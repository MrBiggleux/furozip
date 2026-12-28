//! Changing the open archive from the UI: delete, rename, new folder, and the
//! clipboard (copy, cut, paste) shared with the file manager.
//!
//! - **Copy** extracts the entries into the private folder and puts those
//!   files on the system clipboard: they paste in the Finder, in this archive
//!   or in another one.
//! - **Cut** only remembers the entries: the next paste moves them inside
//!   the archive, without extracting anything.
//! - **Paste** adds the files on the clipboard, whoever copied them, else
//!   moves what was cut.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use furozip_core::AppError;
use furozip_core::edit::Change;
use furozip_core::extract::{self, ConflictChoice, Selection};
use furozip_core::tree::NodeId;
use serde::Deserialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, Runtime};
use ts_rs::TS;

use crate::clipboard;
use crate::jobs::{self, ChangeJob, JobEvent, JobKind, What};
use crate::session::{SessionId, Target, ViewId};
use crate::state::AppState;

/// Entries of the open archive, as the UI names them.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Items {
    /// Rows of a view, as half-open `[start, end)` index ranges: compact even
    /// when 100,000 rows are selected.
    Rows {
        view: ViewId,
        ranges: Vec<(u32, u32)>,
    },
    /// A folder of the sidebar.
    Folder { node: NodeId },
}

/// What `edit_archive` does.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ArchiveEdit {
    Delete {
        items: Items,
    },
    /// `items`: a single one.
    Rename {
        items: Items,
        name: String,
    },
    NewFolder {
        dir: NodeId,
        name: String,
    },
    Paste {
        dir: NodeId,
    },
}

/// The files the last « Copy » extracted.
#[derive(Default)]
pub struct Copies {
    last: Mutex<Option<Copied>>,
}

struct Copied {
    /// In the private folder.
    files: PathBuf,
    archive: PathBuf,
    /// The folder of the archive they all come from, if it is the same one.
    from: Option<Vec<u8>>,
}

impl Copies {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Copied>> {
        self.last.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether `files` were copied from the folder `into` of `archive`:
    /// pasted there again, they are duplicates to keep beside the originals.
    fn duplicates(&self, files: &[PathBuf], archive: &Path, into: &[u8]) -> bool {
        self.lock().as_ref().is_some_and(|copied| {
            copied.archive == archive
                && copied.from.as_deref() == Some(into)
                && files.iter().all(|file| file.starts_with(&copied.files))
        })
    }

