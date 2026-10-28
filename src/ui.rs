//! The windows: the quick profile picker and settings. Plain FLTK, custom drawn.

use crate::browsers::{self, Target};
use crate::config::{self, Config, CustomBrowser, Rule, RuleKind};
use crate::{launch, platform, router};
use fltk::{
    app,
    browser::HoldBrowser,
    button::{Button, CheckButton, RadioButton},
    draw,
    enums::{Align, CallbackTrigger, Color, Event, Font, FrameType, Key, Shortcut},
    frame::Frame,
    group::{Flex, Pack, PackType, Scroll, ScrollType},
    image::{PngImage, RgbImage},
    input::{Input, MultilineInput},
    menu::{Choice, MenuFlag},
    misc::Spinner,
    prelude::*,
    widget::Widget,
    window::Window,
};
use std::cell::RefCell;
use std::rc::Rc;

const ICON: &[u8] = include_bytes!("../assets/icon-256.png");

type Rgb = (u8, u8, u8);

#[derive(Clone, Copy)]
struct Theme {
    bg: Rgb,
    panel: Rgb,
    text: Rgb,
    weak: Rgb,
    border: Rgb,
    accent: Rgb,
    hover: Rgb,
    input: Rgb,
    error: Rgb,
    good: Rgb,
}

fn c(rgb: Rgb) -> Color {
    Color::from_rgb(rgb.0, rgb.1, rgb.2)
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

fn hex(s: &str) -> Rgb {
    let n = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0x5b6cf0);
    ((n >> 16) as u8, (n >> 8) as u8, n as u8)
}

fn setup() -> (app::App, Theme) {
    let a = app::App::default();
    let t = if platform::is_dark() {
        Theme {
            bg: (0x1f, 0x20, 0x24),
            panel: (0x27, 0x29, 0x2e),
            text: (0xe8, 0xe9, 0xec),
            weak: (0x9a, 0x9f, 0xa8),
            border: (0x3a, 0x3d, 0x44),
            accent: (0x7c, 0x8a, 0xff),
            hover: (0x33, 0x36, 0x48),
            input: (0x2d, 0x2f, 0x35),
            error: (0xff, 0x7b, 0x72),
            good: (0x5f, 0xd0, 0x7a),
        }
    } else {
        Theme {
            bg: (0xfa, 0xfa, 0xfc),
            panel: (0xf1, 0xf2, 0xf6),
            text: (0x1f, 0x23, 0x28),
            weak: (0x6b, 0x72, 0x80),
            border: (0xdd, 0xe0, 0xe6),
            accent: (0x5b, 0x6c, 0xf0),
            hover: (0xe9, 0xec, 0xfd),
            input: (0xff, 0xff, 0xff),
            error: (0xc9, 0x2a, 0x2a),
            good: (0x2b, 0x8a, 0x3e),
        }
    };
    app::set_scheme(app::Scheme::Gtk);
    app::background(t.bg.0, t.bg.1, t.bg.2);
    app::background2(t.input.0, t.input.1, t.input.2);
    app::foreground(t.text.0, t.text.1, t.text.2);
    app::set_selection_color(t.accent.0, t.accent.1, t.accent.2);
    app::set_color(Color::Inactive, t.weak.0, t.weak.1, t.weak.2);
    app::set_visible_focus(false);
    #[cfg(windows)]
    {
        Font::set_font(Font::Helvetica, " Segoe UI");
        Font::set_font(Font::HelveticaBold, "BSegoe UI");
    }
    app::set_font_size(14);
    (a, t)
}

/// Anti-aliased filled circle as an image (FLTK's own circles are jagged).
fn circle_image(rgb: Rgb, size: i32) -> Option<RgbImage> {
    let s = size as usize;
    let mut buf = vec![0u8; s * s * 4];
    let r = size as f32 / 2.0;
    for y in 0..s {
        for x in 0..s {
            let dx = x as f32 + 0.5 - r;
            let dy = y as f32 + 0.5 - r;
            let cover = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            let i = (y * s + x) * 4;
            buf[i..i + 4].copy_from_slice(&[rgb.0, rgb.1, rgb.2, (cover * 255.0) as u8]);
        }
    }
    RgbImage::new(&buf, size, size, fltk::enums::ColorDepth::Rgba8).ok()
}

fn initial(t: &Target) -> String {
    let name = t.profile.as_deref().unwrap_or(&t.browser);
    name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase().to_string()
}

fn title(t: &Target) -> &str {
    t.profile.as_deref().unwrap_or(&t.browser)
}

fn subtitle(t: &Target) -> String {
    match (&t.profile, &t.email) {
        (Some(_), Some(e)) => format!("{} \u{b7} {e}", t.browser),
        (Some(_), None) => t.browser.clone(),
        (None, _) => "Browser".into(),
    }
}

/// Draws a profile avatar: coloured disc plus initial.
fn draw_avatar(img: &mut Option<RgbImage>, t: &Target, x: i32, y: i32, size: i32) {
    if let Some(img) = img {
        img.draw(x, y, size, size);
    } else {
        draw::set_draw_color(c(hex(&t.color)));
        draw::draw_pie(x, y, size, size, 0.0, 360.0);
    }
    draw::set_draw_color(Color::White);
    draw::set_font(Font::HelveticaBold, (size as f32 * 0.48) as i32);
    draw::draw_text2(&initial(t), x, y, size, size, Align::Center);
}

/// Text that FLTK would otherwise treat as `@symbol` / `&shortcut` markup.
fn plain(s: &str) -> String {
    s.replace('@', "@@").replace('&', "&&")
}

fn menu_item(s: &str) -> String {
    plain(s).replace('/', "\\/").replace('_', "\\_")
}

