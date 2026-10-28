//! Tests: a page run without a window. Frames are drawn as the window
//! host draws them (up to four passes after input), and clicks, keys,
//! text and the wheel go in as the window's events would.

// (Used by the Linux-only tests.)
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use super::*;
use crate::ui::preview::{self, FakeClip};
use crate::wind::Mods;

pub struct Sim<P: Page> {
    pub page: P,
    pub w: u32,
    pub h: u32,
    k: f32,
    input: Input,
    pub focus: FocusState,
    pub img: PixBuf,
    clip: FakeClip,
    closed: bool,
}

impl<P: Page> Sim<P> {
    /// `page` in a `w`×`h` window (logical px) at scale `k`, first frame drawn.
    pub fn new(page: P, w: u32, h: u32, k: f32) -> Sim<P> {
        let mut s = Sim {
            page,
            w,
            h,
            k,
            input: Input::default(),
            focus: FocusState::default(),
            img: PixBuf::default(),
            clip: FakeClip::default(),
            closed: false,
        };
        s.frame();
        s
    }

    fn phys(&self) -> (u32, u32) {
        ((self.w as f32 * self.k).round() as u32, (self.h as f32 * self.k).round() as u32)
    }

    /// Draw (and settle) as the host does.
    pub fn frame(&mut self) {
        for _ in 0..4 {
            if self.closed {
                return;
            }
            let (pw, ph) = self.phys();
            preview::begin_check(pw);
            self.img = PixBuf::new(pw, ph);
            let th = self.page.theme();
            let area = FRect { x: 0.0, y: 0.0, w: self.w as f32, h: self.h as f32 };
            let fb = crate::uifb::Fb::new(self.img.as_raw_mut(), pw as usize);
            let mut ui = Ui::new(fb, &th, &self.input, &mut self.focus, &mut self.clip, self.k, area);
            self.page.paint(&mut ui, (area.w, area.h));
            let out = ui.finish();
            let acted = self.input.released.is_some() || !self.input.keys.is_empty();
            self.input.end_frame();
            self.page.after(out);
            if self.page.done() {
                self.closed = true;
                return;
            }
            if !out.redraw && !acted {
                return;
            }
        }
    }

    pub fn done(&self) -> bool {
        self.closed
    }

    fn feed(&mut self, ev: Ev) {
        self.input.feed(&ev);
        self.frame();
    }

    fn at(&self, x: f32, y: f32) -> (i32, i32) {
        ((x * self.k).round() as i32, (y * self.k).round() as i32)
    }

    /// Point at (x, y) (logical px).
    pub fn hover(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.feed(Ev::Move { x, y });
    }

    /// Click at (x, y) (logical px).
    pub fn click(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.feed(Ev::Move { x, y });
        self.feed(Ev::Down { x, y });
        self.feed(Ev::Up { x, y });
    }

    /// Where control `id` was last drawn (logical px).
    pub fn rect(&self, id: &str) -> Option<FRect> {
        self.focus.rect_of(id).map(|r| FRect { x: r.x / self.k, y: r.y / self.k, w: r.w / self.k, h: r.h / self.k })
    }

    pub fn has(&self, id: &str) -> bool {
        self.rect(id).is_some()
    }

    /// Click the middle of control `id` (it must be on screen).
    pub fn click_id(&mut self, id: &str) {
        let r = self.rect(id).unwrap_or_else(|| panic!("no control {id:?} on screen"));
        self.click(r.x + r.w / 2.0, r.y + r.h / 2.0);
    }

    pub fn key_with(&mut self, vk: u32, mods: Mods) {
        self.feed(Ev::Key { vk, up: false, repeat: false, mods });
        self.input.feed(&Ev::Key { vk, up: true, repeat: false, mods });
    }

    pub fn key(&mut self, vk: u32) {
        self.key_with(vk, Mods::default());
    }

    /// Type `s` into the focused control.
    pub fn type_text(&mut self, s: &str) {
        for u in s.encode_utf16() {
            self.input.feed(&Ev::Char(u));
        }
        self.frame();
    }

    pub fn wheel(&mut self, delta: i32, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.feed(Ev::Wheel { delta, x, y });
    }

    /// The idle tick; draws when the page asks.
    pub fn tick(&mut self) -> bool {
        let again = self.page.tick();
        if again {
            self.frame();
        }
        again
    }

    /// A new window size (the grid and the scroll follow).
    pub fn resize(&mut self, w: u32, h: u32) {
        self.w = w;
        self.h = h;
        self.frame();
    }

    /// Text drawn past the window's edge or over other text in the last frame.
    pub fn problems(&self) -> Vec<String> {
        preview::take_problems()
    }

    /// Save the last frame as `<name>.png` under `RUSTSHOT_PREVIEW_DIR`.
    pub fn save(&self, name: &str) {
        preview::save(&format!("{name}.png"), &self.img);
    }
}
