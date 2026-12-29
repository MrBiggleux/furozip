//! The native menu bar, in the chosen language. Rebuilt whenever the
//! appearance, palette or language changes, so check marks and texts stay right.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};
use ts_rs::TS;

use crate::locales::{self, Locale};
use crate::prefs::{Appearance, Choices, Palette, ViewMode};
use crate::state::AppState;

const ABOUT: &str = "about";
const CHECK_UPDATES: &str = "checkUpdates";
const AUTO_UPDATE: &str = "autoUpdate";
const OPEN: &str = "open";
const NEW_ARCHIVE: &str = "newArchive";
const NEW_EMPTY_ARCHIVE: &str = "newEmptyArchive";
const ADD_FILES: &str = "addFiles";
const EXTRACT_ALL: &str = "extractAll";
const EXTRACT_SELECTION: &str = "extractSelection";
const NEW_FOLDER: &str = "newFolder";
const RENAME: &str = "rename";
const DELETE: &str = "delete";
/// Before the action of a context menu.
const CONTEXT: &str = "context.";
const SIDEBAR: &str = "sidebar";
const INSPECTOR: &str = "inspector";
const MAC_FILES: &str = "mac-files";
const APPEARANCE: &str = "appearance.";
const PALETTE: &str = "palette.";
const MODE: &str = "mode.";
const LANGUAGE: &str = "language.";
const SYSTEM_LANGUAGE: &str = "language.system";

/// Menu commands the UI handles, sent as the `menu` event.
/// All but `About` are ignored when no archive is open. A context menu sends
/// the same ones as `context-menu`: they are then about what was clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum MenuAction {
    About,
    ExtractAll,
    ExtractSelection,
    Open,
    Copy,
    Cut,
    Paste,
    Rename,
    Delete,
    NewFolder,
    AddFiles,
}

impl MenuAction {
    const CONTEXT: [Self; 10] = [
        Self::ExtractAll,
        Self::ExtractSelection,
        Self::Open,
        Self::Copy,
        Self::Cut,
        Self::Paste,
        Self::Rename,
        Self::Delete,
        Self::NewFolder,
        Self::AddFiles,
    ];

    /// Its text, and the shortcut shown beside it.
    fn label(self) -> (&'static str, Option<&'static str>) {
        match self {
            Self::About => ("menu.about", None),
            Self::ExtractAll => ("menu.extractAll", Some("Shift+CmdOrCtrl+E")),
            Self::ExtractSelection => ("menu.extract", Some("CmdOrCtrl+E")),
            Self::Open => ("menu.openEntry", None),
            Self::Copy => ("menu.copy", Some("CmdOrCtrl+C")),
            Self::Cut => ("menu.cut", Some("CmdOrCtrl+X")),
            Self::Paste => ("menu.paste", Some("CmdOrCtrl+V")),
            Self::Rename => ("menu.rename", Some("F2")),
            #[cfg(target_os = "macos")]
            Self::Delete => ("menu.delete", Some("Cmd+Backspace")),
            #[cfg(not(target_os = "macos"))]
            Self::Delete => ("menu.delete", Some("Delete")),
            Self::NewFolder => ("menu.newFolder", Some("Shift+CmdOrCtrl+N")),
            Self::AddFiles => ("menu.addFiles", Some("Shift+CmdOrCtrl+A")),
        }
    }

    fn context_id(self) -> String {
        format!("{CONTEXT}{self:?}")
    }
}

/// A command of a context menu.
#[derive(Debug, Clone, Copy, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ContextEntry {
    pub action: MenuAction,
    pub enabled: bool,
}

/// The context menu on screen: it must outlive the call that shows it.
struct Shown<R: Runtime>(Mutex<Option<Menu<R>>>);