fn label(text: &str, size: i32, color: Rgb, bold: bool) -> Frame {
    let mut f = Frame::default().with_label(&plain(text));
    f.set_label_size(size);
    f.set_label_color(c(color));
    f.set_label_font(if bold { Font::HelveticaBold } else { Font::Helvetica });
    f.set_align(Align::Left | Align::Inside | Align::Clip);
    f
}

fn style_button(b: &mut impl ButtonExt, t: &Theme, primary: bool) {
    b.set_frame(FrameType::RFlatBox);
    b.set_down_frame(FrameType::RFlatBox);
    b.clear_visible_focus();
    if primary {
        b.set_color(c(t.accent));
        b.set_selection_color(c(mix(t.accent, (0, 0, 0), 0.15)));
        b.set_label_color(Color::White);
    } else {
        b.set_color(c(mix(t.panel, t.border, 0.5)));
        b.set_selection_color(c(t.border));
        b.set_label_color(c(t.text));
    }
}

fn button(text: &str, t: &Theme, primary: bool) -> Button {
    let mut b = Button::default().with_label(&plain(text));
    style_button(&mut b, t, primary);
    b
}

fn style_input(i: &mut impl InputExt, t: &Theme) {
    i.set_frame(FrameType::FlatBox);
    i.set_color(c(t.input));
    i.set_text_color(c(t.text));
    i.set_selection_color(c(mix(t.accent, t.input, 0.6)));
    i.set_cursor_color(c(t.text));
    i.set_text_size(14);
    i.set_trigger(CallbackTrigger::Changed);
}

fn icon_image() -> Option<PngImage> {
    PngImage::from_data(ICON).ok()
}

// ---------------------------------------------------------------- picker

#[derive(PartialEq, Clone, Copy)]
enum Remember {
    Once,
    Site,
    App,
}

struct PickState {
    url: String,
    host: String,
    source: Option<String>,
    targets: Vec<Target>,
    selected: usize,
    scroll: usize,
    remember: Remember,
}

const ROW: i32 = 50;
const MAX_ROWS: usize = 8;

impl PickState {
    /// Opens the link; `Err` carries a message to show.
    fn choose(&self, i: usize) -> Result<(), String> {
        let t = self.targets.get(i).ok_or("No such browser")?;
        launch::open(t, &self.url)?;
        config::remember_last(&t.id, self.source.as_deref());
        let rule = match self.remember {
            Remember::Site if !self.host.is_empty() => {
                Some((RuleKind::Domain, self.host.trim_start_matches("www.").to_string()))
            }
            Remember::App => self.source.clone().map(|s| (RuleKind::Source, s)),
            _ => None,
        };
        if let Some((kind, pattern)) = rule {
            let mut cfg = config::load();
            cfg.rules.retain(|r| !(r.kind == kind && r.pattern.eq_ignore_ascii_case(&pattern)));
            cfg.rules.push(Rule { kind, pattern, target: t.id.clone(), enabled: true });
            config::save(&cfg)?;
        }
        Ok(())
    }
}

