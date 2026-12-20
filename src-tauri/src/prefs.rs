//! Appearance, palette and language: chosen in the View menu, saved by Rust in the
//! app's config folder, sent to the UI as [`Preferences`].

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use furozip_core::tree::MacFiles;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// The colours of the app, each in a light and a dark version. Named after
/// traditional Japanese dyes, like the cloth the app is named after.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Palette {
    /// Indigo
    #[default]
    Ai,
    /// Cherry blossom pink
    Sakura,
    /// Tea green
    Matcha,
    /// Persimmon orange
    Kaki,
    /// Wisteria violet
    Fuji,
    /// Ink grey
    Sumi,
}

impl Palette {
    pub const ALL: [Palette; 6] = [
        Palette::Ai,
        Palette::Sakura,
        Palette::Matcha,
        Palette::Kaki,
        Palette::Fuji,
        Palette::Sumi,
    ];

    /// The id used in menus, files and `<html data-palette>`.
    pub fn id(self) -> &'static str {
        match self {
            Palette::Ai => "ai",
            Palette::Sakura => "sakura",
            Palette::Matcha => "matcha",
            Palette::Kaki => "kaki",
            Palette::Fuji => "fuji",
            Palette::Sumi => "sumi",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }
}

/// How the folder shown is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum ViewMode {
    /// One row per entry, with size, packed size and date.
    #[default]
    Details,
    /// One row per entry, the name only.
    List,
    /// Small icons and names, in as many columns as fit.
    Compact,
    /// Large icons, thumbnails for images.
    Grid,
}

impl ViewMode {
    pub const ALL: [ViewMode; 4] = [
        ViewMode::Details,
        ViewMode::List,
        ViewMode::Compact,
        ViewMode::Grid,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ViewMode::Details => "details",
            ViewMode::List => "list",
            ViewMode::Compact => "compact",
            ViewMode::Grid => "grid",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == id)
    }
}

/// The side panels: shown or not (View menu, toolbar) and their widths
/// (dragged in the window), and the view mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct Layout {
    pub sidebar: bool,
    pub inspector: bool,
    pub sidebar_width: u16,
    pub inspector_width: u16,
    pub mode: ViewMode,
    /// `.DS_Store`, `._name` and `__MACOSX` are listed and extracted.
    pub mac_files: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            sidebar: true,
            inspector: true,
            sidebar_width: 220,
            inspector_width: 300,
            mode: ViewMode::Details,
            mac_files: false,
        }
    }
}

impl Layout {
    pub fn mac_files(self) -> MacFiles {
        if self.mac_files {
            MacFiles::Show
        } else {
            MacFiles::Hide
        }
    }

    pub const SIDEBAR_WIDTHS: (u16, u16) = (160, 420);
    pub const INSPECTOR_WIDTHS: (u16, u16) = (220, 560);

    /// Widths from the UI or an edited file, kept within reason.
    pub fn clamped(self) -> Self {
        let (s0, s1) = Self::SIDEBAR_WIDTHS;
        let (i0, i1) = Self::INSPECTOR_WIDTHS;
        Layout {
            sidebar_width: self.sidebar_width.clamp(s0, s1),
            inspector_width: self.inspector_width.clamp(i0, i1),
            ..self
        }
    }
}

/// What the user picked. `language: None` follows the system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Choices {
    pub appearance: Appearance,
    pub palette: Palette,
    pub language: Option<String>,
    pub layout: Layout,
    /// Look for a new version at launch and once a day (app menu).
    pub auto_update: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Choices {
            appearance: Appearance::default(),
            palette: Palette::default(),
            language: None,
            layout: Layout::default(),
            auto_update: true,
        }
    }
}

impl Choices {
    /// Missing or unreadable file: defaults.
    pub fn load(file: &Path) -> Self {
        std::fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Written next to the target, then renamed: never half a file.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let partial = file.with_extension("json.partial");
        std::fs::write(&partial, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(partial, file)
    }
}

/// What the UI receives: the language is already resolved to a locale code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    pub appearance: Appearance,
    pub palette: Palette,
    pub language: String,
    pub layout: Layout,
}

