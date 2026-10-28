//! Surface drawing shared by the control kit (from Rustshot's editor chrome).

use crate::fonts::UiFont;
use crate::objects::FRect;
use crate::theme::Theme;
use crate::uifb::{Fb, C4};

/// Height of a standard control, logical px.
pub const BTN: f32 = 32.0;

/// Tokens, DPI scale and UI font: what every chrome call needs.
pub struct Ui<'a> {
    pub th: &'a Theme,
    pub s: f32,
    #[allow(dead_code)]
    pub font: Option<&'a UiFont>,
}

impl Ui<'_> {
    fn px(&self, v: f32) -> f32 {
        v * self.s
    }

    /// A crisp "1 px" line at this scale.
    fn line(&self) -> f32 {
        self.s.round().max(1.0)
    }
}

pub const ALL_LAYERS: [usize; 4] = [0, 1, 2, 3];

pub(crate) fn round(r: FRect) -> FRect {
    FRect { x: r.x.round(), y: r.y.round(), w: r.w.round(), h: r.h.round() }
}

pub(crate) fn fill(f: &mut Fb, r: FRect, radius: f32, c: C4) {
    f.fill_rounded(r.x as i32, r.y as i32, r.w as i32, r.h as i32, radius, c);
}

/// Inner 1 px ring along the edge of `r`.
pub(crate) fn ring(f: &mut Fb, ui: &Ui, r: FRect, radius: f32, c: C4) {
    let lw = ui.line();
    let inset = FRect { x: r.x + lw / 2.0, y: r.y + lw / 2.0, w: r.w - lw, h: r.h - lw };
    f.stroke_rounded(inset, radius - lw / 2.0, lw, c);
}

#[allow(clippy::too_many_arguments)]
fn panel(f: &mut Fb, ui: &Ui, r: FRect, radius: f32, layers: &[usize], bg: C4, border: C4, k: f32) {
    let r = round(r);
    let rad = ui.px(radius);
    for &i in layers.iter().rev() {
        let (dy, sp) = (ui.px(crate::theme::SHADOW[i].0), ui.px(crate::theme::SHADOW[i].1));
        let sr = FRect { x: r.x - sp, y: r.y + dy - sp, w: r.w + 2.0 * sp, h: r.h + 2.0 * sp };
        fill(f, round(sr), rad + sp, ui.th.shadow[i].fade(k));
    }
    fill(f, r, rad, bg.fade(k));
    ring(f, ui, r, rad, border.fade(k));
}

/// Shadow layers (SHADOW indices) + surface fill + 1 px inner border.
pub fn surface(f: &mut Fb, ui: &Ui, r: FRect, radius: f32, layers: &[usize], k: f32) {
    panel(f, ui, r, radius, layers, ui.th.surface, ui.th.border, k);
}