pub fn run_picker(url: String, source: Option<String>) {
    let (a, th) = setup();
    let cfg = config::load();
    let targets: Vec<Target> = browsers::detect(&cfg).into_iter().filter(|t| !t.hidden).collect();
    let rows = targets.len().clamp(1, MAX_ROWS) as i32;
    let host = router::host_of(&url);
    let st = Rc::new(RefCell::new(PickState {
        url: url.clone(),
        host: host.clone(),
        source: source.clone(),
        targets,
        selected: 0,
        scroll: 0,
        remember: Remember::Once,
    }));

    const W: i32 = 460;
    let top = if source.is_some() { 82 } else { 66 };
    let list_h = rows * ROW;
    let h = top + list_h + 108;
    let mut win = Window::default().with_size(W, h).with_label("Open link with\u{2026}").center_screen();
    win.set_border(false);
    win.set_color(c(th.bg));

    // Thin outline, since the window has no frame.
    let mut outline = Frame::new(0, 0, W, h, None);
    outline.set_frame(FrameType::BorderBox);
    outline.set_color(c(th.border));

    let mut f = label(if host.is_empty() { "Local file" } else { &host }, 18, th.text, true);
    f.resize(18, 14, W - 140, 26);
    let mut f = label(&url, 12, th.weak, false);
    f.resize(18, 40, W - 36, 18);
    f.set_tooltip(&url);
    if let Some(s) = &source {
        let mut f = label(&format!("from {s}"), 12, th.accent, true);
        f.resize(18, 58, W - 36, 18);
    }
    let mut copy = button("Copy", &th, false);
    copy.resize(W - 112, 14, 58, 26);
    copy.set_label_size(12);
    copy.set_tooltip("Copy link");
    copy.set_callback({
        let url = url.clone();
        move |_| app::copy(&url)
    });
    let mut close = button("\u{d7}", &th, false);
    close.resize(W - 48, 14, 30, 26);
    close.set_tooltip("Cancel (Esc)");
    close.set_callback(|_| app::quit());

    // The list of profiles, drawn by hand.
    let mut list = Widget::new(12, top, W - 24, list_h, None);
    let avatars: Vec<Option<RgbImage>> = st.borrow().targets.iter().map(|t| circle_image(hex(&t.color), 30)).collect();
    let avatars = Rc::new(RefCell::new(avatars));
    list.draw({
        let st = st.clone();
        let avatars = avatars.clone();
        move |w| {
            let s = st.borrow();
            let mut av = avatars.borrow_mut();
            draw::push_clip(w.x(), w.y(), w.w(), w.h());
            if s.targets.is_empty() {
                draw::set_draw_color(c(th.weak));
                draw::set_font(Font::Helvetica, 14);
                draw::draw_text2("No browsers found. Add one in Settings.", w.x(), w.y(), w.w(), ROW, Align::Center);
            }
            for (row, i) in (s.scroll..s.targets.len()).enumerate().take(MAX_ROWS) {
                let t = &s.targets[i];
                let y = w.y() + row as i32 * ROW;
                if i == s.selected {
                    draw::set_draw_color(c(th.hover));
                    draw::draw_rounded_rectf(w.x(), y + 2, w.w(), ROW - 4, 8);
                }
                draw_avatar(&mut av[i], t, w.x() + 10, y + 10, 30);
                draw::set_draw_color(c(th.text));
                draw::set_font(Font::HelveticaBold, 14);
                draw::draw_text2(&plain(title(t)), w.x() + 52, y + 7, w.w() - 90, 20, Align::Left | Align::Inside);
                draw::set_draw_color(c(th.weak));
                draw::set_font(Font::Helvetica, 12);
                draw::draw_text2(&plain(&subtitle(t)), w.x() + 52, y + 26, w.w() - 90, 16, Align::Left | Align::Inside);
                if i < 9 {
                    draw::set_font(Font::Courier, 12);
                    draw::draw_text2(&(i + 1).to_string(), w.x() + w.w() - 30, y, 20, ROW, Align::Center);
                }
            }
            draw::pop_clip();
        }
    });

    let mut error = label("", 12, th.error, false);
    error.resize(18, top + list_h + 46, W - 36, 18);

    // "Remember" choices.
    let mut x = 18;
    let ry = top + list_h + 10;
    let mut options = vec![(Remember::Once, "Just once".to_string())];
    if !host.is_empty() {
        options.push((Remember::Site, format!("Always for {}", host.trim_start_matches("www."))));
    }
    if let Some(s) = &source {
        options.push((Remember::App, format!("Always from {s}")));
    }
    draw::set_font(Font::Helvetica, 12);
    for (value, text) in options {
        let w = (draw::width(&text) as i32 + 22).min(W - 18 - x);
        let mut b = RadioButton::new(x, ry, w, 28, None).with_label(&plain(&text));
        b.set_label_size(12);
        b.set_frame(FrameType::RFlatBox);
        b.set_down_frame(FrameType::RFlatBox);
        b.set_color(c(th.bg));
        b.set_selection_color(c(th.hover));
        b.clear_visible_focus();
        b.set_value(value == Remember::Once);
        b.set_callback({
            let st = st.clone();
            move |_| st.borrow_mut().remember = value
        });
        x += w + 6;
    }

    let mut hint = label("1\u{2013}9 or \u{2191}\u{2193} Enter \u{b7} Esc cancels", 12, th.weak, false);
    hint.resize(18, h - 40, 260, 26);
    let mut settings = button("Settings", &th, false);
    settings.set_label_size(12);
    settings.resize(W - 98, h - 40, 80, 26);
    settings.set_callback(|_| platform::spawn_self(&["--settings"]));

    win.end();

    let mut pick = {
        let st = st.clone();
        let mut error = error.clone();
        move |i: usize| match st.borrow().choose(i) {
            Ok(()) => app::quit(),
            Err(e) => {
                error.set_label(&plain(&e));
                error.redraw();
            }
        }
    };

    list.handle({
        let st = st.clone();
        let mut pick = pick.clone();
        move |w, ev| {
            let row_at = |s: &PickState| {
                let r = (app::event_y() - w.y()) / ROW;
                let i = s.scroll + r.max(0) as usize;
                (i < s.targets.len()).then_some(i)
            };
            match ev {
                Event::Move | Event::Enter => {
                    let mut s = st.borrow_mut();
                    if let Some(i) = row_at(&s) {
                        if s.selected != i {
                            s.selected = i;
                            w.redraw();
                        }
                    }
                    true
                }
                Event::Push => true,
                Event::Released => {
                    let i = row_at(&st.borrow());
                    if let Some(i) = i {
                        pick(i);
                    }
                    true
                }
                Event::MouseWheel => {
                    let mut s = st.borrow_mut();
                    let max = s.targets.len().saturating_sub(MAX_ROWS);
                    s.scroll = match app::event_dy() {
                        app::MouseWheel::Down => (s.scroll + 1).min(max),
                        app::MouseWheel::Up => s.scroll.saturating_sub(1),
                        _ => s.scroll,
                    };
                    w.redraw();
                    true
                }
                _ => false,
            }
        }
    });

    // Keyboard and dragging the frameless window.
    let mut drag_from = (0, 0);
    win.handle({
        let st = st.clone();
        let mut list = list.clone();
        move |w, ev| match ev {
            Event::KeyDown | Event::Shortcut => {
                let key = app::event_key();
                let n = st.borrow().targets.len();
                if key == Key::Escape {
                    app::quit();
                    return true;
                }
                if n == 0 {
                    return false;
                }
                let moved = {
                    let mut s = st.borrow_mut();
                    let old = s.selected;
                    if key == Key::Down || (key == Key::Tab && !app::is_event_shift()) {
                        s.selected = (s.selected + 1) % n;
                    } else if key == Key::Up || (key == Key::Tab && app::is_event_shift()) {
                        s.selected = (s.selected + n - 1) % n;
                    }
                    if s.selected < s.scroll {
                        s.scroll = s.selected;
                    } else if s.selected >= s.scroll + MAX_ROWS {
                        s.scroll = s.selected + 1 - MAX_ROWS;
                    }
                    old != s.selected
                };
                if moved {
                    list.redraw();
                    return true;
                }
                if key == Key::Enter || key == Key::KPEnter {
                    let i = st.borrow().selected;
                    pick(i);
                    return true;
                }
                if let Some(d) = app::event_text().chars().next().and_then(|c| c.to_digit(10)) {
                    if (1..=9).contains(&d) && (d as usize) <= n {
                        pick(d as usize - 1);
                        return true;
                    }
                }
                false
            }
            Event::Push => {
                drag_from = (app::event_x_root() - w.x(), app::event_y_root() - w.y());
                true
            }
            Event::Drag => {
                w.set_pos(app::event_x_root() - drag_from.0, app::event_y_root() - drag_from.1);
                true
            }
            _ => false,
        }
    });

    #[cfg(target_os = "linux")]
    win.set_icon(icon_image());
    win.show();
    platform::bring_to_front(win.raw_handle() as _);
    let _ = a.run();
}

