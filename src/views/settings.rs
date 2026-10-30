//! The Settings window, laid out like Rustshot's Settings board: the
//! rail (General, then one item per browser profile), a 48 px header,
//! the section body (scrolls) and the footer. Every change is saved on
//! its own, a moment after the last edit.

use super::*;
use crate::config::{self, Config, CustomBrowser, Rule, RuleKind};
use crate::ui::TextState;
use crate::ui::controls::wrap;
use crate::update::{self, Release};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const W: u32 = 780;
const H: u32 = 560;
const RAIL_W: f32 = 200.0;
const HDR_H: f32 = 56.0;
const FOOT_H: f32 = 48.0;
const PAD_X: f32 = 22.0;
const BODY_TOP: f32 = 4.0;
const BODY_BOTTOM: f32 = 16.0;
const ROW_H: f32 = 40.0;
const CTL: f32 = 28.0;
const RAIL_ITEM: f32 = 34.0;
const RAIL_PITCH: f32 = 36.0;
const DEL_W: f32 = 28.0;
/// Saved this long after the last change.
const SAVE_AFTER: Duration = Duration::from_millis(400);

#[cfg(windows)]
const TRAY_HELP: Key = key!("settings.tray.help.windows");
#[cfg(target_os = "macos")]
const TRAY_HELP: Key = key!("settings.tray.help.macos");
#[cfg(all(unix, not(target_os = "macos")))]
const TRAY_HELP: Key = key!("settings.tray.help.linux");
const SIZES: [(&str, Key); 3] = [("small", key!("common.size.small")), ("medium", key!("common.size.medium")), ("large", key!("common.size.large"))];
const ORDERS: [(&str, Key); 2] = [("browser", key!("common.by_browser")), ("name", key!("common.a_to_z"))];
/// How long a rule routes all links (minutes).
const ROUTE_FOR: [u64; 3] = [1, 2, 5];
const THEMES: [(&str, Key); 3] =
    [("system", key!("settings.theme.system")), ("light", key!("settings.theme.light")), ("dark", key!("settings.theme.dark"))];
/// The About page's place in `section` (pinned at the rail's foot).
const ABOUT: usize = usize::MAX;
const MORE_APPS: &str = "https://powernapps.net/r/waypoint";

/// Where an update stands (shared with its worker thread).
#[derive(Clone, Debug, PartialEq)]
enum Upd {
    Idle,
    Checking,
    Latest,
    Available(Release),
    Installing(String),
    Failed(String),
    /// Installed: start this exe and close.
    Restart(std::path::PathBuf),
}

/// The running-app chooser over the window.
struct AppPicker {
    apps: Vec<crate::platform::RunningApp>,
    search: TextState,
    top: usize,
}

struct Settings {
    cfg: Config,
    /// The config as last written (JSON), and when it last changed.
    saved: String,
    changed: Option<Instant>,
    targets: Vec<Target>,
    /// 0: General; 1..: `targets[section - 1]`; [`ABOUT`].
    section: usize,
    scroll: Vec<f32>,
    content_h: f32,
    rail_top: f32,
    fields: HashMap<String, TextState>,
    th: Theme,
    is_default: bool,
    checked_default: Instant,
    /// A sign-in follow or recording is shown: repaint each second.
    live: Option<Instant>,
    /// A line in the footer: (text, is an error, when).
    status: Option<(String, bool, Instant)>,
    modal: Option<AppPicker>,
    try_url: TextState,
    focus_next: Option<String>,
    close: bool,
    pics: Pics,
    /// "App is" rules' programs, by lowercase name (kept in app-paths.txt).
    app_paths: HashMap<String, Option<PathBuf>>,
    /// Site icon fetches seen finished (`favicon::FETCHED`).
    fetched: u64,
    upd: Arc<Mutex<Upd>>,
    upd_seen: Upd,
    upd_kind: update::Kind,
}

impl Settings {
    fn new() -> Settings {
        let cfg = config::load();
        crate::i18n::fetch_wanted(false);
        let saved = cfg.to_json().pretty();
        let targets = crate::browsers::detect(&cfg);
        Settings {
            th: crate::theme::resolve(&cfg),
            scroll: vec![0.0; targets.len() + 1],
            targets,
            cfg,
            saved,
            changed: None,
            section: 0,
            content_h: 0.0,
            rail_top: 0.0,
            fields: HashMap::new(),
            is_default: crate::platform::is_default(),
            checked_default: Instant::now(),
            live: None,
            status: None,
            modal: None,
            try_url: TextState::new("https://"),
            focus_next: None,
            close: false,
            pics: Pics::default(),
            app_paths: load_app_paths(),
            fetched: 0,
            upd: Arc::new(Mutex::new(Upd::Idle)),
            upd_seen: Upd::Idle,
            upd_kind: update::Kind::now(),
        }
    }

    /// An "App is" rule's program, for its icon. Found once (the app
    /// running, or installed) and remembered, so it shows when the app is
    /// closed too.
    fn app_program(&mut self, name: &str) -> Option<PathBuf> {
        let key = name.to_lowercase();
        if let Some(p) = self.app_paths.get(&key) {
            return p.clone();
        }
        let found = crate::platform::program_of(name);
        self.app_paths.insert(key, found.clone());
        if found.is_some() {
            let text: String = self.app_paths.iter().filter_map(|(k, p)| Some(format!("{k}\t{}\n", p.as_ref()?.display()))).collect();
            let _ = std::fs::create_dir_all(config::dir());
            let _ = std::fs::write(config::dir().join(APP_PATHS), text);
        }
        found
    }

    /// The glyph a rule's field leads with, and the picture over it.
    fn rule_icon(&mut self, r: &Rule, px: u32) -> Option<(&'static str, Option<Img>)> {
        if r.kind != RuleKind::Source {
            let host = crate::favicon::host_of(r.kind, &r.pattern)?;
            return Some(("globe", self.pics.site(&host, px).cloned()));
        }
        let path = self.app_program(&r.pattern.trim().to_lowercase());
        // (Linux finds the icon by the app's name alone.)
        let app = crate::platform::RunningApp { name: r.pattern.trim().to_string(), path: path.unwrap_or_default() };
        Some(("window", self.pics.running(&app, px).cloned()))
    }

    fn upd(&self) -> Upd {
        self.upd.lock().map(|u| u.clone()).unwrap_or(Upd::Idle)
    }

    /// Ask GitHub on a thread; the section shows the answer.
    fn check_update(&self) {
        if matches!(self.upd(), Upd::Checking | Upd::Installing(_)) {
            return;
        }
        let slot = self.upd.clone();
        let set = move |u: Upd| {
            if let Ok(mut g) = slot.lock() {
                *g = u;
            }
        };
        set(Upd::Checking);
        std::thread::spawn(move || {
            set(match update::check() {
                Ok(Some(r)) => Upd::Available(r),
                Ok(None) => Upd::Latest,
                Err(e) => Upd::Failed(e),
            })
        });
    }

    fn install_update(&self, rel: Release) {
        let slot = self.upd.clone();
        let set = move |u: Upd| {
            if let Ok(mut g) = slot.lock() {
                *g = u;
            }
        };
        set(Upd::Installing(rel.version.clone()));
        std::thread::spawn(move || {
            set(match update::install(&rel) {
                Ok(update::Installed::Restart(exe)) => Upd::Restart(exe),
                Ok(update::Installed::PageOpened) => Upd::Available(rel),
                Err(e) => Upd::Failed(e),
            })
        });
    }

    fn updates(&mut self, ui: &mut Ui, tok: &Tok) {
        sec(ui, tok, tr!("update.title"));
        if !self.upd_kind.checks() {
            note(ui, tok, tr!("update.store"));
            return;
        }
        srow(ui, tok, tr!("update.auto"), Some(tr!("update.auto_help")), |ui| {
            ui.switch("auto_update", &mut self.cfg.auto_update, tok);
        });
        // The version and Check now live in About; news shows here too.
        if matches!(self.upd(), Upd::Available(_) | Upd::Installing(_) | Upd::Failed(_) | Upd::Restart(_)) {
            self.update_row(ui, tok);
        }
    }

    /// Where the update stands, and its button.
    fn update_row(&mut self, ui: &mut Ui, tok: &Tok) {
        let manual = self.upd_kind == update::Kind::Manual;
        let here = update::VERSION;
        let (label, help, button): (String, Option<String>, Option<(&str, bool)>) = match self.upd() {
            Upd::Idle => (tr!("update.version", version = here), None, Some((tr!("update.check_now"), false))),
            Upd::Checking => (tr!("update.checking").into(), None, None),
            Upd::Latest => (tr!("update.latest", version = here), None, Some((tr!("update.check_now"), false))),
            Upd::Available(r) => (
                tr!("update.available", version = r.version),
                Some(if manual { tr!("update.manual_help", version = here) } else { tr!("update.restart_help", version = here) }),
                Some((if manual { tr!("update.download") } else { tr!("update.update") }, true)),
            ),
            Upd::Installing(v) => (tr!("update.installing", version = v), Some(tr!("update.installing_help").into()), None),
            Upd::Failed(e) => (tr!("update.failed").into(), Some(e), Some((tr!("update.try_again"), false))),
            Upd::Restart(_) => (tr!("update.restarting").into(), None, None),
        };
        let mut clicked = false;
        srow(ui, tok, &label, help.as_deref(), |ui| {
            if let Some((b, pri)) = button {
                clicked = ui.cbutton("update", b, None, pri, tok);
            }
        });
        if clicked {
            match self.upd() {
                Upd::Available(r) => self.install_update(r),
                _ => self.check_update(),
            }
        }
    }

