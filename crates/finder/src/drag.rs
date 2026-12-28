//! Dragging entries out of the window, to the Finder or any app that takes
//! files, as file promises: nothing is extracted until the drop, and then
//! straight into the folder it landed in.
//!
//! Each dragged item is an `NSFilePromiseProvider`. When the drop lands, the
//! receiver asks each one to write its file at a URL in the destination
//! folder (`filePromiseProvider:writePromiseToURL:completionHandler:`). The
//! first request hands that folder to the app, which extracts every item there
//! in one job; each request's completion handler is called when the job ends.
//!
//! Outside macOS, [`drag_out`] does nothing and returns `false`.

use std::path::PathBuf;

use raw_window_handle::HasWindowHandle;

/// One item the drop will receive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Promise {
    /// Its name, as it will be written.
    pub name: String,
    pub folder: bool,
}

/// The drop landed: write every promised item into `folder`, then call
/// [`Done::finish`].
pub struct Dropped {
    pub folder: PathBuf,
    pub done: Done,
}

/// Tells the receiver the promised files are written, or will not be.
/// Can be sent to another thread; dropping it unfinished counts as a failure.
pub struct Done(#[cfg(target_os = "macos")] macos::Pending);

impl Done {
    pub fn finish(self, written: bool) {
        #[cfg(target_os = "macos")]
        self.0.finish(written);
        #[cfg(not(target_os = "macos"))]
        let _ = written;
    }
}

/// Starts dragging `promises` out of `window`. Call it on the main thread
/// while the mouse button is down (the UI calls it once the pointer has moved
/// a few pixels). `on_drop` runs on the main thread, once, if the items are
/// dropped where files are accepted. `false`: no drag started.
pub fn drag_out(
    window: &impl HasWindowHandle,
    promises: Vec<Promise>,
    on_drop: impl FnOnce(Dropped) + 'static,
) -> bool {
    if promises.is_empty() {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        macos::drag_out(window, promises, Box::new(on_drop))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, on_drop);
        false
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::RefCell;
    use std::path::Path;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};

    use block2::{DynBlock, RcBlock};
    use objc2::rc::Retained;
    use objc2::runtime::{NSObject, ProtocolObject};
    use objc2::{
        AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    };
    use objc2_app_kit::{
        NSApplication, NSDragOperation, NSDraggingContext, NSDraggingItem, NSDraggingSession,
        NSDraggingSource, NSEvent, NSEventModifierFlags, NSEventType, NSFilePromiseProvider,
        NSFilePromiseProviderDelegate, NSView, NSWorkspace,
    };
    use objc2_foundation::{
        NSArray, NSCocoaErrorDomain, NSError, NSObjectProtocol, NSOperationQueue, NSPoint,
        NSProcessInfo, NSRect, NSSize, NSString, NSURL, NSUserCancelledError,
    };
    use objc2_uniform_type_identifiers::UTType;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    use super::{Done, Dropped, Promise};

    type OnDrop = Box<dyn FnOnce(Dropped)>;

    /// The completion handlers waiting for the job, and its outcome once known
    /// (a request may come after the job ended).
    #[derive(Default)]
    struct Waiting {
        handlers: Vec<RcBlock<dyn Fn(*mut NSError)>>,
        outcome: Option<bool>,
    }

    #[derive(Clone, Default)]
    pub struct Pending(Arc<Mutex<Waiting>>);

    // SAFETY: the only content that is not `Send` is the completion handlers,
    // which AppKit lets be called from any thread; copying and releasing a
    // block is thread-safe (atomic reference count).
    unsafe impl Send for Pending {}

    impl Pending {
        fn add(&self, handler: RcBlock<dyn Fn(*mut NSError)>) {
            let mut waiting = self.0.lock().unwrap_or_else(|e| e.into_inner());
            match waiting.outcome {
                Some(written) => {
                    drop(waiting);
                    call(&handler, written);
                }
                None => waiting.handlers.push(handler),
            }
        }

        pub fn finish(&self, written: bool) {
            let handlers = {
                let mut waiting = self.0.lock().unwrap_or_else(|e| e.into_inner());
                waiting.outcome = Some(written);
                std::mem::take(&mut waiting.handlers)
            };
            for handler in handlers {
                call(&handler, written);
            }
        }
    }

    impl Drop for Done {
        fn drop(&mut self) {
            // a no-op once finished: the handlers were taken then
            let unfinished = {
                let waiting = (self.0).0.lock().unwrap_or_else(|e| e.into_inner());
                waiting.outcome.is_none()
            };
            if unfinished {
                self.0.finish(false);
            }
        }
    }

    /// Success, or « cancelled by the user »: the app shows its own error, the
    /// receiver need not add an alert of its own.
    fn call(handler: &DynBlock<dyn Fn(*mut NSError)>, written: bool) {
        if written {
            handler.call((std::ptr::null_mut(),));
            return;
        }
        // SAFETY: an extern static of Foundation, always initialised.
        let domain = unsafe { NSCocoaErrorDomain };
        // SAFETY: a documented domain and code, no user info.
        let error =
            unsafe { NSError::errorWithDomain_code_userInfo(domain, NSUserCancelledError, None) };
        handler.call((Retained::as_ptr(&error).cast_mut(),));
    }

    /// What every promise of one drag shares.
    struct Shared {
        on_drop: RefCell<Option<OnDrop>>,
        pending: Pending,
    }

    struct PromiseIvars {
        name: String,
        shared: Rc<Shared>,
    }

    define_class!(
        // SAFETY:
        // - NSObject has no subclassing requirements.
        // - `Promiser` does not implement `Drop`.
        // - Main thread only: its operation queue is the main queue.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "FurozipFilePromise"]
        #[ivars = PromiseIvars]
        struct Promiser;

        unsafe impl NSObjectProtocol for Promiser {}

        unsafe impl NSFilePromiseProviderDelegate for Promiser {
            #[unsafe(method_id(filePromiseProvider:fileNameForType:))]
            fn file_name(
                &self,
                _provider: &NSFilePromiseProvider,
                _file_type: &NSString,
            ) -> Retained<NSString> {
                NSString::from_str(&self.ivars().name)
            }

            #[unsafe(method(filePromiseProvider:writePromiseToURL:completionHandler:))]
            fn write_promise(
                &self,
                _provider: &NSFilePromiseProvider,
                url: &NSURL,
                completion: &DynBlock<dyn Fn(*mut NSError)>,
            ) {
                let shared = &self.ivars().shared;
                shared.pending.add(completion.copy());
                // the first request starts the job; the others wait for it
                let Some(on_drop) = shared.on_drop.borrow_mut().take() else {
                    return;
                };
                let folder = url
                    .to_file_path()
                    .and_then(|path| path.parent().map(Path::to_path_buf));
                match folder {
                    Some(folder) => on_drop(Dropped {
                        folder,
                        done: Done(shared.pending.clone()),
                    }),
                    None => shared.pending.finish(false),
                }
            }

            #[unsafe(method_id(operationQueueForFilePromiseProvider:))]
            fn operation_queue(
                &self,
                _provider: &NSFilePromiseProvider,
            ) -> Retained<NSOperationQueue> {
                // the main queue, where this object lives; the work itself runs
                // in the app's background job
                NSOperationQueue::mainQueue()
            }
        }
    );

    impl Promiser {
        fn new(mtm: MainThreadMarker, name: String, shared: Rc<Shared>) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(PromiseIvars { name, shared });
            // SAFETY: `init` is NSObject's designated initializer.
            unsafe { msg_send![super(this), init] }
        }
    }

    define_class!(
        // SAFETY:
        // - NSObject has no subclassing requirements.
        // - `Source` does not implement `Drop`.
        // - Main thread only: AppKit calls dragging sources on the main thread.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "FurozipDragSource"]
        struct Source;

        unsafe impl NSObjectProtocol for Source {}

        unsafe impl NSDraggingSource for Source {
            #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
            fn operation_mask(
                &self,
                _session: &NSDraggingSession,
                _context: NSDraggingContext,
            ) -> NSDragOperation {
                // the archive is never changed: dropped items are copies
                NSDragOperation::Copy
            }
        }
    );

    impl Source {
        fn new(mtm: MainThreadMarker) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(());
            // SAFETY: `init` is NSObject's designated initializer.
            unsafe { msg_send![super(this), init] }
        }
    }

    /// What one drag must keep alive.
    struct Kept {
        _delegates: Vec<Retained<Promiser>>,
        _source: Retained<Source>,
    }

    thread_local! {
        /// The promise providers keep their delegate weakly, and the session
        /// may outlive the call: the last drag's objects live until the next.
        static LAST_DRAG: RefCell<Option<Kept>> = const { RefCell::new(None) };
    }

    pub fn drag_out(
        window: &impl HasWindowHandle,
        promises: Vec<Promise>,
        on_drop: OnDrop,
    ) -> bool {
        let Some(mtm) = MainThreadMarker::new() else {
            return false;
        };
        let Ok(handle) = window.window_handle() else {
            return false;
        };
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
            return false;
        };
        // SAFETY: an AppKit window handle holds a valid NSView, kept alive by
        // the borrowed window for the length of this call.
        let view: &NSView = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
        let Some(ns_window) = view.window() else {
            return false;
        };
        let in_window = ns_window.mouseLocationOutsideOfEventStream();
        let Some(event) = drag_event(mtm, ns_window.windowNumber(), in_window) else {
            return false;
        };
        let at = view.convertPoint_fromView(in_window, None);

        let shared = Rc::new(Shared {
            on_drop: RefCell::new(Some(on_drop)),
            pending: Pending::default(),
        });
        let workspace = NSWorkspace::sharedWorkspace();
        let mut delegates = Vec::with_capacity(promises.len());
        let mut items = Vec::with_capacity(promises.len());
        for (i, promise) in promises.into_iter().enumerate() {
            let content_type = content_type(&promise);
            let delegate = Promiser::new(mtm, promise.name, shared.clone());
            let provider = NSFilePromiseProvider::initWithFileType_delegate(
                NSFilePromiseProvider::alloc(),
                &content_type.identifier(),
                ProtocolObject::from_ref(&*delegate),
            );
            let item = NSDraggingItem::initWithPasteboardWriter(
                NSDraggingItem::alloc(),
                ProtocolObject::from_ref(&*provider),
            );
            // a small fan of icons under the pointer, as the Finder draws
            let shift = 6.0 * i.min(4) as f64;
            let frame = NSRect::new(
                NSPoint::new(at.x - 16.0 + shift, at.y - 16.0 - shift),
                NSSize::new(32.0, 32.0),
            );
            let icon = workspace.iconForContentType(&content_type);
            // SAFETY: the contents are an NSImage, as the documentation asks.
            unsafe { item.setDraggingFrame_contents(frame, Some(&icon)) };
            delegates.push(delegate);
            items.push(item);
        }
        let source = Source::new(mtm);
        let items = NSArray::from_retained_slice(&items);
        let session = view.beginDraggingSessionWithItems_event_source(
            &items,
            &event,
            ProtocolObject::from_ref(&*source),
        );
        session.setAnimatesToStartingPositionsOnCancelOrFail(true);
        LAST_DRAG.with(|last| {
            *last.borrow_mut() = Some(Kept {
                _delegates: delegates,
                _source: source,
            })
        });
        true
    }

    /// The event that starts the session: the current one if it is the
    /// button press or drag that led here, else a drag at the pointer.
    fn drag_event(mtm: MainThreadMarker, window: isize, at: NSPoint) -> Option<Retained<NSEvent>> {
        let app = NSApplication::sharedApplication(mtm);
        if let Some(event) = app.currentEvent()
            && matches!(
                event.r#type(),
                NSEventType::LeftMouseDown | NSEventType::LeftMouseDragged
            )
        {
            return Some(event);
        }
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::LeftMouseDragged,
            at,
            NSEventModifierFlags::empty(),
            NSProcessInfo::processInfo().systemUptime(),
            window,
            None,
            0,
            1,
            1.0,
        )
    }

    /// The type a promise announces, which also picks its icon: the folder
    /// type, the type of the name's extension, or plain data.
    fn content_type(promise: &Promise) -> Retained<UTType> {
        let known = if promise.folder {
            UTType::typeWithIdentifier(&NSString::from_str("public.folder"))
        } else {
            Path::new(&promise.name)
                .extension()
                .and_then(|ext| ext.to_str())
                .and_then(|ext| UTType::typeWithFilenameExtension(&NSString::from_str(ext)))
        };
        known
            .or_else(|| UTType::typeWithIdentifier(&NSString::from_str("public.data")))
            .expect("public.data is a system type")
    }
}