// ---------------------------------------------------------------- settings

#[derive(PartialEq, Clone)]
enum Page {
    Profile(String),
    General,
}

struct SetState {
    cfg: Config,
    targets: Vec<Target>,
    page: Page,
    is_default: bool,
    message: Option<(String, bool)>,
    test_result: String,
    rebuild: bool,
    nav_rows: Vec<(i32, i32, Page)>,
}

impl SetState {
    fn save(&mut self) {
        if let Err(e) = config::save(&self.cfg) {
            self.message = Some((format!("Could not save settings: {e}"), false));
        }
    }

    fn refresh_targets(&mut self) {
        self.targets = browsers::detect(&self.cfg);
    }

    fn target_label(&self, id: &str) -> String {
        self.targets.iter().find(|t| t.id == id).map(|t| t.label()).unwrap_or_else(|| format!("{id} (missing)"))
    }
}

type Shared = Rc<RefCell<SetState>>;

fn rebuild(st: &Shared) {
    st.borrow_mut().rebuild = true;
    app::awake();
}

const NAV_W: i32 = 230;
const SW: i32 = 840;
const SH: i32 = 620;
const CONTENT_W: i32 = SW - NAV_W - 48;

pub fn run_settings() {
    let (a, th) = setup();
    let cfg = config::load();
    // Write defaults on first run so the file is there to look at.
    if !config::dir().join("config.json").exists() {
        let _ = config::save(&cfg);
    }
    let targets = browsers::detect(&cfg);
    let page = targets.first().map(|t| Page::Profile(t.id.clone())).unwrap_or(Page::General);
    let st: Shared = Rc::new(RefCell::new(SetState {
        cfg,
        targets,
        page,
        is_default: platform::is_default(),
        message: None,
        test_result: String::new(),
        rebuild: true,
        nav_rows: vec![],
    }));

    let mut win = Window::default().with_size(SW, SH).with_label("BrowserProfiler").center_screen();
    win.set_color(c(th.bg));
    let mut nav = Widget::new(0, 0, NAV_W, SH, None);
    let mut scroll = Scroll::new(NAV_W, 0, SW - NAV_W, SH, None);
    scroll.set_type(ScrollType::Vertical);
    scroll.set_frame(FrameType::FlatBox);
    scroll.set_color(c(th.bg));
    scroll.set_scrollbar_size(10);
    scroll.end();
    win.end();

    let nav_cache: Rc<RefCell<Vec<Option<RgbImage>>>> = Rc::new(RefCell::new(vec![]));
    let mut logo = icon_image();
    if let Some(l) = &mut logo {
        l.scale(26, 26, true, true);
    }
    nav.draw({
        let st = st.clone();
        let cache = nav_cache.clone();
        move |w| {
            let mut s = st.borrow_mut();
            let mut cache = cache.borrow_mut();
            if cache.len() != s.targets.len() {
                *cache = s.targets.iter().map(|t| circle_image(hex(&t.color), 22)).collect();
            }
            draw::draw_rect_fill(w.x(), w.y(), w.w(), w.h(), c(th.panel));
            draw::draw_rect_fill(w.x() + w.w() - 1, w.y(), 1, w.h(), c(th.border));
            if let Some(l) = &mut logo {
                l.draw(16, 16, 26, 26);
            }
            draw::set_draw_color(c(th.text));
            draw::set_font(Font::HelveticaBold, 16);
            draw::draw_text2("BrowserProfiler", 50, 16, w.w() - 60, 26, Align::Left | Align::Inside);

            let mut rows = vec![];
            let mut y = 58;
            let mut last = String::new();
            for (i, t) in s.targets.iter().enumerate() {
                if y > w.h() - 70 {
                    break;
                }
                if t.browser != last {
                    last = t.browser.clone();
                    draw::set_draw_color(c(th.weak));
                    draw::set_font(Font::HelveticaBold, 11);
                    draw::draw_text2(&plain(&t.browser.to_uppercase()), 18, y + 6, w.w() - 30, 16, Align::Left | Align::Inside);
                    y += 24;
                }
                let page = Page::Profile(t.id.clone());
                if s.page == page {
                    draw::set_draw_color(c(th.hover));
                    draw::draw_rounded_rectf(8, y, w.w() - 16, 34, 7);
                }
                draw_avatar(&mut cache[i], t, 16, y + 6, 22);
                draw::set_draw_color(c(if t.hidden { th.weak } else { th.text }));
                draw::set_font(Font::Helvetica, 14);
                draw::draw_text2(&plain(title(t)), 46, y, w.w() - 86, 34, Align::Left | Align::Inside | Align::Clip);
                let n = s.cfg.rules.iter().filter(|r| r.target == t.id).count();
                if n > 0 {
                    draw::set_draw_color(c(th.weak));
                    draw::set_font(Font::Helvetica, 12);
                    draw::draw_text2(&n.to_string(), w.w() - 40, y, 24, 34, Align::Right | Align::Inside);
                }
                rows.push((y, 34, page));
                y += 36;
            }
            let gy = w.h() - 50;
            if s.page == Page::General {
                draw::set_draw_color(c(th.hover));
                draw::draw_rounded_rectf(8, gy, w.w() - 16, 34, 7);
            }
            draw::set_draw_color(c(th.text));
            draw::set_font(Font::Helvetica, 14);
            draw::draw_text2("General settings", 18, gy, w.w() - 30, 34, Align::Left | Align::Inside);
            rows.push((gy, 34, Page::General));
            s.nav_rows = rows;
        }
    });
    nav.handle({
        let st = st.clone();
        move |_, ev| {
            if ev != Event::Push {
                return false;
            }
            let y = app::event_y();
            let hit = st.borrow().nav_rows.iter().find(|(ry, rh, _)| y >= *ry && y < ry + rh).map(|r| r.2.clone());
            if let Some(p) = hit {
                st.borrow_mut().page = p;
                rebuild(&st);
            }
            true
        }
    });

    win.make_resizable(false);
    #[cfg(target_os = "linux")]
    win.set_icon(icon_image());
    win.show();
    while a.wait() {
        let due = std::mem::take(&mut st.borrow_mut().rebuild);
        if due {
            build_page(&st, &th, &mut scroll);
            nav.redraw();
        }
    }
}

