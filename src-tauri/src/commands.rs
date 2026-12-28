//! The commands the UI may call. Each one is listed in `build.rs` and allowed
//! in `capabilities/main.json`; nothing else is reachable from the web view.

use serde::Serialize;
use tauri::State;
use ts_rs::TS;

use furozip_core::AppError;
use furozip_core::archive::Archive;
use furozip_core::extract::{self, ConflictChoice, Resolution, Selection};
use furozip_core::listing::EntryKind;
use furozip_core::secret::Password;
use furozip_core::tree::{Folder, NodeId, Row, Sort};
use furozip_finder::drag::{self, Dropped, Promise};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::create::{CreateOptions, OfferId};
use crate::edit::{self, ArchiveEdit, Items};
use crate::jobs::{self, ChangeJob, CreateJob, ExtractTarget, JobEvent, JobId, JobKind, What};
use crate::menu::{self, ContextEntry};
use crate::prefs::{Layout, Preferences};
use crate::session::{
    AfterOpen, ArchiveEvent, Inspection, SessionId, Target, ViewId, ViewInfo, noting,
};
use crate::state::AppState;
use crate::update::{self, UpdateEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum LicenseId {
    Furozip,
    SevenZip,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct License {
    pub id: LicenseId,
    pub text: &'static str,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct About {
    pub app_version: &'static str,
    /// `None` when the bundled 7zz cannot be run.
    pub seven_zip_version: Option<String>,
    pub licenses: Vec<License>,
}

#[tauri::command]
pub fn preferences(state: State<'_, AppState>) -> Preferences {
    state.preferences()
}

/// Panels shown or hidden from the toolbar, widths after a drag.
#[tauri::command]
pub fn set_layout<R: Runtime>(app: AppHandle<R>, layout: Layout) -> Result<(), AppError> {
    let state = app.state::<AppState>();
    let before = state.choices().layout;
    let layout = layout.clamped();
    if !state.update(|c| c.layout = layout) {
        return Ok(());
    }
    // the View menu's check marks follow; a width alone needs no new menu
    if (
        before.sidebar,
        before.inspector,
        before.mode,
        before.mac_files,
    ) != (
        layout.sidebar,
        layout.inspector,
        layout.mode,
        layout.mac_files,
    ) {
        crate::apply_preferences(&app).map_err(|e| AppError::io("menu", e))?;
    }
    let _ = app.emit("preferences", state.preferences());
    Ok(())
}

#[tauri::command]
pub async fn about(state: State<'_, AppState>) -> Result<About, AppError> {
    // never fails today: an unusable 7zz is shown as such, not as an error
    let seven_zip_version = match state.engine() {
        Ok(engine) => engine.version().await.ok(),
        Err(_) => None,
    };
    Ok(About {
        app_version: env!("CARGO_PKG_VERSION"),
        seven_zip_version,
        licenses: vec![
            License {
                id: LicenseId::Furozip,
                text: include_str!("../../LICENSE"),
            },
            License {
                id: LicenseId::SevenZip,
                text: include_str!("../../THIRD_PARTY_LICENSES/7-Zip/License.txt"),
            },
        ],
    })
}

/// Show the open panel; the choice is opened like a drop or a double-click.
#[tauri::command]
pub fn pick_archive<R: Runtime>(app: AppHandle<R>) {
    crate::pick_archive(&app);
}

/// The archive's state, for a window that loads after it was opened.
#[tauri::command]
pub fn archive_state(state: State<'_, AppState>) -> Option<ArchiveEvent> {
    state.sessions.last_event()
}

/// One folder, sorted, optionally filtered by a recursive search.
/// `None`: the session was replaced meanwhile.
#[tauri::command]
pub fn open_view(
    state: State<'_, AppState>,
    session: SessionId,
    dir: NodeId,
    sort: Sort,
    query: Option<String>,
) -> Option<ViewInfo> {
    state.sessions.open_view(
        session,
        dir,
        sort,
        query.as_deref(),
        state.choices().layout.mac_files(),
    )
}

/// Give the session its password. Hidden names: the archive is opened with
/// it (then `opened` is emitted). Visible names: it is checked on the content.
/// Kept in Rust until the archive is replaced; `WrongPasswordOrCorrupt` lets
/// the UI ask again.
#[tauri::command]
pub async fn unlock<R: Runtime>(
    app: AppHandle<R>,
    session: SessionId,
    password: Password,
) -> Result<(), AppError> {
    password.validate()?;
    let state = app.state::<AppState>();
    let Some(unlocking) = state.sessions.unlocking(session) else {
        return Err(AppError::Cancelled);
    };
    let engine = state
        .engine()
        .map_err(|e| AppError::io("private folder", e))?;
    let cancel = Some(&unlocking.cancel);
    match unlocking.archive {
        Some(archive) => {
            archive.check_password(&engine, &password, cancel).await?;
            state.sessions.unlocked(session, password, None);
        }
        None => match Archive::open(&engine, &unlocking.path, Some(&password), cancel).await? {
            furozip_core::archive::Opened::Open(archive) => {
                let event = ArchiveEvent::Opened {
                    session,
                    summary: archive.summary(),
                    dir: NodeId::ROOT,
                    refreshed: false,
                };
                if state
                    .sessions
                    .unlocked(session, password, Some((*archive, event.clone())))
                {
                    let _ = app.emit("archive", &event);
                }
            }
            // a password was given: 7zz would not ask for one again
            furozip_core::archive::Opened::Locked => return Err(AppError::WrongPasswordOrCorrupt),
        },
    }
    Ok(())
}

/// Extract the whole archive or a selection: Rust asks where with the folder
/// panel (or, for `Here`, writes next to the archive), then reports on `events`. `false`: nothing started (panel cancelled,
/// selection gone, another job running). `PasswordRequired`: call `unlock`,
/// then try again.
#[tauri::command]
pub async fn extract<R: Runtime>(
    app: AppHandle<R>,
    session: SessionId,
    target: ExtractTarget,
    events: Channel<JobEvent>,
) -> Result<bool, AppError> {
    let state = app.state::<AppState>();
    if state.jobs.busy() {
        return Ok(false);
    }
    let Some(selected) = state.sessions.selection(session, &target) else {
        return Ok(false);
    };
    noting(&app, selected.archive.check_unchanged())?;
    let here = matches!(target, ExtractTarget::Here);
    let mut target = selected;
    // asked before the folder panel, not after
    if target.password.is_none() && extract::needs_password(&target.archive, &target.what) {
        return Err(AppError::PasswordRequired);
    }
    let destination = if here {
        let mac = state.choices().layout.mac_files();
        let (folder, selection) = jobs::here_destination(&target.archive, mac)?;
        target.what = selection;
        folder
    } else {
        let Some(folder) = jobs::pick_destination(&app, &target.archive).await else {
            return Ok(false);
        };
        folder
    };
    let shown = destination
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| destination.to_string_lossy().into_owned());
    Ok(jobs::start(
        &app,
        JobKind::Extract,
        events,
        target,
        destination,
        shown,
        |_| {},
    ))
}

/// Drag the rows of a view out of the window (macOS): they are promised to
/// the Finder, or any app that takes files, and extracted where they are
/// dropped, in a job reported on `events`. `false`: no drag started (rows
/// gone, another job running, not macOS). `PasswordRequired`: as for
/// `extract`; once unlocked, the rows are dragged again.
#[tauri::command]
pub fn drag_out<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    session: SessionId,
    view: ViewId,
    ranges: Vec<(u32, u32)>,
    events: Channel<JobEvent>,
) -> Result<bool, AppError> {
    let state = app.state::<AppState>();
    if state.jobs.busy() {
        return Ok(false);
    }
    let Some(target) = state.sessions.selection(
        session,
        &ExtractTarget::Items {
            items: Items::Rows { view, ranges },
        },
    ) else {
        return Ok(false);
    };
    noting(&app, target.archive.check_unchanged())?;
    // asked now: once dropped, there is no one left to ask
    if target.password.is_none() && extract::needs_password(&target.archive, &target.what) {
        return Err(AppError::PasswordRequired);
    }
    let tree = &target.archive.tree;
    let promises = extract::landing(tree, &target.what)
        .into_iter()
        .map(|id| {
            let node = tree.node(id);
            Promise {
                name: node.name.to_string(),
                folder: node.kind == EntryKind::Dir,
            }
        })
        .collect();
    let handle = app.clone();
    Ok(drag::drag_out(&window, promises, move |dropped| {
        let Dropped { folder, done } = dropped;
        let shown = folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| folder.to_string_lossy().into_owned());
        // another job running: `done` is dropped unfinished, the drop fails
        jobs::start(
            &handle,
            JobKind::Drop,
            events,
            target,
            folder,
            shown,
            move |written| done.finish(written),
        );
    }))
}

