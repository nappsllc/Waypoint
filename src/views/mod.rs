//! Waypoint's windows: the profile picker and Settings, painted
//! with the kit's controls in the Settings board's tokens.

mod picker;
mod settings;
#[cfg(test)]
mod sim;
#[cfg(all(test, windows))]
mod store_shots;
mod welcome;

pub use picker::run as run_picker;

use crate::appicon::Img;
use std::collections::HashMap;

use crate::browsers::Target;
use crate::i18n::Key;
use crate::objects::FRect;
use crate::pixbuf::PixBuf;
use crate::theme::Theme;
use crate::ui::compact::Tok;
use crate::ui::{FocusState, Input, Out, Ui};
use crate::uifb::C4;
use crate::wind::{self, Controls, Cursor, Driver, Ev, Hwnd, WindowSpec};

/// What a window draws and does; [`Host`] runs it.
pub trait Page {
    fn theme(&self) -> Theme;
    /// One frame over the whole window (`size`: logical px).
    fn paint(&mut self, ui: &mut Ui, size: (f32, f32));
    /// The frame's unconsumed Esc / Enter.
    fn after(&mut self, out: Out);
    /// The window should close.
    fn done(&self) -> bool;
    /// Idle tick; true when the page changed and wants a frame.
    fn tick(&mut self) -> bool {
        false
    }
    /// The size (logical px) the window must have for now, as for a sheet
    /// taller than it: it grows to that and goes back once this is `None`.
    fn needs(&self) -> Option<(u32, u32)> {
        None
    }
    /// The user finished dragging the window to `size` (logical px): the
    /// size to settle on instead, if any.
    fn snap(&mut self, _size: (f32, f32)) -> Option<(u32, u32)> {
        None
    }
}

/// The window driver around a [`Page`] (Rustshot's launcher window).
struct Host<'p, P: Page> {
    page: &'p mut P,
    hwnd: Hwnd,
    size: (u32, u32),
    front: bool,
    input: Input,
    focus: FocusState,
    canvas: PixBuf,
    out: PixBuf,
    closing: bool,
    sized_for: f32,
    resizable: bool,
    /// The size before the page's [`Page::needs`] grew the window, and the
    /// size last asked for.
    grown: Option<(u32, u32)>,
    asked: Option<(u32, u32)>,
}

impl<P: Page> Host<'_, P> {
    fn render(&mut self) {
        for _ in 0..4 {
            if self.closing || self.canvas.width() == 0 {
                return;
            }
            let k = wind::follow_scale(self.hwnd, &mut self.sized_for, self.size.0, self.size.1);
            let th = self.page.theme();
            let (w, h) = self.canvas.dimensions();
            let area = FRect { x: 0.0, y: 0.0, w: w as f32 / k, h: h as f32 / k };
            let mut clip = crate::ui::SystemClipboard;
            let fb = crate::uifb::Fb::new(self.canvas.as_raw_mut(), w as usize);
            let mut ui = Ui::new(fb, &th, &self.input, &mut self.focus, &mut clip, k, area);
            self.page.paint(&mut ui, (area.w, area.h));
            let out = ui.finish();
            crate::trace::once("first frame drawn");
            // A click or key may have changed what the page shows: one more pass.
            let acted = self.input.released.is_some() || !self.input.keys.is_empty();
            self.input.end_frame();
            self.page.after(out);
            if self.page.done() {
                self.closing = true;
                return;
            }
            if !out.redraw && !acted {
                return;
            }
        }
    }

    fn settle(&mut self) {
        if self.closing {
            wind::close(self.hwnd);
            return;
        }
        if self.canvas.width() == 0 {
            return;
        }
        let k = wind::scale(self.hwnd);
        let now = ((self.canvas.width() as f32 / k).round() as u32, (self.canvas.height() as f32 / k).round() as u32);
        let want = match (self.page.needs(), self.grown) {
            (Some((w, h)), _) if now.0 < w || now.1 < h => {
                self.grown.get_or_insert(now);
                Some((now.0.max(w), now.1.max(h)))
            }
            (None, Some(before)) => {
                self.grown = None;
                Some(before)
            }
            _ => None,
        };
        if let Some(size) = want
            && self.asked != Some(size)
        {
            self.asked = Some(size);
            wind::resize(self.hwnd, size.0, size.1);
        }
    }
}