fn build_page(st: &Shared, th: &Theme, scroll: &mut Scroll) {
    scroll.clear();
    scroll.begin();
    let mut pack = Pack::new(NAV_W + 24, 20, CONTENT_W, 10, None);
    pack.set_spacing(8);
    pack.set_type(PackType::Vertical);
    let page = st.borrow().page.clone();
    match page {
        Page::Profile(id) => profile_page(st, th, &id),
        Page::General => general_page(st, th),
    }
    // Bottom padding.
    Frame::default().with_size(CONTENT_W, 16);
    pack.end();
    scroll.end();
    scroll.scroll_to(0, 0);
    scroll.redraw();
}

fn row(h: i32) -> Flex {
    let mut f = Flex::default().with_size(CONTENT_W, h).row();
    f.set_spacing(8);
    f
}

fn section(th: &Theme, title: &str, note: &str) {
    Frame::default().with_size(CONTENT_W, 4);
    label(title, 16, th.text, true).set_size(CONTENT_W, 24);
    if !note.is_empty() {
        label(note, 12, th.weak, false).set_size(CONTENT_W, 16);
    }
}

fn check(text: &str, value: bool) -> CheckButton {
    let mut b = CheckButton::default().with_label(&plain(text));
    b.set_value(value);
    b.clear_visible_focus();
    b
}

fn kind_name(k: RuleKind) -> &'static str {
    match k {
        RuleKind::Domain => "Domain",
        RuleKind::Wildcard => "Wildcard",
        RuleKind::Contains => "Contains",
        RuleKind::Regex => "Regex",
        RuleKind::Source => "App",
    }
}

fn kind_hint(k: RuleKind) -> &'static str {
    match k {
        RuleKind::Domain => "e.g. github.com (subdomains included)",
        RuleKind::Wildcard => "e.g. *.atlassian.net/jira/*",
        RuleKind::Contains => "e.g. utm_source=work",
        RuleKind::Regex => r"e.g. ^https://(www\.)?example\.(com|org)/",
        RuleKind::Source => "e.g. Slack",
    }
}

const SITE_KINDS: [RuleKind; 4] = [RuleKind::Domain, RuleKind::Wildcard, RuleKind::Contains, RuleKind::Regex];

fn rule_input(st: &Shared, th: &Theme, i: usize, text: &str, kind: RuleKind) -> Input {
    let mut inp = Input::default();
    style_input(&mut inp, th);
    inp.set_value(text);
    inp.set_tooltip(kind_hint(kind));
    let st = st.clone();
    inp.set_callback(move |inp| {
        let mut s = st.borrow_mut();
        if let Some(r) = s.cfg.rules.get_mut(i) {
            r.pattern = inp.value();
        }
        s.save();
    });
    inp
}

fn remove_button(th: &Theme, on_click: impl FnMut(&mut Button) + 'static) -> Button {
    let mut b = button("\u{d7}", th, false);
    b.set_tooltip("Remove");
    b.set_callback(on_click);
    b
}