    fn say(&mut self, text: impl Into<String>, err: bool) {
        self.status = Some((text.into(), err, Instant::now()));
    }

    /// Write the config if it changed; pick up what the change affects.
    fn save(&mut self) {
        self.changed = None;
        let now = self.cfg.to_json().pretty();
        if now == self.saved {
            return;
        }
        let before = crate::json::parse(&self.saved).map(|v| Config::from_json(&v)).unwrap_or_default();
        match config::save(&self.cfg) {
            Ok(()) => self.saved = now,
            Err(e) => return self.say(tr!("settings.save_failed", error = e), true),
        }
        // A new tile size or new line breaks: the picker sizes itself again.
        if before.picker_size != self.cfg.picker_size || before.new_line != self.cfg.new_line {
            let mut st = config::load_state();
            st.picker_window = None;
            let _ = config::save_state(&st);
        }
        if before.keep_in_tray != self.cfg.keep_in_tray
            && let Err(e) = crate::tray::apply(self.cfg.keep_in_tray)
        {
            self.say(e, true);
        }
        if before.theme != self.cfg.theme || before.accent != self.cfg.accent {
            self.th = crate::theme::resolve(&self.cfg);
        }
        if before.to_json().get("customBrowsers") != self.cfg.to_json().get("customBrowsers") {
            let id = self.current().map(|t| t.id.clone());
            self.targets = crate::browsers::detect(&self.cfg);
            self.scroll.resize(self.targets.len() + 1, 0.0);
            if self.section != ABOUT {
                self.section = id.and_then(|id| self.targets.iter().position(|t| t.id == id)).map_or(0, |i| i + 1);
            }
        }
    }

    fn current(&self) -> Option<&Target> {
        if self.section == ABOUT {
            return None;
        }
        self.section.checked_sub(1).and_then(|i| self.targets.get(i))
    }

    /// A text field bound to `value` (its state kept by `id`).
    fn field(&mut self, ui: &mut Ui, id: &str, value: &mut String) -> bool {
        let st = self.fields.entry(id.to_string()).or_insert_with(|| TextState::new(value));
        if !ui.focus.is_focused(id) && st.text != *value {
            st.set(value);
        }
        let changed = ui.text_field(id, st);
        if changed {
            value.clone_from(&st.text);
        }
        changed
    }
}

// --- Rows -------------------------------------------------------------------

/// A board row: `label` (and `help`, wrapped) on the left, the controls
/// `f` draws laid out right to left on the right.
fn srow(ui: &mut Ui, tok: &Tok, label: &str, help: Option<&str>, f: impl FnOnce(&mut Ui)) {
    let b = ui.bounds();
    let y = ui.cursor_y();
    let lines_max = 2;
    let h = if help.is_some_and(|t| ui.text_w(11.0, t) > b.w * 0.55) { ROW_H + 13.0 } else { ROW_H };
    let cy = y + h / 2.0;
    let ctl = FRect { x: b.x, y: cy - CTL / 2.0, w: b.w, h: CTL };
    let on = ui.enabled;
    let free = ui.area(ctl, |ui| {
        ui.lay.gap = 10.0;
        ui.row_rtl(|ui| {
            f(ui);
            ui.row_free()
        })
    });
    ui.enabled = on;
    let lw = (free - 16.0).max(40.0);
    let k = if on { 1.0 } else { 0.4 };
    let lines: Vec<String> = match help {
        Some(t) => {
            let mut l = wrap(t, lw, |s| ui.text_w(11.0, s));
            if l.len() > lines_max {
                l.truncate(lines_max);
                let last = l.pop().unwrap_or_default();
                l.push(ui.fit_text(11.0, &format!("{last}\u{2026}"), lw));
            }
            l
        }
        None => Vec::new(),
    };
    let block = 15.0 + if lines.is_empty() { 0.0 } else { 1.0 + 13.0 * lines.len() as f32 };
    let top = cy - block / 2.0;
    let x = ui.px(b.x + 2.0);
    let label = ui.fit_text(12.5, label, lw);
    ui.text_at(12.5, &label, x, ui.px(top + 7.5), tok.tx.fade(k), false);
    for (i, l) in lines.iter().enumerate() {
        ui.text_at(11.0, l, x, ui.px(top + 16.0 + 6.5 + 13.0 * i as f32), tok.tx2.fade(k), false);
    }
    ui.space(h + 2.0);
}

/// A muted paragraph (wrapped to the body).
fn note(ui: &mut Ui, tok: &Tok, text: &str) {
    let b = ui.bounds();
    let y = ui.cursor_y();
    let lines = wrap(text, b.w - 4.0, |s| ui.text_w(11.5, s));
    for (i, l) in lines.iter().enumerate() {
        ui.text_at(11.5, l, ui.px(b.x + 2.0), ui.px(y + 7.0 + 15.0 * i as f32), tok.tx2, false);
    }
    ui.space(15.0 * lines.len() as f32 + 6.0);
}

/// A section heading.
fn sec(ui: &mut Ui, tok: &Tok, s: &str) {
    ui.sec(s, tok);
}

/// A list row: its controls 8 px apart, rows 6 px apart.
fn hrow<R>(ui: &mut Ui, f: impl FnOnce(&mut Ui) -> R) -> R {
    let g = ui.lay.gap;
    let out = ui.row(|ui| {
        ui.lay.gap = 8.0;
        let out = f(ui);
        ui.lay.gap = g;
        out
    });
    ui.space(4.0);
    out
}

/// The trash button at the end of a list row.
fn del(ui: &mut Ui, tok: &Tok, id: &str) -> bool {
    ui.width(DEL_W).cbutton(id, "", Some("trash"), false, tok)
}

/// A rail item's fill (selected or hovered); its text colour, and
/// whether it was clicked.
fn rail_item(ui: &mut Ui, tok: &Tok, r: FRect, on: bool) -> (C4, bool) {
    let hov = hovered(ui, r);
    if on {
        fill_rounded(ui, r, 8.0, tok.acbg);
        let p = phys(ui, r);
        ui.fb.stroke_rounded(p, ui.px(8.0), ui.px(1.0), tok.acrg);
    } else if hov {
        fill_rounded(ui, r, 8.0, tok.hv);
    }
    let c = if on { tok.acfg } else if hov { tok.ich } else { tok.tx };
    (c, pressed(ui, r))
}

/// A rail item's icon and name.
fn rail_label(ui: &mut Ui, r: FRect, icon: &str, name: &str, c: C4) {
    let cy = r.y + r.h / 2.0;
    let s = ui.px(16.0);
    let (ix, iy) = (ui.px(r.x + 11.0), ui.px(cy) - s / 2.0);
    crate::icon_path::draw_icon(&mut ui.fb, icon, ix, iy, s, c);
    ui.text_at(12.5, name, ui.px(r.x + 38.0), ui.px(cy), c, false);
}

// --- Painting ---------------------------------------------------------------

impl Page for Settings {
    fn theme(&self) -> Theme {
        self.th
    }

    fn paint(&mut self, ui: &mut Ui, (w, h): (f32, f32)) {
        let tok = compact(ui);
        ui.enabled = self.modal.is_none();
        if let Some(id) = self.focus_next.take() {
            ui.focus.focus(&id);
        }
        fill_rect(ui, FRect { x: 0.0, y: 0.0, w, h }, tok.win);
        self.body(ui, &tok, w, h);
        self.header(ui, &tok, w);
        self.footer(ui, &tok, w, h);
        self.rail(ui, &tok, h);
        title_seam(ui, w, tok.sep);
        if self.modal.is_some() {
            ui.enabled = true;
            self.app_picker(ui, &tok, w, h);
        }
    }

    fn after(&mut self, out: Out) {
        if out.escape {
            if self.modal.is_some() {
                self.modal = None;
            } else {
                self.close = true;
            }
        }
        let now = self.cfg.to_json().pretty();
        if now != self.saved && self.changed.is_none() {
            self.changed = Some(Instant::now());
        }
        if self.close {
            self.save();
        }
    }

    fn done(&self) -> bool {
        self.close
    }

    fn tick(&mut self) -> bool {
        let mut again = false;
        if self.changed.is_some_and(|t| t.elapsed() >= SAVE_AFTER) {
            self.save();
            again = true;
        }
        // Back from the OS's Default apps page: did it take?
        if self.checked_default.elapsed() >= Duration::from_secs(2) {
            self.checked_default = Instant::now();
            let d = crate::platform::is_default();
            again |= d != self.is_default;
            self.is_default = d;
        }
        // A site icon arrived.
        let fetched = crate::favicon::FETCHED.load(std::sync::atomic::Ordering::SeqCst);
        if fetched != self.fetched {
            self.fetched = fetched;
            again = true;
        }
        if self.live.is_some_and(|t| t.elapsed() >= Duration::from_secs(1)) {
            self.live = None;
            again = true;
        }
        if self.status.as_ref().is_some_and(|s| s.2.elapsed() >= Duration::from_secs(6)) {
            self.status = None;
            again = true;
        }
        let u = self.upd();
        if u != self.upd_seen {
            if let Upd::Restart(exe) = &u {
                self.save();
                update::restart(exe);
                self.close = true;
            }
            self.upd_seen = u;
            again = true;
        }
        again
    }
}