impl<P: Page> Driver for Host<'_, P> {
    fn on_create(&mut self, hwnd: Hwnd) {
        crate::trace::mark("window created");
        self.hwnd = hwnd;
        if self.front {
            #[cfg(windows)]
            crate::platform::bring_to_front(hwnd.0);
            #[cfg(target_os = "macos")]
            crate::platform::bring_to_front(hwnd.0 as *mut std::ffi::c_void);
            #[cfg(target_os = "linux")]
            crate::platform::bring_to_front(hwnd.0);
        } else {
            // Opened by another Waypoint (the picker's or the tray's
            // Settings), which let it take the focus: take it, without
            // staying on top as the picker does.
            #[cfg(windows)]
            wind::raise(hwnd);
        }
    }

    fn on_event(&mut self, ev: Ev) -> bool {
        // Right to left the layout stays left to right and the frame is
        // flipped: the pointer is flipped to match.
        let ev = crate::ui::rtl_ev(ev, self.canvas.width());
        match ev {
            Ev::Resize(w, h) => {
                self.canvas = PixBuf::new(w.max(1), h.max(1));
                // A dragged size is the size to keep across a DPI change.
                if self.resizable && self.sized_for > 0.0 && (wind::scale(self.hwnd) - self.sized_for).abs() < 1e-3 {
                    let k = self.sized_for;
                    self.size = (((w as f32) / k).round() as u32, ((h as f32) / k).round() as u32);
                }
                self.render();
            }
            Ev::Close => self.closing = true,
            Ev::ResizeEnd => {
                let k = wind::scale(self.hwnd);
                let now = (self.canvas.width() as f32 / k, self.canvas.height() as f32 / k);
                if let Some((w, h)) = self.page.snap(now)
                    && ((w as f32 - now.0).abs() >= 1.0 || (h as f32 - now.1).abs() >= 1.0)
                {
                    wind::resize_after_drag(self.hwnd, w, h);
                }
            }
            Ev::Timer => {
                wind::follow_scale(self.hwnd, &mut self.sized_for, self.size.0, self.size.1);
                let again = self.page.tick();
                if again {
                    self.render();
                }
                self.settle();
                return again && !self.closing;
            }
            Ev::Move { .. } => {
                self.input.feed(&ev);
                self.render();
                if !self.closing {
                    wind::invalidate(self.hwnd);
                }
            }
            _ => {
                self.input.feed(&ev);
                self.render();
            }
        }
        self.settle();
        !self.closing
    }

    fn frame(&mut self) -> Option<&mut PixBuf> {
        if self.canvas.width() == 0 || self.closing {
            return None;
        }
        if self.out.dimensions() != self.canvas.dimensions() {
            self.out = PixBuf::new(self.canvas.width(), self.canvas.height());
        }
        self.out.as_raw_mut().copy_from_slice(self.canvas.as_raw());
        crate::trace::once("first frame shown");
        Some(&mut self.out)
    }

    fn cursor(&self) -> Cursor {
        Cursor::Arrow
    }

    fn frame_colors(&self) -> Option<wind::FrameColors> {
        Some(crate::ui::paint::WTok::of(&self.page.theme()).frame())
    }
}

/// Run `page` in a `w`×`h` (logical px) window until it closes; `front`
/// keeps it above other windows (the picker); `min` makes it resizable
/// down to that size.
fn run_page(page: &mut impl Page, title: &str, w: u32, h: u32, front: bool, min: Option<(u32, u32)>) {
    let mut host = Host {
        page,
        hwnd: Hwnd::default(),
        size: (w, h),
        front,
        input: Input::default(),
        focus: FocusState::default(),
        canvas: PixBuf::default(),
        out: PixBuf::default(),
        closing: false,
        sized_for: 0.0,
        resizable: min.is_some(),
        grown: None,
        asked: None,
    };
    let spec = WindowSpec { title: title.into(), w, h, resizable: min.is_some(), min: min.unwrap_or((w, h)), controls: Controls::Close };
    if let Err(e) = wind::run_window(spec, &mut host) {
        eprintln!("waypoint: {e:#}");
    }
}

// --- Drawing helpers shared by the windows ----------------------------------