/// The user's choice if available, else the first system language we have
/// (`fr-CA` → `fr`), else English.
pub fn resolve_language<'a>(
    choice: Option<&str>,
    system: &[String],
    available: &[&'a str],
) -> &'a str {
    let matches = |tag: &str| {
        let tag = tag.replace('_', "-").to_ascii_lowercase();
        let primary = tag.split('-').next().unwrap_or_default().to_owned();
        available
            .iter()
            .find(|code| code.to_ascii_lowercase() == tag)
            .or_else(|| {
                available
                    .iter()
                    .find(|code| code.to_ascii_lowercase() == primary)
            })
            .copied()
    };
    choice
        .and_then(matches)
        .or_else(|| system.iter().find_map(|tag| matches(tag)))
        .unwrap_or(crate::locales::FALLBACK)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AVAILABLE: &[&str] = &["en", "fr", "sr"];

    fn system(tags: &[&str]) -> Vec<String> {
        tags.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn language_resolution() {
        assert_eq!(
            resolve_language(None, &system(&["fr-FR", "en-US"]), AVAILABLE),
            "fr"
        );
        assert_eq!(
            resolve_language(None, &system(&["de-DE", "fr_CA"]), AVAILABLE),
            "fr"
        );
        assert_eq!(
            resolve_language(None, &system(&["sr-Latn-RS"]), AVAILABLE),
            "sr"
        );
        assert_eq!(resolve_language(None, &system(&["ja-JP"]), AVAILABLE), "en");
        assert_eq!(
            resolve_language(Some("en"), &system(&["fr-FR"]), AVAILABLE),
            "en"
        );
        // a language file removed since it was chosen: back to the system
        assert_eq!(
            resolve_language(Some("it"), &system(&["fr-FR"]), AVAILABLE),
            "fr"
        );
    }

    #[test]
    fn choices_round_trip_and_survive_garbage() {
        let dir = tempfile_dir();
        let file = dir.join("preferences.json");
        assert_eq!(Choices::load(&file), Choices::default());
        let choices = Choices {
            appearance: Appearance::Dark,
            palette: Palette::Matcha,
            language: Some("fr".into()),
            layout: Layout {
                sidebar: false,
                mode: ViewMode::Grid,
                ..Layout::default()
            },
            auto_update: false,
        };
        choices.save(&file).unwrap();
        assert_eq!(Choices::load(&file), choices);
        std::fs::write(&file, "{ not json").unwrap();
        assert_eq!(Choices::load(&file), Choices::default());
        // a file from before the panels: the rest is kept, panels shown
        std::fs::write(&file, r#"{"appearance":"light"}"#).unwrap();
        let old = Choices::load(&file);
        assert_eq!(old.appearance, Appearance::Light);
        assert_eq!(old.palette, Palette::Ai);
        assert_eq!(old.layout, Layout::default());
        // a file from before updates: they are checked
        assert!(old.auto_update);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn palettes_have_distinct_ids_that_round_trip() {
        for palette in Palette::ALL {
            assert_eq!(Palette::from_id(palette.id()), Some(palette));
            let json = serde_json::to_string(&palette).unwrap();
            assert_eq!(json, format!("\"{}\"", palette.id()));
        }
        assert_eq!(Palette::from_id("plaid"), None);
        for mode in ViewMode::ALL {
            assert_eq!(ViewMode::from_id(mode.id()), Some(mode));
            let json = serde_json::to_string(&mode).unwrap();
            assert_eq!(json, format!("\"{}\"", mode.id()));
        }
    }

    #[test]
    fn widths_are_clamped() {
        let wild = Layout {
            sidebar_width: 5,
            inspector_width: 9000,
            ..Layout::default()
        }
        .clamped();
        assert_eq!((wild.sidebar_width, wild.inspector_width), (160, 560));
    }

    fn tempfile_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("furozip-prefs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
