//! Long jobs: extracting, opening an entry in its default app, creating an
//! archive, adding files to the open one.
//!
//! One job at a time. Each one reports to the UI through its own
//! `Channel<JobEvent>`: progress, conflicts to answer, then how it ended. The UI
//! answers conflicts and cancels with commands that name the job.
//!
//! The UI never sees a disk path: Rust shows the folder panel itself, and keeps
//! what to reveal in the Finder until the UI asks for it.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use furozip_core::AppError;
use furozip_core::archive::{Archive, Opened};
use furozip_core::create;
use furozip_core::engine::{CancellationToken, Engine, Progress};
use furozip_core::extract::{self, Conflict, Reporter, Request, Resolution, Selection};
use furozip_core::secret::Password;
use furozip_core::tree::{MacFiles, NodeId};
use furozip_core::update;
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;
use ts_rs::TS;

use crate::create::CreateOptions;
use crate::locales;
use crate::session::{SessionId, Target, ViewId};
use crate::state::AppState;

pub type JobId = u64;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum JobEvent {
    /// The job runs. `destination`: the folder chosen, the entry being opened,
    /// or the archive being created.
    Started {
        job: JobId,
        destination: String,
    },
    Progress {
        percent: u8,
        current: Option<String>,
    },
    /// Waiting for `resolve_conflict` (or `cancel_job`).
    Conflict {
        conflict: Conflict,
    },
    Done {
        written: u32,
        skipped: u32,
    },
    /// The archive is written. `name`: its file name, which may differ from
    /// the one asked for (" 2" added rather than replace a file).
    Created {
        name: String,
        size: u64,
    },
    Failed {
        error: AppError,
    },
    Cancelled,
}

/// What `extract` writes out.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ExtractTarget {
    All,
    /// Everything, next to the archive and without asking: into its folder
    /// when it holds a single item, else into a new folder named after it.
    Here,
    /// Rows of a view, as half-open `[start, end)` index ranges: compact even
    /// when 100,000 rows are selected.
    Selection {
        view: ViewId,
        ranges: Vec<(u32, u32)>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Extract,
    /// Extract what was dragged out of the window, where it was dropped. The
    /// Finder shows the result itself: nothing to reveal.
    Drop,
    /// Extract one file into the private folder, read-only, and open it.
    Open,
}

struct Running {
    id: JobId,
    cancel: CancellationToken,
    answer: Option<oneshot::Sender<Resolution>>,
}

#[derive(Default)]
pub struct Jobs {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    next: JobId,
    running: Option<Running>,
    /// The last finished job's results, to reveal or open on request.
    finished: Option<Finished>,
}

struct Finished {
    job: JobId,
    /// Extracted top-level items, or the archive created.
    paths: Vec<PathBuf>,
    /// An archive was created: it can be opened.
    created: bool,
}

impl Jobs {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn busy(&self) -> bool {
        self.lock().running.is_some()
    }

    /// `None` while another job runs.
    fn begin(&self) -> Option<(JobId, CancellationToken)> {
        let mut inner = self.lock();
        if inner.running.is_some() {
            return None;
        }
        inner.next += 1;
        let id = inner.next;
        let cancel = CancellationToken::new();
        inner.running = Some(Running {
            id,
            cancel: cancel.clone(),
            answer: None,
        });
        Some((id, cancel))
    }

    fn end(&self, id: JobId, finished: Option<(Vec<PathBuf>, bool)>) {
        let mut inner = self.lock();
        if inner.running.as_ref().is_some_and(|r| r.id == id) {
            inner.running = None;
        }
        if let Some((paths, created)) = finished {
            inner.finished = Some(Finished {
                job: id,
                paths,
                created,
            });
        }
    }

    pub fn cancel(&self, id: JobId) {
        if let Some(running) = self.lock().running.as_ref().filter(|r| r.id == id) {
            running.cancel.cancel();
        }
    }