/// A fixed-width button's width: `min`, or wider when `label` (in this
/// language) needs it.
fn button_w(ui: &Ui, label: &str, min: f32) -> f32 {
    ui.cbutton_width(label, false).max(min)
}

/// A dropdown's width: `min`, or wide enough for its longest item.
fn dropdown_w(ui: &Ui, items: &[&str], min: f32) -> f32 {
    (items.iter().map(|s| ui.text_w(12.0, s)).fold(0.0, f32::max) + 50.0).ceil().max(min)
}

/// Logical → physical px (rounded).
fn phys(ui: &Ui, r: FRect) -> FRect {
    let k = ui.k;
    FRect { x: (r.x * k).round(), y: (r.y * k).round(), w: (r.w * k).round(), h: (r.h * k).round() }
}

fn fill_rect(ui: &mut Ui, r: FRect, c: C4) {
    let p = phys(ui, r);
    #[cfg(test)]
    crate::ui::preview::note_cover(Some(p));
    ui.fb.fill_rect(p.x as i32, p.y as i32, p.w as i32, p.h as i32, c);
}

fn fill_rounded(ui: &mut Ui, r: FRect, radius: f32, c: C4) {
    let p = phys(ui, r);
    #[cfg(test)]
    crate::ui::preview::note_cover(Some(p));
    let rad = ui.px(radius);
    ui.fb.fill_rounded(p.x as i32, p.y as i32, p.w as i32, p.h as i32, rad, c);
}

/// Where a scroll mark's thumb goes, its left edge at `x`: `view` shows
/// `content` px of content from `offset` down. None when it all fits.
fn scroll_thumb(view: FRect, content: f32, offset: f32, x: f32) -> Option<FRect> {
    let max = content - view.h;
    if max <= 0.0 {
        return None;
    }
    let h = view.h * view.h / content;
    let y = view.y + (view.h - h) * offset.clamp(0.0, max) / max;
    Some(FRect { x, y, w: 3.0, h })
}

/// A scroll mark (shows where the view is; not draggable).
fn scroll_mark(ui: &mut Ui, tok: &Tok, view: FRect, content: f32, offset: f32, x: f32) {
    if let Some(r) = scroll_thumb(view, content, offset, x) {
        fill_rounded(ui, r, 1.5, tok.bd);
    }
}

/// A 1 px line (logical; at least one physical pixel thick).
fn line(ui: &mut Ui, x: f32, y: f32, w: f32, h: f32, c: C4) {
    let k = ui.k;
    let lw = k.round().max(1.0) as i32;
    let (px, py) = ((x * k).round() as i32, (y * k).round() as i32);
    let (pw, ph) = if h <= 1.0 { ((w * k).round() as i32, lw) } else { (lw, (h * k).round() as i32) };
    ui.fb.fill_rect(px, py, pw, ph, c);
}

/// The hairline between Windows' title bar and a window's content, which
/// are otherwise the same colour (macOS and Linux title bars draw their own).
fn title_seam(ui: &mut Ui, w: f32, c: C4) {
    if cfg!(windows) {
        line(ui, 0.0, 0.0, w, 1.0, c);
    }
}

/// Text centred on `(cx, cy)` (logical px).
fn text_centered(ui: &mut Ui, size: f32, s: &str, cx: f32, cy: f32, c: C4, bold: bool) {
    let w = ui.text_w(size, s);
    let (x, y) = (ui.px(cx - w / 2.0), ui.px(cy));
    ui.text_at(size, s, x, y, c, bold);
}

/// A target's colour.
fn color_of(t: &Target) -> C4 {
    crate::theme::parse_hex(&t.color).map_or(C4::rgb(0x6b, 0x72, 0x80), |(r, g, b)| C4::rgb(r, g, b))
}

/// The round avatar of a target: its colour and initial, `d` logical px
/// across, centred on `(cx, cy)`.
fn avatar(ui: &mut Ui, t: &Target, cx: f32, cy: f32, d: f32) {
    let c = color_of(t);
    let (pcx, pcy, pr) = (ui.px(cx), ui.px(cy), ui.px(d / 2.0));
    ui.fb.fill_circle(pcx, pcy, pr, c);
    let name = t.profile.as_deref().unwrap_or(&t.browser);
    let initial: String = name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_default();
    // Dark text on a light colour.
    let lum = 0.299 * c.r as f32 + 0.587 * c.g as f32 + 0.114 * c.b as f32;
    let fg = if lum > 170.0 { C4::rgb(20, 22, 28) } else { C4::rgb(255, 255, 255) };
    text_centered(ui, d * 0.45, &initial, cx, cy, fg, true);
}

