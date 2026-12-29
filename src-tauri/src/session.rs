//! The open archive. One at a time: opening another one replaces it (and
//! cancels its analysis if it is still running). An archive on screen stays
//! until the other one is known to be readable: a wrong file, dropped by
//! mistake, costs neither the folder shown nor the selection, nor a password
//! being typed.
//!
//! The UI never sees a disk path. It gets a [`SessionId`] and the file name, then
//! asks for *views* (one folder, sorted, maybe filtered) and pages of rows.
//! Every answer carries the ids it was made for: an answer for a replaced
//! archive or view is dropped instead of being shown in the wrong place.
//!
//! The password, once given, stays here with the session and nowhere else: it
//! is wiped (`SecretString`) when the session is replaced or the app quits.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use furozip_core::AppError;
use furozip_core::archive::{Archive, ArchiveSummary, Opened};
use furozip_core::engine::CancellationToken;
use furozip_core::extract::Selection;
use furozip_core::inspect::{self, Details, Summary};
use furozip_core::listing::EntryKind;
use furozip_core::secret::Password;
use furozip_core::tree::{Crumb, Folder, MacFiles, NodeId, Row, Sort, path_key};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use ts_rs::TS;

use crate::edit::Items;
use crate::jobs::ExtractTarget;
use crate::state::AppState;

pub type SessionId = u64;
pub type ViewId = u64;

/// Sent as the `archive` event, and kept to answer `archive_state` (a window
/// that loads after a double-click in the Finder missed the event).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ArchiveEvent {
    Opening {
        session: SessionId,
        name: String,
        /// Another archive is open, or asks for its password: it stays on
        /// screen until this one is read.
        keeps_open: bool,
    },
    Opened {
        session: SessionId,
        summary: ArchiveSummary,
        /// The folder to show first: the root, or the one on screen when the
        /// archive is read again.
        dir: NodeId,
        /// The same archive, read again after a change: no unwrapping
        /// animation this time.
        refreshed: bool,
    },
    /// The names are hidden behind a password.
    Locked { session: SessionId, name: String },
    /// Any archive already open is still there, under its own session.
    Failed {
        session: SessionId,
        name: String,
        error: AppError,
    },
}

impl ArchiveEvent {
    fn set_session(&mut self, id: SessionId) {
        match self {
            Self::Opening { session, .. }
            | Self::Opened { session, .. }
            | Self::Locked { session, .. }
            | Self::Failed { session, .. } => *session = id,
        }
    }
}

/// What to do once the archive is open, when it was opened for that from the
/// Finder's Services menu. The UI asks with `after_open` when it shows the
/// archive, and starts the extraction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum AfterOpen {
    /// Next to the archive, without asking (`ExtractTarget::Here`).
    ExtractHere,
    /// Asking where with the folder panel (`ExtractTarget::All`).
    ExtractTo,
}

/// One folder of the archive as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ViewInfo {
    pub view: ViewId,
    pub dir: NodeId,
    pub count: u32,
    /// From the archive (named after its file) down to `dir`.
    pub breadcrumb: Vec<Crumb>,
    /// Rows to select, as `[start, end)` ranges: what was just added, renamed
    /// or moved. For the first view after the archive was read again.
    pub select: Vec<(u32, u32)>,
}

struct View {
    id: ViewId,
    dir: NodeId,
    ids: Vec<NodeId>,
    /// Stops the view's thumbnails when another view replaces it.
    thumbnails: CancellationToken,
}

/// What the inspector shows for a selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Inspection {
    /// One entry, or the folder shown when nothing is selected.
    Entry {
        details: Details,
    },
    Many {
        summary: Summary,
    },
}

/// What `preview` reads.
pub struct PreviewTarget {
    pub archive: Arc<Archive>,
    pub password: Option<Arc<Password>>,
    pub cancel: CancellationToken,
}

struct Current {
    id: SessionId,
    path: PathBuf,
    cancel: CancellationToken,
    archive: Option<Arc<Archive>>,
    /// Shared with a running job, which may outlive the session briefly.
    password: Option<Arc<Password>>,
    view: Option<View>,
    /// The preview being read: cancelled by the next one.
    preview: Option<CancellationToken>,
    last: ArchiveEvent,
    /// Taken by the UI once, when it shows the archive.
    then: Option<AfterOpen>,
    /// The folder on screen.
    shown: NodeId,
    /// Cut, to be moved by the next paste.
    cut: Vec<NodeId>,
    /// What the last change touched, to select it.
    touched: HashSet<NodeId>,
    /// The archive before it was read again: its session, and where its
    /// folders are now.
    before: Option<(SessionId, HashMap<NodeId, NodeId>)>,
}

