//! Files on the general pasteboard: what ⌘C copies in the Finder, and what
//! ⌘V pastes there. Main thread only, like the rest of AppKit.
//!
//! Outside macOS, there is never anything on it.

use std::path::{Path, PathBuf};

/// The files and folders copied last, if that is what the pasteboard holds.
pub fn files() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        crate::macos::file_paths(&objc2_app_kit::NSPasteboard::generalPasteboard())
    }
    #[cfg(not(target_os = "macos"))]
    Vec::new()
}

/// Puts files on the pasteboard, in place of what it held.
pub fn set_files(paths: &[PathBuf]) -> bool {
    #[cfg(target_os = "macos")]
    {
        use objc2::runtime::ProtocolObject;
        use objc2_app_kit::{NSPasteboard, NSPasteboardWriting};
        use objc2_foundation::{NSArray, NSURL};

        let urls: Vec<_> = paths
            .iter()
            .filter_map(NSURL::from_file_path)
            .map(ProtocolObject::<dyn NSPasteboardWriting>::from_retained)
            .collect();
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        pasteboard.writeObjects(&NSArray::from_retained_slice(&urls))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = paths;
        false
    }
}

pub fn clear() {
    #[cfg(target_os = "macos")]
    objc2_app_kit::NSPasteboard::generalPasteboard().clearContents();
}

/// Forgets files of `folder` still on the pasteboard: they are about to go.
pub fn forget(folder: &Path) {
    if files().iter().any(|path| path.starts_with(folder)) {
        clear();
    }
}