impl Settings {
    fn rail(&mut self, ui: &mut Ui, tok: &Tok, h: f32) {
        fill_rect(ui, FRect { x: 0.0, y: 0.0, w: RAIL_W, h }, tok.side);
        line(ui, RAIL_W - 1.0, 0.0, 1.0, h, tok.sep);
        // About sits at the foot; the list above it scrolls.
        let foot = FRect { x: 10.0, y: h - 12.0 - RAIL_ITEM, w: RAIL_W - 20.0, h: RAIL_ITEM };
        let area = FRect { x: 10.0, y: 12.0, w: RAIL_W - 20.0, h: foot.y - 8.0 - 12.0 };
        // Profiles past the bottom scroll.
        let full = RAIL_PITCH + 26.0 + RAIL_PITCH * self.targets.len() as f32;
        let max = (full - area.h).max(0.0);
        if ui.input.wheel != 0 && !ui.focus.list_open() && hovered(ui, FRect { x: 0.0, y: 0.0, w: RAIL_W, h }) {
            self.rail_top = (self.rail_top - ui.input.wheel as f32 / 120.0 * RAIL_PITCH).clamp(0.0, max);
        }
        self.rail_top = self.rail_top.min(max);
        let saved = ui.input_clip;
        ui.input_clip = Some(phys(ui, FRect { x: 0.0, y: area.y, w: RAIL_W, h: area.h }));
        let mut y = area.y - self.rail_top;
        let n = self.targets.len() + 1;
        let mut pick = None;
        for i in 0..n {
            if i == 1 {
                let up = crate::i18n::upper(tr!("settings.profiles"));
                if y + 26.0 > area.y {
                    ui.text_at(10.0, &up, ui.px(area.x + 10.0), ui.px(y + 26.0 - 9.0), tok.tx3, true);
                }
                y += 26.0;
            }
            let r = FRect { x: area.x, y, w: area.w, h: RAIL_ITEM };
            y += RAIL_PITCH;
            if r.y < area.y - 1.0 || r.y1() > area.y1() + 1.0 {
                continue;
            }
            let (c, hit) = rail_item(ui, tok, r, i == self.section);
            if hit {
                pick = Some(i);
            }
            let cy = r.y + r.h / 2.0;
            let tx = r.x + 38.0;
            let tw = r.x1() - tx - 6.0;
            if i == 0 {
                rail_label(ui, r, "set-sliders", tr!("settings.general"), c);
                continue;
            }
            let t = &self.targets[i - 1];
            profile_icon(ui, &mut self.pics, t, r.x + 8.0, cy, 22.0);
            let name = t.profile.clone().unwrap_or_else(|| t.browser.clone());
            let k = if t.hidden { 0.5 } else { 1.0 };
            if t.profile.is_some() {
                let name = ui.fit_text(12.5, &name, tw);
                ui.text_at(12.5, &name, ui.px(tx), ui.px(cy - 6.5), c.fade(k), false);
                let b = ui.fit_text(10.5, &t.browser, tw);
                ui.text_at(10.5, &b, ui.px(tx), ui.px(cy + 8.0), tok.tx3.fade(k), false);
            } else {
                let name = ui.fit_text(12.5, &name, tw);
                ui.text_at(12.5, &name, ui.px(tx), ui.px(cy), c.fade(k), false);
            }
        }
        ui.input_clip = saved;
        // The same mark as the body's, just inside the divider.
        scroll_mark(ui, tok, area, full, self.rail_top, RAIL_W - 7.0);
        let (c, hit) = rail_item(ui, tok, foot, self.section == ABOUT);
        if hit {
            pick = Some(ABOUT);
        }
        rail_label(ui, foot, "info", tr!("settings.about"), c);
        // A dot when a new version is out.
        if matches!(self.upd(), Upd::Available(_)) {
            let (dx, dy) = (ui.px(foot.x1() - 14.0), ui.px(foot.y + foot.h / 2.0));
            ui.fb.fill_circle(dx, dy, ui.px(3.5), tok.acfg);
        }
        if let Some(i) = pick {
            self.section = i;
        }
    }

    fn header(&mut self, ui: &mut Ui, tok: &Tok, w: f32) {
        let hw = w - RAIL_W;
        fill_rect(ui, FRect { x: RAIL_W, y: 0.0, w: hw, h: HDR_H }, tok.win);
        line(ui, RAIL_W, HDR_H - 1.0, hw, 1.0, tok.sep);
        let x = RAIL_W + PAD_X;
        let cy = HDR_H / 2.0;
        let Some(t) = self.current().cloned() else {
            let title = if self.section == ABOUT { tr!("settings.about") } else { tr!("settings.general") };
            ui.text_at(15.0, title, ui.px(x), ui.px(cy), tok.tx, true);
            return;
        };
        profile_icon(ui, &mut self.pics, &t, x, cy, 32.0);
        let tx = x + 44.0;
        let bw = ui.cbutton_width(tr!("settings.open_browser"), true).max(120.0);
        let room = w - PAD_X - bw - 12.0 - tx;
        let name = t.profile.clone().unwrap_or_else(|| t.browser.clone());
        let name = ui.fit_text(14.0, &name, room);
        let sub = match (&t.profile, shown_email(&t)) {
            (Some(_), Some(e)) => format!("{} \u{b7} {e}", t.browser),
            (Some(_), None) => t.browser.clone(),
            (None, _) => tr!("common.browser").into(),
        };
        let sub = ui.fit_text(11.0, &sub, room);
        ui.text_at(14.0, &name, ui.px(tx), ui.px(cy - 8.0), tok.tx, true);
        ui.text_at(11.0, &sub, ui.px(tx), ui.px(cy + 9.0), tok.tx2, false);
        let r = FRect { x: w - PAD_X - bw, y: cy - CTL / 2.0, w: bw, h: CTL };
        if ui.place(r).cbutton("open_profile", tr!("settings.open_browser"), Some("set-external"), false, tok) {
            match crate::launch::open(&t, "about:blank") {
                Ok(()) => self.say(tr!("settings.opened", name = t.label()), false),
                Err(e) => self.say(e, true),
            }
        }
    }

    fn footer(&mut self, ui: &mut Ui, tok: &Tok, w: f32, h: f32) {
        let fw = w - RAIL_W;
        let y = h - FOOT_H;
        fill_rect(ui, FRect { x: RAIL_W, y, w: fw, h: FOOT_H }, tok.win);
        line(ui, RAIL_W, y, fw, 1.0, tok.sep);
        let bar = FRect { x: RAIL_W + PAD_X, y: y + (FOOT_H - CTL) / 2.0, w: fw - 2.0 * PAD_X, h: CTL };
        ui.area(bar, |ui| {
            ui.lay.gap = 16.0;
            ui.row(|ui| {
                if ui.clink("open_config", tr!("settings.open_config"), 12.0, false, tok) {
                    let _ = config::save(&self.cfg);
                    crate::platform::open_in_editor(&config::dir().join("config.json"));
                }
                if let Some((text, err, _)) = &self.status {
                    let room = ui.row_free() - 90.0;
                    let t = ui.fit_text(11.5, text, room);
                    let r = ui.alloc(Some(room), CTL);
                    let c = if *err { tok.er } else { tok.tx2 };
                    ui.text_at(11.5, &t, r.x, r.y + r.h / 2.0, c, false);
                }
            })
        });
        ui.area(bar, |ui| {
            ui.row_rtl(|ui| {
                if ui.width(button_w(ui, tr!("settings.done"), 80.0)).cbutton("close", tr!("settings.done"), None, true, tok) {
                    self.close = true;
                }
            })
        });
    }

    fn body(&mut self, ui: &mut Ui, tok: &Tok, w: f32, h: f32) {
        let vp = FRect { x: RAIL_W, y: HDR_H, w: w - RAIL_W, h: h - HDR_H - FOOT_H };
        if self.section == ABOUT {
            self.content_h = 0.0;
            return self.about(ui, tok, vp);
        }
        let sec_i = self.section.min(self.scroll.len() - 1);
        let max = (self.content_h - vp.h).max(0.0);
        if ui.input.wheel != 0 && !ui.focus.list_open() && hovered(ui, vp) {
            self.scroll[sec_i] -= ui.input.wheel as f32 / 120.0 * 48.0;
        }
        self.scroll[sec_i] = self.scroll[sec_i].clamp(0.0, max);
        let top = HDR_H + BODY_TOP - self.scroll[sec_i];
        let area = FRect { x: RAIL_W + PAD_X, y: top, w: vp.w - 2.0 * PAD_X, h: 10_000.0 };
        ui.input_clip = Some(phys(ui, vp));
        let end = ui.area(area, |ui| {
            ui.lay.gap = 2.0;
            match self.current().cloned() {
                None => self.general(ui, tok),
                Some(t) => self.profile(ui, tok, &t),
            }
            ui.cursor_y()
        });
        ui.input_clip = None;
        self.content_h = end - top + BODY_TOP + BODY_BOTTOM;
        // A scroll mark when the section is taller than the view.
        scroll_mark(ui, tok, vp, self.content_h, self.scroll[sec_i], w - 6.0);
    }

    // --- General ------------------------------------------------------------

