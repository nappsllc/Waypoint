//! BrowserProfiler's windows: the profile picker and Settings, painted
//! with the kit's controls in the Settings board's tokens.

mod picker;
mod settings;

pub use picker::run as run_picker;
pub use settings::run as run_settings;

use crate::browsers::Target;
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
            self.input.end_frame();
            self.page.after(out);
            if self.page.done() {
                self.closing = true;
                return;
            }
            if !out.redraw {
                return;
            }
        }
    }

    fn settle(&mut self) {
        if self.closing {
            wind::close(self.hwnd);
        }
    }
}

impl<P: Page> Driver for Host<'_, P> {
    fn on_create(&mut self, hwnd: Hwnd) {
        self.hwnd = hwnd;
        if self.front {
            #[cfg(windows)]
            crate::platform::bring_to_front(hwnd.0);
            #[cfg(target_os = "macos")]
            crate::platform::bring_to_front(hwnd.0 as *mut std::ffi::c_void);
            #[cfg(target_os = "linux")]
            crate::platform::bring_to_front(hwnd.0);
        }
    }

    fn on_event(&mut self, ev: Ev) -> bool {
        match ev {
            Ev::Resize(w, h) => {
                self.canvas = PixBuf::new(w.max(1), h.max(1));
                self.render();
            }
            Ev::Close => self.closing = true,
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
/// keeps it above other windows (the picker).
fn run_page(page: &mut impl Page, title: &str, w: u32, h: u32, front: bool) {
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
    };
    let spec = WindowSpec { title: title.into(), w, h, resizable: false, min: (w, h), controls: Controls::Close };
    if let Err(e) = wind::run_window(spec, &mut host) {
        eprintln!("browserprofiler: {e:#}");
    }
}

// --- Drawing helpers shared by the windows ----------------------------------

/// Logical → physical px (rounded).
fn phys(ui: &Ui, r: FRect) -> FRect {
    let k = ui.k;
    FRect { x: (r.x * k).round(), y: (r.y * k).round(), w: (r.w * k).round(), h: (r.h * k).round() }
}

fn fill_rect(ui: &mut Ui, r: FRect, c: C4) {
    let p = phys(ui, r);
    ui.fb.fill_rect(p.x as i32, p.y as i32, p.w as i32, p.h as i32, c);
}

fn fill_rounded(ui: &mut Ui, r: FRect, radius: f32, c: C4) {
    let p = phys(ui, r);
    let rad = ui.px(radius);
    ui.fb.fill_rounded(p.x as i32, p.y as i32, p.w as i32, p.h as i32, rad, c);
}

/// A 1 px line (logical; at least one physical pixel thick).
fn line(ui: &mut Ui, x: f32, y: f32, w: f32, h: f32, c: C4) {
    let k = ui.k;
    let lw = k.round().max(1.0) as i32;
    let (px, py) = ((x * k).round() as i32, (y * k).round() as i32);
    let (pw, ph) = if h <= 1.0 { ((w * k).round() as i32, lw) } else { (lw, (h * k).round() as i32) };
    ui.fb.fill_rect(px, py, pw, ph, c);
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
    let Some(p) = ui.input.pressed else { return false };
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
