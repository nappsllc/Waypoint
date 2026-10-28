//! Monitor geometry and the pointer position for placing windows (from
//! Rustshot's capture code; the capture itself is not needed here).

/// A rectangle in pixels: x, y, w, h.
pub type IRect = (i32, i32, u32, u32);

#[derive(Debug, Clone)]
pub struct MonInfo {
    /// Physical position in virtual-screen coordinates.
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub scale: f32,
    pub primary: bool,
}

impl MonInfo {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w as i32 && y >= self.y && y < self.y + self.h as i32
    }
}

pub mod pts {
    use super::IRect;

    /// The backing factor for displays of these pixels-per-point scales:
    /// the largest (finite, positive) one, at least 1.
    pub fn factor(scales: &[f64]) -> f64 {
        scales.iter().copied().filter(|s| s.is_finite() && *s > 0.0).fold(1.0, f64::max)
    }

    /// Pixels per point of a display mode `px_w` pixels wide that is
    /// `pt_w` points wide (1 when unknown).
    pub fn mode_scale(px_w: usize, pt_w: usize) -> f64 {
        if px_w > 0 && pt_w > 0 { px_w as f64 / pt_w as f64 } else { 1.0 }
    }

    fn k_of(k: f64) -> f64 {
        if k.is_finite() && k > 0.0 { k } else { 1.0 }
    }

    /// A coordinate in points → pixels.
    pub fn px(v: f64, k: f64) -> i32 {
        (v * k_of(k)).round() as i32
    }

    /// A coordinate in pixels → points.
    pub fn pt(v: i32, k: f64) -> f64 {
        f64::from(v) / k_of(k)
    }

    /// A rect in points (x, y, w, h) → pixels; the edges are rounded (so
    /// rects that touch in points touch in pixels).
    pub fn rect_px((x, y, w, h): (f64, f64, f64, f64), k: f64) -> IRect {
        let (x0, y0, x1, y1) = (px(x, k), px(y, k), px(x + w.max(0.0), k), px(y + h.max(0.0), k));
        (x0, y0, (x1 - x0).max(0) as u32, (y1 - y0).max(0) as u32)
    }

    /// A rect in pixels → points (exact).
    pub fn rect_pt(r: IRect, k: f64) -> (f64, f64, f64, f64) {
        (pt(r.0, k), pt(r.1, k), f64::from(r.2) / k_of(k), f64::from(r.3) / k_of(k))
    }