fn profile_page(st: &Shared, th: &Theme, id: &str) {
    let Some(t) = st.borrow().targets.iter().find(|t| t.id == id).cloned() else {
        st.borrow_mut().page = Page::General;
        rebuild(st);
        return;
    };

    // Header: avatar, name, browser / email.
    let mut head = row(52);
    let mut av = Widget::default();
    let mut img = circle_image(hex(&t.color), 48);
    let tt = t.clone();
    av.draw(move |w| draw_avatar(&mut img, &tt, w.x(), w.y() + 2, 48));
    head.fixed(&av, 48);
    let mut col = Flex::default().column();
    col.set_spacing(0);
    label(title(&t), 22, th.text, true);
    label(&subtitle(&t), 13, th.weak, false);
    col.end();
    head.end();

    let mut r = row(30);
    let mut shown = check("Show in picker", !t.hidden);
    r.fixed(&shown, 150);
    shown.set_callback({
        let st = st.clone();
        let id = id.to_string();
        move |b| {
            let mut s = st.borrow_mut();
            s.cfg.hidden.retain(|h| h != &id);
            if !b.value() {
                s.cfg.hidden.push(id.clone());
            }
            let hidden = s.cfg.hidden.clone();
            for x in &mut s.targets {
                x.hidden = hidden.contains(&x.id);
            }
            s.save();
            app::redraw();
        }
    });
    let mut fallback = check("Use when no rule matches", st.borrow().cfg.default_target.as_deref() == Some(id));
    fallback.set_tooltip("Otherwise the picker opens for links no rule catches");
    r.fixed(&fallback, 220);
    fallback.set_callback({
        let st = st.clone();
        let id = id.to_string();
        move |b| {
            let mut s = st.borrow_mut();
            s.cfg.default_target = b.value().then(|| id.clone());
            s.save();
        }
    });
    Frame::default();
    let mut test = button("Test open", th, false);
    test.set_tooltip("Open example.com in this profile");
    r.fixed(&test, 96);
    test.set_callback({
        let t = t.clone();
        move |_| {
            let _ = launch::open(&t, "https://example.com");
        }
    });
    r.end();
    label(&format!("id: {id}"), 11, th.weak, false).set_size(CONTENT_W, 14);

    section(th, "Sites that open here", "Checked before app rules. The first match wins.");
    let rules: Vec<(usize, Rule)> = st
        .borrow()
        .cfg
        .rules
        .iter()
        .cloned()
        .enumerate()
        .filter(|(_, r)| r.target == id)
        .collect();
    for (i, rule) in rules.iter().filter(|(_, r)| r.kind != RuleKind::Source) {
        let i = *i;
        let mut r = row(30);
        let mut on = check("", rule.enabled);
        on.set_tooltip("Enabled");
        r.fixed(&on, 24);
        on.set_callback({
            let st = st.clone();
            move |b| {
                let mut s = st.borrow_mut();
                s.cfg.rules[i].enabled = b.value();
                s.save();
            }
        });
        let mut kind = Choice::default();
        kind.set_frame(FrameType::FlatBox);
        kind.set_color(c(th.input));
        for k in SITE_KINDS {
            kind.add_choice(kind_name(k));
        }
        kind.set_value(SITE_KINDS.iter().position(|k| *k == rule.kind).unwrap_or(0) as i32);
        r.fixed(&kind, 104);
        let inp = rule_input(st, th, i, &rule.pattern, rule.kind);
        kind.set_callback({
            let st = st.clone();
            let mut inp = inp.clone();
            move |ch| {
                let k = SITE_KINDS[ch.value().max(0) as usize];
                inp.set_tooltip(kind_hint(k));
                let mut s = st.borrow_mut();
                s.cfg.rules[i].kind = k;
                s.save();
            }
        });
        if rule.kind == RuleKind::Regex && regex_lite::Regex::new(&rule.pattern).is_err() {
            let mut warn = label("!", 16, th.error, true);
            warn.set_tooltip("This regex does not compile");
            r.fixed(&warn, 12);
        }
        let rm = remove_button(th, {
            let st = st.clone();
            move |_| {
                let mut s = st.borrow_mut();
                s.cfg.rules.remove(i);
                s.save();
                drop(s);
                rebuild(&st);
            }
        });
        r.fixed(&rm, 32);
        r.end();
    }
    let mut r = row(30);
    let mut add = button("+ Add site", th, false);
    r.fixed(&add, 110);
    add.set_callback({
        let st = st.clone();
        let id = id.to_string();
        move |_| {
            let mut s = st.borrow_mut();
            s.cfg.rules.push(Rule { kind: RuleKind::Domain, pattern: String::new(), target: id.clone(), enabled: true });
            s.save();
            drop(s);
            rebuild(&st);
        }
    });
    Frame::default();
    r.end();

    section(th, "Apps whose links open here", "Any link clicked in these apps, unless a site rule says otherwise.");
    for (i, rule) in rules.iter().filter(|(_, r)| r.kind == RuleKind::Source) {
        let i = *i;
        let mut r = row(30);
        let mut on = check("", rule.enabled);
        r.fixed(&on, 24);
        on.set_callback({
            let st = st.clone();
            move |b| {
                let mut s = st.borrow_mut();
                s.cfg.rules[i].enabled = b.value();
                s.save();
            }
        });
        rule_input(st, th, i, &rule.pattern, RuleKind::Source);
        let rm = remove_button(th, {
            let st = st.clone();
            move |_| {
                let mut s = st.borrow_mut();
                s.cfg.rules.remove(i);
                s.save();
                drop(s);
                rebuild(&st);
            }
        });
        r.fixed(&rm, 32);
        r.end();
    }
    let mut r = row(30);
    let mut pick = button("+ Pick a running app\u{2026}", th, true);
    r.fixed(&pick, 190);
    pick.set_callback({
        let st = st.clone();
        let th = *th;
        let id = id.to_string();
        move |_| {
            if let Some(name) = pick_app(&th) {
                let mut s = st.borrow_mut();
                s.cfg.rules.push(Rule { kind: RuleKind::Source, pattern: name, target: id.clone(), enabled: true });
                s.save();
                drop(s);
                rebuild(&st);
            }
        }
    });
    let mut typed = button("+ Type a name", th, false);
    r.fixed(&typed, 130);
    typed.set_callback({
        let st = st.clone();
        let id = id.to_string();
        move |_| {
            let mut s = st.borrow_mut();
            s.cfg.rules.push(Rule { kind: RuleKind::Source, pattern: String::new(), target: id.clone(), enabled: true });
            s.save();
            drop(s);
            rebuild(&st);
        }
    });
    Frame::default();
    r.end();

    Frame::default().with_size(CONTENT_W, 6);
    let tip = if cfg!(target_os = "linux") {
        "Tip: run browserprofiler --pick <link> to always get the picker."
    } else {
        "Tip: hold Shift while clicking a link to always get the picker."
    };
    label(tip, 12, th.weak, false).set_size(CONTENT_W, 16);
}