/// Whether the pointer is over `r` (logical px) and pointer input lands there.
fn hovered(ui: &Ui, r: FRect) -> bool {
    let p = phys(ui, r);
    let m = ui.input.mouse;
    let inside = crate::ui::contains(p, m);
    let clip_ok = ui.input_clip.is_none_or(|c| crate::ui::contains(c, m));
    ui.enabled && inside && clip_ok
}

/// Whether `r` (logical px) was clicked this frame (pressed there).
fn pressed(ui: &Ui, r: FRect) -> bool {
    let Some(p) = ui.input.pressed else {
        return false;
    };
    let clip_ok = ui.input_clip.is_none_or(|c| crate::ui::contains(c, p));
    ui.enabled && clip_ok && crate::ui::contains(phys(ui, r), p)
}

/// The board's compact look for a frame.
fn compact(ui: &mut Ui) -> Tok {
    let th = *ui.theme;
    let tok = Tok::of(&th);
    ui.text_px = 12.0 * crate::ui::compact::CSS;
    ui.radius = 7.0;
    ui.ctl_h = 28.0;
    ui.field_fill = Some(if th.dark { tok.sf2 } else { C4::rgb(255, 255, 255) });
    tok
}

// --- Pictures: browser icons and profile photos ------------------------------

/// Browser icons and account pictures, loaded on first use at the size
/// drawn (physical px) and kept for the window's life.
#[derive(Default)]
struct Pics {
    cache: HashMap<String, Option<Img>>,
    /// Until then, icons and pictures not loaded yet are left for later
    /// (the window shows first; on a cold disk reading them takes long).
    until: Option<std::time::Instant>,
    /// Some were left for later.
    pub(super) waiting: bool,
}

impl Pics {
    /// Load what is left from now on, and draw again if any was.
    fn load_the_rest(&mut self) -> bool {
        self.until = None;
        std::mem::take(&mut self.waiting)
    }

    /// Whether loading `key` now is left for later.
    fn later(&mut self, key: &str) -> bool {
        let late = !self.cache.contains_key(key) && self.until.is_some_and(|t| std::time::Instant::now() >= t);
        self.waiting |= late;
        late
    }

    fn browser(&mut self, t: &Target, px: u32) -> Option<&Img> {
        // One icon per program (every Chrome profile shares Chrome's).
        let key = format!("b{px}:{}", t.launch.app_bundle.as_deref().unwrap_or(&t.launch.exe).display());
        if self.later(&key) {
            return None;
        }
        self.cache
            .entry(key)
            .or_insert_with(|| crate::trace::time(|| format!("icon of {}", t.browser), || crate::appicon::browser(t, px * 2).map(|i| crate::appicon::resample(&i, px))))
            .as_ref()
    }

    /// The icon of the app the link came from.
    fn app(&mut self, name: &str, px: u32) -> Option<&Img> {
        let key = format!("a{px}:{name}");
        self.cache.entry(key).or_insert_with(|| crate::appicon::app(name, px * 2).map(|i| crate::appicon::resample(&i, px))).as_ref()
    }

    /// A running app's icon (the app chooser), by its program.
    fn running(&mut self, app: &crate::platform::RunningApp, px: u32) -> Option<&Img> {
        let key = format!("r{px}:{}:{}", app.name, app.path.display());
        self.cache
            .entry(key)
            .or_insert_with(|| crate::appicon::running(&app.name, &app.path, px * 2).map(|i| crate::appicon::resample(&i, px)))
            .as_ref()
    }

    /// A rule's site icon, once it is here (looked for again after each
    /// finished fetch).
    fn site(&mut self, host: &str, px: u32) -> Option<&Img> {
        let n = crate::favicon::FETCHED.load(std::sync::atomic::Ordering::SeqCst);
        let key = format!("s{px}:{n}:{host}");
        self.cache.entry(key).or_insert_with(|| crate::favicon::icon(host).map(|i| crate::appicon::resample(&i, px))).as_ref()
    }

