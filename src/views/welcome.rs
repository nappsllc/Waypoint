//! The first-run welcome: three short steps (make Waypoint the default
//! browser, choose the profiles the picker shows, how the picker looks),
//! each skippable. Shown once; `--welcome` brings it back.

use super::*;
use crate::config::{self, Config};
use std::time::{Duration, Instant};

const W: u32 = 600;
const H: u32 = 500;
const PAD: f32 = 28.0;
const FOOT_H: f32 = 60.0;
const CTL: f32 = 28.0;
const STEPS: usize = 3;
const SIZES: [(&str, Key); 3] = [("small", key!("common.size.small")), ("medium", key!("common.size.medium")), ("large", key!("common.size.large"))];
const ORDERS: [(&str, Key); 2] = [("browser", key!("common.by_browser")), ("name", key!("common.a_to_z"))];

struct Welcome {
    cfg: Config,
    targets: Vec<Target>,
    step: usize,
    th: Theme,
    pics: Pics,
    is_default: bool,
    checked: Instant,
    status: Option<(String, bool)>,
    scroll: f32,
    content_h: f32,
    /// Closed: finished (true: open Settings) or skipped.
    end: Option<bool>,
}

impl Welcome {
    fn finish(&mut self, settings: bool) {
        let _ = config::save(&self.cfg);
        let mut st = config::load_state();
        st.set_welcomed(true);
        let _ = config::save_state(&st);
        self.end = Some(settings);
    }
}

/// A big heading and a muted paragraph under it; returns the y below.
fn heading(ui: &mut Ui, tok: &Tok, title: &str, text: &str, y: f32, w: f32) -> f32 {
    ui.text_at(19.0, title, ui.px(PAD), ui.px(y + 12.0), tok.tx, true);
    let lines = crate::ui::controls::wrap(text, w, |s| ui.text_w(12.5, s));
    for (i, l) in lines.iter().enumerate() {
        ui.text_at(12.5, l, ui.px(PAD), ui.px(y + 42.0 + 18.0 * i as f32), tok.tx2, false);
    }
    y + 42.0 + 18.0 * lines.len() as f32 + 8.0
}

impl Page for Welcome {
    fn theme(&self) -> Theme {
        self.th
    }

    fn paint(&mut self, ui: &mut Ui, (w, h): (f32, f32)) {
        let tok = compact(ui);
        fill_rect(ui, FRect { x: 0.0, y: 0.0, w, h }, tok.win);
        let inner = w - 2.0 * PAD;

        let top = 26.0;
        let y0 = top + 26.0;
        match self.step {
            0 => self.step_default(ui, &tok, y0, inner),
            1 => self.step_profiles(ui, &tok, y0, inner, h),
            _ => self.step_look(ui, &tok, y0, inner),
        }
        // Where we are: three dots and "Step n of 3".
        for i in 0..STEPS {
            let c = if i <= self.step { ui.theme.accent } else { tok.bd };
            let r = FRect { x: PAD + i as f32 * 30.0, y: top, w: 24.0, h: 4.0 };
            fill_rounded(ui, r, 2.0, c);
        }
        let s = tr!("welcome.step", n = self.step + 1, total = STEPS);
        let sw = ui.text_w(11.0, &s);
        ui.text_at(11.0, &s, ui.px(w - PAD - sw), ui.px(top + 2.0), tok.tx3, false);


        // Footer: Skip on the left; Back and Next / Finish on the right.
        let fy = h - FOOT_H;
        fill_rect(ui, FRect { x: 0.0, y: fy, w, h: FOOT_H }, tok.win);
        line(ui, 0.0, fy, w, 1.0, tok.sep);
        title_seam(ui, w, tok.sep);
        let bar = FRect { x: PAD, y: fy + (FOOT_H - CTL) / 2.0, w: inner, h: CTL };
        let mut skip = false;
        ui.area(bar, |ui| {
            ui.row(|ui| {
                skip = ui.clink("skip", tr!("welcome.skip"), 12.0, false, &tok);
            })
        });
        let last = self.step + 1 == STEPS;
        let (mut next, mut back) = (false, false);
        ui.area(bar, |ui| {
            ui.lay.gap = 8.0;
            ui.row_rtl(|ui| {
                let label = if last { tr!("welcome.finish") } else { tr!("welcome.next") };
                next = ui.width(button_w(ui, label, 96.0)).cbutton("next", label, None, true, &tok);
                if self.step > 0 {
                    back = ui.width(button_w(ui, tr!("welcome.back"), 76.0)).cbutton("back", tr!("welcome.back"), None, false, &tok);
                }
            })
        });
        if skip {
            self.finish(false);
        } else if back {
            self.step -= 1;
            self.scroll = 0.0;
        } else if next {
            if last {
                self.finish(true);
            } else {
                self.step += 1;
                self.scroll = 0.0;
            }
        }
    }

