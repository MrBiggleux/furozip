//! Creating an archive. Rust keeps the files and folders the user chose (by
//! panel or drop) and offers them to the UI by name only, with the
//! `create-request` event. The UI fills in the form and names the offer back
//! in `create_archive`.
//!
//! Also the window's drop zones: one regular file can be opened or
//! compressed, anything else only compressed.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use furozip_core::create;
use furozip_core::tree::RowKind;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, Runtime, Window};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;
use ts_rs::TS;

use crate::locales;
use crate::state::AppState;

pub type OfferId = u64;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SourceItem {
    pub name: String,
    pub kind: RowKind,
}

/// Sent as the `create-request` event: open the creation form.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct CreateOffer {
    pub offer: OfferId,
    pub items: Vec<SourceItem>,
    /// The archive's name without its extension.
    pub suggested: String,
    /// The folder it will be saved in, by name.
    pub folder: String,
}

/// The form, as the UI sends it.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct CreateOptions {
    pub name: String,
    pub format: create::Format,
    pub level: create::Level,
    pub exclude_mac: bool,
    pub hide_names: bool,
}

/// Where a drop would land.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum DropZone {
    Open,
    Compress,
}

/// Sent as the `drag-hover` event while files are dragged over the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DragHover {
    pub active: bool,
    /// One regular file: the window shows both zones.
    pub can_open: bool,
    pub zone: DropZone,
}

impl DragHover {
    const NONE: DragHover = DragHover {
        active: false,
        can_open: false,
        zone: DropZone::Compress,
    };
}

pub struct Offer {
    pub sources: Vec<PathBuf>,
    pub folder: PathBuf,
}

#[derive(Default)]
pub struct Creations {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    next: OfferId,
    offer: Option<(OfferId, Offer)>,
    /// What the window last showed of a drag in progress.
    drag: Option<DragHover>,
}

impl Creations {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Replaces any earlier offer: the form shows the latest one.
    fn offer(&self, offer: Offer) -> OfferId {
        let mut inner = self.lock();
        inner.next += 1;
        let id = inner.next;
        inner.offer = Some((id, offer));
        id
    }

    /// Sources and folder of a live offer.
    pub fn get(&self, id: OfferId) -> Option<(Vec<PathBuf>, PathBuf)> {
        self.lock()
            .offer
            .as_ref()
            .filter(|(offer, _)| *offer == id)
            .map(|(_, o)| (o.sources.clone(), o.folder.clone()))
    }

    pub fn take(&self, id: OfferId) {
        let mut inner = self.lock();
        if inner.offer.as_ref().is_some_and(|(offer, _)| *offer == id) {
            inner.offer = None;
        }
    }

    fn set_folder(&self, id: OfferId, folder: PathBuf) -> bool {
        match self.lock().offer.as_mut().filter(|(offer, _)| *offer == id) {
            Some((_, offer)) => {
                offer.folder = folder;
                true
            }
            None => false,
        }
    }
}

/// A folder or file as the UI may show it: its name, never its path.
pub fn shown(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

fn kind(path: &Path) -> RowKind {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_symlink() => RowKind::Link,
        Ok(m) if m.is_dir() => RowKind::Dir,
        _ => RowKind::File,
    }
}

/// Offer `sources` to the form, to be saved next to the first one.
pub fn offer<R: Runtime>(app: &AppHandle<R>, mut sources: Vec<PathBuf>) {
    sources.dedup();
    sources.retain(|p| p.symlink_metadata().is_ok());
    let Some(folder) = sources.first().and_then(|p| p.parent()).map(Path::to_owned) else {
        return;
    };
    let event = CreateOffer {
        offer: 0,
        items: sources
            .iter()
            .map(|p| SourceItem {
                name: shown(p),
                kind: kind(p),
            })
            .collect(),
        suggested: create::suggested_name(&sources),
        folder: shown(&folder),
    };
    let state = app.state::<AppState>();
    let offer = state.creations.offer(Offer { sources, folder });
    let _ = app.emit("create-request", CreateOffer { offer, ..event });
}

