//! `m2native://` links on macOS. The system does not put the link on the
//! command line: it starts (or wakes) the app bundle that claims the scheme
//! in its Info.plist (`CFBundleURLTypes`) and sends it a Get URL Apple Event
//! (class and id `GURL`, the link in the direct object `----`). This installs
//! a handler for that event with NSAppleEventManager. It must be installed
//! before the application finishes launching, so that the event that started
//! the app is delivered to it: right after winit makes the NSApplication and
//! before its run loop starts.

use std::sync::{Mutex, OnceLock};

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject};
use objc2::{define_class, msg_send, sel, AllocAnyThread};

/// `kInternetEventClass` and `kAEGetURL`, both 'GURL'.
const GURL: u32 = u32::from_be_bytes(*b"GURL");
/// `keyDirectObject`, '----'.
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

type Callback = Box<dyn Fn(String) + Send>;

static CALLBACK: OnceLock<Mutex<Callback>> = OnceLock::new();

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop.
    #[unsafe(super(NSObject))]
    #[name = "M2nativeUrlHandler"]
    struct UrlHandler;

    impl UrlHandler {
        #[unsafe(method(handleGetURLEvent:withReplyEvent:))]
        fn handle_get_url(&self, event: *mut AnyObject, _reply: *mut AnyObject) {
            if let Some(url) = unsafe { event_url(event) } {
                if let Some(cb) = CALLBACK.get() {
                    if let Ok(cb) = cb.lock() {
                        cb(url);
                    }
                }
            }
        }
    }
);

/// The link in a Get URL event: `[[event paramDescriptorForKeyword:'----'] stringValue]`.
unsafe fn event_url(event: *mut AnyObject) -> Option<String> {
    let event = unsafe { event.as_ref() }?;
    let desc: *mut AnyObject = unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] };
    let desc = unsafe { desc.as_ref() }?;
    let s: *mut AnyObject = unsafe { msg_send![desc, stringValue] };
    let s = unsafe { s.as_ref() }?;
    let p: *const std::ffi::c_char = unsafe { msg_send![s, UTF8String] };
    if p.is_null() {
        return None;
    }
    Some(unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned())
}

/// Send every `m2native://` link the system gives this app to `on_link`
/// (called on the main thread). Only the first call installs anything.
pub fn install(on_link: impl Fn(String) + Send + 'static) {
    if CALLBACK.set(Mutex::new(Box::new(on_link))).is_err() {
        return;
    }
    let Some(manager_class) = AnyClass::get(c"NSAppleEventManager") else { return };
    let handler: Retained<UrlHandler> = unsafe { msg_send![UrlHandler::alloc(), init] };
    unsafe {
        let manager: *mut AnyObject = msg_send![manager_class, sharedAppleEventManager];
        let Some(manager) = manager.as_ref() else { return };
        let _: () = msg_send![
            manager,
            setEventHandler: &*handler,
            andSelector: sel!(handleGetURLEvent:withReplyEvent:),
            forEventClass: GURL,
            andEventID: GURL
        ];
    }
    // The manager does not retain its handler: keep it for the process.
    std::mem::forget(handler);
}
