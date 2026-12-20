//! The open archive. One at a time: opening another one replaces it (and
//! cancels its analysis if it is still running).
//!
//! The UI never sees a disk path. It gets a [`SessionId`] and the file name, then
//! asks for *views* (one folder, sorted, maybe filtered) and pages of rows.
//! Every answer carries the ids it was made for: an answer for a replaced
//! archive or view is dropped instead of being shown in the wrong place.
//!
//! The password, once given, stays here with the session and nowhere else: it
//! is wiped (`SecretString`) when the session is replaced or the app quits.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use furozip_core::AppError;
use furozip_core::archive::{Archive, ArchiveSummary, Opened};
use furozip_core::engine::CancellationToken;
use furozip_core::extract::Selection;
use furozip_core::inspect::{self, Details, Summary};
use furozip_core::listing::EntryKind;
use furozip_core::secret::Password;
use furozip_core::tree::{Crumb, Folder, MacFiles, NodeId, Row, Sort};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use ts_rs::TS;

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
    },
    Opened {
        session: SessionId,
        summary: ArchiveSummary,
        /// The folder to show first: the root, or after files were added,
        /// the folder they went into.
        dir: NodeId,
        /// The same archive, read again after files were added: no
        /// unwrapping animation this time.
        refreshed: bool,
    },
    /// The names are hidden behind a password.
    Locked {
        session: SessionId,
        name: String,
    },
    Failed {
        session: SessionId,
        name: String,
        error: AppError,
    },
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
}

impl Sessions {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A new session replaces the current one.
    fn begin(
        &self,
        name: String,
        path: PathBuf,
        then: Option<AfterOpen>,
    ) -> (SessionId, CancellationToken, ArchiveEvent) {
        let mut inner = self.lock();
        if let Some(previous) = inner.current.take() {
            previous.cancel.cancel();
        }
        inner.next += 1;
        let id = inner.next;
        let cancel = CancellationToken::new();
        let event = ArchiveEvent::Opening { session: id, name };
        inner.current = Some(Current {
            id,
            path,
            cancel: cancel.clone(),
            archive: None,
            password: None,
            view: None,
            preview: None,
            last: event.clone(),
            then,
        });
        (id, cancel, event)
    }

    /// Store the result if the session is still the current one.
    fn finish(&self, id: SessionId, archive: Option<Archive>, event: ArchiveEvent) -> bool {
        let mut inner = self.lock();
        match inner.current.as_mut() {
            Some(current) if current.id == id => {
                current.archive = archive.map(Arc::new);
                current.last = event;
                true
            }
            _ => false,
        }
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

    /// At quit: drop the archive and wipe its password.
    pub fn close(&self) {
        self.lock().current = None;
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
        };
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
        let inner = self.lock();
        let current = inner.current.as_ref().filter(|c| c.id == session)?;
        let archive = current.archive.clone()?;
        let selection = match target {
            ExtractTarget::All | ExtractTarget::Here => Selection::All,
            ExtractTarget::Selection { view, ranges } => {
                let v = current.view.as_ref().filter(|v| v.id == *view)?;
                let mut nodes = Vec::new();
                for &(start, end) in ranges {
                    let end = (end as usize).min(v.ids.len());
                    let start = (start as usize).min(end);
                    nodes.extend_from_slice(&v.ids[start..end]);
                }
                if nodes.is_empty() {
                    return None;
                }
                Selection::Entries { base: v.dir, nodes }
            }
        };
        Some(Target {
            archive,
            what: selection,
            password: current.password.clone(),
        })
    }

    /// The open archive and its password, to add files into its folder `dir`;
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

    /// The archive, read again after files were added to it, replaces the
    /// one of `session` under a new session id: every view, row and preview of
    /// the old tree is stale. The password and the Finder's request stay.
    /// `dir`: the folder to show, as listed. `None`: the session was replaced
    /// meanwhile, and the new archive is dropped.
    pub fn refreshed(
        &self,
        session: SessionId,
        archive: Archive,
        dir: &[u8],
    ) -> Option<ArchiveEvent> {
        let mut inner = self.lock();
        inner.next += 1;
        let id = inner.next;
        let current = inner.current.as_mut().filter(|c| c.id == session)?;
        current.cancel.cancel();
        let tree = &archive.tree;
        let dir = tree
            .ids()
            .find(|&n| tree.node(n).kind == EntryKind::Dir && tree.raw_path(n) == dir)
            .unwrap_or(NodeId::ROOT);
        let event = ArchiveEvent::Opened {
            session: id,
            summary: archive.summary(),
            dir,
            refreshed: true,
        };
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
        if state.sessions.finish(id, archive, event.clone()) {
            let _ = app.emit("archive", &event);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(!sessions.finish(first, None, late));
        assert_eq!(
            sessions.last_event(),
            Some(ArchiveEvent::Opening {
                session: second,
                name: "b.zip".into()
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

    #[test]
    fn a_locked_session_can_be_unlocked_once_listed_as_locked() {
        let sessions = Sessions::default();
        let (id, _, _) =
            sessions.begin("x.7z".into(), "/x.7z".into(), Some(AfterOpen::ExtractHere));
        let locked = ArchiveEvent::Locked {
            session: id,
            name: "x.7z".into(),
        };
        assert!(sessions.finish(id, None, locked));
        let unlocking = sessions.unlocking(id).unwrap();
        assert_eq!(unlocking.path, PathBuf::from("/x.7z"));
        assert!(unlocking.archive.is_none());
        // « Extract Here » from the Finder waits for the names to be unlocked
        assert_eq!(sessions.take_after_open(id), None);
        sessions.close();
        assert!(sessions.unlocking(id).is_none());
    }
}
