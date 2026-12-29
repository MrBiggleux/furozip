//! Files on the system clipboard, to and from the file manager. Main thread
//! only: Tauri runs its non-async commands there.

#[cfg(not(target_os = "linux"))]
pub use furozip_finder::clipboard::{clear, files, forget, set_files};

#[cfg(target_os = "linux")]
pub use linux::{clear, files, forget, set_files};

#[cfg(target_os = "linux")]
mod linux {
    use std::path::{Path, PathBuf};

    use gtk::{Clipboard, TargetEntry, TargetFlags, gdk};

    /// What file managers understand: GNOME and its cousins read the first,
    /// which says « copy », the others the standard list.
    const GNOME: &str = "x-special/gnome-copied-files";
    const LIST: &str = "text/uri-list";

    fn clipboard() -> Clipboard {
        Clipboard::get(&gdk::SELECTION_CLIPBOARD)
    }

    pub fn files() -> Vec<PathBuf> {
        clipboard()
            .wait_for_uris()
            .iter()
            .filter_map(|uri| tauri::Url::parse(uri).ok()?.to_file_path().ok())
            .collect()
    }

    pub fn set_files(paths: &[PathBuf]) -> bool {
        let uris: Vec<String> = paths
            .iter()
            .filter_map(|path| tauri::Url::from_file_path(path).ok())
            .map(String::from)
            .collect();
        let targets = [GNOME, LIST]
            .iter()
            .enumerate()
            .map(|(info, target)| TargetEntry::new(target, TargetFlags::empty(), info as u32))
            .collect::<Vec<_>>();
        clipboard().set_with_data(&targets, move |_, selection, info| {
            if info == 0 {
                let text = format!("copy\n{}", uris.join("\n"));
                selection.set(&gdk::Atom::intern(GNOME), 8, text.as_bytes());
            } else {
                selection.set_uris(&uris.iter().map(String::as_str).collect::<Vec<_>>());
            }
        })
    }

    /// Emptied for good: `clear` alone only drops what this app put there.
    pub fn clear() {
        let clipboard = clipboard();
        clipboard.set_text("");
        clipboard.clear();
    }

    /// The clipboard goes with the app that filled it.
    pub fn forget(_folder: &Path) {}
}