    fn after(&mut self, out: Out) {
        if out.escape {
            self.finish(false);
        }
    }

    fn done(&self) -> bool {
        self.end.is_some()
    }

    fn tick(&mut self) -> bool {
        // Back from the OS's Default apps page: did it take?
        if self.step == 0 && self.checked.elapsed() >= Duration::from_secs(2) {
            self.checked = Instant::now();
            let d = crate::platform::is_default();
            if d != self.is_default {
                self.is_default = d;
                return true;
            }
        }
        false
    }
}

impl Welcome {
    fn step_default(&mut self, ui: &mut Ui, tok: &Tok, y: f32, inner: f32) {
        let text = tr!("welcome.intro");
        let y = heading(ui, tok, tr!("welcome.title"), text, y, inner);
        // The card: the state (wrapped) and the button.
        let (title, sub) =
            if self.is_default { (tr!("common.is_default"), tr!("welcome.default.done")) } else { (tr!("welcome.default.make"), Self::how_text()) };
        let bw = button_w(ui, tr!("common.make_default"), 128.0);
        let room = inner - 20.0 - 44.0 - 16.0 - 20.0 - bw - 12.0;
        let title = crate::ui::controls::wrap(title, room, |s| ui.text_w(13.5, s));
        let sub = crate::ui::controls::wrap(sub, room, |s| ui.text_w(11.5, s));
        let text_h = 18.0 * title.len() as f32 + 2.0 + 15.0 * sub.len() as f32;
        let card = FRect { x: PAD, y: y + 10.0, w: inner, h: (text_h + 40.0).max(96.0) };
        fill_rounded(ui, card, 12.0, tok.side);
        let p = phys(ui, card);
        ui.fb.stroke_rounded(p, ui.px(12.0), ui.px(1.0), tok.sep);
        let cy = card.y + card.h / 2.0;
        let icon = FRect { x: card.x + 20.0, y: cy - 22.0, w: 44.0, h: 44.0 };
        fill_rounded(ui, icon, 11.0, ui.theme.accent);
        let s = ui.px(26.0);
        let (ix, iy) = (ui.px(icon.x + 9.0), ui.px(icon.y + 9.0));
        crate::icon_path::draw_icon(&mut ui.fb, "route", ix, iy, s, C4::rgb(255, 255, 255));
        let tx = icon.x1() + 16.0;
        let mut ty = cy - text_h / 2.0;
        for l in &title {
            ui.text_at(13.5, l, ui.px(tx), ui.px(ty + 9.0), tok.tx, true);
            ty += 18.0;
        }
        ty += 2.0;
        for l in &sub {
            ui.text_at(11.5, l, ui.px(tx), ui.px(ty + 7.5), tok.tx2, false);
            ty += 15.0;
        }
        let br = FRect { x: card.x1() - 20.0 - bw, y: cy - CTL / 2.0, w: bw, h: CTL };
        if self.is_default {
            let s = ui.px(22.0);
            let (ix, iy) = (ui.px(br.x1() - 24.0), ui.px(cy) - s / 2.0);
            let c = ui.theme.success;
            crate::icon_path::draw_icon(&mut ui.fb, "okc", ix, iy, s, c);
        } else if ui.place(br).cbutton("make_default", tr!("common.make_default"), None, true, tok) {
            self.status = Some(match crate::platform::register() {
                Ok(m) => (m, false),
                Err(e) => (e, true),
            });
            self.is_default = crate::platform::is_default();
        }
        let mut y = card.y1() + 18.0;
        if let Some((m, err)) = &self.status {
            let lines = crate::ui::controls::wrap(m, inner, |s| ui.text_w(11.5, s));
            for l in &lines {
                ui.text_at(11.5, l, ui.px(PAD), ui.px(y), if *err { tok.er } else { tok.tx2 }, false);
                y += 16.0;
            }
            y += 6.0;
        }
        let tips = [tr!("welcome.tip.browser"), tr!("welcome.tip.shift"), tr!("welcome.tip.later")];
        for t in tips {
            let s = ui.px(14.0);
            let (ix, iy) = (ui.px(PAD), ui.px(y + 8.0) - s / 2.0);
            crate::icon_path::draw_icon(&mut ui.fb, "check", ix, iy, s, tok.tx3);
            let lines = crate::ui::controls::wrap(t, inner - 22.0, |s| ui.text_w(12.0, s));
            for l in &lines {
                ui.text_at(12.0, l, ui.px(PAD + 22.0), ui.px(y + 8.0), tok.tx2, false);
                y += 16.0;
            }
            y += 8.0;
        }
    }