/// The archive read again: after a change made here, or by something else.
pub struct Fresh {
    pub archive: Archive,
    /// What the change touched and moved ([`furozip_core::update::Updated`]).
    pub items: Vec<Vec<u8>>,
    pub moved: Vec<(Vec<u8>, Vec<u8>)>,
    /// Changed by something else: a password checked before may be wrong now.
    pub foreign: bool,
}

/// What a job needs from the session.
pub struct Target<T> {
    pub archive: Arc<Archive>,
    pub what: T,
    pub password: Option<Arc<Password>>,
}

/// What `unlock` works on.
pub struct Unlocking {
    pub path: PathBuf,
    pub cancel: CancellationToken,
    /// `None`: the names are hidden, the archive is not open yet.
    pub archive: Option<Arc<Archive>>,
}

#[derive(Default)]
pub struct Sessions {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    next: u64,
    current: Option<Current>,
    /// Being analysed while `current` (open or locked) stays on screen.
    opening: Option<Current>,
}

impl Sessions {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A new session replaces the current one: at once, or when an archive is
    /// open or locked, once this one is read ([`Self::finish`]).
    fn begin(
        &self,
        name: String,
        path: PathBuf,
        then: Option<AfterOpen>,
    ) -> (SessionId, CancellationToken, ArchiveEvent) {
        let mut inner = self.lock();
        if let Some(previous) = inner.opening.take() {
            previous.cancel.cancel();
        }
        let keep = inner
            .current
            .as_ref()
            .is_some_and(|c| c.archive.is_some() || matches!(c.last, ArchiveEvent::Locked { .. }));
        if !keep && let Some(previous) = inner.current.take() {
            previous.cancel.cancel();
        }
        inner.next += 1;
        let id = inner.next;
        let cancel = CancellationToken::new();
        let event = ArchiveEvent::Opening {
            session: id,
            name,
            keeps_open: keep,
        };
        let session = Current {
            id,
            path,
            cancel: cancel.clone(),
            archive: None,
            password: None,
            view: None,
            preview: None,
            last: event.clone(),
            then,
            shown: NodeId::ROOT,
            cut: Vec::new(),
            touched: HashSet::new(),
            before: None,
        };
        if keep {
            inner.opening = Some(session);
        } else {
            inner.current = Some(session);
        }
        (id, cancel, event)
    }

    /// Store the result, unless yet another archive was opened meanwhile.
    /// Returns the event to send, `None` when there is nothing to say. An
    /// archive that failed to open leaves the one on screen in place.
    fn finish(
        &self,
        id: SessionId,
        archive: Option<Archive>,
        mut event: ArchiveEvent,
    ) -> Option<ArchiveEvent> {
        let mut inner = self.lock();
        if let Some(mut session) = inner.opening.take_if(|o| o.id == id) {
            if matches!(event, ArchiveEvent::Failed { .. }) {
                return Some(event);
            }
            if let Some(previous) = inner.current.take() {
                previous.cancel.cancel();
                // read again meanwhile (files were added), under a later id:
                // the UI ignores ids that go back
                if previous.id > id {
                    inner.next += 1;
                    session.id = inner.next;
                    event.set_session(session.id);
                }
            }
            session.archive = archive.map(Arc::new);
            session.last = event.clone();
            inner.current = Some(session);
            return Some(event);
        }
        let current = inner.current.as_mut().filter(|c| c.id == id)?;
        current.archive = archive.map(Arc::new);
        current.last = event.clone();
        Some(event)
    }

    /// The session `unlock` may work on; `None` if it was replaced, or is
    /// still being analysed, or failed.
    pub fn unlocking(&self, session: SessionId) -> Option<Unlocking> {
        let inner = self.lock();
        let current = inner.current.as_ref().filter(|c| c.id == session)?;
        let archive = current.archive.clone();
        if archive.is_none() && !matches!(current.last, ArchiveEvent::Locked { .. }) {
            return None;
        }
        Some(Unlocking {
            path: current.path.clone(),
            cancel: current.cancel.clone(),
            archive,
        })
    }

