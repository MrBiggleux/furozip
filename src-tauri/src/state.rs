use std::path::PathBuf;
use std::sync::Mutex;

use furozip_core::engine::Engine;
use furozip_core::staging::Journal;
use furozip_core::temp::PrivateTemp;

use crate::add::Additions;
use crate::create::Creations;
use crate::edit::Copies;
use crate::jobs::Jobs;
use crate::locales;
use crate::prefs::{Choices, Preferences, resolve_language};
use crate::session::Sessions;
use crate::update::Updates;

pub struct AppState {
    pub temp: PrivateTemp,
    /// The bundled 7zz, next to the app's executable.
    pub sidecar: PathBuf,
    pub choices_file: PathBuf,
    pub choices: Mutex<Choices>,
    pub system_languages: Vec<String>,
    pub sessions: Sessions,
    pub jobs: Jobs,
    /// Files and folders offered for a new archive.
    pub creations: Creations,
    /// Files and folders offered to the open archive.
    pub additions: Additions,
    /// The entries copied last, extracted for the clipboard.
    pub copies: Copies,
    /// Staging folders in use, swept at startup and at quit.
    pub journal: Journal,
    /// The update offered, downloading or installed.
    pub updates: Updates,
}

impl AppState {
    pub fn choices(&self) -> Choices {
        self.choices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Apply `change` and save; true when something changed.
    pub fn update(&self, change: impl FnOnce(&mut Choices)) -> bool {
        let mut choices = self.choices.lock().unwrap_or_else(|e| e.into_inner());
        let before = choices.clone();
        change(&mut choices);
        if *choices == before {
            return false;
        }
        if let Err(e) = choices.save(&self.choices_file) {
            eprintln!("preferences not saved: {e}");
        }
        true
    }

    pub fn language(&self) -> &'static str {
        resolve_language(
            self.choices().language.as_deref(),
            &self.system_languages,
            &locales::codes(),
        )
    }

    pub fn preferences(&self) -> Preferences {
        let choices = self.choices();
        Preferences {
            appearance: choices.appearance,
            palette: choices.palette,
            language: self.language().to_owned(),
            layout: choices.layout,
        }
    }

    pub fn engine(&self) -> std::io::Result<Engine> {
        Ok(Engine::new(&self.sidecar, self.temp.dir("scratch")?))
    }
}