    /// Waypoint's own icon.
    fn logo(&mut self, px: u32) -> Option<&Img> {
        let key = format!("logo{px}");
        self.cache
            .entry(key)
            .or_insert_with(|| {
                let png = crate::pngfile::decode(include_bytes!("../../assets/icon-256.png")).ok()?;
                Some(crate::appicon::resample(&crate::appicon::Img { w: png.w, h: png.h, rgba: png.rgba }, px))
            })
            .as_ref()
    }

    fn picture(&mut self, t: &Target, px: u32) -> Option<&Img> {
        let path = t.picture.as_ref()?;
        let key = format!("p{px}:{}", path.display());
        if self.later(&key) {
            return None;
        }
        self.cache
            .entry(key)
            .or_insert_with(|| crate::trace::time(|| format!("picture of {}", display_name(t)), || crate::appicon::png(path).map(|i| crate::appicon::resample(&i, px))))
            .as_ref()
    }
}


/// Draw `img` with its top-left at physical (x, y); `round` clips it to
/// the inscribed circle (anti-aliased).
fn blit(ui: &mut Ui, img: &Img, x: f32, y: f32, round: bool) {
    let (x0, y0) = (x.round() as i32, y.round() as i32);
    let r = img.w as f32 / 2.0;
    for py in 0..img.h {
        for px in 0..img.w {
            let i = ((py * img.w + px) * 4) as usize;
            let mut a = img.rgba[i + 3] as f32;
            if round {
                let (dx, dy) = (px as f32 + 0.5 - r, py as f32 + 0.5 - r);
                let cov = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
                a *= cov;
            }
            if a < 1.0 {
                continue;
            }
            let c = C4::new(img.rgba[i], img.rgba[i + 1], img.rgba[i + 2], a as u8);
            ui.fb.blend_px(x0 + px as i32, y0 + py as i32, c);
        }
    }
}

/// The browser's own icon, `size` logical px square at (x, y); a rounded
/// tile with its initial when the icon cannot be read.
fn browser_icon(ui: &mut Ui, pics: &mut Pics, t: &Target, x: f32, y: f32, size: f32) {
    let px = ui.px(size).round().max(8.0) as u32;
    let (ox, oy) = (ui.px(x), ui.px(y));
    if let Some(img) = pics.browser(t, px) {
        blit(ui, img, ox, oy, false);
        return;
    }
    // Not loaded yet: nothing rather than the stand-in for a moment.
    if pics.waiting {
        return;
    }
    let r = FRect { x, y, w: size, h: size };
    fill_rounded(ui, r, size * 0.22, C4::rgb(0x5b, 0x7c, 0xfa));
    let s = size * 0.62;
    let (ix, iy) = (ui.px(x + (size - s) / 2.0), ui.px(y + (size - s) / 2.0));
    let ps = ui.px(s);
    crate::icon_path::draw_icon(&mut ui.fb, "globe", ix, iy, ps, C4::rgb(255, 255, 255));
}

/// A profile's picture, else its coloured initial: `d` logical px across,
/// centred on (cx, cy).
fn profile_badge(ui: &mut Ui, pics: &mut Pics, t: &Target, cx: f32, cy: f32, d: f32) {
    let px = ui.px(d).round().max(8.0) as u32;
    let (x, y) = (ui.px(cx) - px as f32 / 2.0, ui.px(cy) - px as f32 / 2.0);
    if let Some(img) = pics.picture(t, px) {
        blit(ui, img, x, y, true);
    } else {
        avatar(ui, t, cx, cy, d);
    }
}

/// The name a target goes by: the profile, else the browser.
fn display_name(t: &Target) -> &str {
    t.profile.as_deref().unwrap_or(&t.browser)
}

/// The email to show under a profile's name, unless the name already is it.
fn shown_email(t: &Target) -> Option<&str> {
    t.email.as_deref().filter(|e| t.profile.as_deref() != Some(*e))
}