    /// Keep a checked password, and the archive it opened (hidden names).
    /// `false`: the session was replaced meanwhile; the password is dropped.
    pub fn unlocked(
        &self,
        session: SessionId,
        password: Password,
        opened: Option<(Archive, ArchiveEvent)>,
    ) -> bool {
        let mut inner = self.lock();
        let Some(current) = inner.current.as_mut().filter(|c| c.id == session) else {
            return false;
        };
        current.password = Some(Arc::new(password));
        if let Some((archive, event)) = opened {
            current.archive = Some(Arc::new(archive));
            current.last = event;
        }
        true
    }

    /// The archive of `session` can no longer be shown: opening it again
    /// must not keep it on screen.
    pub fn forget(&self, session: SessionId) {
        let mut inner = self.lock();
        if let Some(gone) = inner.current.take_if(|c| c.id == session) {
            gone.cancel.cancel();
        }
    }

    /// At quit: drop the archive and wipe its password.
    pub fn close(&self) {
        let mut inner = self.lock();
        inner.current = None;
        inner.opening = None;
    }

    /// What the Finder asked for when it opened this session; asked once.
    pub fn take_after_open(&self, session: SessionId) -> Option<AfterOpen> {
        let mut inner = self.lock();
        let current = inner.current.as_mut().filter(|c| c.id == session)?;
        // only once the archive is open: a locked one keeps it until unlocked
        current.archive.as_ref()?;
        current.then.take()
    }

    pub fn last_event(&self) -> Option<ArchiveEvent> {
        self.lock().current.as_ref().map(|c| c.last.clone())
    }

    /// Sort and filter one folder; `None` if the session was replaced.
    pub fn open_view(
        &self,
        session: SessionId,
        dir: NodeId,
        sort: Sort,
        query: Option<&str>,
        mac: MacFiles,
    ) -> Option<ViewInfo> {
        let mut inner = self.lock();
        inner.next += 1;
        let view_id = inner.next;
        let current = inner.current.as_mut().filter(|c| c.id == session)?;
        let archive = current.archive.clone()?;
        let tree = &archive.tree;
        // a stale or wrong id falls back to the root rather than failing, and
        // so does a folder just hidden (inside `__MACOSX`)
        let dir = match tree.get(dir) {
            Some(node)
                if node.kind == EntryKind::Dir
                    && !tree.breadcrumb(dir).iter().any(|c| tree.hidden(c.id, mac)) =>
            {
                dir
            }
            _ => NodeId::ROOT,
        };
        let ids = tree.list(dir, sort, query, mac);
        let breadcrumb = tree
            .breadcrumb(dir)
            .into_iter()
            .map(|c| {
                if c.id == NodeId::ROOT {
                    Crumb {
                        id: c.id,
                        name: archive.name.clone(),
                    }
                } else {
                    c
                }
            })
            .collect();
        let info = ViewInfo {
            view: view_id,
            dir,
            count: ids.len() as u32,
            breadcrumb,
            select: ranges(&ids, &current.touched),
        };
        current.shown = dir;
        if let Some(old) = current.view.take() {
            old.thumbnails.cancel();
        }
        current.view = Some(View {
            id: view_id,
            dir,
            ids,
            thumbnails: current.cancel.child_token(),
        });
        Some(info)
    }

    /// What an extraction of `target` covers; `None` if the session or the view
    /// was replaced, or if the selection is empty.
    pub fn selection(
        &self,
        session: SessionId,
        target: &ExtractTarget,
    ) -> Option<Target<Selection>> {
        match target {
            ExtractTarget::Items { items } => self.items(session, items),
            ExtractTarget::All | ExtractTarget::Here => {
                let inner = self.lock();
                let current = inner.current.as_ref().filter(|c| c.id == session)?;
                Some(Target {
                    archive: current.archive.clone()?,
                    what: Selection::All,
                    password: current.password.clone(),
                })
            }
        }
    }

    /// Entries named by the UI; `None` if the session or the view was
    /// replaced, or if there are none.
    pub fn items(&self, session: SessionId, items: &Items) -> Option<Target<Selection>> {
        let inner = self.lock();
        let current = inner.current.as_ref().filter(|c| c.id == session)?;
        let archive = current.archive.clone()?;
        let (base, nodes) = match items {
            Items::Rows { view, ranges } => {
                let v = current.view.as_ref().filter(|v| v.id == *view)?;
                let mut nodes = Vec::new();
                for &(start, end) in ranges {
                    let end = (end as usize).min(v.ids.len());
                    let start = (start as usize).min(end);
                    nodes.extend_from_slice(&v.ids[start..end]);
                }
                (v.dir, nodes)
            }
            Items::Folder { node } => {
                let parent = archive.tree.get(*node)?.parent;
                let nodes = Vec::from_iter((*node != NodeId::ROOT).then_some(*node));
                (parent, nodes)
            }
        };
        if nodes.is_empty() {
            return None;
        }
        Some(Target {
            archive,
            what: Selection::Entries { base, nodes },
            password: current.password.clone(),
        })
    }

