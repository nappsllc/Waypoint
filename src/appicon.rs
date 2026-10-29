//! Pictures for the picker: each browser's own icon (from its exe on
//! Windows, its bundle on macOS, the icon theme on Linux) and a profile's
//! account picture (Chrome and Edge keep one in the profile folder).
//! Everything is optional: a missing picture falls back to the coloured
//! initial.

use crate::browsers::Target;
use std::path::Path;

/// Straight-alpha RGBA pixels.
#[derive(Clone)]
pub struct Img {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

impl Img {
    fn ok(self) -> Option<Img> {
        (self.w > 0 && self.h > 0 && self.rgba.len() == (self.w * self.h * 4) as usize).then_some(self)
    }
}

/// `img` scaled to `px` square (box filter on premultiplied colour).
pub fn resample(img: &Img, px: u32) -> Img {
    let (sw, sh) = (img.w as f32, img.h as f32);
    let mut out = vec![0u8; (px * px * 4) as usize];
    let (fx, fy) = (sw / px as f32, sh / px as f32);
    for y in 0..px {
        let (y0, y1) = ((y as f32 * fy) as u32, (((y + 1) as f32 * fy).ceil() as u32).clamp(1, img.h));
        for x in 0..px {
            let (x0, x1) = ((x as f32 * fx) as u32, (((x + 1) as f32 * fx).ceil() as u32).clamp(1, img.w));
            let mut acc = [0u32; 4];
            let mut n = 0u32;
            for sy in y0.min(y1 - 1)..y1 {
                for sx in x0.min(x1 - 1)..x1 {
                    let i = ((sy * img.w + sx) * 4) as usize;
                    let a = img.rgba[i + 3] as u32;
                    acc[0] += img.rgba[i] as u32 * a;
                    acc[1] += img.rgba[i + 1] as u32 * a;
                    acc[2] += img.rgba[i + 2] as u32 * a;
                    acc[3] += a;
                    n += 1;
                }
            }
            let o = ((y * px + x) * 4) as usize;
            if let Some(q) = std::num::NonZeroU32::new(acc[3]) {
                for c in 0..3 {
                    out[o + c] = (acc[c] / q).min(255) as u8;
                }
                out[o + 3] = (acc[3] / n.max(1)).min(255) as u8;
            }
        }
    }
    Img { w: px, h: px, rgba: out }
}

/// A PNG file as RGBA.
pub fn png(path: &Path) -> Option<Img> {
    let bytes = std::fs::read(path).ok()?;
    let img = crate::pngfile::decode(&bytes).ok()?;
    Img { w: img.w, h: img.h, rgba: img.rgba }.ok()
}

/// The browser's icon, about `px` physical pixels square.
pub fn browser(t: &Target, px: u32) -> Option<Img> {
    #[cfg(windows)]
    {
        win::exe_icon(&crate::browsers::icon_exe(&t.launch.exe), px)
    }
    #[cfg(target_os = "macos")]
    {
        let path = t.launch.app_bundle.as_deref().unwrap_or(&t.launch.exe);
        mac::file_icon(path, px)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::theme_icon(t, px)
    }
}

/// The icon of the app a link came from (`name` as `source_app` gave it).
pub fn app(name: &str, px: u32) -> Option<Img> {
    #[cfg(windows)]
    {
        let _ = name;
        win::exe_icon(&crate::platform::source_path()?, px)
    }
    #[cfg(target_os = "macos")]
    {
        let home = crate::dirs::home_dir().unwrap_or_default();
        let dirs = [std::path::PathBuf::from("/Applications"), "/System/Applications".into(), home.join("Applications")];
        let path = dirs.iter().map(|d| d.join(format!("{name}.app"))).find(|p| p.exists())?;
        mac::file_icon(&path, px)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut names = vec![name.to_string(), name.to_lowercase()];
        if let Some(stem) = crate::platform::source_path().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())) {
            names.push(stem);
        }
        linux::theme_named(&names, px)
    }
}

/// The icon of a running app (`path` as `running_apps` found it).
pub fn running(name: &str, path: &Path, px: u32) -> Option<Img> {
    #[cfg(windows)]
    {
        let _ = name;
        if path.as_os_str().is_empty() {
            return None;
        }
        win::exe_icon(path, px)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = name;
        if path.as_os_str().is_empty() {
            return None;
        }
        mac::file_icon(path, px)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut names = vec![name.to_string(), name.to_lowercase()];
        if let Some(stem) = path.file_name() {
            names.push(stem.to_string_lossy().into_owned());
        }
        linux::theme_named(&names, px)
    }
}

// ---------------------------------------------------------------- Windows

