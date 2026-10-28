//! macOS: links arrive as Apple Events, not command-line arguments.
//! A tiny background agent receives them, routes them, and starts a copy
//! of itself with `--pick` when the picker is needed.

use crate::macos_objc::make_class;
use crate::wind::{msg0, msg1, msg4, objc_cls, objc_sel};
use core::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

const fn four_cc(s: &[u8; 4]) -> u32 {
    (s[0] as u32) << 24 | (s[1] as u32) << 16 | (s[2] as u32) << 8 | s[3] as u32
}
const GURL: u32 = four_cc(b"GURL");
const KEY_DIRECT_OBJECT: u32 = four_cc(b"----");
const KEY_SENDER_PID: u32 = four_cc(b"spid");

static GOT_URL: AtomicBool = AtomicBool::new(false);
static LAST_ACTIVITY: AtomicU64 = AtomicU64::new(0);

unsafe fn ns_str(obj: *mut c_void) -> Option<String> {
    if obj.is_null() {
        return None;
    }
    let p: *const c_char = unsafe { msg0(obj, objc_sel(c"UTF8String")) };
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
}

/// Name of the app that sent the Apple Event (e.g. "Kiro").
unsafe fn sender_name(event: *mut c_void) -> Option<String> {
    unsafe {
        let d: *mut c_void = msg1(event, objc_sel(c"attributeDescriptorForKeyword:"), KEY_SENDER_PID);
        if d.is_null() {
            return crate::platform::source_app();
        }
        let pid: i32 = msg0(d, objc_sel(c"int32Value"));
        if pid <= 0 {
            return crate::platform::source_app();
        }
        let app: *mut c_void =
            msg1(objc_cls(c"NSRunningApplication"), objc_sel(c"runningApplicationWithProcessIdentifier:"), pid);
        if app.is_null() {
            return None;
        }
        ns_str(msg0(app, objc_sel(c"localizedName")))
    }
}

/// `-handleGetURL:withReplyEvent:`
extern "C" fn handle_get_url(_this: *mut c_void, _sel: usize, event: *mut c_void, _reply: *mut c_void) {
    GOT_URL.store(true, Ordering::SeqCst);
    LAST_ACTIVITY.store(crate::config::now(), Ordering::SeqCst);
    if event.is_null() {
        return;
    }
    let url = unsafe {
        let d: *mut c_void = msg1(event, objc_sel(c"paramDescriptorForKeyword:"), KEY_DIRECT_OBJECT);
        if d.is_null() { None } else { ns_str(msg0(d, objc_sel(c"stringValue"))) }
    };
    let Some(url) = url.and_then(|u| crate::router::normalize_input(&u)) else { return };
    let source = unsafe { sender_name(event) };
    crate::handle_link(&url, source);
}

/// Receive links in this process (agent, picker and settings windows alike,
/// because macOS may deliver a link to any running copy of the app).
pub fn install_handler() {
    unsafe {
        let cls = make_class(
            c"BPURLHandler",
            &[],
            &[(c"handleGetURL:withReplyEvent:", handle_get_url as *const c_void, c"v@:@@")],
        );
        let handler: *mut c_void = msg0(msg0::<*mut c_void>(cls, objc_sel(c"alloc")), objc_sel(c"init"));
        let manager: *mut c_void = msg0(objc_cls(c"NSAppleEventManager"), objc_sel(c"sharedAppleEventManager"));
        // The handler lives as long as the process; the manager does not retain it.
        let _: () = msg4(
            manager,
            objc_sel(c"setEventHandler:andSelector:forEventClass:andEventID:"),
            handler,
            objc_sel(c"handleGetURL:withReplyEvent:"),
            GURL,
            GURL,
        );
    }
}

pub fn run_agent() {
    unsafe {
        let app: *mut c_void = msg0(objc_cls(c"NSApplication"), objc_sel(c"sharedApplication"));
        // Accessory: no Dock icon, no focus stealing.
        let _: i8 = msg1(app, objc_sel(c"setActivationPolicy:"), 1isize);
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

        let _: () = msg0(app, objc_sel(c"run"));
    }
}

/// `--tray`: the link agent with a menu-bar icon. It stays (links skip the
/// start-up) until the setting is turned off.
pub fn run_tray() {
    unsafe {
        let app: *mut c_void = msg0(objc_cls(c"NSApplication"), objc_sel(c"sharedApplication"));
        let _: i8 = msg1(app, objc_sel(c"setActivationPolicy:"), 1isize);
        install_handler();
        crate::tray_macos::create();
        std::thread::spawn(|| loop {
            std::thread::sleep(crate::tray::POLL);
            if !crate::tray::wanted() {
                crate::tray::hand_over();
                std::process::exit(0);
            }
        });
        let _: () = msg0(app, objc_sel(c"run"));
    }
}

/// Floating level + activate, so the picker shows up on top with focus.
pub fn float_window(nswindow: *mut c_void) {
    if nswindow.is_null() {
        return;
    }
    unsafe {
        let _: () = msg1(nswindow, objc_sel(c"setLevel:"), 3isize);
        let app: *mut c_void = msg0(objc_cls(c"NSApplication"), objc_sel(c"sharedApplication"));
        let _: () = msg1(app, objc_sel(c"activateIgnoringOtherApps:"), 1i8);
    }
}
