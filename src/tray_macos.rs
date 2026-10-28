//! The macOS menu-bar icon of `waypoint --tray` (from Rustshot's tray): an
//! `NSStatusItem` with the app icon and an `NSMenu` rebuilt each time it
//! opens. Main thread only.

use crate::macos_objc::{self as oc, Id};
use crate::tray::{self, MenuItem};
use crate::wind::{msg0, msg1, msg2, msg3, ns_string, objc_cls, objc_sel};
use core::ffi::c_void;
use std::cell::RefCell;

struct State {
    _item: Id,
    menu: Id,
    target: Id,
    /// The menu's items now (an `NSMenuItem`'s tag indexes them).
    items: Vec<MenuItem>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// The icon's size in points (drawn at 2x for Retina).
const PT: f64 = 18.0;

#[repr(C)]
#[derive(Clone, Copy)]
struct NSSize {
    w: f64,
    h: f64,
}

/// Put the icon in the menu bar (call on the main thread).
pub fn create() {
    let st = unsafe { make() };
    if st.is_none() {
        eprintln!("waypoint: no menu bar icon");
    }
    STATE.with(|s| *s.borrow_mut() = st);
}

unsafe fn make() -> Option<State> {
    unsafe {
        let bar: *mut c_void = msg0(objc_cls(c"NSStatusBar"), objc_sel(c"systemStatusBar"));
        if bar.is_null() {
            return None;
        }
        // NSVariableStatusItemLength.
        let item = Id::retain(msg1(bar, objc_sel(c"statusItemWithLength:"), -1.0f64))?;
        let menu = oc::new_obj(objc_cls(c"NSMenu"))?;
        let _: () = msg1(menu.ptr(), objc_sel(c"setAutoenablesItems:"), 0i8);
        let cls = oc::make_class(
            c"WaypointTrayTarget",
            &[c"NSMenuDelegate"],
            &[(c"act:", act as *const c_void, c"v@:@"), (c"menuNeedsUpdate:", needs_update as *const c_void, c"v@:@")],
        );
        let target = oc::new_obj(cls)?;
        let _: () = msg1(menu.ptr(), objc_sel(c"setDelegate:"), target.ptr());
        let _: () = msg1(item.ptr(), objc_sel(c"setMenu:"), menu.ptr());
        let button: *mut c_void = msg0(item.ptr(), objc_sel(c"button"));
        if !button.is_null() {
            set_image(button);
            let _: () = msg1(button, objc_sel(c"setToolTip:"), ns_string(&tray::tip_text()));
        }
        Some(State { _item: item, menu, target, items: Vec::new() })
    }
}

unsafe fn set_image(button: *mut c_void) {
    unsafe {
        let n = (PT * 2.0) as u32;
        let rgba = tray::tray_icon_rgba(n, false);
        let Ok(png) = crate::pngfile::encode(n, n, crate::pngfile::Color::Rgba, &rgba) else { return };
        let data: *mut c_void = msg0::<*mut c_void>(objc_cls(c"NSData"), objc_sel(c"alloc"));
        let data: *mut c_void = msg2(data, objc_sel(c"initWithBytes:length:"), png.as_ptr(), png.len());
        let Some(data) = Id::owned(data) else { return };
        let img: *mut c_void = msg0(objc_cls(c"NSImage"), objc_sel(c"alloc"));
        let Some(img) = Id::owned(msg1(img, objc_sel(c"initWithData:"), data.ptr())) else { return };
        let _: () = msg1(img.ptr(), objc_sel(c"setSize:"), NSSize { w: PT, h: PT });
        let _: () = msg1(button, objc_sel(c"setImage:"), img.ptr());
    }
}

/// Fill the menu from the model (it is about to open).
unsafe fn rebuild(st: &mut State) {
    unsafe {
        let menu = st.menu.ptr();
        let _: () = msg0(menu, objc_sel(c"removeAllItems"));
        st.items = tray::current_menu();
        for (i, it) in st.items.iter().enumerate() {
            if *it == MenuItem::Separator {
                let sep: *mut c_void = msg0(objc_cls(c"NSMenuItem"), objc_sel(c"separatorItem"));
                let _: () = msg1(menu, objc_sel(c"addItem:"), sep);
                continue;
            }
            let mi: *mut c_void = msg0(objc_cls(c"NSMenuItem"), objc_sel(c"alloc"));
            let mi: *mut c_void =
                msg3(mi, objc_sel(c"initWithTitle:action:keyEquivalent:"), ns_string(it.label()), objc_sel(c"act:"), ns_string(""));
            let Some(mi) = Id::owned(mi) else { continue };
            let _: () = msg1(mi.ptr(), objc_sel(c"setTarget:"), st.target.ptr());
            let _: () = msg1(mi.ptr(), objc_sel(c"setTag:"), i as isize);
            let _: () = msg1(mi.ptr(), objc_sel(c"setEnabled:"), i8::from(!it.grayed()));
            let _: () = msg1(menu, objc_sel(c"addItem:"), mi.ptr());
        }
    }
}

unsafe extern "C" fn needs_update(_this: *mut c_void, _cmd: usize, _menu: *mut c_void) {
    STATE.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            unsafe { rebuild(st) }
        }
    });
}

unsafe extern "C" fn act(_this: *mut c_void, _cmd: usize, sender: *mut c_void) {
    if sender.is_null() {
        return;
    }
    let tag: isize = unsafe { msg0(sender, objc_sel(c"tag")) };
    let item = STATE.with(|s| s.borrow().as_ref().and_then(|st| st.items.get(tag as usize).copied()));
    let Some(item) = item else { return };
    tray::activate(item);
    if item == MenuItem::Quit {
        std::process::exit(0);
    }
}