/// Open the file at `index` of a view in its default app, from a read-only
/// copy in the private folder. `false`: not a file, or another job runs.
/// `PasswordRequired`: as for `extract`.
#[tauri::command]
pub fn open_entry<R: Runtime>(
    app: AppHandle<R>,
    session: SessionId,
    view: ViewId,
    index: u32,
    events: Channel<JobEvent>,
) -> Result<bool, AppError> {
    let state = app.state::<AppState>();
    if state.jobs.busy() {
        return Ok(false);
    }
    let Some(target) = state.sessions.file(session, view, index) else {
        return Ok(false);
    };
    let (archive, id) = (&target.archive, target.what);
    noting(&app, archive.check_unchanged())?;
    let node = archive.tree.node(id);
    let (shown, base) = (node.name.to_string(), node.parent);
    // one folder per opening: two entries of the same name never collide
    let destination = state
        .temp
        .dir("opened")
        .and_then(|dir| {
            let dir = tempfile::Builder::new()
                .prefix("open-")
                .tempdir_in(dir)?
                .keep();
            Ok(dir)
        })
        .map_err(|e| AppError::io("private folder", e))?;
    let selection = Selection::Entries {
        base,
        nodes: vec![id],
    };
    if target.password.is_none() && extract::needs_password(archive, &selection) {
        return Err(AppError::PasswordRequired);
    }
    let target = Target {
        archive: target.archive,
        what: selection,
        password: target.password,
    };
    Ok(jobs::start(
        &app,
        JobKind::Open,
        events,
        target,
        destination,
        shown,
        |_| {},
    ))
}