/// Modal list of running apps; returns the chosen name.
fn pick_app(th: &Theme) -> Option<String> {
    let apps = Rc::new(platform::running_apps());
    let shown: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(apps.to_vec()));
    let chosen: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

    let mut win = Window::default().with_size(380, 470).with_label("Choose an app").center_screen();
    win.set_color(c(th.bg));
    let mut f = label("Links from which app?", 16, th.text, true);
    f.resize(16, 12, 348, 24);
    let mut f = label("Apps running now. Start the app first if it is missing.", 12, th.weak, false);
    f.resize(16, 36, 348, 16);
    let mut search = Input::new(16, 60, 348, 30, None);
    style_input(&mut search, th);
    search.set_tooltip("Search");
    let mut list = HoldBrowser::new(16, 98, 348, 316, None);
    list.set_frame(FrameType::FlatBox);
    list.set_color(c(th.input));
    list.set_selection_color(c(th.accent));
    list.set_text_size(14);
    list.set_format_char('\u{1}');
    for a in apps.iter() {
        list.add(a);
    }
    let mut cancel = button("Cancel", th, false);
    cancel.resize(196, 424, 80, 30);
    let mut ok = button("Add", th, true);
    ok.resize(284, 424, 80, 30);
    win.end();
    win.make_modal(true);

    search.set_callback({
        let mut list = list.clone();
        let shown = shown.clone();
        let apps = apps.clone();
        move |s| {
            let q = s.value().to_lowercase();
            let mut v = shown.borrow_mut();
            *v = apps.iter().filter(|a| a.to_lowercase().contains(&q)).cloned().collect();
            list.clear();
            for a in v.iter() {
                list.add(a);
            }
            if !v.is_empty() {
                list.select(1);
            }
        }
    });
    let take = {
        let shown = shown.clone();
        let chosen = chosen.clone();
        let list = list.clone();
        let mut win = win.clone();
        move || {
            let i = list.value();
            if i > 0 {
                *chosen.borrow_mut() = shown.borrow().get(i as usize - 1).cloned();
                win.hide();
            }
        }
    };
    list.set_callback({
        let mut take = take.clone();
        move |_| {
            if app::event_clicks() {
                take();
            }
        }
    });
    ok.set_callback({
        let mut take = take.clone();
        move |_| take()
    });
    search.handle({
        let mut take = take.clone();
        move |_, ev| {
            if ev == Event::KeyDown && app::event_key() == Key::Enter {
                take();
                return true;
            }
            false
        }
    });
    cancel.set_callback({
        let mut win = win.clone();
        move |_| win.hide()
    });
    win.show();
    let _ = search.take_focus();
    while win.shown() {
        app::wait();
    }
    chosen.take()
}