/// The panel to choose what to compress: files and folders at once on macOS.
pub fn pick_sources<R: Runtime>(app: &AppHandle<R>) {
    let locale = locales::find(app.state::<AppState>().language());
    let title = locale.text("native.compress");
    let handle = app.clone();
    let deliver = move |sources: Vec<PathBuf>| {
        if !sources.is_empty() {
            offer(&handle, sources);
        }
    };

    #[cfg(target_os = "macos")]
    {
        // As the dialog plugin does: build the panel on the main thread, wait
        // for it elsewhere.
        let window = app.get_webview_window("main");
        let _ = app.run_on_main_thread(move || {
            let mut panel = rfd::AsyncFileDialog::new()
                .set_title(title)
                .set_can_create_directories(false);
            if let Some(window) = &window {
                panel = panel.set_parent(window);
            }
            let chosen = panel.pick_files_or_folders();
            std::thread::spawn(move || {
                let chosen = tauri::async_runtime::block_on(chosen).unwrap_or_default();
                deliver(chosen.iter().map(|f| f.path().to_owned()).collect());
            });
        });
    }

    // elsewhere (development on Linux): files only
    #[cfg(not(target_os = "macos"))]
    app.dialog()
        .file()
        .set_title(title)
        .pick_files(move |chosen| {
            deliver(
                chosen
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|f| f.into_path().ok())
                    .collect(),
            );
        });
}

/// The folder panel, to save the archive elsewhere. `None`: cancelled, or the
/// offer was replaced.
pub async fn change_folder<R: Runtime>(app: &AppHandle<R>, id: OfferId) -> Option<String> {
    let state = app.state::<AppState>();
    let (_, folder) = state.creations.get(id)?;
    let locale = locales::find(state.language());
    let (tx, rx) = oneshot::channel();
    let mut panel = app
        .dialog()
        .file()
        .set_title(locale.text("native.saveIn"))
        .set_can_create_directories(true)
        .set_directory(&folder);
    if let Some(window) = app.get_webview_window("main") {
        panel = panel.set_parent(&window);
    }
    panel.pick_folder(move |folder| {
        let _ = tx.send(folder.and_then(|f| f.into_path().ok()));
    });
    let folder = rx.await.ok().flatten()?;
    let name = shown(&folder);
    state.creations.set_folder(id, folder).then_some(name)
}

/// Files dragged over the window. The UI is told which zone is under the
/// pointer, and only when that changes; the paths stay here.
pub fn on_drag<R: Runtime>(window: &Window<R>, event: &tauri::DragDropEvent) {
    use tauri::DragDropEvent;
    let app = window.app_handle();
    let state = app.state::<AppState>();
    let zone_at = |can_open: bool, position: &PhysicalPosition<f64>| {
        let width = window.inner_size().map(|s| s.width).unwrap_or(0);
        if can_open && position.x < f64::from(width) / 2.0 {
            DropZone::Open
        } else {
            DropZone::Compress
        }
    };
    let show = |hover: DragHover| {
        let mut inner = state.creations.lock();
        let changed = match inner.drag.as_mut() {
            Some(last) if *last == hover => false,
            Some(last) => {
                *last = hover;
                true
            }
            None => true,
        };
        drop(inner);
        if changed {
            let _ = app.emit("drag-hover", hover);
        }
    };
    match event {
        DragDropEvent::Enter { paths, position } => {
            let can_open = matches!(paths.as_slice(), [one] if one.is_file());
            let hover = DragHover {
                active: true,
                can_open,
                zone: zone_at(can_open, position),
            };
            state.creations.lock().drag = Some(hover);
            let _ = app.emit("drag-hover", hover);
        }
        DragDropEvent::Over { position } => {
            let can_open = state
                .creations
                .lock()
                .drag
                .as_ref()
                .is_some_and(|last| last.can_open);
            show(DragHover {
                active: true,
                can_open,
                zone: zone_at(can_open, position),
            });
        }
        DragDropEvent::Drop { paths, position } => {
            state.creations.lock().drag = None;
            let _ = app.emit("drag-hover", DragHover::NONE);
            let can_open = matches!(paths.as_slice(), [one] if one.is_file());
            match zone_at(can_open, position) {
                DropZone::Open => crate::session::open(app, paths[0].clone()),
                DropZone::Compress => offer(app, paths.clone()),
            }
        }
        DragDropEvent::Leave => {
            state.creations.lock().drag = None;
            let _ = app.emit("drag-hover", DragHover::NONE);
        }
        _ => {}
    }
}