    /// A rect in pixels → whole points (edges rounded).
    pub fn rect_pt_i(r: IRect, k: f64) -> IRect {
        let k = k_of(k);
        let e = |v: i64| (v as f64 / k).round() as i32;
        let (x0, y0) = (e(i64::from(r.0)), e(i64::from(r.1)));
        let (x1, y1) = (e(i64::from(r.0) + i64::from(r.2)), e(i64::from(r.1) + i64::from(r.3)));
        (x0, y0, (x1 - x0).max(0) as u32, (y1 - y0).max(0) as u32)
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::MonInfo;
    use crate::anyhow::{anyhow, Result};
    use core::ffi::{c_char, c_int, c_uint, c_ulong, c_void};

    #[allow(clashing_extern_declarations)]
    #[link(name = "X11")]
    unsafe extern "C" {
        fn XOpenDisplay(name: *const c_char) -> *mut c_void;
        fn XCloseDisplay(dpy: *mut c_void) -> c_int;
        fn XDefaultScreen(dpy: *mut c_void) -> c_int;
        fn XRootWindow(dpy: *mut c_void, screen: c_int) -> c_ulong;
        fn XDisplayWidth(dpy: *mut c_void, screen: c_int) -> c_int;
        fn XDisplayHeight(dpy: *mut c_void, screen: c_int) -> c_int;
        fn XQueryPointer(
            dpy: *mut c_void,
            w: c_ulong,
            root_return: *mut c_ulong,
            child_return: *mut c_ulong,
            root_x: *mut c_int,
            root_y: *mut c_int,
            win_x: *mut c_int,
            win_y: *mut c_int,
            mask_return: *mut c_uint,
        ) -> c_int;
    }
    #[repr(C)]
    struct XRRMonitorInfo {
        name: c_ulong,
        primary: c_int,
        automatic: c_int,
        noutput: c_int,
        x: c_int,
        y: c_int,
        width: c_int,
        height: c_int,
        mwidth: c_int,
        mheight: c_int,
        outputs: *mut c_ulong,
    }

    #[link(name = "Xrandr")]
    unsafe extern "C" {
        fn XRRQueryExtension(dpy: *mut c_void, event_base: *mut c_int, error_base: *mut c_int) -> c_int;
        fn XRRGetMonitors(dpy: *mut c_void, window: c_ulong, get_active: c_int, n: *mut c_int) -> *mut XRRMonitorInfo;
        fn XRRFreeMonitors(monitors: *mut XRRMonitorInfo);
    }

    /// Map XRandR 1.5 monitor entries `(x, y, w, h, primary)` to `MonInfo`s,
    /// skipping entries without a positive size.
    fn monitors_from_xrr(entries: &[(i32, i32, i32, i32, bool)]) -> Vec<MonInfo> {
        entries
            .iter()
            .filter(|&&(_, _, w, h, _)| w > 0 && h > 0)
            .map(|&(x, y, w, h, primary)| MonInfo { x, y, w: w as u32, h: h as u32, scale: 1.0, primary })
            .collect()
    }

    /// One `MonInfo` per XRandR 1.5 monitor (root-relative, physical pixels,
    /// scale 1.0); falls back to a single `MonInfo` covering the root window
    /// when XRandR is unavailable or reports nothing.
    pub fn monitors() -> Result<Vec<MonInfo>> {
        crate::wind::init_x11();
        unsafe {
            let dpy = XOpenDisplay(core::ptr::null());
            if dpy.is_null() {
                return Err(anyhow!("cannot open X display"));
            }
            let screen = XDefaultScreen(dpy);
            let root = XRootWindow(dpy, screen);
            let mut mons = Vec::new();
            let (mut eb, mut er) = (0, 0);
            if XRRQueryExtension(dpy, &mut eb, &mut er) != 0 {
                let mut n: c_int = 0;
                let p = XRRGetMonitors(dpy, root, 1, &mut n);
                if !p.is_null() {
                    let entries: Vec<_> = core::slice::from_raw_parts(p, n.max(0) as usize)
                        .iter()
                        .map(|m| (m.x, m.y, m.width, m.height, m.primary != 0))
                        .collect();
                    mons = monitors_from_xrr(&entries);
                    XRRFreeMonitors(p);
                }
            }
            let w = XDisplayWidth(dpy, screen);
            let h = XDisplayHeight(dpy, screen);
            XCloseDisplay(dpy);
            if !mons.is_empty() {
                return Ok(mons);
            }
            if w <= 0 || h <= 0 {
                return Err(anyhow!("no monitors found"));
            }
            Ok(vec![MonInfo {
                x: 0,
                y: 0,
                w: w as u32,
                h: h as u32,
                scale: 1.0,
                primary: true,
            }])
        }
    }

    pub fn cursor_pos() -> (i32, i32) {
        crate::wind::init_x11();
        unsafe {
            let dpy = XOpenDisplay(core::ptr::null());
            if dpy.is_null() {
                return (0, 0);
            }
            let root = XRootWindow(dpy, XDefaultScreen(dpy));
            let (mut rw, mut cw) = (0 as c_ulong, 0 as c_ulong);
            let (mut rx, mut ry, mut wx, mut wy) = (0 as c_int, 0 as c_int, 0 as c_int, 0 as c_int);
            let mut mask = 0 as c_uint;
            let _ = XQueryPointer(
                dpy,
                root,
                &mut rw,
                &mut cw,
                &mut rx,
                &mut ry,
                &mut wx,
                &mut wy,
                &mut mask,
            );
            XCloseDisplay(dpy);
            (rx, ry)
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{pts, IRect, MonInfo};
    use crate::anyhow::{anyhow, Result};
    use core::ffi::c_void;

    /// Quartz point (window/server coordinates, y down).
    #[repr(C)]
    #[derive(Clone, Copy, Default, Debug)]
    pub struct CGPoint {
        pub x: f64,
        pub y: f64,
    }

    /// Quartz size (points).
    #[repr(C)]
    #[derive(Clone, Copy, Default, Debug)]
    pub struct CGSize {
        pub width: f64,
        pub height: f64,
    }

    /// Quartz rectangle in points (origin + size).
    #[repr(C)]
    #[derive(Clone, Copy, Default, Debug)]
    pub struct CGRect {
        pub origin: CGPoint,
        pub size: CGSize,
    }

    // --- FFI ------------------------------------------------------------------

    // `cargo check` compiles this per cross-target without linking; the symbols
    // resolve on a real mac against the named system frameworks.
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGGetActiveDisplayList(max: u32, ids: *mut u32, count: *mut u32) -> i32;
        fn CGDisplayBounds(id: u32) -> CGRect;
        fn CGMainDisplayID() -> u32;
        fn CGDisplayCopyDisplayMode(id: u32) -> *mut c_void;
        fn CGDisplayModeGetPixelWidth(mode: *mut c_void) -> usize;
        fn CGDisplayModeGetWidth(mode: *mut c_void) -> usize;
        fn CGDisplayModeRelease(mode: *mut c_void);
        // Deprecated in macOS 14 (ScreenCaptureKit replaces it) but still the
        // only FFI-only desktop snapshot API; never compiled, never warned here.
        fn CGWindowListCreateImage(
            rect: CGRect,
            list_option: u32,
            window_id: u32,
            image_option: u32,
        ) -> *mut c_void;
        fn CGImageGetWidth(image: *mut c_void) -> usize;
        fn CGImageGetHeight(image: *mut c_void) -> usize;
        fn CGImageGetBitsPerPixel(image: *mut c_void) -> usize;
        fn CGImageGetBytesPerRow(image: *mut c_void) -> usize;
        fn CGImageGetBitmapInfo(image: *mut c_void) -> u32;
        fn CGImageGetDataProvider(image: *mut c_void) -> *mut c_void;
        fn CGImageRelease(image: *mut c_void);
        fn CGDataProviderCopyData(provider: *mut c_void) -> *mut c_void;
        fn CGEventCreate(source: *mut c_void) -> *mut c_void;
        fn CGEventGetLocation(event: *mut c_void) -> CGPoint;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const c_void);
        fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
        fn CFDataGetLength(data: *const c_void) -> i64;
    }

    /// Pixels per point of display `id` (`CGDisplayModeGetPixelWidth /
    /// GetWidth`: 2 on Retina, also in scaled modes; 1 when unknown).
    /// `CGDisplayPixelsWide` would not do: it reports points in HiDPI modes.
    pub fn display_scale(id: u32) -> f64 {
        unsafe {
            let m = CGDisplayCopyDisplayMode(id);
            if m.is_null() {
                return 1.0;
            }
            let s = pts::mode_scale(CGDisplayModeGetPixelWidth(m), CGDisplayModeGetWidth(m));
            CGDisplayModeRelease(m);
            s
        }
    }

    /// The active displays and their bounds (points).
    fn displays() -> Vec<(u32, CGRect)> {
        unsafe {
            let mut ids = [0u32; 32];
            let mut count = 0u32;
            if CGGetActiveDisplayList(32, ids.as_mut_ptr(), &mut count) != 0 {
                return Vec::new();
            }
            ids[..(count as usize).min(32)].iter().map(|&id| (id, CGDisplayBounds(id))).collect()
        }
    }

    /// Pixels per point of the shared code's coordinates: the largest scale
    /// of the active displays (see [`super::pts`]).
    pub fn backing() -> f64 {
        let scales: Vec<f64> = displays().iter().map(|d| display_scale(d.0)).collect();
        pts::factor(&scales)
    }

    /// A rect of the shared code (pixels) in global points.
    pub fn to_points(r: IRect) -> (f64, f64, f64, f64) {
        pts::rect_pt(r, backing())
    }

    /// [`to_points`] in whole points.
    pub fn to_points_i(r: IRect) -> IRect {
        pts::rect_pt_i(r, backing())
    }

    /// A rect in global points as the shared code's pixels.
    pub fn from_points(r: (f64, f64, f64, f64)) -> IRect {
        pts::rect_px(r, backing())
    }

    /// Active displays via `CGGetActiveDisplayList`, in pixels (points ×
    /// [`backing`]; every monitor's `scale` is that factor, the density its
    /// shot is drawn at), sorted by (x, y) so `screenN` numbering in the CLI
    /// stays stable across calls.
    pub fn monitors() -> Result<Vec<MonInfo>> {
        let ds = displays();
        if ds.is_empty() {
            return Err(anyhow!("no monitors found"));
        }
        let k = pts::factor(&ds.iter().map(|d| display_scale(d.0)).collect::<Vec<_>>());
        let primary = unsafe { CGMainDisplayID() };
        let mut out: Vec<MonInfo> = ds
            .iter()
            .map(|&(id, b)| {
                let (x, y, w, h) = pts::rect_px((b.origin.x, b.origin.y, b.size.width, b.size.height), k);
                MonInfo { x, y, w, h, scale: k as f32, primary: id == primary }
            })
            .collect();
        crate::sort::by_key(&mut out, |m| (m.x, m.y));
        Ok(out)
    }

    /// Global cursor position in pixels (`CGEventCreate` never fails in
    /// practice; fall back to the main display origin if it somehow does).
    pub fn cursor_pos() -> (i32, i32) {
        unsafe {
            let ev = CGEventCreate(core::ptr::null_mut());
            if ev.is_null() {
                return (0, 0);
            }
            let p = CGEventGetLocation(ev);
            CFRelease(ev);
            let k = backing();
            (pts::px(p.x, k), pts::px(p.y, k))
        }
    }

    /// Height of the main display in points — the flip factor Cocoa needs to
    /// map Quartz top-down rects to `NSWindow` bottom-up frames (used by
    /// `wind_macos`, which would otherwise have to re-declare CGDisplayBounds).
    pub fn main_display_height() -> f64 {
        unsafe {
            let b = CGDisplayBounds(CGMainDisplayID());
            b.size.height
        }
    }
}

#[cfg(not(windows))]
pub use imp::*;
