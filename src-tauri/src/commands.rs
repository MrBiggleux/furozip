//! The commands the UI may call. Each one is listed in `build.rs` and allowed
//! in `capabilities/main.json`; nothing else is reachable from the web view.

use serde::Serialize;
use tauri::State;
use ts_rs::TS;

use furozip_core::AppError;
use furozip_core::tree::{NodeId, Row, Sort};
use tauri::{AppHandle, Runtime};

use crate::prefs::Preferences;
use crate::session::{ArchiveEvent, SessionId, ViewId, ViewInfo};
use crate::state::AppState;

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
    state
        .sessions
        .open_view(session, dir, sort, query.as_deref())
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
