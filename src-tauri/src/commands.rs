//! The commands the UI may call. Each one is listed in `build.rs` and allowed
//! in `capabilities/main.json`; nothing else is reachable from the web view.

use serde::Serialize;
use tauri::State;
use ts_rs::TS;

use furozip_core::AppError;

use crate::prefs::Preferences;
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