    /// Remember what the next paste moves; replaces an earlier cut.
    pub fn cut(&self, session: SessionId, nodes: Vec<NodeId>) {
        if let Some(current) = self.lock().current.as_mut().filter(|c| c.id == session) {
            current.cut = nodes;
        }
    }

    pub fn cut_nodes(&self, session: SessionId) -> Vec<NodeId> {
        let inner = self.lock();
        let current = inner.current.as_ref().filter(|c| c.id == session);
        current.map(|c| c.cut.clone()).unwrap_or_default()
    }

    /// Where folders of the previous reading of the archive are now, those
    /// that still exist: the sidebar keeps them open.
    pub fn follow_folders(
        &self,
        session: SessionId,
        from: SessionId,
        folders: &[NodeId],
    ) -> Vec<NodeId> {
        let inner = self.lock();
        let current = inner.current.as_ref().filter(|c| c.id == session);
        match current.and_then(|c| c.before.as_ref()) {
            Some((before, now)) if *before == from => folders
                .iter()
                .filter_map(|id| now.get(id).copied())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The open archive, if its file changed since it was read.
    pub fn changed(&self) -> Option<(SessionId, Arc<Archive>, Option<Arc<Password>>)> {
        let inner = self.lock();
        let current = inner.current.as_ref()?;
        let archive = current.archive.as_ref()?;
        matches!(
            archive.check_unchanged(),
            Err(AppError::ArchiveChanged { .. })
        )
        .then(|| (current.id, archive.clone(), current.password.clone()))
    }

    /// The open archive and its password, to change it in its folder `dir`;
    /// `None` if the session was replaced or is not open.
    pub fn addition(&self, session: SessionId, dir: NodeId) -> Option<Target<NodeId>> {
        let inner = self.lock();
        let current = inner.current.as_ref().filter(|c| c.id == session)?;
        Some(Target {
            archive: current.archive.clone()?,
            what: dir,
            password: current.password.clone(),
        })
    }

    /// The folder holding the current archive, whatever its state.
    pub fn folder(&self) -> Option<PathBuf> {
        let inner = self.lock();
        inner.current.as_ref()?.path.parent().map(PathBuf::from)
    }

    /// The current session, if its archive is open and can take files.
    pub fn updatable(&self) -> Option<SessionId> {
        let inner = self.lock();
        let current = inner.current.as_ref()?;
        current
            .archive
            .as_ref()
            .filter(|a| furozip_core::update::updatable(a))
            .map(|_| current.id)
    }

    /// The archive, read again, replaces the one of `session` under a new
    /// session id: every view, row and preview of the old tree is stale. The
    /// folder on screen stays, or follows if it was renamed; deleted, the
    /// nearest one above is shown. `None`: the session was replaced
    /// meanwhile, and the new archive is dropped.
    pub fn refreshed(&self, session: SessionId, fresh: Fresh) -> Option<ArchiveEvent> {
        let Fresh {
            archive,
            items,
            moved,
            foreign,
        } = fresh;
        let mut inner = self.lock();
        inner.next += 1;
        let id = inner.next;
        let current = inner.current.as_mut().filter(|c| c.id == session)?;
        let old = current.archive.clone()?;
        current.cancel.cancel();

        let index = archive.tree.index();
        let moved: HashMap<Vec<u8>, Vec<u8>> = moved.into_iter().collect();
        // parents come first in a tree: each folder's new path from its parent's
        let mut paths: HashMap<NodeId, Vec<u8>> = HashMap::from([(NodeId::ROOT, Vec::new())]);
        let mut now = HashMap::from([(NodeId::ROOT, NodeId::ROOT)]);
        for dir in old.tree.ids() {
            let node = old.tree.node(dir);
            if node.kind != EntryKind::Dir {
                continue;
            }
            let path = moved.get(&old.tree.path(dir)).cloned().unwrap_or_else(|| {
                match paths.get(&node.parent).filter(|parent| !parent.is_empty()) {
                    Some(parent) => [parent, b"/".as_slice(), &node.raw].concat(),
                    None => node.raw.to_vec(),
                }
            });
            if let Some(&found) = index.get(&path_key(&path)) {
                now.insert(dir, found);
            }
            paths.insert(dir, path);
        }
        let dir = paths
            .get(&current.shown)
            .map_or(NodeId::ROOT, |path| archive.tree.nearest_folder(path));
        let event = ArchiveEvent::Opened {
            session: id,
            summary: archive.summary(),
            dir,
            refreshed: true,
        };
        current.touched = items
            .iter()
            .filter_map(|path| index.get(&path_key(path)).copied())
            .collect();
        if foreign && !archive.names_hidden {
            current.password = None;
        }
        current.before = Some((session, now));
        current.cut = Vec::new();
        current.shown = dir;
        current.id = id;
        current.cancel = CancellationToken::new();
        current.archive = Some(Arc::new(archive));
        current.view = None;
        current.preview = None;
        current.last = event.clone();
        Some(event)
    }

    /// The file at `index` of a view, for opening it; `None` for a folder or
    /// a link, or if the view was replaced.
    pub fn file(&self, session: SessionId, view: ViewId, index: u32) -> Option<Target<NodeId>> {
        let inner = self.lock();
        let current = inner.current.as_ref().filter(|c| c.id == session)?;
        let archive = current.archive.clone()?;
        let v = current.view.as_ref().filter(|v| v.id == view)?;
        let id = *v.ids.get(index as usize)?;
        (archive.tree.node(id).kind == EntryKind::File).then(|| Target {
            archive,
            what: id,
            password: current.password.clone(),
        })
    }

    /// The folders inside `dir`, for the sidebar.
    pub fn folders(&self, session: SessionId, dir: NodeId, mac: MacFiles) -> Option<Vec<Folder>> {
        let inner = self.lock();
        let current = inner.current.as_ref().filter(|c| c.id == session)?;
        Some(current.archive.as_ref()?.tree.folders(dir, mac))
    }

    /// The selected rows of a view: nothing selected describes the folder shown.
    pub fn inspect(
        &self,
        session: SessionId,
        view: ViewId,
        ranges: &[(u32, u32)],
    ) -> Option<Inspection> {
        let inner = self.lock();
        let current = inner.current.as_ref().filter(|c| c.id == session)?;
        let archive = current.archive.as_ref()?;
        let v = current.view.as_ref().filter(|v| v.id == view)?;
        let mut ids = Vec::new();
        for &(start, end) in ranges {
            let end = (end as usize).min(v.ids.len());
            let start = (start as usize).min(end);
            ids.extend_from_slice(&v.ids[start..end]);
        }
        let has_password = current.password.is_some();
        Some(match ids.as_slice() {
            [] => Inspection::Entry {
                details: inspect::details(archive, v.dir, has_password),
            },
            [one] => Inspection::Entry {
                details: inspect::details(archive, *one, has_password),
            },
            many => Inspection::Many {
                summary: inspect::summary(&archive.tree, many),
            },
        })
    }

    /// Starts reading a preview: the previous one, if still running, is
    /// cancelled. `None` if the session was replaced.
    pub fn preview(&self, session: SessionId) -> Option<PreviewTarget> {
        let mut inner = self.lock();
        let current = inner.current.as_mut().filter(|c| c.id == session)?;
        let archive = current.archive.clone()?;
        // a child of the session's token: replacing the archive stops it too
        let cancel = current.cancel.child_token();
        if let Some(previous) = current.preview.replace(cancel.clone()) {
            previous.cancel();
        }
        Some(PreviewTarget {
            archive,
            password: current.password.clone(),
            cancel,
        })
    }

    /// Reading a thumbnail for the current view: stopped when the view is
    /// replaced (another folder, sort or search) or the archive closed.
    /// `None` if that already happened.
    pub fn thumbnail(&self, session: SessionId, view: ViewId) -> Option<PreviewTarget> {
        let inner = self.lock();
        let current = inner.current.as_ref().filter(|c| c.id == session)?;
        let v = current.view.as_ref().filter(|v| v.id == view)?;
        Some(PreviewTarget {
            archive: current.archive.clone()?,
            password: current.password.clone(),
            cancel: v.thumbnails.clone(),
        })
    }

    /// Rows `start..end` of the current view; `None` if the view was replaced.
    pub fn rows(&self, session: SessionId, view: ViewId, start: u32, end: u32) -> Option<Vec<Row>> {
        let inner = self.lock();
        let current = inner.current.as_ref().filter(|c| c.id == session)?;
        let archive = current.archive.as_ref()?;
        let v = current.view.as_ref().filter(|v| v.id == view)?;
        let end = (end as usize).min(v.ids.len());
        let start = (start as usize).min(end);
        Some(archive.tree.rows(v.dir, &v.ids[start..end]))
    }
}

/// The rows of `ids` that are in `chosen`, as `[start, end)` ranges.
fn ranges(ids: &[NodeId], chosen: &HashSet<NodeId>) -> Vec<(u32, u32)> {
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    if chosen.is_empty() {
        return ranges;
    }
    for (i, _) in ids.iter().enumerate().filter(|(_, id)| chosen.contains(id)) {
        let i = i as u32;
        match ranges.last_mut() {
            Some(last) if last.1 == i => last.1 = i + 1,
            _ => ranges.push((i, i + 1)),
        }
    }
    ranges
}

/// Reads the open archive again if something else changed its file, and shows
/// it in the same folder. Called when the window comes back to the front, and
/// when a command or a job found the change (`asked`): only then is a file
/// that no longer opens worth a card, it may be halfway written.
pub fn refresh_if_changed<R: Runtime>(app: &AppHandle<R>, asked: bool) {
    let state = app.state::<AppState>();
    if state.jobs.busy() {
        return;
    }
    let Some((session, old, password)) = state.sessions.changed() else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let Ok(engine) = state.engine() else {
            return;
        };
        let password = password.filter(|_| old.names_hidden);
        match Archive::open(&engine, &old.path, password.as_deref(), None).await {
            Ok(Opened::Open(archive)) => {
                let fresh = Fresh {
                    archive: *archive,
                    items: Vec::new(),
                    moved: Vec::new(),
                    foreign: true,
                };
                if let Some(event) = state.sessions.refreshed(session, fresh) {
                    let _ = app.emit("archive", &event);
                }
            }
            // protected now, or by another password: asked for, as when opening
            Ok(Opened::Locked) | Err(AppError::WrongPasswordOrCorrupt) => {
                state.sessions.forget(session);
                open(&app, old.path.clone());
            }
            Err(_) if asked => open(&app, old.path.clone()),
            Err(_) => {}
        }
    });
}