#[tauri::command]
pub fn resolve_conflict(
    state: State<'_, AppState>,
    job: JobId,
    choice: ConflictChoice,
    apply_to_all: bool,
) {
    state.jobs.answer(
        job,
        Resolution {
            choice,
            apply_to_all,
        },
    );
}

#[tauri::command]
pub fn cancel_job(state: State<'_, AppState>, job: JobId) {
    state.jobs.cancel(job);
}

/// Show what a finished extraction wrote, selected in the Finder.
#[tauri::command]
pub fn reveal_job(state: State<'_, AppState>, job: JobId) -> Result<(), AppError> {
    match state.jobs.revealable(job) {
        Some(paths) => jobs::reveal(&paths),
        None => Ok(()),
    }
}

/// Show the panel to choose files and folders to compress; the choice comes
/// back as a `create-request` event.
#[tauri::command]
pub fn pick_sources<R: Runtime>(app: AppHandle<R>) {
    crate::create::pick_sources(&app);
}

/// Save the offered archive in another folder: the folder panel, then its
/// name. `None`: cancelled, or the offer was replaced.
#[tauri::command]
pub async fn change_create_folder<R: Runtime>(app: AppHandle<R>, offer: OfferId) -> Option<String> {
    crate::create::change_folder(&app, offer).await
}

/// Write the offered sources into a new archive, reporting on `events`.
/// Refused before anything starts (bad name, password that cannot work,
/// source gone): the error. `false`: the offer was replaced, or another job
/// runs. The password is kept only while the job runs.
#[tauri::command]
pub fn create_archive<R: Runtime>(
    app: AppHandle<R>,
    offer: OfferId,
    options: CreateOptions,
    password: Option<Password>,
    events: Channel<JobEvent>,
) -> Result<bool, AppError> {
    let state = app.state::<AppState>();
    if state.jobs.busy() {
        return Ok(false);
    }
    let Some((sources, folder)) = state.creations.get(offer) else {
        return Ok(false);
    };
    let work = CreateJob {
        sources,
        folder,
        options,
        password,
    };
    furozip_core::create::check(&work.request())?;
    let started = jobs::start_create(&app, events, work);
    if started {
        state.creations.take(offer);
    }
    Ok(started)
}