    fn general(&mut self, ui: &mut Ui, tok: &Tok) {
        sec(ui, tok, tr!("settings.default.title"));
        let (label, help) = if self.is_default {
            (tr!("common.is_default"), tr!("settings.default.yes_help"))
        } else {
            (tr!("settings.default.no"), tr!("settings.default.no_help"))
        };
        let mut make = false;
        srow(ui, tok, label, Some(help), |ui| {
            if self.is_default {
                let r = ui.alloc(Some(24.0), CTL);
                let s = ui.px(18.0);
                crate::icon_path::draw_icon(&mut ui.fb, "check", r.x + (r.w - s) / 2.0, r.y + (r.h - s) / 2.0, s, ui.theme.success);
            } else {
                make = ui.cbutton("make_default", tr!("common.make_default"), None, true, tok);
            }
        });
        if make {
            match crate::platform::register() {
                Ok(m) => self.say(m, false),
                Err(e) => self.say(e, true),
            }
            self.is_default = crate::platform::is_default();
        }

        let mut names: Vec<String> = vec![tr!("settings.fallback.picker").into()];
        names.extend(self.targets.iter().map(|t| t.label()));
        let mut sel = self.cfg.default_target.as_ref().and_then(|id| self.targets.iter().position(|t| &t.id == id)).map_or(0, |i| i + 1);
        srow(ui, tok, tr!("settings.fallback"), Some(tr!("settings.fallback_help")), |ui| {
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            ui.width(220.0).dropdown("fallback", &refs, &mut sel);
        });
        self.cfg.default_target = sel.checked_sub(1).and_then(|i| self.targets.get(i)).map(|t| t.id.clone());

        sec(ui, tok, tr!("common.picker"));
        let mut z = SIZES.iter().position(|(v, _)| *v == self.cfg.picker_size).unwrap_or(1);
        srow(ui, tok, tr!("settings.picker.size"), Some(tr!("settings.picker.size_help")), |ui| {
            let labels: Vec<&str> = SIZES.iter().map(|(_, l)| l.get()).collect();
            ui.seg("picker_size", &labels, &mut z, tok);
        });
        self.cfg.picker_size = SIZES[z.min(SIZES.len() - 1)].0.into();
        let mut o = ORDERS.iter().position(|(v, _)| *v == self.cfg.picker_group).unwrap_or(0);
        srow(ui, tok, tr!("common.order"), Some(tr!("settings.picker.order_help")), |ui| {
            let labels: Vec<&str> = ORDERS.iter().map(|(_, l)| l.get()).collect();
            ui.seg("picker_group", &labels, &mut o, tok);
        });
        self.cfg.picker_group = ORDERS[o.min(ORDERS.len() - 1)].0.into();
        if self.cfg.picker_group == "browser" {
            self.line_breaks(ui, tok);
        }

        sec(ui, tok, tr!("settings.tray"));
        srow(ui, tok, tr!("settings.tray.keep"), Some(TRAY_HELP.get()), |ui| {
            ui.switch("keep_in_tray", &mut self.cfg.keep_in_tray, tok);
        });

        self.updates(ui, tok);

        sec(ui, tok, tr!("settings.links"));
        srow(ui, tok, tr!("settings.unwrap"), Some(tr!("settings.unwrap_help")), |ui| {
            ui.switch("unwrap", &mut self.cfg.unwrap_links, tok);
        });

        sec(ui, tok, tr!("settings.try"));
        note(ui, tok, tr!("settings.try_help"));
        let mut check = false;
        let mut open = false;
        hrow(ui, |ui| {
            let bw = ui.cbutton_width(tr!("common.open"), false) + ui.cbutton_width(tr!("settings.try.check"), false) + 2.0 * ui.lay.gap;
            let free = ui.row_free() - bw;
            ui.width(free).text_field("try_url", &mut self.try_url);
            check = ui.cbutton("try_check", tr!("settings.try.check"), None, false, tok);
            open = ui.cbutton("try_open", tr!("common.open"), None, false, tok);
        });
        if check || open {
            match crate::router::normalize_input(self.try_url.text.trim()) {
                None => self.say(tr!("settings.try.not_web"), true),
                Some(url) => {
                    let ids: Vec<String> = self.targets.iter().map(|t| t.id.clone()).collect();
                    let d = crate::router::decide(&self.cfg, &ids, &config::State::default(), &url, None, config::now());
                    let whom = d.target.as_ref().and_then(|id| self.targets.iter().find(|t| &t.id == id)).map(|t| t.label());
                    let msg = match whom {
                        Some(l) => tr!("settings.try.opens_in", name = l, reason = d.reason),
                        None => tr!("settings.try.picker", reason = d.reason),
                    };
                    self.say(msg, false);
                    if open {
                        let _ = config::save(&self.cfg);
                        if let Err(url) = crate::route(&url, None, false) {
                            crate::platform::spawn_self(&["--pick", &url]);
                        }
                    }
                }
            }
        }

        sec(ui, tok, tr!("settings.other"));
        note(ui, tok, tr!("settings.other_help"));
        let mut gone = None;
        let mut list = std::mem::take(&mut self.cfg.custom_browsers);
        for (i, b) in list.iter_mut().enumerate() {
            hrow(ui, |ui| {
                ui.width(130.0);
                self.field(ui, &format!("cb_name{i}"), &mut b.name);
                let free = ui.row_free() - 120.0 - DEL_W - 2.0 * ui.lay.gap;
                ui.width(free);
                self.field(ui, &format!("cb_path{i}"), &mut b.path);
                ui.width(120.0);
                self.field(ui, &format!("cb_args{i}"), &mut b.args);
                if del(ui, tok, &format!("cb_del{i}")) {
                    gone = Some(i);
                }
            });
        }
        if let Some(i) = gone {
            list.remove(i);
        }
        if hrow(ui, |ui| ui.cbutton("cb_add", tr!("settings.other.add"), Some("plus"), false, tok)) {
            list.push(CustomBrowser { name: tr!("settings.other.new_name").into(), path: String::new(), args: String::new() });
            self.focus_next = Some(format!("cb_path{}", list.len() - 1));
        }
        self.cfg.custom_browsers = list;

        sec(ui, tok, tr!("settings.appearance"));
        let mut list: Vec<(String, String)> = vec![(String::new(), language_name(""))];
        list.extend(crate::i18n::languages().into_iter().map(|l| (l.code.to_string(), l.name.to_string())));
        let cur = self.cfg.language.trim();
        let mut sel = list.iter().position(|(code, _)| code.eq_ignore_ascii_case(cur)).unwrap_or(0);
        let mut picked = false;
        let help = match crate::i18n::fetch_state() {
            crate::i18n::Fetch::Downloading => tr!("settings.language.downloading", name = crate::i18n::current_name()),
            crate::i18n::Fetch::Unavailable => tr!("settings.language.unavailable", name = crate::i18n::current_name()),
            crate::i18n::Fetch::Failed(error) => tr!("settings.language.failed", name = crate::i18n::current_name(), error),
            _ => tr!("settings.language_help").to_string(),
        };
        srow(ui, tok, tr!("settings.language"), Some(&help), |ui| {
            let refs: Vec<&str> = list.iter().map(|(_, name)| name.as_str()).collect();
            picked = ui.width(220.0).dropdown("language", &refs, &mut sel);
        });
        if picked {
            self.cfg.language = list[sel].0.clone();
            crate::i18n::set_language(&self.cfg.language);
            crate::i18n::fetch_wanted(true);
            // Saved now: other windows (the tray) follow it.
            self.save();
        }
        let mut t = THEMES.iter().position(|(v, _)| self.cfg.theme.eq_ignore_ascii_case(v)).unwrap_or(0);
        srow(ui, tok, tr!("settings.theme"), None, |ui| {
            let labels: Vec<&str> = THEMES.iter().map(|(_, l)| l.get()).collect();
            ui.seg("theme", &labels, &mut t, tok);
        });
        self.cfg.theme = THEMES[t.min(THEMES.len() - 1)].0.into();
        let hex = |c: C4| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b);
        let cur = self.cfg.accent.to_ascii_lowercase();
        let mut pick = None;
        srow(ui, tok, tr!("settings.accent"), None, |ui| {
            ui.lay.gap = 10.0;
            for a in crate::theme::ACCENTS.iter().rev() {
                if ui.swatch(&format!("accent_{}", a.0.to_lowercase()), Some(a.1), cur == hex(a.1), tok) {
                    pick = Some(hex(a.1));
                }
            }
            if ui.swatch("accent_default", Some(crate::theme::DARK.accent), cur.is_empty(), tok) {
                pick = Some(String::new());
            }
        });
        if let Some(p) = pick {
            self.cfg.accent = p;
        }
    }

    // --- About --------------------------------------------------------------

    /// The app, its version (and Check for updates), what it is, more apps
    /// and the fine print: Rustshot's About page.
    fn about(&mut self, ui: &mut Ui, tok: &Tok, vp: FRect) {
        let x = vp.x + PAD_X;
        let w = vp.w - 2.0 * PAD_X;
        let top = vp.y + 24.0;
        let icon = 64.0;
        let px = ui.px(icon).round() as u32;
        if let Some(img) = self.pics.logo(px) {
            super::blit(ui, img, ui.px(x), ui.px(top), false);
        }
        let tx = x + icon + 18.0;
        let tw = x + w - tx;
        ui.text_at(18.0, "Waypoint", ui.px(tx), ui.px(top + 11.0), tok.tx, true);

        // "Version 0.1.0 · Check for updates", or where the check stands.
        let vy = top + 33.0;
        let (news, link): (String, Option<&str>) = if !self.upd_kind.checks() {
            (tr!("about.store").into(), None)
        } else {
            match self.upd() {
                Upd::Idle => (String::new(), Some(tr!("about.check"))),
                Upd::Checking => (tr!("about.checking").into(), None),
                Upd::Latest => (tr!("about.latest").into(), None),
                Upd::Available(r) => (tr!("about.available", version = r.version), None),
                Upd::Installing(v) => (tr!("update.installing", version = v), None),
                // (The row below says what failed, with Try again.)
                Upd::Failed(_) => (String::new(), None),
                Upd::Restart(_) => (tr!("update.restarting").into(), None),
            }
        };
        let mut ver = tr!("about.version", version = update::VERSION);
        if link.is_some() || !news.is_empty() {
            ver.push_str(" \u{b7} ");
        }
        let vw = ui.text_w(12.0, &ver);
        ui.text_at(12.0, &ver, ui.px(tx), ui.px(vy), tok.tx2, false);
        let nx = tx + vw;
        let mut check = false;
        match link {
            Some(l) => {
                check = ui.area(FRect { x: nx, y: vy - CTL / 2.0, w: tw - vw, h: CTL }, |ui| ui.row(|ui| ui.clink("about_check", l, 12.0, false, tok)));
            }
            None => {
                let n = ui.fit_text(12.0, &news, tw - vw);
                ui.text_at(12.0, &n, ui.px(nx), ui.px(vy), tok.tx2, false);
            }
        }
        if check {
            self.check_update();
        }
        let lines = wrap(tr!("about.blurb"), tw, |s| ui.text_w(12.0, s));
        let by = vy + 20.0;
        for (i, l) in lines.iter().enumerate() {
            ui.text_at(12.0, l, ui.px(tx), ui.px(by + 17.0 * i as f32), tok.tx2, false);
        }
        let mut y = (by + 17.0 * lines.len() as f32 - 8.0).max(top + icon) + 14.0;

        // Update, Try again or Download, with its details.
        if matches!(self.upd(), Upd::Available(_) | Upd::Failed(_)) {
            ui.area(FRect { x: tx - 2.0, y, w: tw + 2.0, h: 10_000.0 }, |ui| {
                ui.lay.gap = 2.0;
                self.update_row(ui, tok);
            });
            y += ROW_H + 15.0;
        }

        y += 6.0;
        line(ui, x, y, w, 1.0, tok.sep);
        y += 26.0;
        ui.text_at(10.0, &crate::i18n::upper(tr!("about.more")), ui.px(x), ui.px(y), tok.tx3, true);
        let label = "powernapps.net";
        let lw = ui.text_w(12.0, label) + 19.0;
        let more = ui.area(FRect { x: x + w - lw.ceil(), y: y - CTL / 2.0, w: lw.ceil(), h: CTL }, |ui| ui.row(|ui| ui.clink("about_more", label, 12.0, true, tok)));
        if more && let Err(url) = crate::route(MORE_APPS, None, false) {
            crate::platform::spawn_self(&["--pick", &url]);
        }
        y += 30.0;
        ui.text_at(11.0, tr!("about.made"), ui.px(x), ui.px(y), tok.tx3, false);
        ui.text_at(11.0, tr!("about.license"), ui.px(x), ui.px(y + 17.0), tok.tx3, false);
    }

    /// Grouped by browser: which browsers start a new line of tiles in the
    /// picker, a checkbox each with the return glyph (the first browser
    /// starts one anyway).
    fn line_breaks(&mut self, ui: &mut Ui, tok: &Tok) {
        let mut names: Vec<String> = Vec::new();
        for t in &self.targets {
            if !names.contains(&t.browser) {
                names.push(t.browser.clone());
            }
        }
        if names.len() < 2 {
            return;
        }
        srow(ui, tok, tr!("settings.picker.breaks"), Some(tr!("settings.picker.breaks_help")), |_| {});
        let b = ui.bounds();
        let (mut x, mut y) = (b.x, ui.cursor_y());
        for (i, name) in names.iter().enumerate().skip(1) {
            let icon = 14.0;
            let w = (16.0 + 8.0 + ui.text_w(12.0, name) + 6.0 + icon).ceil();
            if x > b.x && x + w > b.x1() {
                (x, y) = (b.x, y + CTL + 6.0);
            }
            let mut on = self.cfg.new_line.contains(name);
            ui.area(FRect { x, y, w, h: CTL }, |ui| ui.row(|ui| ui.checkbox(&format!("new_line{i}"), name, &mut on, tok)));
            let k = if ui.enabled { 1.0 } else { 0.4 };
            let (ix, iy, is) = (ui.px(x + w - icon), ui.px(y + (CTL - icon) / 2.0), ui.px(icon));
            crate::icon_path::draw_icon(&mut ui.fb, "enter", ix, iy, is, tok.tx3.fade(k));
            if on != self.cfg.new_line.contains(name) {
                if on {
                    self.cfg.new_line.push(name.clone());
                } else {
                    self.cfg.new_line.retain(|n| n != name);
                }
            }
            x += w + 18.0;
        }
        let end = y + CTL + 10.0;
        ui.space((end - ui.cursor_y()).max(0.0));
    }

    // --- One profile --------------------------------------------------------

    fn profile(&mut self, ui: &mut Ui, tok: &Tok, t: &Target) {
        sec(ui, tok, tr!("common.picker"));
        let mut shown = !self.cfg.hidden.contains(&t.id);
        srow(ui, tok, tr!("profile.show"), Some(tr!("profile.show_help")), |ui| {
            ui.switch("shown", &mut shown, tok);
        });
        if shown == self.cfg.hidden.contains(&t.id) {
            if shown {
                self.cfg.hidden.retain(|h| h != &t.id);
            } else {
                self.cfg.hidden.push(t.id.clone());
            }
            if let Some(x) = self.targets.iter_mut().find(|x| x.id == t.id) {
                x.hidden = !shown;
            }
        }
        let mut fallback = self.cfg.default_target.as_deref() == Some(&t.id);
        srow(ui, tok, tr!("profile.fallback"), Some(tr!("profile.fallback_help")), |ui| {
            ui.switch("fallback", &mut fallback, tok);
        });
        if fallback {
            self.cfg.default_target = Some(t.id.clone());
        } else if self.cfg.default_target.as_deref() == Some(&t.id) {
            self.cfg.default_target = None;
        }

        sec(ui, tok, tr!("profile.rules"));
        note(ui, tok, tr!("profile.rules_help"));
        let mut rules = std::mem::take(&mut self.cfg.rules);
        let mut gone = None;
        let mut any = false;
        let labels: Vec<&str> = RuleKind::ALL.iter().map(|k| k.label()).collect();
        let kind_w = dropdown_w(ui, &labels, 170.0);
        // The rule routing all links now, and the seconds left.
        let now = config::now();
        let following = config::load_state().last.filter(|l| l.follow_left(now) > 0).and_then(|l| Some((l.rule.clone()?, l.follow_left(now))));
        let mut stop = false;
        for (i, r) in rules.iter_mut().enumerate() {
            if r.target != t.id {
                continue;
            }
            any = true;
            let lead = self.rule_icon(r, ui.px(16.0) as u32);
            hrow(ui, |ui| {
                ui.switch(&format!("rule_on{i}"), &mut r.enabled, tok);
                let mut k = RuleKind::ALL.iter().position(|kind| *kind == r.kind).unwrap_or(0);
                if ui.width(kind_w).dropdown(&format!("rule_kind{i}"), &labels, &mut k) {
                    r.kind = RuleKind::ALL[k];
                }
                let free = ui.row_free() - DEL_W - ui.lay.gap;
                ui.width(free);
                ui.placeholder = Some(r.kind.example());
                ui.field_icon = lead.as_ref().map(|l| l.0);
                self.field(ui, &format!("rule{i}"), &mut r.pattern);
                if let Some((_, Some(img))) = &lead {
                    field_picture(ui, img);
                }
                if del(ui, tok, &format!("rule_del{i}")) {
                    gone = Some(i);
                }
            });
            if r.kind == RuleKind::Regex && !r.pattern.is_empty() && crate::regex::Regex::new(&r.pattern).is_err() {
                let y = ui.cursor_y();
                let b = ui.bounds();
                ui.text_at(11.0, tr!("common.bad_regex"), ui.px(b.x + 50.0 + kind_w), ui.px(y + 6.0), tok.er, false);
                ui.space(16.0);
            }
            // Routing all links for a while after it, and the time left
            // while it does.
            let left = following.as_ref().filter(|(k, _)| *k == r.key()).map(|(_, s)| *s);
            let help = match left {
                Some(s) if r.route_all => tr!("profile.routing", time = mins(s)),
                _ => tr!("profile.route_help").into(),
            };
            if left.is_some() {
                self.live.get_or_insert_with(Instant::now);
            }
            // (A hand-set value shows as the nearest choice until changed.)
            let mut m = ROUTE_FOR.iter().rposition(|v| *v <= r.minutes).unwrap_or(0);
            let mut changed = false;
            srow(ui, tok, tr!("profile.route"), Some(&help), |ui| {
                if left.is_some() && r.route_all && ui.cbutton(&format!("rule_stop{i}"), tr!("profile.stop"), None, false, tok) {
                    stop = true;
                }
                let on = ui.enabled;
                ui.enabled = on && r.route_all;
                let labels: Vec<String> = ROUTE_FOR.iter().map(|&m| trn!("profile.minutes", m)).collect();
                let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
                changed = ui.width(dropdown_w(ui, &labels, 90.0)).dropdown(&format!("rule_min{i}"), &labels, &mut m);
                ui.enabled = on;
                ui.switch(&format!("rule_all{i}"), &mut r.route_all, tok);
            });
            if changed {
                r.minutes = ROUTE_FOR[m.min(ROUTE_FOR.len() - 1)];
            }
            ui.space(6.0);
        }
        if !any {
            note(ui, tok, tr!("profile.no_rules"));
        }
        if stop {
            let mut st = config::load_state();
            if let Some(l) = st.last.as_mut() {
                l.follow = 0;
            }
            let _ = config::save_state(&st);
        }
        let (mut add, mut pick) = (false, false);
        hrow(ui, |ui| {
            add = ui.cbutton("rule_add", tr!("common.add_rule"), Some("plus"), false, tok);
            pick = ui.cbutton("app_pick", tr!("profile.pick_app"), Some("window"), false, tok);
        });
        if add {
            rules.push(Rule::new(RuleKind::Domain, String::new(), t.id.clone()));
            self.focus_next = Some(format!("rule{}", rules.len() - 1));
        }
        if let Some(i) = gone {
            rules.remove(i);
            // Ids follow positions: forget the fields after it.
            self.fields.retain(|k, _| !k.starts_with("rule"));
        }
        self.cfg.rules = rules;
        if pick {
            let mut apps = crate::platform::running_apps();
            apps.retain(|a| !a.name.eq_ignore_ascii_case(crate::platform::APP_NAME));
            self.modal = Some(AppPicker { apps, search: TextState::default(), top: 0 });
            self.focus_next = Some("app_search".into());
        }
    }

    // --- The running-app chooser --------------------------------------------

    fn app_picker(&mut self, ui: &mut Ui, tok: &Tok, w: f32, h: f32) {
        let Some(m) = self.modal.as_mut() else { return };
        let (cw, ch) = (400.0, (h - 80.0).min(440.0));
        let card = FRect { x: ((w - cw) / 2.0).round(), y: ((h - ch) / 2.0).round(), w: cw, h: ch };
        ui.modal_card(card);
        // (The kit's surface is see-through: the card is opaque here.)
        fill_rounded(ui, card, 12.0, tok.win);
        let p = phys(ui, card);
        ui.fb.stroke_rounded(p, ui.px(12.0), ui.px(1.0), tok.sep);
        let pad = 20.0;
        let inner = cw - 2.0 * pad;
        ui.text_at(14.0, tr!("apps.title"), ui.px(card.x + pad), ui.px(card.y + pad + 8.0), tok.tx, true);
        let help = wrap(tr!("apps.help"), inner, |s| ui.text_w(11.5, s));
        for (i, l) in help.iter().enumerate() {
            ui.text_at(11.5, l, ui.px(card.x + pad), ui.px(card.y + pad + 28.0 + 15.0 * i as f32), tok.tx2, false);
        }
        // The search box and the list below the help's lines.
        let top = card.y + pad + 44.0 + 15.0 * (help.len().max(1) - 1) as f32;
        ui.area(FRect { x: card.x + pad, y: top, w: inner, h: CTL }, |ui| {
            ui.field_icon = Some("search");
            if ui.text_field("app_search", &mut m.search) {
                m.top = 0;
            }
        });
        let q = m.search.text.trim().to_lowercase();
        let list: Vec<&crate::platform::RunningApp> =
            m.apps.iter().filter(|a| q.is_empty() || a.name.to_lowercase().contains(&q)).collect();
        let ly = top + CTL + 10.0;
        let lh = card.y1() - pad - CTL - 12.0 - ly;
        let rh = 30.0;
        let rows = (lh / rh).floor().max(1.0) as usize;
        let max = list.len().saturating_sub(rows);
        if ui.input.wheel != 0 && hovered(ui, FRect { x: card.x, y: ly, w: cw, h: lh }) {
            m.top = if ui.input.wheel > 0 { m.top.saturating_sub(2) } else { (m.top + 2).min(max) };
        }
        m.top = m.top.min(max);
        let mut chosen = None;
        if list.is_empty() {
            let msg = if m.apps.is_empty() { tr!("apps.none") } else { tr!("apps.no_match") };
            for (i, l) in wrap(msg, inner, |s| ui.text_w(12.0, s)).iter().enumerate() {
                ui.text_at(12.0, l, ui.px(card.x + pad), ui.px(ly + rh / 2.0 + 16.0 * i as f32), tok.tx2, false);
            }
        }
        for (row, a) in list.iter().skip(m.top).take(rows).enumerate() {
            let r = FRect { x: card.x + pad - 6.0, y: ly + row as f32 * rh, w: inner + 12.0, h: rh - 2.0 };
            if hovered(ui, r) {
                fill_rounded(ui, r, 6.0, tok.hv);
            }
            if pressed(ui, r) {
                chosen = Some(a.name.clone());
            }
            // The app's own icon (loaded as its row first shows), else a window.
            let s = ui.px(16.0);
            let (ix, iy) = (ui.px(r.x + 7.5), ui.px(r.y + r.h / 2.0) - s / 2.0);
            let glyph = ui.px(15.0);
            match self.pics.running(a, s as u32) {
                Some(img) => blit(ui, img, ix, iy, false),
                None => crate::icon_path::draw_icon(&mut ui.fb, "window", ix, iy, glyph, tok.ic),
            }
            let name = ui.fit_text(12.5, &a.name, r.w - 44.0);
            ui.text_at(12.5, &name, ui.px(r.x + 32.0), ui.px(r.y + r.h / 2.0), tok.tx, false);
        }
        let bar = FRect { x: card.x + pad, y: card.y1() - pad - CTL, w: inner, h: CTL };
        let typed = m.search.text.trim().to_string();
        let mut cancel = false;
        ui.area(bar, |ui| {
            ui.lay.gap = 8.0;
            ui.row_rtl(|ui| {
                cancel = ui.width(button_w(ui, tr!("common.cancel"), 76.0)).cbutton("app_cancel", tr!("common.cancel"), None, false, tok);
                ui.enabled = !typed.is_empty();
                if ui.width(button_w(ui, tr!("common.add"), 76.0)).cbutton("app_typed", tr!("common.add"), None, list.is_empty(), tok) {
                    chosen = Some(typed.clone());
                }
                ui.enabled = true;
            })
        });
        if cancel {
            self.modal = None;
        }
        if let Some(app) = chosen {
            self.modal = None;
            if let Some(t) = self.current() {
                let name = crate::router::app_name(&app);
                let id = t.id.clone();
                self.cfg.rules.retain(|r| !(r.kind == RuleKind::Source && r.pattern.eq_ignore_ascii_case(&name)));
                self.cfg.rules.push(Rule::new(RuleKind::Source, name, id));
                self.fields.retain(|k, _| !k.starts_with("rule"));
            }
        }
    }
}