    /// At quit: stop whatever runs and wait (briefly) for its clean-up.
    pub fn cancel_all_and_wait(&self) {
        if let Some(running) = self.lock().running.as_ref() {
            running.cancel.cancel();
        }
        for _ in 0..60 {
            if !self.busy() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    fn ask(&self, id: JobId) -> oneshot::Receiver<Resolution> {
        let (tx, rx) = oneshot::channel();
        if let Some(running) = self.lock().running.as_mut().filter(|r| r.id == id) {
            running.answer = Some(tx);
        }
        rx
    }

    pub fn answer(&self, id: JobId, resolution: Resolution) {
        let sender = self
            .lock()
            .running
            .as_mut()
            .filter(|r| r.id == id)
            .and_then(|r| r.answer.take());
        if let Some(sender) = sender {
            let _ = sender.send(resolution);
        }
    }

    pub fn revealable(&self, id: JobId) -> Option<Vec<PathBuf>> {
        self.lock()
            .finished
            .as_ref()
            .filter(|f| f.job == id)
            .map(|f| f.paths.clone())
    }

    /// The archive a finished creation wrote.
    pub fn created(&self, id: JobId) -> Option<PathBuf> {
        self.lock()
            .finished
            .as_ref()
            .filter(|f| f.job == id && f.created)
            .and_then(|f| f.paths.first().cloned())
    }
}

/// Reports to the UI through the job's channel.
struct ChannelReporter<R: Runtime> {
    app: AppHandle<R>,
    job: JobId,
    events: Channel<JobEvent>,
    cancel: CancellationToken,
}

impl<R: Runtime> Reporter for ChannelReporter<R> {
    fn progress(&mut self, progress: Progress) {
        let _ = self.events.send(JobEvent::Progress {
            percent: progress.percent,
            current: progress.current,
        });
    }

    async fn conflict(&mut self, conflict: Conflict) -> Option<Resolution> {
        let answer = self.app.state::<AppState>().jobs.ask(self.job);
        let _ = self.events.send(JobEvent::Conflict { conflict });
        tokio::select! {
            answer = answer => answer.ok(),
            () = self.cancel.cancelled() => None,
        }
    }
}

/// The folder panel, opened on the archive's own folder. `None`: cancelled.
pub async fn pick_destination<R: Runtime>(
    app: &AppHandle<R>,
    archive: &Archive,
) -> Option<PathBuf> {
    let (tx, rx) = oneshot::channel();
    let locale = locales::find(app.state::<AppState>().language());
    let mut panel = app
        .dialog()
        .file()
        .set_title(locale.text("native.extractTo"))
        .set_can_create_directories(true);
    if let Some(dir) = archive.path.parent() {
        panel = panel.set_directory(dir);
    }
    if let Some(window) = app.get_webview_window("main") {
        panel = panel.set_parent(&window);
    }
    panel.pick_folder(move |folder| {
        let _ = tx.send(folder.and_then(|f| f.into_path().ok()));
    });
    rx.await.ok().flatten()
}

/// Where « Extract Here » writes, and what: next to the archive. A single
/// item at its top goes straight there; several go into a new folder named
/// after the archive (« 2 » added if the name is taken), as Archive Utility
/// does. They are then selected one by one, so that the extraction does not
/// wrap them in a folder of its own a second time.
pub fn here_destination(
    archive: &Archive,
    mac: MacFiles,
) -> Result<(PathBuf, Selection), AppError> {
    let parent = archive
        .path
        .parent()
        .ok_or_else(|| AppError::io("destination", "the archive has no folder"))?;
    let shown: Vec<NodeId> = archive.tree.shown_children(NodeId::ROOT, mac).collect();
    if shown.len() <= 1 {
        return Ok((parent.to_owned(), Selection::All));
    }
    let name = folder_name(&archive.name);
    let folder = extract::free_name(parent, std::ffi::OsStr::new(&name), true)
        .map_err(|e| AppError::io("destination", e))?;
    std::fs::create_dir(&folder).map_err(|e| AppError::io("destination", e))?;
    let selection = Selection::Entries {
        base: NodeId::ROOT,
        nodes: shown,
    };
    Ok((folder, selection))
}

/// « Photos » for `Photos.zip` and `Photos.tar.gz`.
fn folder_name(archive: &str) -> String {
    let lower = archive.to_ascii_lowercase();
    let doubled = [
        ".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tar.lz", ".tar.z",
    ];
    let stem = match doubled.iter().find(|ext| lower.ends_with(*ext)) {
        // ASCII lowercase keeps byte offsets
        Some(ext) => &archive[..archive.len() - ext.len()],
        None => Path::new(archive)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(archive),
    };
    let stem = stem.trim();
    // `.zip` alone would give a hidden folder
    if stem.is_empty() || stem.starts_with('.') {
        "Archive".to_owned()
    } else {
        stem.to_owned()
    }
}

/// Starts a job in the background. `false`: another one runs, nothing started.
/// The job holds the password only while it runs. `then` learns, once the job
/// ends, whether it succeeded.
pub fn start<R: Runtime>(
    app: &AppHandle<R>,
    kind: JobKind,
    events: Channel<JobEvent>,
    target: Target<Selection>,
    destination: PathBuf,
    shown: String,
    then: impl FnOnce(bool) + Send + 'static,
) -> bool {
    let Target {
        archive,
        what: selection,
        password,
    } = target;
    let state = app.state::<AppState>();
    let Some((job, cancel)) = state.jobs.begin() else {
        return false;
    };
    let _ = events.send(JobEvent::Started {
        job,
        destination: shown,
    });
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let mut reporter = ChannelReporter {
            app: app.clone(),
            job,
            events: events.clone(),
            cancel: cancel.clone(),
        };
        let result = match state.engine() {
            Ok(engine) => {
                extract::extract(
                    &engine,
                    Request {
                        archive: &archive,
                        selection,
                        destination: &destination,
                        password: password.as_deref(),
                        // what the list shows is what lands on disk
                        mac_files: state.choices().layout.mac_files(),
                    },
                    &state.journal,
                    &mut reporter,
                    &cancel,
                )
                .await
            }
            Err(e) => Err(AppError::io("private folder", e)),
        };
        let result = match (kind, result) {
            (JobKind::Open, Ok(done)) => open_read_only(&done.top_level).map(|()| done),
            (_, result) => result,
        };
        let succeeded = result.is_ok();
        let (event, reveal) = match result {
            Ok(done) => (
                JobEvent::Done {
                    written: done.written,
                    skipped: done.skipped,
                },
                (kind == JobKind::Extract).then_some((done.top_level, false)),
            ),
            Err(AppError::Cancelled) => (JobEvent::Cancelled, None),
            Err(error) => (JobEvent::Failed { error }, None),
        };
        #[cfg(debug_assertions)]
        eprintln!(
            "[furozip] job {job} into {}: {event:?}",
            destination.display()
        );
        state.jobs.end(job, reveal);
        then(succeeded);
        let _ = events.send(event);
    });
    true
}