/// Offer an empty archive to the creation form (`create-request`).
#[tauri::command]
pub fn offer_empty_archive<R: Runtime>(app: AppHandle<R>) {
    crate::create::offer_empty(&app);
}

/// The panel to choose files to add to the open archive; they come back as
/// an `add-request` event.
#[tauri::command]
pub fn pick_additions<R: Runtime>(app: AppHandle<R>) {
    crate::add::pick(&app);
}

/// Add the offered files into the folder `dir` of the archive, reporting on
/// `events`; the archive is then shown again, in that folder, under a new
/// session. `false`: the offer or the session was replaced, or another job
/// runs. `PasswordRequired`: call `unlock`, then try again: the offer stays.
/// Refused before anything starts (a format that takes no files, a source
/// gone): the error.
#[tauri::command]
pub fn add_files<R: Runtime>(
    app: AppHandle<R>,
    session: SessionId,
    dir: NodeId,
    offer: OfferId,
    events: Channel<JobEvent>,
) -> Result<bool, AppError> {
    let state = app.state::<AppState>();
    if state.jobs.busy() {
        return Ok(false);
    }
    let Some(sources) = state.additions.get(offer, session) else {
        return Ok(false);
    };
    let Some(target) = state.sessions.addition(session, dir) else {
        return Ok(false);
    };
    let work = ChangeJob {
        session,
        archive: target.archive,
        password: target.password,
        what: What::Add {
            sources,
            into: dir,
            on_conflict: None,
        },
    };
    noting(&app, work.check())?;
    let started = jobs::start_change(&app, events, work);
    if started {
        state.additions.take(offer);
    }
    Ok(started)
}

/// Delete, rename, create a folder or paste, reporting on `events`; the
/// archive is then shown again, in the same folder, under a new session.
/// `false`: the session or the rows were replaced, or another job runs.
/// `PasswordRequired`: call `unlock`, then try again. Refused before anything
/// starts (a name taken, nothing to paste…): the error.
#[tauri::command]
pub fn edit_archive<R: Runtime>(
    app: AppHandle<R>,
    session: SessionId,
    edit: ArchiveEdit,
    events: Channel<JobEvent>,
) -> Result<bool, AppError> {
    noting(&app, edit::start(&app, session, edit, events))
}

/// Remember entries for the next paste, which moves them. Returns their ids.
#[tauri::command]
pub fn cut_entries<R: Runtime>(app: AppHandle<R>, session: SessionId, items: Items) -> Vec<NodeId> {
    edit::cut(&app, session, &items)
}

/// Put entries on the system clipboard, extracted into the private folder
/// first; reported on `events`. `false` and `PasswordRequired`: as for `extract`.
#[tauri::command]
pub fn copy_entries<R: Runtime>(
    app: AppHandle<R>,
    session: SessionId,
    items: Items,
    events: Channel<JobEvent>,
) -> Result<bool, AppError> {
    noting(&app, edit::copy(&app, session, &items, events))
}

/// Where folders of session `from` are in `session`, the same archive read
/// again: those that are gone are left out.
#[tauri::command]
pub fn follow_folders(
    state: State<'_, AppState>,
    session: SessionId,
    from: SessionId,
    folders: Vec<NodeId>,
) -> Vec<NodeId> {
    state.sessions.follow_folders(session, from, &folders)
}

/// Show a context menu under the pointer; `null` is a separator. The choice
/// comes back as a `context-menu` event.
#[tauri::command]
pub fn context_menu<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    entries: Vec<Option<ContextEntry>>,
) -> Result<(), AppError> {
    menu::context(&app, &window, &entries).map_err(|e| AppError::io("menu", e))
}

/// Open the archive a finished creation wrote.
#[tauri::command]
pub fn open_job<R: Runtime>(app: AppHandle<R>, job: JobId) {
    if let Some(path) = app.state::<AppState>().jobs.created(job) {
        crate::session::open(&app, path);
    }
}