fn general_page(st: &Shared, th: &Theme) {
    label("General settings", 22, th.text, true).set_size(CONTENT_W, 30);

    section(th, "Default browser", "");
    let mut r = row(30);
    let is_default = st.borrow().is_default;
    if is_default {
        label("\u{2713} BrowserProfiler is your default browser", 14, th.good, true);
    } else {
        label("BrowserProfiler is not the default browser yet.", 14, th.text, false);
    }
    let mut b = button(if is_default { "Stop being default" } else { "Make default" }, th, !is_default);
    r.fixed(&b, 150);
    b.set_callback({
        let st = st.clone();
        move |_| {
            let res = if is_default { platform::unregister() } else { platform::register() };
            let mut s = st.borrow_mut();
            s.message = Some(match res {
                Ok(m) => (m, true),
                Err(m) => (m, false),
            });
            s.is_default = platform::is_default();
            drop(s);
            rebuild(&st);
        }
    });
    let mut again = button("Check", th, false);
    again.set_tooltip("Check again");
    r.fixed(&again, 70);
    again.set_callback({
        let st = st.clone();
        move |_| {
            st.borrow_mut().is_default = platform::is_default();
            rebuild(&st);
        }
    });
    r.end();
    if let Some((m, ok)) = st.borrow().message.clone() {
        label(&m, 12, if ok { th.weak } else { th.error }, false).set_size(CONTENT_W, 18);
    }

    section(th, "When no rule matches", "");
    let mut ch = Choice::default().with_size(CONTENT_W, 30);
    ch.set_frame(FrameType::FlatBox);
    ch.set_color(c(th.input));
    let ids: Vec<Option<String>> = {
        let s = st.borrow();
        std::iter::once(None).chain(s.targets.iter().map(|t| Some(t.id.clone()))).collect()
    };
    {
        let s = st.borrow();
        ch.add("Show the picker", Shortcut::None, MenuFlag::Normal, |_| {});
        for t in &s.targets {
            ch.add(&menu_item(&t.label()), Shortcut::None, MenuFlag::Normal, |_| {});
        }
        let cur = ids.iter().position(|i| *i == s.cfg.default_target).unwrap_or(0);
        ch.set_value(cur as i32);
    }
    ch.set_callback({
        let st = st.clone();
        move |ch| {
            let mut s = st.borrow_mut();
            s.cfg.default_target = ids.get(ch.value().max(0) as usize).cloned().flatten();
            s.save();
        }
    });

    section(
        th,
        "Login flows",
        "When an app (e.g. Kiro) opens a sign-in page or a localhost callback soon after another link, \
         it goes to the same profile instead of asking again.",
    );
    let follow = st.borrow().cfg.follow_login;
    let mut cb = check("Keep login pages in the profile the app just used", follow);
    cb.set_size(CONTENT_W, 26);
    cb.set_callback({
        let st = st.clone();
        move |b| {
            let mut s = st.borrow_mut();
            s.cfg.follow_login = b.value();
            s.save();
        }
    });
    let mut r = row(30);
    let w = label("Within", 14, th.text, false);
    r.fixed(&w, 52);
    let mut sp = Spinner::default();
    sp.set_range(1.0, 120.0);
    sp.set_step(1.0);
    sp.set_value(st.borrow().cfg.follow_minutes as f64);
    sp.set_frame(FrameType::FlatBox);
    sp.set_color(c(th.input));
    r.fixed(&sp, 70);
    sp.set_callback({
        let st = st.clone();
        move |sp| {
            let mut s = st.borrow_mut();
            s.cfg.follow_minutes = sp.value().clamp(1.0, 120.0) as u64;
            s.save();
        }
    });
    label("minutes", 14, th.text, false);
    r.end();
    label("Login pages, one per line (*.example.com, paths allowed):", 12, th.weak, false).set_size(CONTENT_W, 16);
    let mut hosts = MultilineInput::default().with_size(CONTENT_W, 120);
    style_input(&mut hosts, th);
    hosts.set_value(&st.borrow().cfg.login_hosts.join("\n"));
    hosts.set_callback({
        let st = st.clone();
        move |h| {
            let mut s = st.borrow_mut();
            s.cfg.login_hosts = h.value().lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
            s.save();
        }
    });

    section(th, "Links", "");
    let mut cb = check(
        "Unwrap Outlook Safe Links and Google/Facebook/YouTube redirects",
        st.borrow().cfg.unwrap_links,
    );
    cb.set_size(CONTENT_W, 26);
    cb.set_callback({
        let st = st.clone();
        move |b| {
            let mut s = st.borrow_mut();
            s.cfg.unwrap_links = b.value();
            s.save();
        }
    });

    section(
        th,
        "Other browsers",
        "Any program that takes a link. {url} marks where the link goes; otherwise it is added at the end.",
    );
    let customs = st.borrow().cfg.custom_browsers.clone();
    for (i, cb) in customs.iter().enumerate() {
        let mut r = row(30);
        let fields: [(&str, &str, i32); 3] = [
            (&cb.name, "Name", 120),
            (&cb.path, "Full path to the program or .app", 0),
            (&cb.args, "Arguments, e.g. --incognito {url}", 170),
        ];
        for (field, (value, tip, width)) in fields.into_iter().enumerate() {
            let mut inp = Input::default();
            style_input(&mut inp, th);
            inp.set_value(value);
            inp.set_tooltip(tip);
            if width > 0 {
                r.fixed(&inp, width);
            }
            inp.set_callback({
                let st = st.clone();
                move |inp| {
                    let mut s = st.borrow_mut();
                    if let Some(b) = s.cfg.custom_browsers.get_mut(i) {
                        match field {
                            0 => b.name = inp.value(),
                            1 => b.path = inp.value(),
                            _ => b.args = inp.value(),
                        }
                    }
                    s.save();
                    s.refresh_targets();
                    app::redraw();
                }
            });
        }
        let rm = remove_button(th, {
            let st = st.clone();
            move |_| {
                let mut s = st.borrow_mut();
                s.cfg.custom_browsers.remove(i);
                s.save();
                s.refresh_targets();
                drop(s);
                rebuild(&st);
            }
        });
        r.fixed(&rm, 32);
        r.end();
    }
    let mut r = row(30);
    let mut add = button("+ Add browser", th, false);
    r.fixed(&add, 130);
    add.set_callback({
        let st = st.clone();
        move |_| {
            let mut s = st.borrow_mut();
            s.cfg.custom_browsers.push(CustomBrowser { name: "Custom".into(), path: String::new(), args: String::new() });
            s.save();
            s.refresh_targets();
            drop(s);
            rebuild(&st);
        }
    });
    let mut rescan = button("Rescan browsers", th, false);
    r.fixed(&rescan, 140);
    rescan.set_callback({
        let st = st.clone();
        move |_| {
            st.borrow_mut().refresh_targets();
            rebuild(&st);
        }
    });
    Frame::default();
    r.end();

    section(th, "Try a link", "Shows where a link would go, without opening it.");
    let mut r = row(30);
    let mut url = Input::default();
    style_input(&mut url, th);
    url.set_tooltip("https://\u{2026}");
    let mut from = Input::default();
    style_input(&mut from, th);
    from.set_tooltip("Opened from app (optional)");
    r.fixed(&from, 150);
    let mut go = button("Test", th, true);
    r.fixed(&go, 70);
    r.end();
    let mut result = label(&st.borrow().test_result.clone(), 13, th.text, false);
    result.set_size(CONTENT_W, 36);
    result.set_align(Align::Left | Align::Inside | Align::Wrap);
    go.set_callback({
        let st = st.clone();
        move |_| {
            let text = test_link(&st.borrow(), &url.value(), &from.value());
            result.set_label(&plain(&text));
            result.redraw();
            st.borrow_mut().test_result = text;
        }
    });

    section(th, "Files", &config::dir().join("config.json").to_string_lossy());
    let mut r = row(30);
    let mut edit = button("Edit config.json", th, false);
    r.fixed(&edit, 150);
    edit.set_callback(|_| platform::open_in_editor(&config::dir().join("config.json")));
    let mut folder = button("Open folder", th, false);
    r.fixed(&folder, 120);
    folder.set_callback(|_| {
        let _ = std::fs::create_dir_all(config::dir());
        platform::open_path(&config::dir());
    });
    Frame::default();
    r.end();
    Frame::default().with_size(CONTENT_W, 8);
    label(&format!("BrowserProfiler {} \u{b7} MIT License", env!("CARGO_PKG_VERSION")), 12, th.weak, false)
        .set_size(CONTENT_W, 16);
}

fn test_link(s: &SetState, url: &str, from: &str) -> String {
    let Some(url) = router::normalize_input(url) else {
        return "Enter a full http(s) link.".into();
    };
    let ids: Vec<String> = s.targets.iter().map(|t| t.id.clone()).collect();
    let from = Some(from.trim()).filter(|f| !f.is_empty());
    let d = router::decide(&s.cfg, &ids, &config::State::default(), &url, from, config::now());
    let to = d.target.as_deref().map(|id| s.target_label(id)).unwrap_or_else(|| "the picker".into());
    let unwrapped = if d.url != url { format!("  (unwrapped to {})", d.url) } else { String::new() };
    format!("\u{2192} {to}  \u{b7}  {}{unwrapped}", d.reason)
}