#[cfg(windows)]
mod win {
    use super::Img;
    use std::ffi::c_void;
    use std::path::Path;

    type H = *mut c_void;

    #[repr(C)]
    struct IconInfo {
        icon: i32,
        x: u32,
        y: u32,
        mask: H,
        color: H,
    }

    #[repr(C)]
    struct BitmapInfoHeader {
        size: u32,
        w: i32,
        h: i32,
        planes: u16,
        bits: u16,
        compression: u32,
        image_size: u32,
        xppm: i32,
        yppm: i32,
        used: u32,
        important: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn PrivateExtractIconsW(file: *const u16, index: i32, cx: i32, cy: i32, icons: *mut H, ids: *mut u32, n: u32, flags: u32) -> u32;
        fn GetIconInfo(icon: H, info: *mut IconInfo) -> i32;
        fn DestroyIcon(icon: H) -> i32;
        fn GetDC(hwnd: H) -> H;
        fn ReleaseDC(hwnd: H, dc: H) -> i32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn GetDIBits(dc: H, bmp: H, start: u32, lines: u32, bits: *mut c_void, info: *mut BitmapInfoHeader, usage: u32) -> i32;
        fn DeleteObject(obj: H) -> i32;
    }

    /// The exe's first icon at `px` (Windows scales the nearest size).
    pub fn exe_icon(exe: &Path, px: u32) -> Option<Img> {
        let wide: Vec<u16> = exe.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect();
        let px = px.clamp(16, 256);
        let mut icon: H = std::ptr::null_mut();
        let mut id = 0u32;
        // SAFETY: one icon handle out, destroyed below.
        let n = unsafe { PrivateExtractIconsW(wide.as_ptr(), 0, px as i32, px as i32, &mut icon, &mut id, 1, 0) };
        if n == 0 || n == u32::MAX || icon.is_null() {
            return None;
        }
        let img = unsafe { icon_pixels(icon, px) };
        unsafe { DestroyIcon(icon) };
        img
    }

    unsafe fn icon_pixels(icon: H, px: u32) -> Option<Img> {
        unsafe {
            let mut info = IconInfo { icon: 0, x: 0, y: 0, mask: std::ptr::null_mut(), color: std::ptr::null_mut() };
            if GetIconInfo(icon, &mut info) == 0 {
                return None;
            }
            let mut bgra = vec![0u8; (px * px * 4) as usize];
            let mut hdr = BitmapInfoHeader {
                size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                w: px as i32,
                h: -(px as i32),
                planes: 1,
                bits: 32,
                compression: 0,
                image_size: 0,
                xppm: 0,
                yppm: 0,
                used: 0,
                important: 0,
            };
            let dc = GetDC(std::ptr::null_mut());
            let got = !info.color.is_null() && GetDIBits(dc, info.color, 0, px, bgra.as_mut_ptr().cast(), &mut hdr, 0) != 0;
            ReleaseDC(std::ptr::null_mut(), dc);
            if !info.color.is_null() {
                DeleteObject(info.color);
            }
            if !info.mask.is_null() {
                DeleteObject(info.mask);
            }
            if !got {
                return None;
            }
            // Old icons carry no alpha: opaque then.
            let no_alpha = bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
            for p in bgra.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
                if no_alpha {
                    p[3] = 255;
                }
            }
            Img { w: px, h: px, rgba: bgra }.ok()
        }
    }
}

// ---------------------------------------------------------------- macOS