/// A profile at list size: the browser icon `d` across with its x at
/// `x`, centred on `cy`, and the profile's picture on its corner.
fn profile_icon(ui: &mut Ui, pics: &mut Pics, t: &Target, x: f32, cy: f32, d: f32) {
    browser_icon(ui, pics, t, x, cy - d / 2.0, d);
    if t.profile.as_ref().is_some_and(|p| *p != t.browser) {
        let b = (d * 0.56).round();
        let (bx, by) = (x + d - b * 0.3, cy + d / 2.0 - b * 0.3);
        let bg = Tok::of(ui.theme).win;
        ui.fb.fill_circle(ui.px(bx), ui.px(by), ui.px(b / 2.0 + 1.5), bg);
        profile_badge(ui, pics, t, bx, by, b);
    }
}

/// `img` over the glyph the text field just drawn leads with.
pub(super) fn field_picture(ui: &mut Ui, img: &Img) {
    let r = ui.last_alloc;
    let s = ui.px(16.0);
    let (x, y) = (r.x + ui.px(10.0), (r.y + (r.h - s) / 2.0).round());
    let bg = ui.field_fill.unwrap_or(ui.theme.field_bg);
    ui.fb.fill_rect(x as i32 - 1, y as i32 - 1, s as i32 + 2, s as i32 + 2, bg);
    blit(ui, img, x, y, false);
}

/// [`profile_icon`] as one picture `d` px (physical) across plus the badge
/// that overhangs it, on `bg`: for a dropdown's items. Without the
/// profile's picture the badge is its colour.
fn profile_pic(pics: &mut Pics, t: &Target, d: u32, bg: C4) -> Option<Img> {
    let icon = pics.browser(t, d)?.clone();
    let badge = t.profile.as_ref().is_some_and(|p| *p != t.browser);
    let b = (d as f32 * 0.56).round();
    let c = if badge { (d as f32 + 0.2 * b + 2.0).ceil() as u32 } else { d };
    let mut out = Img { w: c, h: c, rgba: vec![0; (c * c * 4) as usize] };
    let put = |out: &mut Img, x: i32, y: i32, col: [u8; 4]| {
        if x < 0 || y < 0 || x >= out.w as i32 || y >= out.h as i32 {
            return;
        }
        let i = ((y as u32 * out.w + x as u32) * 4) as usize;
        let a = col[3] as f32 / 255.0;
        let da = out.rgba[i + 3] as f32 / 255.0;
        let oa = a + da * (1.0 - a);
        for (k, &c) in col.iter().take(3).enumerate() {
            let v = (c as f32 * a + out.rgba[i + k] as f32 * da * (1.0 - a)) / oa.max(1e-6);
            out.rgba[i + k] = v.round() as u8;
        }
        out.rgba[i + 3] = (oa * 255.0).round() as u8;
    };
    for y in 0..icon.h {
        for x in 0..icon.w {
            let i = ((y * icon.w + x) * 4) as usize;
            put(&mut out, x as i32, y as i32, [icon.rgba[i], icon.rgba[i + 1], icon.rgba[i + 2], icon.rgba[i + 3]]);
        }
    }
    if !badge {
        return Some(out);
    }
    // The badge's centre, its ring in the background colour, then the
    // picture (round) or the profile's colour.
    let (cx, cy) = (d as f32 - 0.3 * b, d as f32 - 0.3 * b);
    let disc = |out: &mut Img, r: f32, col: C4| {
        for y in 0..c {
            for x in 0..c {
                let dist = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let cov = (r - dist + 0.5).clamp(0.0, 1.0);
                if cov > 0.0 {
                    put(out, x as i32, y as i32, [col.r, col.g, col.b, (col.a as f32 * cov) as u8]);
                }
            }
        }
    };
    disc(&mut out, b / 2.0 + 1.5, bg);
    match pics.picture(t, b as u32).cloned() {
        Some(p) => {
            let (ox, oy) = ((cx - p.w as f32 / 2.0).round() as i32, (cy - p.h as f32 / 2.0).round() as i32);
            let r = p.w as f32 / 2.0;
            for y in 0..p.h {
                for x in 0..p.w {
                    let i = ((y * p.w + x) * 4) as usize;
                    let dist = ((x as f32 + 0.5 - r).powi(2) + (y as f32 + 0.5 - r).powi(2)).sqrt();
                    let a = p.rgba[i + 3] as f32 * (r - dist + 0.5).clamp(0.0, 1.0);
                    put(&mut out, ox + x as i32, oy + y as i32, [p.rgba[i], p.rgba[i + 1], p.rgba[i + 2], a as u8]);
                }
            }
        }
        None => disc(&mut out, b / 2.0, color_of(t)),
    }
    Some(out)
}

