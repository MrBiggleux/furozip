//! Updates. Rust asks the latest GitHub release for `latest.json`, downloads the
//! app it names, checks its minisign signature against the public key in
//! `tauri.conf.json`, and replaces the app in place. The web view only hears
//! about it (the `update` event) and answers with three commands: install,
//! restart, release notes. It never sees a URL it could change.
//!
//! Checked a few seconds after launch, then once a day, unless turned off in
//! the app menu; « Check for Updates… » checks at once and also says when
//! there is nothing new.

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_updater::{Update, UpdaterExt};
use ts_rs::TS;

use crate::state::AppState;

/// Long enough for the window to settle; short enough to be seen at once.
const FIRST_CHECK: Duration = Duration::from_secs(5);
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// Why an update could not be had.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum UpdateStep {
    /// Asking GitHub: offline, or no release with `latest.json` yet.
    Check,
    /// Download, signature or replacement of the app.
    Install,
    /// The app runs from the disk image or a quarantined copy, which cannot be
    /// replaced: it must be moved to Applications first (macOS).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Location,
    /// Not installed from one of the release's packages (a development build,
    /// or on Linux a binary that is neither the AppImage, the .deb nor the
    /// .rpm): it is updated the way it was installed.
    Package,
}

/// Sent as the `update` event, and by `update_state` for a window that loads later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum UpdateEvent {
    /// A newer version is published; `install_update` installs it.
    Available { version: String },
    /// `percent` is `None` while GitHub has not said how big it is.
    Downloading {
        version: String,
        percent: Option<u8>,
    },
    /// Installed: `restart_to_update` starts it.
    Ready { version: String },
    /// After a check from the menu only: `version` is the one running.
    UpToDate { version: String },
    /// After a check from the menu, or a failed installation. `detail` is
    /// technical, shown small under a translated sentence.
    Failed { step: UpdateStep, detail: String },
}

#[derive(Default)]
pub struct Updates {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    checking: bool,
    installing: bool,
    pending: Option<Update>,
    /// Installed, waiting for a restart: nothing more to check until then.
    ready: Option<String>,
    /// The last event that still matters, for `update_state`.
    last: Option<UpdateEvent>,
}

impl Updates {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What a window loading now should show: an offer, a download or a restart.
    pub fn last_event(&self) -> Option<UpdateEvent> {
        self.lock().last.clone()
    }

    pub fn ready(&self) -> bool {
        self.lock().ready.is_some()
    }

    /// The version offered or installed, for its release notes.
    pub fn offered_version(&self) -> Option<String> {
        let inner = self.lock();
        inner
            .pending
            .as_ref()
            .map(|u| u.version.clone())
            .or_else(|| inner.ready.clone())
    }
}

fn emit<R: Runtime>(app: &AppHandle<R>, event: UpdateEvent, remember: bool) {
    let state = app.state::<AppState>();
    {
        let mut inner = state.updates.lock();
        if remember {
            inner.last = Some(event.clone());
        }
    }
    let _ = app.emit("update", event);
}

/// Starts the daily checks. Not in development builds: `tauri dev` would
/// offer the published version, and installing it would replace `target/debug`.
pub fn start<R: Runtime>(app: &AppHandle<R>) {
    if matches!(cannot_replace_app(), Some((UpdateStep::Package, _))) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            if app.state::<AppState>().choices().auto_update {
                check(&app, false).await;
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}

/// From the menu: says the outcome whatever it is.
pub fn check_now<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move { check(&app, true).await });
}

/// `manual`: the person asked, so « up to date » and failures are shown too.
/// A background check fails silently (offline, GitHub unreachable).
async fn check<R: Runtime>(app: &AppHandle<R>, manual: bool) {
    let state = app.state::<AppState>();
    {
        let mut inner = state.updates.lock();
        // already offered, downloading or installed: show that again
        if inner.checking || inner.installing || inner.pending.is_some() || inner.ready.is_some() {
            let last = inner.last.clone();
            drop(inner);
            if manual && let Some(last) = last {
                let _ = app.emit("update", last);
            }
            return;
        }
        inner.checking = true;
    }
    let result = match app.updater() {
        Ok(updater) => updater.check().await,
        Err(e) => Err(e),
    };
    state.updates.lock().checking = false;
    match result {
        Ok(Some(update)) => {
            let version = update.version.clone();
            state.updates.lock().pending = Some(update);
            emit(app, UpdateEvent::Available { version }, true);
        }
        Ok(None) => {
            if manual {
                let version = app.package_info().version.to_string();
                emit(app, UpdateEvent::UpToDate { version }, false);
            }
        }
        Err(e) => {
            eprintln!("update check: {e}");
            if manual {
                let failed = UpdateEvent::Failed {
                    step: UpdateStep::Check,
                    detail: e.to_string(),
                };
                emit(app, failed, false);
            }
        }
    }
}

