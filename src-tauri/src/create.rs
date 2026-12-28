//! Creating an archive. Rust keeps the files and folders the user chose (by
//! panel or drop) and offers them to the UI by name only, with the
//! `create-request` event. The UI fills in the form and names the offer back
//! in `create_archive`.
//!
//! An offer may hold nothing: the form then creates an empty archive.
//!
//! Also the window's drop zones: one regular file can be opened, anything
//! can be compressed, and added to the open archive when it takes files.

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
    /// None: an empty archive, to add files to later.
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
    /// Into the folder the open archive shows.
    Add,
    Compress,
}

/// Sent as the `drag-hover` event while files are dragged over the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DragHover {
    pub active: bool,
    /// One regular file: the window shows an « Open » zone.
    pub can_open: bool,
    /// An archive that takes files is open, and no job runs: an « Add » zone.
    pub can_add: bool,
    pub zone: DropZone,
}

impl DragHover {
    const NONE: DragHover = DragHover {
        active: false,
        can_open: false,
        can_add: false,
        zone: DropZone::Compress,
    };

    /// The zones side by side, left to right.
    fn zones(can_open: bool, can_add: bool) -> Vec<DropZone> {
        let mut zones = Vec::with_capacity(3);
        if can_open {
            zones.push(DropZone::Open);
        }
        if can_add {
            zones.push(DropZone::Add);
        }
        zones.push(DropZone::Compress);
        zones
    }

    /// The zone at `x`, in a window `width` wide: both in the same unit.
    fn zone_at(can_open: bool, can_add: bool, x: f64, width: f64) -> DropZone {
        let zones = Self::zones(can_open, can_add);
        let index = (x.max(0.0) * zones.len() as f64 / width.max(1.0)) as usize;
        zones[index.min(zones.len() - 1)]
    }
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
    let suggested = create::suggested_name(&sources);
    send(app, sources, folder, suggested);
}

/// Offer an empty archive, saved next to the open one, else on the Desktop.
pub fn offer_empty<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<AppState>();
    let Some(folder) = state
        .sessions
        .folder()
        .or_else(|| app.path().desktop_dir().ok())
        .or_else(|| app.path().home_dir().ok())
    else {
        return;
    };
    let name = locales::find(state.language()).text("native.emptyArchive");
    send(app, Vec::new(), folder, name.to_owned());
}

fn send<R: Runtime>(app: &AppHandle<R>, sources: Vec<PathBuf>, folder: PathBuf, suggested: String) {
    let event = CreateOffer {
        offer: 0,
        items: sources
            .iter()
            .map(|p| SourceItem {
                name: shown(p),
                kind: kind(p),
            })
            .collect(),
        suggested,
        folder: shown(&folder),
    };
    let state = app.state::<AppState>();
    let offer = state.creations.offer(Offer { sources, folder });
    let _ = app.emit("create-request", CreateOffer { offer, ..event });
}

/// The panel to choose what to compress: files and folders at once on macOS.
pub fn pick_sources<R: Runtime>(app: &AppHandle<R>) {
    let locale = locales::find(app.state::<AppState>().language());
    let handle = app.clone();
    pick_paths(app, locale.text("native.compress"), move |sources| {
        offer(&handle, sources)
    });
}

/// A panel to choose files and folders (files only on Linux). `deliver` is
/// called on another thread, and not when the panel is cancelled.
pub fn pick_paths<R: Runtime>(
    app: &AppHandle<R>,
    title: &'static str,
    deliver: impl FnOnce(Vec<PathBuf>) + Send + 'static,
) {
    let deliver = move |sources: Vec<PathBuf>| {
        if !sources.is_empty() {
            deliver(sources);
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
    // Tauri calls the position physical, but wry gives it in logical points
    // (AppKit's and GTK's): it is compared with the logical width. On a Retina
    // screen the physical one is twice as large, and shifts every zone.
    let zone_at = |can_open: bool, can_add: bool, position: &PhysicalPosition<f64>| {
        let scale = window.scale_factor().unwrap_or(1.0);
        let width = window
            .inner_size()
            .map(|s| s.to_logical::<f64>(scale).width)
            .unwrap_or(0.0);
        DragHover::zone_at(can_open, can_add, position.x, width)
    };
    // decided when the drag comes in: a job that ends meanwhile adds no zone
    let can_add = || !state.jobs.busy() && state.sessions.updatable().is_some();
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
            let can_add = can_add();
            let hover = DragHover {
                active: true,
                can_open,
                can_add,
                zone: zone_at(can_open, can_add, position),
            };
            state.creations.lock().drag = Some(hover);
            let _ = app.emit("drag-hover", hover);
        }
        DragDropEvent::Over { position } => {
            let Some(last) = state.creations.lock().drag else {
                return;
            };
            show(DragHover {
                zone: zone_at(last.can_open, last.can_add, position),
                ..last
            });
        }
        DragDropEvent::Drop { paths, position } => {
            let last = state.creations.lock().drag.take();
            let _ = app.emit("drag-hover", DragHover::NONE);
            let can_open = matches!(paths.as_slice(), [one] if one.is_file());
            let can_add = last.is_some_and(|l| l.can_add) && can_add();
            match zone_at(can_open, can_add, position) {
                DropZone::Open => crate::session::open(app, paths[0].clone()),
                DropZone::Add => {
                    if let Some(session) = state.sessions.updatable() {
                        crate::add::offer(app, session, paths.clone());
                    }
                }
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

#[cfg(test)]
mod tests {
    use super::{DragHover, DropZone};

    #[test]
    fn zones_share_the_width_of_the_window() {
        let at = |x| DragHover::zone_at(true, true, x, 900.0);
        assert_eq!(at(10.0), DropZone::Open);
        assert_eq!(at(299.0), DropZone::Open);
        assert_eq!(at(301.0), DropZone::Add);
        assert_eq!(at(599.0), DropZone::Add);
        assert_eq!(at(601.0), DropZone::Compress);
        // on the edges, or a point outside
        assert_eq!(at(900.0), DropZone::Compress);
        assert_eq!(at(-3.0), DropZone::Open);
        assert_eq!(DragHover::zone_at(false, true, 440.0, 900.0), DropZone::Add);
        assert_eq!(
            DragHover::zone_at(false, false, 10.0, 900.0),
            DropZone::Compress
        );
    }
}
