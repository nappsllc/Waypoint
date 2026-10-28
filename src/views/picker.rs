//! The profile picker: the link, one row per browser profile (click,
//! 1–9, or arrows and Enter), whether to remember the choice, and Copy
//! link / Settings / Cancel.

use super::*;
use crate::config::{self, Rule, RuleKind};
use crate::ui::KeyIn;
use crate::wind::key;
use std::time::Instant;

const W: u32 = 440;
const PAD: f32 = 18.0;
const HEAD_H: f32 = 78.0;
const ROW: f32 = 48.0;
const MAX_ROWS: usize = 8;
const REMEMBER_H: f32 = 64.0;
const FOOT_H: f32 = 52.0;

struct Picker {
    url: String,
    host: String,
    source: Option<String>,
    targets: Vec<Target>,
    sel: usize,
    /// The first row shown (the list scrolls by whole rows).
    top: usize,
    remember: usize,
    th: Theme,
    chosen: Option<usize>,
    cancel: bool,
    settings: bool,
    copied: Option<Instant>,
    error: Option<String>,
}

impl Picker {
    fn rows(&self) -> usize {
        self.targets.len().clamp(1, MAX_ROWS)
    }

    fn height(&self) -> u32 {
        (HEAD_H + self.rows() as f32 * ROW + 8.0 + REMEMBER_H + FOOT_H) as u32
    }

    fn select(&mut self, i: usize) {
        if self.targets.is_empty() {
            return;
        }
        self.sel = i.min(self.targets.len() - 1);
        let rows = self.rows();
        if self.sel < self.top {
            self.top = self.sel;
        } else if self.sel >= self.top + rows {
            self.top = self.sel + 1 - rows;
        }
    }

    /// The "remember" choices: just once, this site, this app.
    fn remember_labels(&self) -> Vec<String> {
        let mut v = vec!["Just this link".to_string(), site_of(&self.host)];
        if let Some(app) = &self.source {
            v.push(crate::router::app_label(app));
        }
        v
    }

    /// Open the link in target `i`; the window closes when it started.
    fn open(&mut self, i: usize) {
        let Some(t) = self.targets.get(i) else { return };
        match crate::launch::open(t, &self.url) {
            Ok(()) => {
                config::remember_last(&t.id, self.source.as_deref());
                let rule = match (self.remember, &self.source) {
                    (1, _) => Some((RuleKind::Domain, site_of(&self.host))),
                    (2, Some(app)) => Some((RuleKind::Source, crate::router::app_name(app))),
                    _ => None,
                };
                if let Some((kind, pattern)) = rule {
                    let mut cfg = config::load();
                    cfg.rules.retain(|r| !(r.kind == kind && r.pattern.eq_ignore_ascii_case(&pattern)));
                    // The newest choice wins over older rules.
                    cfg.rules.insert(0, Rule { kind, pattern, target: t.id.clone(), enabled: true });
                    let _ = config::save(&cfg);
                }
                self.chosen = Some(i);
            }
            Err(e) => self.error = Some(e),
        }
    }
}

