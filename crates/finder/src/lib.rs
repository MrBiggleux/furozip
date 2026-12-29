//! The Finder's right-click › Services menu: « Compress with Furozip » on any
//! selection, « Extract Here » and « Extract To… » on archives.
//!
//! macOS reads the services from `NSServices` in the app's Info.plist
//! (`src-tauri/Info.plist`) and, when one is chosen, sends a message such as
//! `compressFiles:userData:error:` to the app's services provider, with the
//! selected files on a pasteboard. This crate is that provider: it reads the
//! file paths and hands them to the safe callback given to [`register`].
//! Everything else (what to do with them) stays in the app.
//!
//! Outside macOS, [`register`] does nothing.
//!
//! [`clipboard`] reads and writes the files copied with ⌘C; [`drag`] lets entries be dragged out of the window, to the Finder.

pub mod clipboard;
pub mod drag;

use std::path::PathBuf;

/// The service chosen in the Finder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Open the creation form with the selected files and folders.
    Compress,
    /// Extract the archive next to itself, without asking.
    ExtractHere,
    /// Extract the archive, asking where with the folder panel.
    ExtractTo,
}

impl Action {
    /// The `NSMessage` of each service in Info.plist, which macOS calls as
    /// `<message>:userData:error:`.
    pub const MESSAGES: [(&'static str, Action); 3] = [
        ("compressFiles", Action::Compress),
        ("extractHere", Action::ExtractHere),
        ("extractTo", Action::ExtractTo),
    ];
}

/// A service chosen in the Finder: the action and the files it was chosen on
/// (never empty).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub action: Action,
    pub paths: Vec<PathBuf>,
}

/// Becomes the app's services provider. Call once, on the main thread, once
/// the application exists (Tauri's `setup`). `handler` runs on the main thread.
pub fn register(handler: impl Fn(Request) + 'static) {
    #[cfg(target_os = "macos")]
    macos::register(Box::new(handler));
    #[cfg(not(target_os = "macos"))]
    drop(handler);
}

#[cfg(target_os = "macos")]
mod macos {
    use std::path::PathBuf;

    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{
        ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    };
    use objc2_app_kit::{
        NSApplication, NSPasteboard, NSPasteboardURLReadingFileURLsOnlyKey, NSUpdateDynamicServices,
    };
    use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSObjectProtocol, NSString, NSURL};

    use super::{Action, Request};

    type Handler = Box<dyn Fn(Request)>;

    define_class!(
        // SAFETY:
        // - NSObject has no subclassing requirements.
        // - `Provider` does not implement `Drop`.
        // - Main thread only: AppKit calls services providers on the main thread.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "FurozipServicesProvider"]
        #[ivars = Handler]
        struct Provider;

        // The signatures AppKit expects:
        // - (void)message:(NSPasteboard *)pboard userData:(NSString *)data error:(NSString **)error
        impl Provider {
            #[unsafe(method(compressFiles:userData:error:))]
            fn compress_files(
                &self,
                pasteboard: &NSPasteboard,
                _data: Option<&NSString>,
                _error: *mut *mut NSString,
            ) {
                self.deliver(Action::Compress, pasteboard);
            }

            #[unsafe(method(extractHere:userData:error:))]
            fn extract_here(
                &self,
                pasteboard: &NSPasteboard,
                _data: Option<&NSString>,
                _error: *mut *mut NSString,
            ) {
                self.deliver(Action::ExtractHere, pasteboard);
            }

            #[unsafe(method(extractTo:userData:error:))]
            fn extract_to(
                &self,
                pasteboard: &NSPasteboard,
                _data: Option<&NSString>,
                _error: *mut *mut NSString,
            ) {
                self.deliver(Action::ExtractTo, pasteboard);
            }
        }

        unsafe impl NSObjectProtocol for Provider {}
    );

    impl Provider {
        fn new(mtm: MainThreadMarker, handler: Handler) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(handler);
            // SAFETY: `init` is NSObject's designated initializer.
            unsafe { msg_send![super(this), init] }
        }

        fn deliver(&self, action: Action, pasteboard: &NSPasteboard) {
            let paths = file_paths(pasteboard);
            if !paths.is_empty() {
                (self.ivars())(Request { action, paths });
            }
        }
    }

    /// The file URLs on the pasteboard, as paths; anything else is ignored.
    pub(crate) fn file_paths(pasteboard: &NSPasteboard) -> Vec<PathBuf> {
        let classes = NSArray::from_slice(&[NSURL::class()]);
        let yes = NSNumber::new_bool(true);
        // SAFETY: an extern static of AppKit, always initialised.
        let key = unsafe { NSPasteboardURLReadingFileURLsOnlyKey };
        let options: Retained<NSDictionary<NSString, AnyObject>> =
            NSDictionary::from_slices(&[key], &[yes.as_ref()]);
        // SAFETY: the classes are NSURL, which conforms to NSPasteboardReading,
        // and the option is a documented key with an NSNumber value.
        let objects = unsafe { pasteboard.readObjectsForClasses_options(&classes, Some(&options)) };
        objects
            .map(|objects| {
                objects
                    .iter()
                    .filter_map(|object| object.downcast::<NSURL>().ok())
                    .filter_map(|url| url.to_file_path())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn register(handler: Handler) {
        let Some(mtm) = MainThreadMarker::new() else {
            eprintln!("Finder services: not on the main thread, not registered");
            return;
        };
        let provider = Provider::new(mtm, handler);
        let app = NSApplication::sharedApplication(mtm);
        // SAFETY: the provider answers the messages declared in Info.plist,
        // with the signatures AppKit uses.
        unsafe { app.setServicesProvider(Some(&provider)) };
        // NSApplication does not retain its services provider: it lives as
        // long as the app.
        std::mem::forget(provider);
        // the Finder sees the services without waiting for a log out
        NSUpdateDynamicServices();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The messages must be the `NSMessage` values of `src-tauri/Info.plist`.
    #[test]
    fn info_plist_declares_every_message() {
        let plist = include_str!("../../../src-tauri/Info.plist");
        for (message, _) in Action::MESSAGES {
            let declared = format!("<key>NSMessage</key>\n      <string>{message}</string>");
            assert!(plist.contains(&declared), "Info.plist lacks {message}");
        }
    }
}