/// Passes `result` on; if the archive turns out to have changed, it is read
/// again while the UI says so.
pub fn noting<R: Runtime, T>(
    app: &AppHandle<R>,
    result: Result<T, AppError>,
) -> Result<T, AppError> {
    if let Err(AppError::ArchiveChanged { .. }) = &result {
        refresh_if_changed(app, true);
    }
    result
}

/// Open `path` and tell the UI how it goes: `opening`, then `opened`, `locked`
/// or `failed`. Returns at once; the analysis runs in the background.
pub fn open<R: Runtime>(app: &AppHandle<R>, path: PathBuf) {
    open_then(app, path, None);
}

/// [`open`], then extract it once the UI shows it (Finder services).
pub fn open_then<R: Runtime>(app: &AppHandle<R>, path: PathBuf, then: Option<AfterOpen>) {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let state = app.state::<AppState>();
    let (id, cancel, opening) = state.sessions.begin(name.clone(), path.clone(), then);
    let _ = app.emit("archive", &opening);

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        #[cfg(debug_assertions)]
        let started = std::time::Instant::now();
        let result = match state.engine() {
            Ok(engine) => Archive::open(&engine, &path, None, Some(&cancel)).await,
            Err(e) => Err(AppError::io("private folder", e)),
        };
        let (archive, event) = match result {
            Ok(Opened::Open(archive)) => {
                let summary = archive.summary();
                (
                    Some(*archive),
                    ArchiveEvent::Opened {
                        session: id,
                        summary,
                        dir: NodeId::ROOT,
                        refreshed: false,
                    },
                )
            }
            Ok(Opened::Locked) => (None, ArchiveEvent::Locked { session: id, name }),
            // replaced by another archive: nothing to say
            Err(AppError::Cancelled) => return,
            Err(error) => (
                None,
                ArchiveEvent::Failed {
                    session: id,
                    name,
                    error,
                },
            ),
        };
        #[cfg(debug_assertions)]
        if let Some(a) = &archive {
            eprintln!(
                "[furozip] analysed {} nodes in {:?}",
                a.tree.len(),
                started.elapsed()
            );
        }
        if let Some(event) = state.sessions.finish(id, archive, event) {
            let _ = app.emit("archive", &event);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use furozip_core::archive::{Access, Encryption};
    use furozip_core::listing::{ArchiveInfo, Cipher, Listing, RawEntry};
    use furozip_core::tree::Tree;

    #[test]
    fn a_new_session_cancels_and_replaces_the_previous_one() {
        let sessions = Sessions::default();
        let (first, cancel_first, _) = sessions.begin("a.zip".into(), "/a.zip".into(), None);
        let (second, _, _) = sessions.begin("b.zip".into(), "/b.zip".into(), None);
        assert!(cancel_first.is_cancelled());
        assert_ne!(first, second);
        // the first analysis ends late: ignored
        let late = ArchiveEvent::Locked {
            session: first,
            name: "a.zip".into(),
        };
        assert!(sessions.finish(first, None, late).is_none());
        assert_eq!(
            sessions.last_event(),
            Some(ArchiveEvent::Opening {
                session: second,
                name: "b.zip".into(),
                keeps_open: false,
            })
        );
        assert!(
            sessions
                .open_view(first, NodeId::ROOT, Sort::default(), None, MacFiles::Hide)
                .is_none()
        );
        // still analysing: nothing to unlock yet
        assert!(sessions.unlocking(second).is_none());
        // a password for a replaced session is dropped, not kept
        let password = Password::new("pw".into()).unwrap();
        assert!(!sessions.unlocked(first, password, None));
    }

    fn archive(name: &str) -> Archive {
        let listing = Listing {
            info: ArchiveInfo::default(),
            entries: Vec::new(),
        };
        Archive {
            path: PathBuf::from("/").join(name),
            name: name.into(),
            format: "zip".into(),
            access: Access::Direct,
            tree: Tree::build(&listing, name),
            names_hidden: false,
            content_encrypted: false,
            encryption: Encryption::None,
            unsafe_entries: Vec::new(),
            warning: None,
            headers: Default::default(),
            stamp: Default::default(),
        }
    }

    fn again(archive: Archive) -> Fresh {
        Fresh {
            archive,
            items: Vec::new(),
            moved: Vec::new(),
            foreign: false,
        }
    }

    fn holding(name: &str, paths: &[&str]) -> Archive {
        let entries = paths
            .iter()
            .map(|path| RawEntry {
                path: Some(path.trim_end_matches('/').into()),
                kind: if path.ends_with('/') {
                    EntryKind::Dir
                } else {
                    EntryKind::File
                },
                size: None,
                packed: None,
                modified: None,
                encrypted: false,
                cipher: Cipher::default(),
                method: None,
                crc: None,
                link: None,
                hardlink: None,
                mode: None,
            })
            .collect();
        let listing = Listing {
            info: ArchiveInfo::default(),
            entries,
        };
        Archive {
            tree: Tree::build(&listing, name),
            ..archive(name)
        }
    }

    #[test]
    fn read_again_the_folders_are_followed_and_what_changed_is_selected() {
        let sessions = Sessions::default();
        let (id, _, _) = sessions.begin("a.zip".into(), "/a.zip".into(), None);
        let a = holding("a.zip", &["docs/", "docs/sub/", "docs/sub/x.txt", "z.txt"]);
        let old = |path: &str| a.tree.find(path.as_bytes()).unwrap();
        let (docs, sub) = (old("docs"), old("docs/sub"));
        let event = opened(id, &a);
        sessions.finish(id, Some(a), event).unwrap();
        sessions.cut(id, vec![sub]);
        sessions
            .open_view(id, sub, Sort::default(), None, MacFiles::Hide)
            .unwrap();

        let b = holding("a.zip", &["a.txt", "papers/", "papers/sub/", "z.txt"]);
        let new = |path: &str| b.tree.find(path.as_bytes()).unwrap();
        let (papers, papers_sub) = (new("papers"), new("papers/sub"));
        let fresh = Fresh {
            items: vec![b"papers".to_vec()],
            moved: vec![(b"docs".to_vec(), b"papers".to_vec())],
            ..again(b)
        };
        let Some(ArchiveEvent::Opened { session, dir, .. }) = sessions.refreshed(id, fresh) else {
            panic!("not opened");
        };
        assert_eq!(dir, papers_sub);
        assert_eq!(
            sessions.follow_folders(session, id, &[NodeId::ROOT, docs, sub]),
            [NodeId::ROOT, papers, papers_sub]
        );
        // what was cut was cut from the previous reading
        assert!(sessions.cut_nodes(session).is_empty());
        let view = |dir| {
            sessions
                .open_view(session, dir, Sort::default(), None, MacFiles::Hide)
                .unwrap()
        };
        assert_eq!(view(NodeId::ROOT).select, [(0, 1)]);
        assert!(view(papers).select.is_empty());
    }

    fn opened(session: SessionId, archive: &Archive) -> ArchiveEvent {
        ArchiveEvent::Opened {
            session,
            summary: archive.summary(),
            dir: NodeId::ROOT,
            refreshed: false,
        }
    }

    fn failed(session: SessionId) -> ArchiveEvent {
        ArchiveEvent::Failed {
            session,
            name: "note.txt".into(),
            error: AppError::Unsupported,
        }
    }

    fn open_one(sessions: &Sessions) -> SessionId {
        let (id, _, _) = sessions.begin("a.zip".into(), "/a.zip".into(), None);
        let a = archive("a.zip");
        let event = opened(id, &a);
        assert!(sessions.finish(id, Some(a), event).is_some());
        id
    }

    #[test]
    fn a_file_that_does_not_open_leaves_the_open_archive_alone() {
        let sessions = Sessions::default();
        let first = open_one(&sessions);
        let before = sessions.last_event();
        let (wrong, _, opening) = sessions.begin("note.txt".into(), "/note.txt".into(), None);
        assert!(matches!(
            opening,
            ArchiveEvent::Opening {
                keeps_open: true,
                ..
            }
        ));
        // still usable while the other file is read
        assert_eq!(sessions.updatable(), Some(first));
        assert_eq!(
            sessions.finish(wrong, None, failed(wrong)),
            Some(failed(wrong))
        );
        assert_eq!(sessions.updatable(), Some(first));
        assert_eq!(sessions.last_event(), before);
    }

    #[test]
    fn a_file_that_does_not_open_leaves_the_password_form_alone() {
        let sessions = Sessions::default();
        let (first, _, _) = sessions.begin("a.7z".into(), "/a.7z".into(), None);
        let locked = ArchiveEvent::Locked {
            session: first,
            name: "a.7z".into(),
        };
        sessions.finish(first, None, locked);
        let (wrong, _, _) = sessions.begin("note.txt".into(), "/note.txt".into(), None);
        assert!(sessions.finish(wrong, None, failed(wrong)).is_some());
        assert!(sessions.unlocking(first).is_some());
    }

    #[test]
    fn a_file_that_opens_replaces_the_open_archive() {
        let sessions = Sessions::default();
        let first = open_one(&sessions);
        // the first one is replaced in turn before it is read
        let (dropped, cancelled, _) = sessions.begin("b.zip".into(), "/b.zip".into(), None);
        let (second, _, _) = sessions.begin("c.zip".into(), "/c.zip".into(), None);
        assert!(cancelled.is_cancelled());
        assert!(sessions.finish(dropped, None, failed(dropped)).is_none());
        // files were added to the archive on screen meanwhile: a later id
        let refreshed = sessions.refreshed(first, again(archive("a.zip"))).unwrap();
        let ArchiveEvent::Opened { session: later, .. } = refreshed else {
            panic!("not opened");
        };
        assert!(later > second);
        let c = archive("c.zip");
        let event = opened(second, &c);
        let Some(ArchiveEvent::Opened { session, .. }) = sessions.finish(second, Some(c), event)
        else {
            panic!("not opened");
        };
        assert!(session > later, "ids only go up");
        assert_eq!(sessions.updatable(), Some(session));
    }

    #[test]
    fn a_locked_session_can_be_unlocked_once_listed_as_locked() {
        let sessions = Sessions::default();
        let (id, _, _) =
            sessions.begin("x.7z".into(), "/x.7z".into(), Some(AfterOpen::ExtractHere));
        let locked = ArchiveEvent::Locked {
            session: id,
            name: "x.7z".into(),
        };
        assert!(sessions.finish(id, None, locked).is_some());
        let unlocking = sessions.unlocking(id).unwrap();
        assert_eq!(unlocking.path, PathBuf::from("/x.7z"));
        assert!(unlocking.archive.is_none());
        // « Extract Here » from the Finder waits for the names to be unlocked
        assert_eq!(sessions.take_after_open(id), None);
        sessions.close();
        assert!(sessions.unlocking(id).is_none());
    }
}