    /// At quit: the files go, and must not stay on the clipboard.
    pub fn forget(&self) {
        if let Some(copied) = self.lock().take() {
            clipboard::forget(&copied.files);
        }
    }
}

/// Starts the change. `false`: another job runs, or the archive, the view or
/// the entries are gone.
pub fn start<R: Runtime>(
    app: &AppHandle<R>,
    session: SessionId,
    edit: ArchiveEdit,
    events: Channel<JobEvent>,
) -> Result<bool, AppError> {
    let state = app.state::<AppState>();
    if state.jobs.busy() {
        return Ok(false);
    }
    let nodes = |items: &Items| match state.sessions.items(session, items)?.what {
        Selection::Entries { nodes, .. } => Some(nodes),
        Selection::All => None,
    };
    let Some(Target {
        archive, password, ..
    }) = state.sessions.addition(session, NodeId::ROOT)
    else {
        return Ok(false);
    };
    let what = match edit {
        ArchiveEdit::Delete { items } => {
            let Some(nodes) = nodes(&items) else {
                return Ok(false);
            };
            What::Edit(Change::Delete { nodes })
        }
        ArchiveEdit::Rename { items, name } => match nodes(&items).as_deref() {
            Some(&[node]) => What::Edit(Change::Rename { node, name }),
            _ => return Ok(false),
        },
        ArchiveEdit::NewFolder { dir, name } => What::Edit(Change::NewFolder { into: dir, name }),
        ArchiveEdit::Paste { dir } => {
            let mut sources = clipboard::files();
            sources.dedup();
            let cut = state.sessions.cut_nodes(session);
            if !sources.is_empty() {
                if archive.tree.get(dir).is_none() {
                    return Ok(false);
                }
                let into = archive.tree.path(dir);
                let duplicates = state.copies.duplicates(&sources, &archive.path, &into);
                What::Add {
                    sources,
                    into: dir,
                    on_conflict: duplicates.then_some(ConflictChoice::KeepBoth),
                }
            } else if !cut.is_empty() {
                What::Edit(Change::Move {
                    nodes: cut,
                    into: dir,
                })
            } else {
                return Err(AppError::NothingToPaste);
            }
        }
    };
    let work = ChangeJob {
        session,
        archive,
        password,
        what,
    };
    work.check()?;
    Ok(jobs::start_change(app, events, work))
}

/// Remembers the entries for the next paste. Returns their ids: the UI dims
/// them. The clipboard is emptied: what it held must not be pasted instead.
pub fn cut<R: Runtime>(app: &AppHandle<R>, session: SessionId, items: &Items) -> Vec<NodeId> {
    let state = app.state::<AppState>();
    let nodes = match state.sessions.items(session, items) {
        Some(Target {
            what: Selection::Entries { nodes, .. },
            ..
        }) => nodes,
        _ => return Vec::new(),
    };
    state.sessions.cut(session, nodes.clone());
    clipboard::clear();
    nodes
}

/// Starts extracting the entries for the clipboard. `PasswordRequired`: as
/// for `extract`.
pub fn copy<R: Runtime>(
    app: &AppHandle<R>,
    session: SessionId,
    items: &Items,
    events: Channel<JobEvent>,
) -> Result<bool, AppError> {
    let state = app.state::<AppState>();
    if state.jobs.busy() {
        return Ok(false);
    }
    let Some(target) = state.sessions.items(session, items) else {
        return Ok(false);
    };
    target.archive.check_unchanged()?;
    if target.password.is_none() && extract::needs_password(&target.archive, &target.what) {
        return Err(AppError::PasswordRequired);
    }
    let Selection::Entries { base, nodes } = &target.what else {
        return Ok(false);
    };
    let tree = &target.archive.tree;
    // where each one lands, below the folder it is extracted to: among search
    // results, some come with the folders above them
    let landed: Vec<PathBuf> = nodes
        .iter()
        .map(|&id| PathBuf::from(tree.display_path(*base, id)))
        .collect();
    let from = tree.node(nodes[0]).parent;
    let together = nodes.iter().all(|&id| tree.node(id).parent == from);
    let private = |e: std::io::Error| AppError::io("private folder", e);
    let folder = tempfile::Builder::new()
        .prefix("copy-")
        .tempdir_in(state.temp.dir("copies").map_err(private)?)
        .map_err(private)?
        .keep();
    let raw = folder.join("raw");
    std::fs::create_dir(&raw).map_err(private)?;
    let shown = match nodes.as_slice() {
        [one] => tree.node(*one).name.to_string(),
        _ => String::new(),
    };
    let copied = Copied {
        files: folder,
        archive: target.archive.path.clone(),
        from: together.then(|| tree.path(from)),
    };
    // the cut entries are forgotten: the last of the two wins
    state.sessions.cut(session, Vec::new());
    let handle = app.clone();
    let destination = raw.clone();
    Ok(jobs::start(
        app,
        JobKind::Copy(Box::new(move || offer(&handle, copied, &raw, &landed))),
        events,
        target,
        destination,
        shown,
        |_| {},
    ))
}

/// The entries are extracted: side by side in one folder, then on the
/// clipboard. Returns how many.
fn offer<R: Runtime>(
    app: &AppHandle<R>,
    copied: Copied,
    raw: &Path,
    landed: &[PathBuf],
) -> Result<u32, AppError> {
    let io = |e: std::io::Error| AppError::io("private folder", e);
    let flat = copied.files.join("files");
    std::fs::create_dir(&flat).map_err(io)?;
    let mut files = Vec::new();
    for path in landed {
        let from = raw.join(path);
        // inside a folder already taken, or left out (a macOS file)
        let (Ok(meta), Some(name)) = (from.symlink_metadata(), path.file_name()) else {
            continue;
        };
        let mut to = flat.join(name);
        if to.symlink_metadata().is_ok() {
            to = extract::free_name(&flat, name, meta.is_dir()).map_err(io)?;
        }
        std::fs::rename(from, &to).map_err(io)?;
        files.push(to);
    }
    let count = files.len() as u32;
    let handle = app.clone();
    app.run_on_main_thread(move || {
        clipboard::set_files(&files);
        // the files of the copy before this one: no longer on the clipboard
        let before = handle.state::<AppState>().copies.lock().replace(copied);
        if let Some(before) = before {
            let _ = furozip_core::staging::force_remove(&before.files);
        }
    })
    .map_err(|e| AppError::io("clipboard", e))?;
    Ok(count)
}