/// The folders inside `dir`, for the sidebar. `None`: the session was replaced.
#[tauri::command]
pub fn folders(state: State<'_, AppState>, session: SessionId, dir: NodeId) -> Option<Vec<Folder>> {
    let mac = state.choices().layout.mac_files();
    state.sessions.folders(session, dir, mac)
}

/// What the inspector shows for the selected rows (`[start, end)` ranges);
/// none selected: the folder shown. `None`: the view was replaced.
#[tauri::command]
pub fn inspect(
    state: State<'_, AppState>,
    session: SessionId,
    view: ViewId,
    ranges: Vec<(u32, u32)>,
) -> Option<Inspection> {
    state.sessions.inspect(session, view, &ranges)
}

/// The data of a previewable file, as raw bytes (an `ArrayBuffer` in the UI).
/// Read into memory with `x -so`, never written to disk. A newer preview
/// cancels this one: `Cancelled`.
#[tauri::command]
pub async fn preview(
    state: State<'_, AppState>,
    session: SessionId,
    node: NodeId,
) -> Result<tauri::ipc::Response, AppError> {
    let Some(target) = state.sessions.preview(session) else {
        return Err(AppError::Cancelled);
    };
    if target.archive.tree.get(node).is_none() {
        return Err(AppError::io("preview", "no such entry"));
    }
    let engine = state
        .engine()
        .map_err(|e| AppError::io("private folder", e))?;
    let bytes = target
        .archive
        .read_preview(
            &engine,
            node,
            target.password.as_deref(),
            Some(&target.cancel),
        )
        .await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// The data of an image shown as a thumbnail in the grid view, as raw bytes:
/// the web view scales it down. Read into memory, never written to disk;
/// images over 8 MiB are refused. Another view cancels it: `Cancelled`.
#[tauri::command]
pub async fn thumbnail(
    state: State<'_, AppState>,
    session: SessionId,
    view: ViewId,
    node: NodeId,
) -> Result<tauri::ipc::Response, AppError> {
    let Some(target) = state.sessions.thumbnail(session, view) else {
        return Err(AppError::Cancelled);
    };
    if target.archive.tree.get(node).is_none() {
        return Err(AppError::io("thumbnail", "no such entry"));
    }
    let engine = state
        .engine()
        .map_err(|e| AppError::io("private folder", e))?;
    let bytes = target
        .archive
        .read_thumbnail(
            &engine,
            node,
            target.password.as_deref(),
            Some(&target.cancel),
        )
        .await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Rows `start..end` of a view. `None`: the view was replaced meanwhile.
#[tauri::command]
pub fn view_rows(
    state: State<'_, AppState>,
    session: SessionId,
    view: ViewId,
    start: u32,
    end: u32,
) -> Option<Vec<Row>> {
    state.sessions.rows(session, view, start, end)
}

/// The update offered, downloading or installed, for a window that loads after
/// the `update` event.
#[tauri::command]
pub fn update_state(state: State<'_, AppState>) -> Option<UpdateEvent> {
    state.updates.last_event()
}

/// Downloads and installs the update offered; the outcome arrives as `update` events.
#[tauri::command]
pub async fn install_update<R: Runtime>(app: AppHandle<R>) {
    update::install(&app).await;
}

/// Starts the installed version. `false`: a job runs, the UI waits for it.
#[tauri::command]
pub fn restart_to_update<R: Runtime>(app: AppHandle<R>) -> bool {
    if app.state::<AppState>().jobs.busy() {
        return false;
    }
    update::restart(&app);
    true
}

/// The release page of the version offered, in the browser.
#[tauri::command]
pub fn update_notes(state: State<'_, AppState>) -> Result<(), AppError> {
    let Some(version) = state.updates.offered_version() else {
        return Ok(());
    };
    tauri_plugin_opener::open_url(update::notes_url(&version), None::<&str>)
        .map_err(|e| AppError::io("browser", e))
}

/// What the Finder asked for when it opened this archive (Services menu):
/// extract it at once. Answered once per session; `None` otherwise.
#[tauri::command]
pub fn after_open(state: State<'_, AppState>, session: SessionId) -> Option<AfterOpen> {
    state.sessions.take_after_open(session)
}
