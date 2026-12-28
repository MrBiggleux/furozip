//! Adding files to the open archive. Rust keeps the files and folders the
//! user chose (by panel or drop on the « Add » zone) and tells the UI with the
//! `add-request` event, by count only. The UI then starts the job with
//! `add_files`, naming the offer and the folder it shows.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use ts_rs::TS;

use crate::create::OfferId;
use crate::locales;
use crate::session::SessionId;
use crate::state::AppState;

/// Sent as the `add-request` event: add these files to the folder shown.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct AddOffer {
    pub offer: OfferId,
    /// The archive they go into: an offer for a replaced one is ignored.
    pub session: SessionId,
    pub count: u32,
}

#[derive(Default)]
pub struct Additions {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    next: OfferId,
    offer: Option<(OfferId, SessionId, Vec<PathBuf>)>,
}

impl Additions {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The sources of a live offer for `session`. Kept until the job starts:
    /// asking for the password first, then trying again, finds them still.
    pub fn get(&self, id: OfferId, session: SessionId) -> Option<Vec<PathBuf>> {
        self.lock()
            .offer
            .as_ref()
            .filter(|(offer, s, _)| *offer == id && *s == session)
            .map(|(_, _, sources)| sources.clone())
    }

    pub fn take(&self, id: OfferId) {
        let mut inner = self.lock();
        if inner
            .offer
            .as_ref()
            .is_some_and(|(offer, _, _)| *offer == id)
        {
            inner.offer = None;
        }
    }
}

/// Offer `sources` to the archive of `session`; the latest offer replaces any other.
pub fn offer<R: Runtime>(app: &AppHandle<R>, session: SessionId, mut sources: Vec<PathBuf>) {
    sources.dedup();
    sources.retain(|p| p.symlink_metadata().is_ok());
    if sources.is_empty() {
        return;
    }
    let count = sources.len() as u32;
    let state = app.state::<AppState>();
    let offer = {
        let mut inner = state.additions.lock();
        inner.next += 1;
        let id = inner.next;
        inner.offer = Some((id, session, sources));
        id
    };
    let _ = app.emit(
        "add-request",
        AddOffer {
            offer,
            session,
            count,
        },
    );
}

/// The panel to choose what to add to the open archive. Nothing when no
/// archive that can take files is open.
pub fn pick<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<AppState>();
    let Some(session) = state.sessions.updatable() else {
        return;
    };
    let title = locales::find(state.language()).text("native.add");
    let handle = app.clone();
    crate::create::pick_paths(app, title, move |sources| offer(&handle, session, sources));
}