/// Downloads, verifies and installs the offered update. The new version runs
/// after `restart`. Progress and the outcome arrive as `update` events.
pub async fn install<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<AppState>();
    let update = {
        let mut inner = state.updates.lock();
        if inner.installing {
            return;
        }
        let Some(update) = inner.pending.clone() else {
            return;
        };
        inner.installing = true;
        update
    };
    let version = update.version.clone();

    if let Some((step, detail)) = cannot_replace_app() {
        state.updates.lock().installing = false;
        let failed = UpdateEvent::Failed { step, detail };
        // the offer stays: it works once the app is in Applications
        emit(app, failed, false);
        return;
    }

    emit(
        app,
        UpdateEvent::Downloading {
            version: version.clone(),
            percent: None,
        },
        true,
    );
    let mut received: u64 = 0;
    let mut shown: Option<u8> = None;
    let result = update
        .download_and_install(
            |chunk, total| {
                received += chunk as u64;
                let Some(total) = total.filter(|t| *t > 0) else {
                    return;
                };
                let percent = (received.saturating_mul(100) / total).min(100) as u8;
                // one event per percent, not per network chunk
                if shown != Some(percent) {
                    shown = Some(percent);
                    let _ = app.emit(
                        "update",
                        UpdateEvent::Downloading {
                            version: version.clone(),
                            percent: Some(percent),
                        },
                    );
                }
            },
            || {},
        )
        .await;

    let mut inner = state.updates.lock();
    inner.installing = false;
    match result {
        Ok(()) => {
            inner.pending = None;
            inner.ready = Some(version.clone());
            drop(inner);
            emit(app, UpdateEvent::Ready { version }, true);
        }
        Err(e) => {
            eprintln!("update install: {e}");
            // offered again, so it can be retried
            inner.last = Some(UpdateEvent::Available { version });
            drop(inner);
            let failed = UpdateEvent::Failed {
                step: UpdateStep::Install,
                detail: e.to_string(),
            };
            emit(app, failed, false);
        }
    }
}

/// The new version starts in place of this one, through the usual exit:
/// jobs are cancelled, staging folders and the private folder are cleaned.
pub fn restart<R: Runtime>(app: &AppHandle<R>) {
    if app.state::<AppState>().updates.ready() {
        app.request_restart();
    }
}

/// The release page of an offered version, opened by Rust in the browser.
pub fn notes_url(version: &str) -> String {
    format!(
        "{}/releases/tag/v{version}",
        env!("CARGO_PKG_REPOSITORY").trim_end_matches('/')
    )
}

/// Why the running app cannot be replaced, if it cannot: a development
/// build; on macOS the read-only disk image, or a copy macOS runs from a
/// random read-only folder because it was never moved (App Translocation);
/// on Linux a binary that did not come in one of the release's packages,
/// whose kind the updater reads to install the same one (AppImage, deb, rpm).
fn cannot_replace_app() -> Option<(UpdateStep, String)> {
    if cfg!(debug_assertions) {
        return Some((UpdateStep::Package, "development build".into()));
    }
    #[cfg(target_os = "linux")]
    if tauri::utils::platform::bundle_type().is_none() {
        return Some((UpdateStep::Package, "not installed from a package".into()));
    }
    #[cfg(target_os = "macos")]
    {
        let exe = std::env::current_exe().ok()?;
        let path = exe.to_string_lossy();
        if path.starts_with("/Volumes/") || path.contains("/AppTranslocation/") {
            return Some((
                UpdateStep::Location,
                format!("running from {}", exe.display()),
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_have_the_shape_the_ui_expects() {
        let json = serde_json::to_value(UpdateEvent::Downloading {
            version: "0.2.0".into(),
            percent: Some(42),
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "kind": "downloading", "version": "0.2.0", "percent": 42 })
        );
        let json = serde_json::to_value(UpdateEvent::Failed {
            step: UpdateStep::Location,
            detail: "x".into(),
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "kind": "failed", "step": "location", "detail": "x" })
        );
        let json = serde_json::to_value(UpdateEvent::UpToDate {
            version: "0.1.0".into(),
        })
        .unwrap();
        assert_eq!(json["kind"], "upToDate");
    }

    #[test]
    fn notes_point_at_the_release_tag() {
        assert_eq!(
            notes_url("0.2.0"),
            "https://github.com/MrBiggleux/furozip/releases/tag/v0.2.0"
        );
    }
}