/// Shows a native context menu under the pointer. `None` is a separator.
pub fn context<R: Runtime>(
    app: &AppHandle<R>,
    window: &WebviewWindow<R>,
    entries: &[Option<ContextEntry>],
) -> tauri::Result<()> {
    let locale = locales::find(app.state::<AppState>().language());
    let menu = Menu::new(app)?;
    for entry in entries {
        match entry {
            None => menu.append(&PredefinedMenuItem::separator(app)?)?,
            Some(ContextEntry { action, enabled }) => {
                let (text, shortcut) = action.label();
                menu.append(&MenuItem::with_id(
                    app,
                    action.context_id(),
                    locale.text(text),
                    *enabled,
                    shortcut,
                )?)?;
            }
        }
    }
    app.manage(Shown::<R>(Mutex::default()));
    let shown = app.state::<Shown<R>>();
    *shown.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(menu.clone());
    window.popup_menu(&menu)
}

pub fn build<R: Runtime>(
    app: &AppHandle<R>,
    locale: &'static Locale,
    choices: &Choices,
) -> tauri::Result<Menu<R>> {
    let t = |key| locale.text(key);
    let sep = || PredefinedMenuItem::separator(app);

    let app_menu = Submenu::with_items(
        app,
        "Furozip",
        true,
        &[
            &MenuItem::with_id(app, ABOUT, t("menu.about"), true, None::<&str>)?,
            &MenuItem::with_id(
                app,
                CHECK_UPDATES,
                t("menu.checkUpdates"),
                true,
                None::<&str>,
            )?,
            &CheckMenuItem::with_id(
                app,
                AUTO_UPDATE,
                t("menu.autoUpdate"),
                true,
                choices.auto_update,
                None::<&str>,
            )?,
            &sep()?,
            &PredefinedMenuItem::services(app, Some(t("menu.services")))?,
            &sep()?,
            &PredefinedMenuItem::hide(app, Some(t("menu.hide")))?,
            &PredefinedMenuItem::hide_others(app, Some(t("menu.hideOthers")))?,
            &PredefinedMenuItem::show_all(app, Some(t("menu.showAll")))?,
            &sep()?,
            &PredefinedMenuItem::quit(app, Some(t("menu.quit")))?,
        ],
    )?;

    let file = Submenu::with_items(
        app,
        t("menu.file"),
        true,
        &[
            &MenuItem::with_id(
                app,
                NEW_ARCHIVE,
                t("menu.newArchive"),
                true,
                Some("CmdOrCtrl+N"),
            )?,
            &MenuItem::with_id(
                app,
                NEW_EMPTY_ARCHIVE,
                t("menu.newEmptyArchive"),
                true,
                Some("Alt+CmdOrCtrl+N"),
            )?,
            &MenuItem::with_id(app, OPEN, t("menu.open"), true, Some("CmdOrCtrl+O"))?,
            &sep()?,
            // ignored when no archive that takes files is open
            &MenuItem::with_id(
                app,
                ADD_FILES,
                t("menu.addFiles"),
                true,
                Some("Shift+CmdOrCtrl+A"),
            )?,
            &MenuItem::with_id(
                app,
                NEW_FOLDER,
                t("menu.newFolder"),
                true,
                Some("Shift+CmdOrCtrl+N"),
            )?,
            // no shortcut here: a text field needs these keys. The list has them
            &MenuItem::with_id(app, RENAME, t("menu.rename"), true, None::<&str>)?,
            &MenuItem::with_id(app, DELETE, t("menu.delete"), true, None::<&str>)?,
            &sep()?,
            &MenuItem::with_id(
                app,
                EXTRACT_ALL,
                t("menu.extractAll"),
                true,
                Some("CmdOrCtrl+Shift+E"),
            )?,
            &MenuItem::with_id(
                app,
                EXTRACT_SELECTION,
                t("menu.extractSelection"),
                true,
                Some("CmdOrCtrl+E"),
            )?,
            &sep()?,
            &PredefinedMenuItem::close_window(app, Some(t("menu.closeWindow")))?,
        ],
    )?;

    let edit = Submenu::with_items(
        app,
        t("menu.edit"),
        true,
        &[
            &PredefinedMenuItem::undo(app, Some(t("menu.undo")))?,
            &PredefinedMenuItem::redo(app, Some(t("menu.redo")))?,
            &sep()?,
            &PredefinedMenuItem::cut(app, Some(t("menu.cut")))?,
            &PredefinedMenuItem::copy(app, Some(t("menu.copy")))?,
            &PredefinedMenuItem::paste(app, Some(t("menu.paste")))?,
            &PredefinedMenuItem::select_all(app, Some(t("menu.selectAll")))?,
        ],
    )?;

    let appearance_item = |value: Appearance, key| {
        let id = format!("{APPEARANCE}{}", appearance_id(value));
        CheckMenuItem::with_id(
            app,
            id,
            t(key),
            true,
            choices.appearance == value,
            None::<&str>,
        )
    };
    let appearance = Submenu::with_items(
        app,
        t("menu.appearance"),
        true,
        &[
            &appearance_item(Appearance::System, "menu.appearance.system")?,
            &sep()?,
            &appearance_item(Appearance::Light, "menu.appearance.light")?,
            &appearance_item(Appearance::Dark, "menu.appearance.dark")?,
        ],
    )?;

    let palette = Submenu::with_items(app, t("menu.palette"), true, &[])?;
    for value in Palette::ALL {
        palette.append(&CheckMenuItem::with_id(
            app,
            format!("{PALETTE}{}", value.id()),
            t(palette_key(value)),
            true,
            choices.palette == value,
            None::<&str>,
        )?)?;
    }

    let language = Submenu::with_items(
        app,
        t("menu.language"),
        true,
        &[
            &CheckMenuItem::with_id(
                app,
                SYSTEM_LANGUAGE,
                t("menu.language.system"),
                true,
                choices.language.is_none(),
                None::<&str>,
            )?,
            &sep()?,
        ],
    )?;
    for other in locales::LOCALES {
        let checked = choices.language.as_deref() == Some(other.code);
        let id = format!("{LANGUAGE}{}", other.code);
        // each language under its own name, so anyone can find theirs
        language.append(&CheckMenuItem::with_id(
            app,
            id,
            other.name,
            true,
            checked,
            None::<&str>,
        )?)?;
    }

    let mode_item = |value: ViewMode, key, shortcut| {
        CheckMenuItem::with_id(
            app,
            format!("{MODE}{}", value.id()),
            t(key),
            true,
            choices.layout.mode == value,
            Some(shortcut),
        )
    };

    let view = Submenu::with_items(
        app,
        t("menu.view"),
        true,
        &[
            &mode_item(ViewMode::Details, "menu.mode.details", "CmdOrCtrl+1")?,
            &mode_item(ViewMode::List, "menu.mode.list", "CmdOrCtrl+2")?,
            &mode_item(ViewMode::Compact, "menu.mode.compact", "CmdOrCtrl+3")?,
            &mode_item(ViewMode::Grid, "menu.mode.grid", "CmdOrCtrl+4")?,
            &sep()?,
            &CheckMenuItem::with_id(
                app,
                SIDEBAR,
                t("menu.sidebar"),
                true,
                choices.layout.sidebar,
                Some("Ctrl+Cmd+S"),
            )?,
            &CheckMenuItem::with_id(
                app,
                INSPECTOR,
                t("menu.inspector"),
                true,
                choices.layout.inspector,
                Some("Alt+Cmd+I"),
            )?,
            &sep()?,
            // the Finder's shortcut for hidden files
            &CheckMenuItem::with_id(
                app,
                MAC_FILES,
                t("menu.macFiles"),
                true,
                choices.layout.mac_files,
                Some("Shift+CmdOrCtrl+Period"),
            )?,
            &sep()?,
            &appearance,
            &palette,
            &language,
            &sep()?,
            &PredefinedMenuItem::fullscreen(app, Some(t("menu.fullscreen")))?,
        ],
    )?;

    let window = Submenu::with_items(
        app,
        t("menu.window"),
        true,
        &[
            &PredefinedMenuItem::minimize(app, Some(t("menu.minimize")))?,
            &PredefinedMenuItem::maximize(app, Some(t("menu.zoom")))?,
        ],
    )?;

    Menu::with_items(app, &[&app_menu, &file, &edit, &view, &window])
}