#[cfg(target_os = "macos")]
mod mac {
    use super::Img;
    use crate::wind::{msg0, msg1, msg3, ns_string, objc_cls, objc_sel};
    use std::ffi::c_void;
    use std::path::Path;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
        fn CGColorSpaceRelease(space: *mut c_void);
        fn CGBitmapContextCreate(data: *mut c_void, w: usize, h: usize, bpc: usize, bpr: usize, space: *const c_void, info: u32) -> *const c_void;
        fn CGContextDrawImage(ctx: *const c_void, r: Rect, img: *mut c_void);
        fn CGContextRelease(ctx: *const c_void);
    }

    /// Finder's icon for the bundle, drawn at `px`.
    pub fn file_icon(path: &Path, px: u32) -> Option<Img> {
        let px = px.clamp(16, 512);
        let pool = crate::macos_objc::Pool::new();
        let out = unsafe {
            let ws: *mut c_void = msg0(objc_cls(c"NSWorkspace"), objc_sel(c"sharedWorkspace"));
            let ns: *mut c_void = msg1(ws, objc_sel(c"iconForFile:"), ns_string(&path.to_string_lossy()));
            if ns.is_null() {
                return None;
            }
            let mut want = Rect { x: 0.0, y: 0.0, w: px as f64, h: px as f64 };
            let cg: *mut c_void = msg3(
                ns,
                objc_sel(c"CGImageForProposedRect:context:hints:"),
                &mut want as *mut Rect,
                std::ptr::null_mut::<c_void>(),
                std::ptr::null_mut::<c_void>(),
            );
            if cg.is_null() {
                return None;
            }
            let mut rgba = vec![0u8; (px * px * 4) as usize];
            let space = CGColorSpaceCreateDeviceRGB();
            // kCGImageAlphaPremultipliedLast, bytes in R G B A order.
            let ctx = CGBitmapContextCreate(rgba.as_mut_ptr().cast(), px as usize, px as usize, 8, px as usize * 4, space, 1);
            CGColorSpaceRelease(space);
            if ctx.is_null() {
                return None;
            }
            CGContextDrawImage(ctx, Rect { x: 0.0, y: 0.0, w: px as f64, h: px as f64 }, cg);
            CGContextRelease(ctx);
            for p in rgba.as_chunks_mut::<4>().0 {
                let a = p[3] as u32;
                if a > 0 && a < 255 {
                    for c in &mut p[..3] {
                        *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                    }
                }
            }
            Img { w: px, h: px, rgba }.ok()
        };
        drop(pool);
        out
    }
}

// ---------------------------------------------------------------- Linux

#[cfg(all(unix, not(target_os = "macos")))]
mod linux {
    use super::{png, Img, Target};
    use std::path::PathBuf;

    /// Icon-theme names to try for a target: its browser's usual names,
    /// then the executable's file name.
    fn names(t: &Target) -> Vec<String> {
        let kind = t.id.split(':').next().unwrap_or("");
        let known: &[&str] = match kind {
            "chrome" => &["google-chrome", "google-chrome-stable"],
            "edge" => &["microsoft-edge", "microsoft-edge-stable"],
            "brave" => &["brave-browser", "brave"],
            "vivaldi" => &["vivaldi", "vivaldi-stable"],
            "yandex" => &["yandex-browser", "yandex-browser-beta"],
            "chromium" => &["chromium", "chromium-browser"],
            "opera" => &["opera"],
            "firefox" => &["firefox"],
            "firefoxdev" => &["firefox-developer-edition"],
            "nightly" => &["firefox-nightly"],
            "floorp" => &["floorp", "one.ablaze.floorp"],
            "waterfox" => &["waterfox"],
            "zen" => &["zen-browser", "zen"],
            "librewolf" => &["librewolf"],
            "chrome-flatpak" => &["com.google.Chrome"],
            "edge-flatpak" => &["com.microsoft.Edge"],
            "brave-flatpak" => &["com.brave.Browser"],
            "chromium-flatpak" => &["org.chromium.Chromium"],
            "firefox-flatpak" => &["org.mozilla.firefox"],
            "zen-flatpak" => &["app.zen_browser.zen"],
            "librewolf-flatpak" => &["io.gitlab.librewolf-community"],
            _ => &[],
        };
        let mut v: Vec<String> = known.iter().map(|s| s.to_string()).collect();
        if let Some(stem) = t.launch.exe.file_name() {
            v.push(stem.to_string_lossy().into_owned());
        }
        v
    }

    fn data_dirs() -> Vec<PathBuf> {
        let mut v = Vec::new();
        if let Some(d) = crate::dirs::data_dir() {
            v.push(d.join("flatpak/exports/share"));
            v.push(d);
        }
        let sys = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        v.extend(sys.split(':').map(PathBuf::from));
        v.push("/var/lib/flatpak/exports/share".into());
        v
    }

    /// The smallest theme PNG at least `px` square, else the largest.
    pub fn theme_icon(t: &Target, px: u32) -> Option<Img> {
        theme_named(&names(t), px)
    }

    /// The first of `names` the icon theme has.
    pub fn theme_named(names: &[String], px: u32) -> Option<Img> {
        const SIZES: [u32; 7] = [32, 48, 64, 96, 128, 256, 512];
        let dirs = data_dirs();
        for name in names {
            let mut order: Vec<u32> = SIZES.iter().copied().filter(|s| *s >= px).collect();
            order.extend(SIZES.iter().rev().copied().filter(|s| *s < px));
            for s in order {
                for d in &dirs {
                    let p = d.join(format!("icons/hicolor/{s}x{s}/apps/{name}.png"));
                    if let Some(img) = png(&p) {
                        return Some(img);
                    }
                }
            }
            for d in &dirs {
                if let Some(img) = png(&d.join(format!("pixmaps/{name}.png"))) {
                    return Some(img);
                }
            }
        }
        None
    }
}