    fn how_text() -> &'static str {
        if cfg!(windows) {
            tr!("welcome.default.how.windows")
        } else if cfg!(target_os = "macos") {
            tr!("welcome.default.how.macos")
        } else {
            tr!("welcome.default.how.linux")
        }
    }

    fn step_profiles(&mut self, ui: &mut Ui, tok: &Tok, y0: f32, inner: f32, h: f32) {
        let text = tr!("welcome.profiles.text");
        let y = heading(ui, tok, tr!("welcome.profiles.title"), text, y0, inner);
        let view = FRect { x: 0.0, y, w: inner + 2.0 * PAD, h: h - FOOT_H - y - 8.0 };
        let max = (self.content_h - view.h).max(0.0);
        if ui.input.wheel != 0 && !ui.focus.list_open() && hovered(ui, view) {
            self.scroll -= ui.input.wheel as f32 / 120.0 * 40.0;
        }
        self.scroll = self.scroll.clamp(0.0, max);
        if self.targets.is_empty() {
            ui.text_at(12.5, tr!("welcome.profiles.none"), ui.px(PAD), ui.px(y + 16.0), tok.tx2, false);
            return;
        }
        let top = y - self.scroll;
        ui.input_clip = Some(phys(ui, view));
        let (flip, end) = ui.area(FRect { x: PAD, y: top, w: inner, h: 10_000.0 }, |ui| {
            ui.lay.gap = 2.0;
            let f = profile_rows(ui, tok, &mut self.pics, &self.targets, "wel");
            (f, ui.cursor_y())
        });
        ui.input_clip = None;
        self.content_h = end - top;
        if let Some(i) = flip {
            set_hidden(&mut self.cfg, &mut self.targets[i], None);
        }
        if max > 0.0 {
            let th = view.h * view.h / self.content_h;
            let ty = view.y + (view.h - th) * self.scroll / max;
            fill_rounded(ui, FRect { x: view.x1() - 8.0, y: ty, w: 3.0, h: th }, 1.5, tok.bd);
        }
        // Rows scrolled up under the heading are covered by it.
        fill_rect(ui, FRect { x: 0.0, y: 0.0, w: view.w, h: y }, tok.win);
        heading(ui, tok, tr!("welcome.profiles.title"), text, y0, inner);
    }

    fn step_look(&mut self, ui: &mut Ui, tok: &Tok, y: f32, inner: f32) {
        let text = tr!("welcome.look.text");
        let mut y = heading(ui, tok, tr!("welcome.look.title"), text, y, inner) + 6.0;
        // A label and its help left of a control `sw` wide.
        let row = |ui: &mut Ui, label: &str, help: &str, y: f32, sw: f32| {
            let room = inner - sw - 16.0;
            let label = ui.fit_text(12.5, label, room);
            ui.text_at(12.5, &label, ui.px(PAD), ui.px(y + 7.0), tok.tx, false);
            let help = ui.fit_text(11.0, help, room);
            ui.text_at(11.0, &help, ui.px(PAD), ui.px(y + 23.0), tok.tx2, false);
        };
        let mut z = SIZES.iter().position(|(v, _)| *v == self.cfg.picker_size).unwrap_or(1);
        let labels: Vec<&str> = SIZES.iter().map(|(_, l)| l.get()).collect();
        let sw = ui.seg_width(&labels);
        row(ui, tr!("welcome.look.size"), tr!("welcome.look.size_help"), y, sw);
        ui.area(FRect { x: PAD + inner - sw, y: y + 1.0, w: sw, h: CTL }, |ui| {
            ui.seg("w_size", &labels, &mut z, tok);
        });
        self.cfg.picker_size = SIZES[z.min(SIZES.len() - 1)].0.into();
        y += 48.0;
        let mut o = ORDERS.iter().position(|(v, _)| *v == self.cfg.picker_group).unwrap_or(0);
        let labels: Vec<&str> = ORDERS.iter().map(|(_, l)| l.get()).collect();
        let sw = ui.seg_width(&labels);
        row(ui, tr!("common.order"), tr!("welcome.look.order_help"), y, sw);
        ui.area(FRect { x: PAD + inner - sw, y: y + 1.0, w: sw, h: CTL }, |ui| {
            ui.seg("w_order", &labels, &mut o, tok);
        });
        self.cfg.picker_group = ORDERS[o.min(ORDERS.len() - 1)].0.into();
        y += 48.0;
        // A preview: the first profiles as tiles of the chosen size.
        let (tw, th, icon) = match self.cfg.picker_size.as_str() {
            "small" => (96.0, 104.0, 40.0),
            "large" => (144.0, 156.0, 72.0),
            _ => (118.0, 128.0, 54.0),
        };
        let mut shown: Vec<&Target> = self.targets.iter().filter(|t| !t.hidden).collect();
        if self.cfg.picker_group == "name" {
            shown.sort_by_key(|t| display_name(t).to_lowercase());
        }
        let n = ((inner + 10.0) / (tw + 10.0)).floor().max(1.0) as usize;
        for (i, t) in shown.iter().take(n).enumerate() {
            let r = FRect { x: PAD + i as f32 * (tw + 10.0), y: y + 4.0, w: tw, h: th };
            if i == 0 {
                fill_rounded(ui, r, 10.0, tok.acbg);
                let p = phys(ui, r);
                ui.fb.stroke_rounded(p, ui.px(10.0), ui.px(1.0), tok.acrg);
            } else {
                fill_rounded(ui, r, 10.0, tok.side);
            }
            let (ix, iy) = (r.x + (r.w - icon) / 2.0, r.y + 14.0);
            browser_icon(ui, &mut self.pics, t, ix, iy, icon);
            if t.profile.as_ref().is_some_and(|p| *p != t.browser) {
                let d = (icon * 0.5).round();
                let (cx, cy) = (ix + icon - d * 0.32, iy + icon - d * 0.32);
                let bg = if i == 0 { tok.win } else { tok.side };
                ui.fb.fill_circle(ui.px(cx), ui.px(cy), ui.px(d / 2.0 + 2.5), bg);
                profile_badge(ui, &mut self.pics, t, cx, cy, d);
            }
            let name = ui.fit_text(12.5, display_name(t), tw - 14.0);
            text_centered(ui, 12.5, &name, r.x + r.w / 2.0, iy + icon + 18.0, tok.tx, true);
        }
    }
}