fn palette_key(value: Palette) -> &'static str {
    match value {
        Palette::Ai => "menu.palette.ai",
        Palette::Sakura => "menu.palette.sakura",
        Palette::Matcha => "menu.palette.matcha",
        Palette::Kaki => "menu.palette.kaki",
        Palette::Fuji => "menu.palette.fuji",
        Palette::Sumi => "menu.palette.sumi",
    }
}

fn appearance_id(value: Appearance) -> &'static str {
    match value {
        Appearance::System => "system",
        Appearance::Light => "light",
        Appearance::Dark => "dark",
    }
}

pub fn on_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    let id = event.id().as_ref();
    let state = app.state::<AppState>();
    if id.starts_with(CONTEXT) {
        let chosen = MenuAction::CONTEXT.iter().find(|a| a.context_id() == id);
        if let Some(action) = chosen {
            let _ = app.emit("context-menu", action);
        }
        return;
    }
    // the UI knows the session and the selection: it starts the job
    let action = match id {
        OPEN => {
            crate::pick_archive(app);
            return;
        }
        NEW_ARCHIVE => {
            crate::create::pick_sources(app);
            return;
        }
        NEW_EMPTY_ARCHIVE => {
            crate::create::offer_empty(app);
            return;
        }
        ADD_FILES => {
            crate::add::pick(app);
            return;
        }
        CHECK_UPDATES => {
            crate::update::check_now(app);
            return;
        }
        EXTRACT_ALL => Some(MenuAction::ExtractAll),
        EXTRACT_SELECTION => Some(MenuAction::ExtractSelection),
        NEW_FOLDER => Some(MenuAction::NewFolder),
        RENAME => Some(MenuAction::Rename),
        DELETE => Some(MenuAction::Delete),
        _ => None,
    };
    if let Some(action) = action {
        let _ = app.emit("menu", action);
        return;
    }
    let changed = if id == ABOUT {
        let _ = app.emit("menu", MenuAction::About);
        false
    } else if let Some(value) = id.strip_prefix(APPEARANCE) {
        let appearance = match value {
            "light" => Appearance::Light,
            "dark" => Appearance::Dark,
            _ => Appearance::System,
        };
        state.update(|c| c.appearance = appearance)
    } else if let Some(palette) = id.strip_prefix(PALETTE).and_then(Palette::from_id) {
        state.update(|c| c.palette = palette)
    } else if let Some(mode) = id.strip_prefix(MODE).and_then(ViewMode::from_id) {
        state.update(|c| c.layout.mode = mode)
    } else if id == AUTO_UPDATE {
        state.update(|c| c.auto_update = !c.auto_update)
    } else if id == SIDEBAR {
        state.update(|c| c.layout.sidebar = !c.layout.sidebar)
    } else if id == INSPECTOR {
        state.update(|c| c.layout.inspector = !c.layout.inspector)
    } else if id == MAC_FILES {
        state.update(|c| c.layout.mac_files = !c.layout.mac_files)
    } else if id == SYSTEM_LANGUAGE {
        state.update(|c| c.language = None)
    } else if let Some(code) = id.strip_prefix(LANGUAGE) {
        state.update(|c| c.language = Some(code.to_owned()))
    } else {
        false
    };
    // even when nothing changed: the click toggled a check mark, rebuild to restore it
    if id != ABOUT {
        if let Err(e) = crate::apply_preferences(app) {
            eprintln!("menu: {e}");
        }
        if changed {
            let _ = app.emit("preferences", state.preferences());
        }
    }
}