/// What `start_create` writes.
pub struct CreateJob {
    pub sources: Vec<PathBuf>,
    pub folder: PathBuf,
    pub options: CreateOptions,
    pub password: Option<Password>,
}

impl CreateJob {
    pub fn request(&self) -> create::Request<'_> {
        create::Request {
            sources: &self.sources,
            folder: &self.folder,
            name: &self.options.name,
            format: self.options.format,
            level: self.options.level,
            password: self.password.as_ref(),
            hide_names: self.options.hide_names,
            exclude_mac: self.options.exclude_mac,
        }
    }
}

/// Starts creating an archive in the background. `false`: another job runs.
/// The password is wiped when the job ends.
pub fn start_create<R: Runtime>(
    app: &AppHandle<R>,
    events: Channel<JobEvent>,
    work: CreateJob,
) -> bool {
    let state = app.state::<AppState>();
    let Some((job, cancel)) = state.jobs.begin() else {
        return false;
    };
    let _ = events.send(JobEvent::Started {
        job,
        destination: format!("{}.{}", work.options.name, work.options.format.extension()),
    });
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let progress_events = events.clone();
        let mut progress = move |p: Progress| {
            let _ = progress_events.send(JobEvent::Progress {
                percent: p.percent,
                current: p.current,
            });
        };
        let result = match state.engine() {
            Ok(engine) => {
                create::create(
                    &engine,
                    &work.request(),
                    &state.journal,
                    &mut progress,
                    &cancel,
                )
                .await
            }
            Err(e) => Err(AppError::io("private folder", e)),
        };
        let empty = work.sources.is_empty();
        drop(work);
        // an empty archive is made to be filled: it opens at once
        if let Ok(created) = &result
            && empty
        {
            crate::session::open(&app, created.path.clone());
        }
        let (event, finished) = match result {
            Ok(created) => (
                JobEvent::Created {
                    name: crate::create::shown(&created.path),
                    size: created.size,
                },
                Some((vec![created.path], true)),
            ),
            Err(AppError::Cancelled) => (JobEvent::Cancelled, None),
            Err(error) => (JobEvent::Failed { error }, None),
        };
        #[cfg(debug_assertions)]
        eprintln!("[furozip] job {job} create: {event:?}");
        state.jobs.end(job, finished);
        let _ = events.send(event);
    });
    true
}

/// What `start_add` adds, and where.
pub struct AddJob {
    /// The session the archive was opened in: refreshed once the files are in.
    pub session: SessionId,
    pub target: Target<NodeId>,
    pub sources: Vec<PathBuf>,
}