/// Where "App is" rules' programs are remembered (name, a tab, the path).
const APP_PATHS: &str = "app-paths.txt";

fn load_app_paths() -> HashMap<String, Option<PathBuf>> {
    let text = std::fs::read_to_string(config::dir().join(APP_PATHS)).unwrap_or_default();
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(k, p)| (k.to_string(), Some(PathBuf::from(p))))
        .collect()
}

/// `img` over the glyph the text field just drawn leads with.
fn field_picture(ui: &mut Ui, img: &Img) {
    let r = ui.last_alloc;
    let s = ui.px(16.0);
    let (x, y) = (r.x + ui.px(10.0), (r.y + (r.h - s) / 2.0).round());
    let bg = ui.field_fill.unwrap_or(ui.theme.field_bg);
    ui.fb.fill_rect(x as i32 - 1, y as i32 - 1, s as i32 + 2, s as i32 + 2, bg);
    blit(ui, img, x, y, false);
}

/// Show Settings until it is closed.
pub fn run() {
    update::clean_up();
    let mut s = Settings::new();
    // The daily look, or the details of a version seen before.
    if s.upd_kind.checks() && s.cfg.auto_update {
        let st = config::load_state();
        if update::known_newer().is_some() || config::now().saturating_sub(st.update_checked) >= update::DAY {
            s.check_update();
        }
    }
    run_page(&mut s, "Waypoint", W, H, false, None);
}

