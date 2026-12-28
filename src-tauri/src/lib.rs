//! The Tauri shell around `furozip-core`: window, native menus, preferences and
//! the commands the UI may call. Rust decides, React displays.

mod add;
mod clipboard;
mod commands;
mod create;
mod edit;
mod jobs;
mod locales;
mod menu;
mod prefs;
mod session;
mod state;
mod update;

use std::sync::Mutex;

use tauri::{AppHandle, Manager, Runtime, Theme, WindowEvent};
use tauri_plugin_dialog::DialogExt;

use crate::prefs::{Appearance, Choices};
use crate::state::AppState;

pub fn run() {
    let builder = tauri::Builder::default();
    // Linux: a file opened while Furozip runs goes to the window already
    // there (macOS does that itself, with `RunEvent::Opened`). First plugin,
    // so a second instance stops before doing anything else.
    #[cfg(target_os = "linux")]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
        // a relative path is relative to the second instance's folder
        let args = args
            .into_iter()
            .map(|a| std::path::Path::new(&cwd).join(a).into_os_string());
        if let Some(path) = file_argument(std::iter::once(Default::default()).chain(args.skip(1))) {
            session::open(app, path);
        }
    }));
    builder
        // used from Rust only: the web view has no dialog permission
        .plugin(tauri_plugin_dialog::init())
        // used from Rust only (`update.rs`): no updater permission in capabilities/main.json
        .plugin(tauri_plugin_updater::Builder::new().build())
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
                creations: Default::default(),
                additions: Default::default(),
                copies: Default::default(),
                journal,
                updates: Default::default(),
            });
            apply_preferences(app.handle())?;
            update::start(app.handle());
            let handle = app.handle().clone();
            furozip_finder::register(move |request| on_service(&handle, request));
            // a file given on the command line (`npm run tauri dev -- -- some.zip`)
            if let Some(path) = file_argument(std::env::args_os()) {
                session::open(app.handle(), path);
            }
            Ok(())
        })
        .on_menu_event(menu::on_event)
        .on_window_event(|window, event| {
            // files dropped on the window: Rust gets the paths, the UI only the zone
            match event {
                WindowEvent::DragDrop(drop) => create::on_drag(window, drop),
                // back from another app, which may have changed the archive
                WindowEvent::Focused(true) => {
                    session::refresh_if_changed(window.app_handle(), false);
                }
                _ => {}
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
            commands::drag_out,
            commands::unlock,
            commands::set_layout,
            commands::thumbnail,
            commands::folders,
            commands::inspect,
            commands::preview,
            commands::resolve_conflict,
            commands::cancel_job,
            commands::reveal_job,
            commands::pick_sources,
            commands::change_create_folder,
            commands::create_archive,
            commands::offer_empty_archive,
            commands::pick_additions,
            commands::add_files,
            commands::edit_archive,
            commands::cut_entries,
            commands::copy_entries,
            commands::follow_folders,
            commands::context_menu,
            commands::open_job,
            commands::update_state,
            commands::install_update,
            commands::restart_to_update,
            commands::update_notes,
            commands::after_open,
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
                    state.copies.forget();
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

/// A Finder service (right-click › Services) chosen on some files. The app
/// comes to the front: the creation form, or the archive being extracted.
fn on_service<R: Runtime>(app: &AppHandle<R>, request: furozip_finder::Request) {
    use furozip_finder::Action;
    use session::AfterOpen;

    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    let then = match request.action {
        Action::Compress => return create::offer(app, request.paths),
        Action::ExtractHere => AfterOpen::ExtractHere,
        Action::ExtractTo => AfterOpen::ExtractTo,
    };
    // one archive at a time, like the window: the first one chosen
    if let Some(path) = request.paths.into_iter().find(|p| p.is_file()) {
        session::open_then(app, path, Some(then));
    }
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

/// Tauri copies the sidecar next to the executable, in development
/// (`target/debug`) as in the bundle: `binaries/7zz-<triple>` as `7zz` in
/// `Contents/MacOS`; on Linux `binaries/furozip-7zz-<triple>` as
/// `furozip-7zz` (`tauri.linux.conf.json`), since the packages install it in
/// `/usr/bin`, where `7zz` is the distribution's own.
fn sidecar_path() -> std::io::Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe
        .parent()
        .ok_or_else(|| std::io::Error::other("executable without a folder"))?;
    let name = if cfg!(target_os = "linux") {
        "furozip-7zz"
    } else {
        "7zz"
    };
    Ok(dir.join(name))
}

/// The archive among command-line arguments: Linux file managers start the
/// app with the file as its argument (`npm run tauri dev -- -- some.zip` too).
fn file_argument(args: impl IntoIterator<Item = std::ffi::OsString>) -> Option<std::path::PathBuf> {
    args.into_iter()
        .skip(1)
        .map(std::path::PathBuf::from)
        .find(|p| p.is_file())
}