impl AddJob {
    pub fn request(&self) -> update::Request<'_> {
        update::Request {
            archive: &self.target.archive,
            sources: &self.sources,
            into: self.target.what,
            password: self.target.password.as_deref(),
            exclude_mac: true,
        }
    }

    /// The folder they go into, by name: the archive's for its root.
    fn shown(&self) -> String {
        let archive = &self.target.archive;
        match self.target.what {
            NodeId::ROOT => archive.name.clone(),
            dir => archive.tree.node(dir).name.to_string(),
        }
    }
}

/// Starts adding files to the open archive. `false`: another job runs. Once
/// they are in, the archive is read again and shown in the same folder,
/// before `Done` is sent.
pub fn start_add<R: Runtime>(app: &AppHandle<R>, events: Channel<JobEvent>, work: AddJob) -> bool {
    let state = app.state::<AppState>();
    let Some((job, cancel)) = state.jobs.begin() else {
        return false;
    };
    let _ = events.send(JobEvent::Started {
        job,
        destination: work.shown(),
    });
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let mut reporter = ChannelReporter {
            app: app.clone(),
            job,
            events: events.clone(),
            cancel: cancel.clone(),
        };
        let result = match state.engine() {
            Ok(engine) => {
                let added = update::add(
                    &engine,
                    &work.request(),
                    &state.journal,
                    &mut reporter,
                    &cancel,
                )
                .await;
                match added {
                    Ok(added) if added.added > 0 => {
                        refresh(&app, &engine, &work).await;
                        Ok(added)
                    }
                    other => other,
                }
            }
            Err(e) => Err(AppError::io("private folder", e)),
        };
        drop(work);
        let event = match result {
            Ok(added) => JobEvent::Done {
                written: added.added,
                skipped: added.skipped,
            },
            Err(AppError::Cancelled) => JobEvent::Cancelled,
            Err(error) => JobEvent::Failed { error },
        };
        #[cfg(debug_assertions)]
        eprintln!("[furozip] job {job} add: {event:?}");
        state.jobs.end(job, None);
        let _ = events.send(event);
    });
    true
}

/// Reads the archive again and shows it in the folder the files went into.
/// Should that fail, it is opened anew, as from the Finder.
async fn refresh<R: Runtime>(app: &AppHandle<R>, engine: &Engine, work: &AddJob) {
    let archive = &work.target.archive;
    let password = work.target.password.as_deref();
    let dir = match work.target.what {
        NodeId::ROOT => Vec::new(),
        dir => archive.tree.raw_path(dir),
    };
    let sessions = &app.state::<AppState>().sessions;
    match Archive::open(engine, &archive.path, password, None).await {
        Ok(Opened::Open(fresh)) => {
            if let Some(event) = sessions.refreshed(work.session, *fresh, &dir) {
                let _ = app.emit("archive", &event);
            }
        }
        _ => {
            if sessions.updatable() == Some(work.session) {
                sessions.forget(work.session);
                crate::session::open(app, archive.path.clone());
            }
        }
    }
}

/// The copy is the user's to look at, not to edit: changes would be lost
/// with the private folder.
fn open_read_only(items: &[PathBuf]) -> Result<(), AppError> {
    use std::os::unix::fs::PermissionsExt;
    let path: &Path = items
        .first()
        .ok_or_else(|| AppError::io("open entry", "nothing extracted"))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o444))
        .map_err(|e| AppError::io("open entry", e))?;
    // The launcher's message quotes the private path: keep it out of the UI.
    tauri_plugin_opener::open_path(path, None::<&str>)
        .map_err(|_| AppError::io("open entry", "no application could open it"))
}

pub fn reveal(paths: &[PathBuf]) -> Result<(), AppError> {
    tauri_plugin_opener::reveal_items_in_dir(paths)
        .map_err(|_| AppError::io("show in Finder", "the Finder could not show it"))
}

#[cfg(test)]
mod tests {
    use super::folder_name;

    #[test]
    fn extract_here_folders_are_named_after_the_archive() {
        assert_eq!(folder_name("Photos.zip"), "Photos");
        assert_eq!(folder_name("Projet 2026.tar.gz"), "Projet 2026");
        assert_eq!(folder_name("src.TAR.XZ"), "src");
        assert_eq!(folder_name("été.7z"), "été");
        assert_eq!(folder_name("v1.2.rar"), "v1.2");
        assert_eq!(folder_name("README"), "README");
        assert_eq!(folder_name(".zip"), "Archive");
    }
}