/// The host without a leading `www.` (what a site rule names).
fn site_of(host: &str) -> String {
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

impl Page for Picker {
    fn theme(&self) -> Theme {
        self.th
    }

    fn paint(&mut self, ui: &mut Ui, (w, h): (f32, f32)) {
        let tok = compact(ui);
        fill_rect(ui, FRect { x: 0.0, y: 0.0, w, h }, tok.win);
        let inner = w - 2.0 * PAD;

        // The link.
        let from = match &self.source {
            Some(app) => format!("Link from {}", crate::router::app_label(app)),
            None => "Open link".to_string(),
        };
        let from = ui.fit_text(11.5, &from, inner);
        ui.text_at(11.5, &from, ui.px(PAD), ui.px(PAD + 6.0), tok.tx2, false);
        let host = if self.host.is_empty() { self.url.clone() } else { self.host.clone() };
        let host = ui.fit_text(15.0, &host, inner);
        ui.text_at(15.0, &host, ui.px(PAD), ui.px(PAD + 28.0), tok.tx, true);
        let url = ui.fit_text(11.0, &self.url, inner);
        ui.text_at(11.0, &url, ui.px(PAD), ui.px(PAD + 48.0), tok.tx3, false);

        // Keys: arrows, 1–9; Enter and Esc come back through `after`.
        for ev in &ui.input.keys {
            match *ev {
                KeyIn::Key { vk, mods } if !mods.ctrl && !mods.alt => match vk {
                    key::UP => self.select(self.sel.saturating_sub(1)),
                    key::DOWN => self.select(self.sel + 1),
                    key::HOME => self.select(0),
                    key::END => self.select(usize::MAX),
                    _ => {}
                },
                KeyIn::Text(c @ '1'..='9') => {
                    let i = c as usize - '1' as usize;
                    if i < self.targets.len() {
                        self.chosen_key(i);
                    }
                }
                _ => {}
            }
        }
        if ui.input.wheel != 0 && self.targets.len() > MAX_ROWS {
            let max = self.targets.len() - MAX_ROWS;
            self.top = if ui.input.wheel > 0 { self.top.saturating_sub(1) } else { (self.top + 1).min(max) };
        }

        // The profiles.
        let y0 = HEAD_H;
        if self.targets.is_empty() {
            let msg = "No browsers found. Add one in Settings.";
            ui.text_at(12.5, msg, ui.px(PAD), ui.px(y0 + ROW / 2.0), tok.tx2, false);
        }
        let mut click = None;
        for (row, i) in (self.top..self.targets.len()).take(MAX_ROWS).enumerate() {
            let r = FRect { x: 8.0, y: y0 + row as f32 * ROW, w: w - 16.0, h: ROW - 4.0 };
            let hov = hovered(ui, r);
            if hov && ui.input.moved {
                self.sel = i;
            }
            if self.sel == i {
                fill_rounded(ui, r, 8.0, tok.acbg);
                let p = phys(ui, r);
                ui.fb.stroke_rounded(p, ui.px(8.0), ui.px(1.0), tok.acrg);
            } else if hov {
                fill_rounded(ui, r, 8.0, tok.hv);
            }
            if pressed(ui, r) {
                click = Some(i);
            }
            let t = &self.targets[i];
            let cy = r.y + r.h / 2.0;
            avatar(ui, t, r.x + 10.0 + 15.0, cy, 30.0);
            let tx = r.x + 10.0 + 30.0 + 12.0;
            let tw = r.x1() - tx - 40.0;
            let name = t.profile.clone().unwrap_or_else(|| t.browser.clone());
            let name = ui.fit_text(13.0, &name, tw);
            ui.text_at(13.0, &name, ui.px(tx), ui.px(cy - 8.0), tok.tx, true);
            let sub = match (&t.profile, &t.email) {
                (Some(_), Some(e)) => format!("{} \u{b7} {e}", t.browser),
                (Some(_), None) => t.browser.clone(),
                (None, _) => "Browser".to_string(),
            };
            let sub = ui.fit_text(11.0, &sub, tw);
            ui.text_at(11.0, &sub, ui.px(tx), ui.px(cy + 9.0), tok.tx2, false);
            if i < 9 {
                let kr = FRect { x: r.x1() - 12.0 - 22.0, y: cy - 11.0, w: 22.0, h: 22.0 };
                fill_rounded(ui, kr, 5.0, tok.key_bg);
                text_centered(ui, 11.5, &(i + 1).to_string(), kr.x + kr.w / 2.0, cy, tok.key_tx, true);
            }
        }
        if let Some(i) = click {
            self.chosen_key(i);
        }
        // More rows than fit: a thin scroll mark.
        let rows = self.rows();
        if self.targets.len() > rows {
            let track = rows as f32 * ROW;
            let th = track * rows as f32 / self.targets.len() as f32;
            let ty = y0 + track * self.top as f32 / self.targets.len() as f32;
            fill_rounded(ui, FRect { x: w - 5.0, y: ty, w: 3.0, h: th }, 1.5, tok.bd);
        }

        // Remember the choice.
        let ry = y0 + rows as f32 * ROW + 8.0;
        line(ui, PAD, ry, inner, 1.0, tok.sep);
        ui.text_at(11.5, "Remember the choice for", ui.px(PAD), ui.px(ry + 18.0), tok.tx2, false);
        let labels = self.remember_labels();
        let fitted: Vec<String> = {
            let each = (inner - 6.0) / labels.len() as f32 - 22.0;
            labels.iter().map(|l| ui.fit_text(11.5, l, each)).collect()
        };
        let refs: Vec<&str> = fitted.iter().map(String::as_str).collect();
        let mut sel = self.remember;
        ui.area(FRect { x: PAD, y: ry + 30.0, w: inner, h: 30.0 }, |ui| {
            ui.seg("remember", &refs, &mut sel, &tok);
        });
        self.remember = sel;

        // Footer.
        let fy = h - FOOT_H;
        line(ui, 0.0, fy, w, 1.0, tok.sep);
        let bar = FRect { x: PAD, y: fy + (FOOT_H - 28.0) / 2.0, w: inner, h: 28.0 };
        let copied = self.copied.is_some_and(|t| t.elapsed().as_millis() < 1500);
        ui.area(bar, |ui| {
            ui.lay.gap = 14.0;
            ui.row(|ui| {
                let label = if copied { "Copied" } else { "Copy link" };
                if ui.clink("copy", label, 12.0, false, &tok) {
                    let _ = crate::clip::set_text(&self.url);
                    self.copied = Some(Instant::now());
                }
                if ui.clink("settings", "Settings", 12.0, false, &tok) {
                    self.settings = true;
                }
            })
        });
        ui.area(bar, |ui| {
            ui.lay.gap = 8.0;
            ui.row_rtl(|ui| {
                ui.enabled = !self.targets.is_empty();
                if ui.width(72.0).cbutton("open", "Open", None, true, &tok) {
                    click = Some(self.sel);
                }
                ui.enabled = true;
                if ui.width(72.0).cbutton("cancel", "Cancel", None, false, &tok) {
                    self.cancel = true;
                }
            })
        });
        if let Some(i) = click {
            self.chosen_key(i);
        }
        if let Some(e) = &self.error {
            let e = ui.fit_text(11.0, e, inner);
            ui.text_at(11.0, &e, ui.px(PAD), ui.px(fy - 10.0), tok.er, false);
        }
    }

    fn after(&mut self, out: Out) {
        if out.escape {
            self.cancel = true;
        } else if out.enter {
            self.chosen_key(self.sel);
        }
    }

    fn done(&self) -> bool {
        self.chosen.is_some() || self.cancel || self.settings
    }

    fn tick(&mut self) -> bool {
        // "Copied" turns back into "Copy link".
        match self.copied {
            Some(t) if t.elapsed().as_millis() >= 1500 => {
                self.copied = None;
                true
            }
            _ => false,
        }
    }
}

impl Picker {
    /// A row was chosen by click, number or Enter.
    fn chosen_key(&mut self, i: usize) {
        if self.chosen.is_none() {
            self.open(i);
        }
    }
}

/// Show the picker for `url` (opened from `source`) until a profile is
/// chosen or it is closed.
pub fn run(url: String, source: Option<String>) {
    let cfg = config::load();
    let all = crate::browsers::detect(&cfg);
    let shown: Vec<Target> = all.iter().filter(|t| !t.hidden).cloned().collect();
    let targets = if shown.is_empty() { all } else { shown };
    // Start on the profile used last.
    let last = config::load_state().last.map(|l| l.target);
    let sel = last.and_then(|id| targets.iter().position(|t| t.id == id)).unwrap_or(0);
    let mut p = Picker {
        host: crate::router::host_of(&url),
        url,
        source,
        targets,
        sel: 0,
        top: 0,
        remember: 0,
        th: crate::theme::resolve(&cfg),
        chosen: None,
        cancel: false,
        settings: false,
        copied: None,
        error: None,
    };
    p.select(sel);
    let h = p.height();
    run_page(&mut p, "Open with", W, h, true);
    if p.settings {
        crate::platform::spawn_self(&["--settings"]);
    }
}