/// The name a `language` setting shows: the language's own, or "System
/// (Deutsch)" for the system's.
fn language_name(setting: &str) -> String {
    let langs = crate::i18n::languages();
    let name = |code: &str| langs.iter().find(|l| l.code.eq_ignore_ascii_case(code)).map(|l| l.name);
    match name(setting.trim()) {
        Some(n) if !setting.trim().is_empty() => n.to_string(),
        _ => tr!("settings.language.system", name = name(crate::i18n::system_language()).unwrap_or("English")),
    }
}

/// "3 min" or "45 s".
fn mins(secs: u64) -> String {
    if secs >= 60 { trn!("profile.minutes", secs.div_ceil(60)) } else { trn!("profile.seconds", secs) }
}


/// Tests (the Store's screenshots): Settings over `targets` and `cfg`, on
/// rail item `section` (0: General), as the Store build draws it.
#[cfg(all(test, windows))]
pub(super) fn shot(targets: Vec<Target>, cfg: Config, section: usize, k: f32) -> crate::pixbuf::PixBuf {
    let mut p = Settings::new();
    p.scroll = vec![0.0; targets.len() + 1];
    p.targets = targets;
    p.saved = cfg.to_json().pretty();
    p.cfg = cfg;
    p.section = section;
    p.is_default = true;
    p.upd_kind = update::Kind::Store;
    let mut s = super::sim::Sim::new(p, W, H, k);
    s.frame();
    std::mem::take(&mut s.img)
}