impl Welcome {
    fn new() -> Welcome {
        let cfg = config::load();
        crate::i18n::fetch_wanted(false);
        let targets = crate::browsers::detect(&cfg);
        Welcome {
            th: crate::theme::resolve(&cfg),
            cfg,
            targets,
            step: 0,
            pics: Pics::default(),
            is_default: crate::platform::is_default(),
            checked: Instant::now(),
            status: None,
            scroll: 0.0,
            content_h: 0.0,
            end: None,
        }
    }
}

/// Show the welcome; true when it was finished (open Settings next).
pub fn run() -> bool {
    let mut p = Welcome::new();
    run_page(&mut p, tr!("welcome.title"), W, H, false, None);
    p.end == Some(true)
}

// (The made-up home has Linux browsers.)
#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::super::sim::Sim;
    use super::*;
    use crate::testenv;
    use crate::wind::key;

    fn welcome() -> Sim<Welcome> {
        Sim::new(Welcome::new(), W, H, 1.0)
    }

    fn clean(s: &Sim<Welcome>) {
        let p = s.problems();
        assert!(p.is_empty(), "{p:?}");
    }

    fn seg(s: &mut Sim<Welcome>, id: &str, n: usize, of: usize) {
        let r = s.rect(id).unwrap();
        s.click(r.x + r.w * (n as f32 + 0.5) / of as f32, r.y + r.h / 2.0);
    }

    #[test]
    fn three_steps_then_settings() {
        let _g = testenv::lock();
        let mut s = welcome();
        clean(&s);
        s.save("welcome-1");
        // Step 1: make Waypoint the default browser.
        s.click_id("make_default");
        assert!(s.page.is_default);
        assert!(!s.page.status.as_ref().unwrap().1);
        s.frame();
        clean(&s);
        s.click_id("next");
        assert_eq!(s.page.step, 1);
        clean(&s);
        s.save("welcome-2");
        // Step 2: Work off; the list scrolls in a short window.
        let r = s.rect("wel_show1").unwrap();
        s.click(r.x + r.w / 2.0, r.y + r.h / 2.0);
        assert!(s.page.targets[1].hidden);
        s.resize(W, 330);
        s.wheel(-240, 300.0, 250.0);
        assert!(s.page.scroll > 0.0);
        s.resize(W, H);
        s.click_id("back");
        assert_eq!(s.page.step, 0);
        s.click_id("next");
        s.click_id("next");
        assert_eq!(s.page.step, 2);
        // Step 3: the picker's look.
        seg(&mut s, "w_size", 0, 3);
        seg(&mut s, "w_order", 1, 2);
        clean(&s);
        s.save("welcome-3");
        seg(&mut s, "w_size", 2, 3);
        s.click_id("next");
        assert!(s.done());
        assert_eq!(s.page.end, Some(true));
        let c = config::load();
        assert_eq!((c.picker_size.as_str(), c.picker_group.as_str()), ("large", "name"));
        assert_eq!(c.hidden, vec![s.page.targets[1].id.clone()]);
        assert!(config::load_state().welcomed);
    }

    #[test]
    fn skip_or_esc_ends_it_without_settings() {
        let _g = testenv::lock();
        let mut s = welcome();
        s.click_id("skip");
        assert_eq!(s.page.end, Some(false));
        assert!(config::load_state().welcomed);
        let mut s = welcome();
        s.key(key::ESCAPE);
        assert_eq!(s.page.end, Some(false));
    }

    #[test]
    fn the_default_is_checked_again_and_no_browsers_says_so() {
        let _g = testenv::lock();
        let mut s = welcome();
        crate::platform::register().unwrap();
        s.page.checked = Instant::now() - Duration::from_secs(3);
        assert!(s.tick());
        assert!(s.page.is_default);
        s.page.checked = Instant::now() - Duration::from_secs(3);
        assert!(!s.tick());
        s.page.targets.clear();
        s.page.step = 1;
        s.frame();
        clean(&s);
        s.page.step = 2;
        s.frame();
        assert!(Welcome::how_text().contains("xdg-settings") || !cfg!(target_os = "linux"));
    }

    /// Each step of the welcome fits in every language.
    #[test]
    fn fits_in_every_language() {
        let _g = testenv::lock();
        for lang in crate::ui::preview::langs() {
            crate::i18n::with_lang(lang, || {
                let mut s = welcome();
                for step in 0..STEPS {
                    s.page.step = step;
                    s.frame();
                    s.save(&format!("lang/{lang}/welcome-{}", step + 1));
                    let p = s.problems();
                    assert!(p.is_empty(), "{lang} step {step}: {p:#?}");
                }
                s.page.step = 0;
                s.page.status = Some((tr!("register.linux.failed").into(), true));
                s.frame();
                let p = s.problems();
                assert!(p.is_empty(), "{lang} an error: {p:#?}");
            });
        }
    }
}
