//! The Tauri shell around `furozip-core`: window, native menus, preferences and
//! the commands the UI may call. Rust decides, React displays.

mod commands;
mod locales;
mod menu;
mod prefs;
mod state;

use std::sync::Mutex;

use tauri::{AppHandle, Manager, Runtime, Theme};

use crate::prefs::{Appearance, Choices};
use crate::state::AppState;

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            // emptied now (after a crash) and again on quit
            let temp = furozip_core::temp::PrivateTemp::open(
                std::env::temp_dir().join(&app.config().identifier),
            )?;
            let choices_file = app.path().app_config_dir()?.join("preferences.json");
            let choices = Choices::load(&choices_file);
            app.manage(AppState {
                temp,
                sidecar: sidecar_path()?,
                choices_file,
                choices: Mutex::new(choices),
                system_languages: sys_locale::get_locales().collect(),
            });
            apply_preferences(app.handle())?;
            Ok(())
        })
        .on_menu_event(menu::on_event)
        .invoke_handler(tauri::generate_handler![
            commands::about,
            commands::preferences
        ])
        .build(tauri::generate_context!())
        .expect("error while building Furozip")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event
                && let Some(state) = app.try_state::<AppState>()
                && let Err(e) = state.temp.purge()
            {
                eprintln!("private folder not emptied: {e}");
            }
        });
}

/// Theme and menu from the current choices.
pub(crate) fn apply_preferences<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let state = app.state::<AppState>();
    let choices = state.choices();
    app.set_theme(match choices.appearance {
        Appearance::System => None,
        Appearance::Light => Some(Theme::Light),
        Appearance::Dark => Some(Theme::Dark),
    });
    let locale = locales::find(state.language());
    app.set_menu(menu::build(app, locale, &choices)?)?;
    Ok(())
}

/// Tauri copies `binaries/7zz-<triple>` next to the executable as `7zz`, in
/// development (`target/debug`) as in the bundle (`Contents/MacOS`).
fn sidecar_path() -> std::io::Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe
        .parent()
        .ok_or_else(|| std::io::Error::other("executable without a folder"))?;
    Ok(dir.join("7zz"))
}