// (The made-up home has Linux browsers.)
#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::super::sim::Sim;
    use super::*;
    use crate::testenv;
    use crate::wind::key;

    fn settings() -> Sim<Settings> {
        Sim::new(Settings::new(), W, H, 1.0)
    }

    /// Scroll the body until control `id` is in view.
    fn reveal(s: &mut Sim<Settings>, id: &str) {
        for _ in 0..40 {
            let r = s.rect(id).unwrap_or_else(|| panic!("no {id}"));
            if r.y >= HDR_H && r.y1() <= H as f32 - FOOT_H {
                return;
            }
            let d = if r.y < HDR_H { 120 } else { -120 };
            s.wheel(d, 500.0, 300.0);
        }
        panic!("{id} stays out of view");
    }

    fn click(s: &mut Sim<Settings>, id: &str) {
        reveal(s, id);
        s.click_id(id);
    }

    /// Pick item `n` of dropdown `id` with the keyboard.
    fn choose(s: &mut Sim<Settings>, id: &str, n: usize) {
        click(s, id);
        s.key(key::HOME);
        for _ in 0..n {
            s.key(key::DOWN);
        }
        s.key(key::RETURN);
    }

    /// Click segment `n` of `of` in segmented control `id`.
    fn seg(s: &mut Sim<Settings>, id: &str, n: usize, of: usize) {
        reveal(s, id);
        let r = s.rect(id).unwrap();
        s.click(r.x + r.w * (n as f32 + 0.5) / of as f32, r.y + r.h / 2.0);
    }

    /// The rail item `i` (0: General; 1..: profiles).
    fn rail(s: &mut Sim<Settings>, i: usize) {
        let y = if i == 0 { 12.0 } else { 12.0 + RAIL_PITCH + 26.0 + RAIL_PITCH * (i - 1) as f32 };
        s.click(100.0, y + RAIL_ITEM / 2.0);
    }

    fn about(s: &mut Sim<Settings>) {
        s.click(100.0, H as f32 - 12.0 - RAIL_ITEM / 2.0);
    }

    /// Wait for the update thread, then draw what it found.
    fn settle_update(s: &mut Sim<Settings>) {
        for _ in 0..200 {
            if !matches!(s.page.upd(), Upd::Checking | Upd::Installing(_)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        s.tick();
    }

    /// Save now (as the timer would).
    fn save_now(s: &mut Sim<Settings>) -> Config {
        s.page.changed = Some(Instant::now() - Duration::from_secs(1));
        s.tick();
        config::load()
    }

    #[test]
    fn general_draws_cleanly_and_saves_its_choices() {
        let _g = testenv::lock();
        let mut s = settings();
        let p = s.problems();
        assert!(p.is_empty(), "{p:?}");
        s.save("settings-general");
        choose(&mut s, "fallback", 2);
        seg(&mut s, "picker_size", 2, 3);
        seg(&mut s, "picker_group", 1, 2);
        click(&mut s, "unwrap");
        click(&mut s, "auto_update");
        seg(&mut s, "theme", 2, 3);
        assert!(s.page.th.dark);
        click(&mut s, "accent_default");
        let c = save_now(&mut s);
        assert_eq!(c.default_target.as_deref(), Some("chrome:Profile 1"));
        assert_eq!((c.picker_size.as_str(), c.picker_group.as_str(), c.theme.as_str()), ("large", "name", "dark"));
        assert!(!c.unwrap_links && !c.auto_update);
        let p = s.problems();
        assert!(p.is_empty(), "{p:?}");
        s.save("settings-general-dark");
        // Back to the picker: an accent, light, and no fallback.
        let sw = crate::theme::ACCENTS.first().map(|a| format!("accent_{}", a.0.to_lowercase())).unwrap();
        click(&mut s, &sw);
        seg(&mut s, "theme", 1, 3);
        choose(&mut s, "fallback", 0);
        let c = save_now(&mut s);
        assert!(!c.accent.is_empty() && c.theme == "light" && c.default_target.is_none());
    }

    #[test]
    fn make_default_uses_the_desktop_tools() {
        let _g = testenv::lock();
        let mut s = settings();
        assert!(!s.page.is_default);
        click(&mut s, "make_default");
        assert!(s.page.is_default);
        assert!(s.page.status.as_ref().unwrap().0.contains("default browser"));
        assert_eq!(config::load_state().previous_default.as_deref(), Some("firefox.desktop"));
        // It drops back when another browser takes over (checked every 2 s).
        crate::platform::unregister().unwrap();
        s.page.checked_default = Instant::now() - Duration::from_secs(3);
        assert!(s.tick());
        assert!(!s.page.is_default);
    }

    #[cfg(not(windows))]
    #[test]
    fn keep_in_tray_adds_and_removes_the_login_item() {
        let _g = testenv::lock();
        let mut s = settings();
        click(&mut s, "keep_in_tray");
        save_now(&mut s);
        assert_eq!(testenv::launched(1), vec!["waypoint --tray"]);
        let item = crate::tray::autostart::file().unwrap();
        assert!(item.is_file());
        click(&mut s, "keep_in_tray");
        save_now(&mut s);
        assert!(!item.exists());
    }

    #[test]
    fn try_a_link() {
        let _g = testenv::lock();
        let mut c = Config::default();
        c.rules.push(Rule::new(RuleKind::Domain, "github.com".into(), "firefox:dev".into()));
        config::save(&c).unwrap();
        let mut s = settings();
        click(&mut s, "try_url");
        s.key(key::END);
        s.type_text("github.com/x");
        click(&mut s, "try_check");
        assert!(s.page.status.as_ref().unwrap().0.starts_with("Opens in dev"), "{:?}", s.page.status);
        s.page.try_url = TextState::new("https://example.com");
        click(&mut s, "try_check");
        assert!(s.page.status.as_ref().unwrap().0.starts_with("Shows the picker"));
        s.page.try_url = TextState::new("not a link");
        click(&mut s, "try_check");
        assert_eq!(s.page.status.as_ref().unwrap(), &("That is not a web link".to_string(), true, s.page.status.as_ref().unwrap().2));
        s.page.try_url = TextState::new("https://github.com/y");
        click(&mut s, "try_open");
        assert_eq!(testenv::launched(1), vec!["firefox -P dev https://github.com/y"]);
        s.page.try_url = TextState::new("https://example.com/z");
        click(&mut s, "try_open");
        assert_eq!(testenv::launched(2)[1], "waypoint --pick https://example.com/z");
        // The line in the footer goes after a while.
        s.page.status.as_mut().unwrap().2 = Instant::now() - Duration::from_secs(7);
        assert!(s.tick());
        assert!(s.page.status.is_none());
    }

    #[test]
    fn other_browsers_are_added_edited_and_removed() {
        let _g = testenv::lock();
        let mut s = settings();
        let before = s.page.targets.len();
        click(&mut s, "cb_add");
        assert!(s.focus.is_focused("cb_path0"));
        s.type_text("/opt/mybrowser/run");
        click(&mut s, "cb_args0");
        s.type_text("--new {url}");
        let c = save_now(&mut s);
        assert_eq!(c.custom_browsers[0].path, "/opt/mybrowser/run");
        assert_eq!(c.custom_browsers[0].args, "--new {url}");
        assert_eq!(s.page.targets.len(), before + 1);
        assert!(s.page.targets.iter().any(|t| t.id == "custom:My browser"));
        click(&mut s, "cb_del0");
        let c = save_now(&mut s);
        assert!(c.custom_browsers.is_empty());
        assert_eq!(s.page.targets.len(), before);
    }

    #[test]
    fn a_profile_page_and_its_rules() {
        let _g = testenv::lock();
        let mut s = settings();
        rail(&mut s, 2);
        assert_eq!(s.page.current().unwrap().id, "chrome:Profile 1");
        let p = s.problems();
        assert!(p.is_empty(), "{p:?}");
        // Hide it, make it the fallback.
        click(&mut s, "shown");
        click(&mut s, "fallback");
        let c = save_now(&mut s);
        assert_eq!(c.hidden, vec!["chrome:Profile 1"]);
        assert_eq!(c.default_target.as_deref(), Some("chrome:Profile 1"));
        click(&mut s, "shown");
        click(&mut s, "fallback");
        // A rule: URL contains, routing all links for 5 minutes.
        click(&mut s, "rule_add");
        assert!(s.focus.is_focused("rule0"));
        s.type_text("app.kiro.dev/signin");
        choose(&mut s, "rule_kind0", 1);
        click(&mut s, "rule_all0");
        choose(&mut s, "rule_min0", 2);
        click(&mut s, "rule_on0");
        let c = save_now(&mut s);
        assert!(c.hidden.is_empty() && c.default_target.is_none());
        let r = &c.rules[0];
        assert_eq!((r.kind, r.pattern.as_str(), r.target.as_str()), (RuleKind::ALL[1], "app.kiro.dev/signin", "chrome:Profile 1"));
        assert!(r.route_all && !r.enabled);
        assert_eq!(r.minutes, 5);
        s.save("settings-profile");
        // A bad regular expression says so.
        choose(&mut s, "rule_kind0", RuleKind::ALL.iter().position(|k| *k == RuleKind::Regex).unwrap());
        s.page.cfg.rules[0].pattern = "(".into();
        s.frame();
        // Gone again.
        click(&mut s, "rule_del0");
        assert!(save_now(&mut s).rules.is_empty());
        // Another profile; the header opens the browser.
        rail(&mut s, 4);
        assert_eq!(s.page.current().unwrap().id, "firefox:dev");
        s.click_id("open_profile");
        assert_eq!(testenv::launched(1), vec!["firefox -P dev about:blank"]);
        rail(&mut s, 0);
        assert!(s.page.current().is_none());
    }

    #[test]
    fn a_routing_rule_shows_the_time_left_and_stops() {
        let _g = testenv::lock();
        let mut c = Config::default();
        let mut r = Rule::new(RuleKind::Source, "kiro".into(), "chrome:Default".into());
        r.route_all = true;
        let key = r.key();
        c.rules.push(r);
        config::save(&c).unwrap();
        config::remember_last("chrome:Default", Some("kiro"), 90, Some(key));
        let mut s = settings();
        rail(&mut s, 1);
        assert!(s.has("rule_stop0"));
        assert!(s.page.live.is_some());
        s.page.live = Some(Instant::now() - Duration::from_secs(2));
        assert!(s.tick());
        click(&mut s, "rule_stop0");
        s.frame();
        assert_eq!(config::load_state().last.unwrap().follow, 0);
        assert_eq!((mins(90), mins(45)), ("2 min".to_string(), "45 s".to_string()));
    }

    #[test]
    fn pick_a_running_app() {
        let _g = testenv::lock();
        let mut s = settings();
        rail(&mut s, 1);
        click(&mut s, "app_pick");
        assert!(s.page.modal.is_some());
        s.page.modal.as_mut().unwrap().apps = (0..30).map(|i| format!("App {i:02}").as_str().into()).collect();
        s.frame();
        s.save("settings-app-picker");
        s.wheel(-240, 390.0, 280.0);
        assert!(s.page.modal.as_ref().unwrap().top > 0);
        s.wheel(240, 390.0, 280.0);
        s.type_text("app 07");
        assert_eq!(s.page.modal.as_ref().unwrap().top, 0);
        // The one match, clicked.
        s.click(390.0, (H as f32 - (H as f32 - 80.0).min(440.0)) / 2.0 + 20.0 + 44.0 + CTL + 10.0 + 14.0);
        assert!(s.page.modal.is_none());
        let c = save_now(&mut s);
        assert_eq!((c.rules[0].kind, c.rules[0].pattern.as_str()), (RuleKind::Source, "app 07"));
        // Typed by hand; Cancel; Esc.
        click(&mut s, "app_pick");
        s.page.modal.as_mut().unwrap().apps.clear();
        s.type_text("Kiro");
        s.click_id("app_typed");
        assert!(save_now(&mut s).rules.iter().any(|r| r.pattern == "kiro"));
        click(&mut s, "app_pick");
        s.click_id("app_cancel");
        assert!(s.page.modal.is_none());
        click(&mut s, "app_pick");
        s.key(key::ESCAPE);
        assert!(s.page.modal.is_none() && !s.done());
    }

    #[test]
    fn about_page_and_updates() {
        let _g = testenv::lock();
        let mut s = settings();
        s.page.upd_kind = update::Kind::Manual;
        about(&mut s);
        assert_eq!(s.page.section, ABOUT);
        let p = s.problems();
        assert!(p.is_empty(), "{p:?}");
        s.save("settings-about");
        s.click_id("about_more");
        assert_eq!(testenv::launched(1), vec!["waypoint --pick https://powernapps.net/r/waypoint"]);
        // No network: the check fails, and says so.
        let feed_at = testenv::root().join("www/api.github.com/repos/nappsllc/waypoint/releases/latest");
        std::fs::create_dir_all(&feed_at).unwrap();
        s.click_id("about_check");
        settle_update(&mut s);
        assert!(matches!(s.page.upd(), Upd::Failed(_)), "{:?}", s.page.upd());
        std::fs::remove_dir_all(&feed_at).unwrap();
        // Up to date.
        let feed = format!(r#"{{"tag_name":"v{}","assets":[]}}"#, update::VERSION);
        testenv::serve("https://api.github.com/repos/nappsllc/waypoint/releases/latest", feed.as_bytes());
        s.click_id("update");
        settle_update(&mut s);
        assert_eq!(s.page.upd(), Upd::Latest);
        // A newer one: a dot on About; Download opens the release page here.
        testenv::serve("https://api.github.com/repos/nappsllc/waypoint/releases/latest", br#"{"tag_name":"v99.0.0","assets":[]}"#);
        *s.page.upd.lock().unwrap() = Upd::Idle;
        s.frame();
        s.click_id("about_check");
        settle_update(&mut s);
        assert!(matches!(s.page.upd(), Upd::Available(_)));
        s.save("settings-about-update");
        rail(&mut s, 0);
        click(&mut s, "update");
        settle_update(&mut s);
        assert!(testenv::launched(2).iter().any(|l| l.starts_with("xdg-open https://github.com/nappsllc/waypoint/releases")));
        // The Store build has nothing to check.
        s.page.upd_kind = update::Kind::Store;
        about(&mut s);
        let p = s.problems();
        assert!(p.is_empty(), "{p:?}");
        rail(&mut s, 0);
    }

    #[test]
    fn footer_done_esc_and_the_config_file() {
        let _g = testenv::lock();
        let mut s = settings();
        s.click_id("open_config");
        assert!(testenv::launched(1)[0].starts_with("xdg-open ") && testenv::launched(1)[0].ends_with("config.json"));
        s.page.cfg.picker_size = "small".into();
        s.click_id("close");
        assert!(s.done());
        assert_eq!(config::load().picker_size, "small");
        let mut s = settings();
        s.key(key::ESCAPE);
        assert!(s.done());
    }

    #[test]
    fn a_tall_rail_scrolls() {
        let _g = testenv::lock();
        let c = Config {
            custom_browsers: (0..14).map(|i| CustomBrowser { name: format!("B{i}"), path: "/x".into(), args: String::new() }).collect(),
            ..Config::default()
        };
        config::save(&c).unwrap();
        let mut s = settings();
        s.wheel(-120 * 6, 100.0, 300.0);
        assert!(s.page.rail_top > 0.0);
        s.wheel(120 * 6, 100.0, 300.0);
        assert_eq!(s.page.rail_top, 0.0);
    }

    /// The wheel over an open dropdown list scrolls the list, not the page.
    #[test]
    fn an_open_list_takes_the_wheel() {
        let _g = testenv::lock();
        let c = Config {
            custom_browsers: (0..30).map(|i| CustomBrowser { name: format!("B{i}"), path: "/x".into(), args: String::new() }).collect(),
            ..Config::default()
        };
        config::save(&c).unwrap();
        let mut s = settings();
        click(&mut s, "fallback");
        assert!(s.focus.list_open());
        let (page, rail) = (s.page.scroll[0], s.page.rail_top);
        let r = s.rect("fallback").unwrap();
        s.wheel(-120 * 3, r.x + 20.0, H as f32 / 2.0);
        assert!(s.focus.list_open());
        assert_eq!((s.page.scroll[0], s.page.rail_top), (page, rail), "the page stays put");
        // Closed again (a press on the header), the wheel scrolls the page.
        s.click(RAIL_W + 20.0, HDR_H / 2.0);
        assert!(!s.focus.list_open());
        s.wheel(-120 * 3, 500.0, 300.0);
        assert!(s.page.scroll[0] > page);
    }

    #[test]
    fn opened_by_hand_the_first_time_the_welcome_comes_first() {
        let _g = testenv::lock();
        let mut st = config::load_state();
        st.update_checked = 0;
        config::save_state(&st).unwrap();
        assert!(!config::load_state().welcomed);
    }

    /// Every page of Settings, its lists and its sheets fit in every
    /// language (and the pseudo-languages): no label cut, no text past
    /// the edge or over other text, scrolled top to bottom.
    #[test]
    fn fits_in_every_language() {
        let _g = testenv::lock();
        let mut cfg = Config::default();
        for (i, kind) in RuleKind::ALL.into_iter().enumerate() {
            let mut r = Rule::new(kind, format!("example{i}.com"), "chrome:Profile 1".into());
            r.route_all = kind == RuleKind::Source;
            cfg.rules.push(r);
        }
        cfg.rules.push(Rule::new(RuleKind::Regex, "(".into(), "chrome:Profile 1".into()));
        config::save(&cfg).unwrap();
        let check = |s: &mut Sim<Settings>, what: &str, lang: &str| {
            let mut p = s.problems();
            if !p.is_empty() {
                // A font another test thread found mid-frame can change a
                // width between measuring and drawing: a real cut stays.
                crate::text::wait_fonts();
                s.frame();
                p = s.problems();
            }
            assert!(p.is_empty(), "{lang} {what}: {p:#?}");
        };
        for lang in crate::ui::preview::langs() {
            crate::i18n::with_lang(lang, || {
                let mut s = settings();
                check(&mut s, "general", lang);
                for i in 0..30 {
                    s.wheel(-120, 500.0, 300.0);
                    check(&mut s, &format!("general, scrolled {i}"), lang);
                }
                click(&mut s, "language");
                assert!(s.page.cfg.language.is_empty(), "opening the list picks nothing");
                check(&mut s, "languages", lang);
                s.key(key::END);
                check(&mut s, "languages, at the end", lang);
                s.key(key::ESCAPE);
                for st in
                    [Upd::Available(Release { version: "9.9.9".into(), assets: vec![] }), Upd::Failed("x".into()), Upd::Installing("9.9.9".into())]
                {
                    *s.page.upd.lock().unwrap() = st;
                    s.frame();
                    check(&mut s, "an update", lang);
                    about(&mut s);
                    check(&mut s, "about, an update", lang);
                    rail(&mut s, 0);
                }
                *s.page.upd.lock().unwrap() = Upd::Idle;
                about(&mut s);
                check(&mut s, "about", lang);
                rail(&mut s, 2);
                check(&mut s, "a profile", lang);
                for i in 0..20 {
                    s.wheel(-120, 500.0, 300.0);
                    check(&mut s, &format!("a profile, scrolled {i}"), lang);
                }
                s.page.modal = Some(AppPicker { apps: vec!["Slack".into(), "Kiro".into()], search: TextState::default(), top: 0 });
                s.frame();
                check(&mut s, "apps", lang);
                s.page.modal.as_mut().unwrap().search = TextState::new("zzz");
                s.frame();
                check(&mut s, "apps, no match", lang);
                s.page.modal.as_mut().unwrap().apps.clear();
                s.frame();
                check(&mut s, "apps, none", lang);
                s.save(&format!("lang/{lang}/settings"));
            });
        }
    }
}
