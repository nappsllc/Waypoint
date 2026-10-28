//! macOS: links arrive as Apple Events, not command-line arguments.
//! A tiny background agent receives them, routes them, and starts a copy
//! of itself with `--pick` when the picker is needed.

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject, Sel};
use objc2::{define_class, msg_send, sel, AllocAnyThread};
use std::ffi::CStr;
use std::os::raw::c_char;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

#[link(name = "AppKit", kind = "framework")]
extern "C" {}

const fn four_cc(s: &[u8; 4]) -> u32 {
    (s[0] as u32) << 24 | (s[1] as u32) << 16 | (s[2] as u32) << 8 | s[3] as u32
}
const GURL: u32 = four_cc(b"GURL");
const KEY_DIRECT_OBJECT: u32 = four_cc(b"----");
const KEY_SENDER_PID: u32 = four_cc(b"spid");

static GOT_URL: AtomicBool = AtomicBool::new(false);
static LAST_ACTIVITY: AtomicU64 = AtomicU64::new(0);

fn class(name: &CStr) -> &'static AnyClass {
    AnyClass::get(name).expect("missing Cocoa class")
}

unsafe fn ns_string(obj: &AnyObject) -> Option<String> {
    let p: *const c_char = msg_send![obj, UTF8String];
    (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
}

/// Name of the app that sent the Apple Event (e.g. "Kiro").
unsafe fn sender_name(event: &AnyObject) -> Option<String> {
    let d: Option<Retained<AnyObject>> = msg_send![event, attributeDescriptorForKeyword: KEY_SENDER_PID];
    let pid: i32 = msg_send![&*d?, int32Value];
    if pid <= 0 {
        return crate::platform::source_app();
    }
    let app: Option<Retained<AnyObject>> =
        msg_send![class(c"NSRunningApplication"), runningApplicationWithProcessIdentifier: pid];
    let name: Option<Retained<AnyObject>> = msg_send![&*app?, localizedName];
    ns_string(&name?)
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "BPURLHandler"]
    struct Handler;

    impl Handler {
        #[unsafe(method(handleGetURL:withReplyEvent:))]
        fn handle_get_url(&self, event: *mut AnyObject, _reply: *mut AnyObject) {
            GOT_URL.store(true, Ordering::SeqCst);
            LAST_ACTIVITY.store(crate::config::now(), Ordering::SeqCst);
            let Some(event) = (unsafe { event.as_ref() }) else { return };
            let url = unsafe {
                let d: Option<Retained<AnyObject>> = msg_send![event, paramDescriptorForKeyword: KEY_DIRECT_OBJECT];
                d.and_then(|d| {
                    let s: Option<Retained<AnyObject>> = msg_send![&*d, stringValue];
                    s.and_then(|s| ns_string(&s))
                })
            };
            let Some(url) = url.and_then(|u| crate::router::normalize_input(&u)) else { return };
            let source = unsafe { sender_name(event) };
            crate::handle_link(&url, source);
        }
    }
);

/// Receive links in this process (agent, picker and settings windows alike,
/// because macOS may deliver a link to any running copy of the app).
pub fn install_handler() {
    unsafe {
        let handler: Retained<Handler> = msg_send![Handler::alloc(), init];
        let manager: Retained<AnyObject> = msg_send![class(c"NSAppleEventManager"), sharedAppleEventManager];
        let selector: Sel = sel!(handleGetURL:withReplyEvent:);
        let _: () = msg_send![
            &*manager,
            setEventHandler: &*handler,
            andSelector: selector,
            forEventClass: GURL,
            andEventID: GURL
        ];
        // The event manager does not retain its handler.
        std::mem::forget(handler);
    }
}

pub fn run_agent() {
    unsafe {
        let app: Retained<AnyObject> = msg_send![class(c"NSApplication"), sharedApplication];
        // Accessory: no Dock icon, no focus stealing.
        let _: bool = msg_send![&*app, setActivationPolicy: 1isize];
        install_handler();

        std::thread::spawn(|| {
            // Opened by hand (no link)? Show settings, then leave.
            std::thread::sleep(Duration::from_millis(800));
            if !GOT_URL.load(Ordering::SeqCst) {
                crate::platform::spawn_self(&["--settings"]);
                std::process::exit(0);
            }
            // Stay around briefly for bursts of links, then exit.
            loop {
                std::thread::sleep(Duration::from_secs(5));
                if crate::config::now().saturating_sub(LAST_ACTIVITY.load(Ordering::SeqCst)) >= 30 {
                    std::process::exit(0);
                }
            }
        });

        let _: () = msg_send![&*app, run];
    }
}

/// Floating level + activate, so the picker shows up on top with focus.
pub fn float_window(nswindow: *mut std::ffi::c_void) {
    unsafe {
        let Some(win) = (nswindow as *mut AnyObject).as_ref() else { return };
        let _: () = msg_send![win, setLevel: 3isize];
        let app: Retained<AnyObject> = msg_send![class(c"NSApplication"), sharedApplication];
        let _: () = msg_send![&*app, activateIgnoringOtherApps: true];
    }
}
