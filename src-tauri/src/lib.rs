//! The Tauri shell around `furozip-core`: window, native menus, preferences and
//! the commands the UI may call. Rust decides, React displays.

mod commands;
mod jobs;
mod locales;
mod menu;
mod prefs;
mod session;
mod state;

use std::sync::Mutex;

use tauri::{AppHandle, DragDropEvent, Emitter, Manager, Runtime, Theme, WindowEvent};
use tauri_plugin_dialog::DialogExt;

use crate::prefs::{Appearance, Choices};
use crate::state::AppState;

pub fn run() {
    tauri::Builder::default()
        // used from Rust only: the web view has no dialog permission
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // emptied now (after a crash) and again on quit
            let temp = furozip_core::temp::PrivateTemp::open(
                std::env::temp_dir().join(&app.config().identifier),
            )?;
            // staging folders a crash left in some destination
            let journal = furozip_core::staging::Journal::new(
                app.path().app_local_data_dir()?.join("staging.txt"),
            );
            if let Err(e) = journal.sweep() {
                eprintln!("staging folders not removed: {e}");
            }
            let choices_file = app.path().app_config_dir()?.join("preferences.json");
            let choices = Choices::load(&choices_file);
            app.manage(AppState {
                temp,
                sidecar: sidecar_path()?,
                choices_file,
                choices: Mutex::new(choices),
                system_languages: sys_locale::get_locales().collect(),
                sessions: Default::default(),
                jobs: Default::default(),
                journal,
            });
            apply_preferences(app.handle())?;
            // a file given on the command line (`npm run tauri dev -- -- some.zip`)
            if let Some(path) = std::env::args_os()
                .skip(1)
                .map(std::path::PathBuf::from)
                .find(|p| p.is_file())
            {
                session::open(app.handle(), path);
            }
            Ok(())
        })
        .on_menu_event(menu::on_event)
        .on_window_event(|window, event| {
            // files dropped on the window: Rust gets the paths, the UI only a hover flag
            if let WindowEvent::DragDrop(drop) = event {
                let app = window.app_handle();
                match drop {
                    DragDropEvent::Enter { .. } => {
                        let _ = app.emit("drag-hover", true);
                    }
                    DragDropEvent::Leave => {
                        let _ = app.emit("drag-hover", false);
                    }
                    DragDropEvent::Drop { paths, .. } => {
                        let _ = app.emit("drag-hover", false);
                        if let Some(path) = paths.first() {
                            session::open(app, path.clone());
                        }
                    }
                    _ => {}
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::about,
            commands::preferences,
            commands::pick_archive,
            commands::archive_state,
            commands::open_view,
            commands::view_rows,
            commands::extract,
            commands::open_entry,
            commands::unlock,
            commands::set_layout,
            commands::folders,
            commands::inspect,
            commands::preview,
            commands::resolve_conflict,
            commands::cancel_job,
            commands::reveal_job,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Furozip")
        .run(|app, event| match event {
            // a double-click in the Finder, or a file dropped on the Dock icon
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Opened { urls } => {
                if let Some(path) = urls.iter().find_map(|url| url.to_file_path().ok()) {
                    session::open(app, path);
                }
            }
            tauri::RunEvent::Exit => {
                if let Some(state) = app.try_state::<AppState>() {
                    // a running extraction stops and removes its staging folder
                    state.jobs.cancel_all_and_wait();
                    // wipes the password
                    state.sessions.close();
                    if let Err(e) = state.journal.sweep() {
                        eprintln!("staging folders not removed: {e}");
                    }
                    if let Err(e) = state.temp.purge() {
                        eprintln!("private folder not emptied: {e}");
                    }
                }
            }
            _ => {}
        });
}

/// The open panel. Any file may be chosen: 7zz reads far more formats than a
/// filter could list, and says so plainly when it cannot.
pub(crate) fn pick_archive<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    app.dialog().file().pick_file(move |choice| {
        if let Some(path) = choice.and_then(|p| p.into_path().ok()) {
            session::open(&handle, path);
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