/// One row per profile: its icon, name, browser (and e-mail) and an on/off
/// switch (off: hidden from the picker). Returns the row whose switch flipped.
fn profile_rows(ui: &mut Ui, tok: &Tok, pics: &mut Pics, targets: &[Target], id: &str) -> Option<usize> {
    let mut flip = None;
    for (i, t) in targets.iter().enumerate() {
        let y = ui.cursor_y();
        let b = ui.bounds();
        let mut on = !t.hidden;
        let g = ui.lay.gap;
        ui.row(|ui| {
            ui.lay.gap = 8.0;
            ui.alloc(Some(ui.row_free() - 44.0), 34.0);
            if ui.switch(&format!("{id}_show{i}"), &mut on, tok) {
                flip = Some(i);
            }
            ui.lay.gap = g;
        });
        ui.space(4.0);
        let cy = y + 17.0;
        profile_icon(ui, pics, t, b.x + 2.0, cy, 26.0);
        let k = if t.hidden { 0.5 } else { 1.0 };
        let tx = b.x + 40.0;
        let tw = b.w - 100.0;
        let name = ui.fit_text(12.5, display_name(t), tw);
        ui.text_at(12.5, &name, ui.px(tx), ui.px(cy - 7.0), tok.tx.fade(k), false);
        let sub = match shown_email(t) {
            Some(e) if t.profile.is_some() => format!("{} \u{b7} {e}", t.browser),
            _ => t.browser.clone(),
        };
        let sub = ui.fit_text(10.5, &sub, tw);
        ui.text_at(10.5, &sub, ui.px(tx), ui.px(cy + 8.0), tok.tx3.fade(k), false);
    }
    flip
}

/// Show or hide `t` in the picker (`None`: flip it).
fn set_hidden(cfg: &mut crate::config::Config, t: &mut Target, hide: Option<bool>) {
    let hide = hide.unwrap_or(!t.hidden);
    t.hidden = hide;
    cfg.hidden.retain(|h| h != &t.id);
    if hide {
        cfg.hidden.push(t.id.clone());
    }
}

/// Opened by hand: the welcome the first time (per build: the Store build
/// shares the state but still has to be made the default), Settings after.
pub fn run_home() {
    if !crate::config::load_state().welcomed_here() {
        if welcome::run() {
            settings::run();
        }
        return;
    }
    settings::run();
}

#[cfg(test)]
mod link_tests {
    use super::picker::link_runs;

    #[test]
    fn a_link_reads_left_to_right_in_a_mirrored_frame() {
        // Left to right: the host, then the rest after it.
        assert_eq!(link_runs(10.0, 80.0, 120.0, false), (10.0, 90.0));
        // Mirrored (x runs from the right edge): the rest first, then the
        // host, which the flip puts on the left of it on screen.
        let (hx, rx) = link_runs(10.0, 80.0, 120.0, true);
        assert_eq!((hx, rx), (130.0, 10.0));
        let mirror = |x: f32, wid: f32| 400.0 - x - wid;
        assert!(mirror(hx, 80.0) < mirror(rx, 120.0), "host left of the rest on screen");
    }
}

#[cfg(test)]
mod scroll_tests {
    use super::*;

    #[test]
    fn a_scroll_mark_shows_only_when_content_overflows() {
        let view = FRect { x: 0.0, y: 10.0, w: 100.0, h: 100.0 };
        assert_eq!(scroll_thumb(view, 100.0, 0.0, 5.0), None);
        let top = scroll_thumb(view, 400.0, 0.0, 5.0).unwrap();
        assert_eq!((top.x, top.y, top.w, top.h), (5.0, 10.0, 3.0, 25.0));
        let end = scroll_thumb(view, 400.0, 300.0, 5.0).unwrap();
        assert_eq!(end.y1(), view.y1(), "at the end, the thumb touches the bottom");
        assert!(scroll_thumb(view, 400.0, 150.0, 5.0).unwrap().y > top.y);
    }
}
