//! The two windows: the quick picker and settings. Drawn with egui (no webview).

use crate::browsers::{self, Target};
use crate::config::{self, Config, CustomBrowser, Rule, RuleKind};
use crate::{launch, platform, router};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Id, Key, Layout, Margin, RichText, Sense, Stroke, Vec2,
};

const ACCENT: Color32 = Color32::from_rgb(0x5b, 0x6c, 0xf0);

fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-256.png")).unwrap_or_default()
}

fn style(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        for w in [
            &mut s.visuals.widgets.noninteractive,
            &mut s.visuals.widgets.inactive,
            &mut s.visuals.widgets.hovered,
            &mut s.visuals.widgets.active,
            &mut s.visuals.widgets.open,
        ] {
            w.corner_radius = CornerRadius::same(6);
        }
        s.visuals.selection.bg_fill = ACCENT;
        s.visuals.hyperlink_color = ACCENT;
    });
}

fn color(hex: &str) -> Color32 {
    let h = hex.trim_start_matches('#');
    let n = u32::from_str_radix(h, 16).unwrap_or(0x5b6cf0);
    Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}

fn initial(t: &Target) -> String {
    let name = t.profile.as_deref().unwrap_or(&t.browser);
    name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase().to_string()
}

fn paint_avatar(painter: &egui::Painter, center: egui::Pos2, radius: f32, t: &Target) {
    painter.circle_filled(center, radius, color(&t.color));
    painter.text(center, Align2::CENTER_CENTER, initial(t), FontId::proportional(radius * 0.95), Color32::WHITE);
}

fn avatar(ui: &mut egui::Ui, t: &Target, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_avatar(ui.painter(), rect.center(), size / 2.0, t);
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

// ---------------------------------------------------------------- picker

#[derive(PartialEq, Clone, Copy)]
enum Remember {
    Once,
    Site,
    App,
}

struct Picker {
    url: String,
    host: String,
    source: Option<String>,
    targets: Vec<Target>,
    selected: usize,
    remember: Remember,
    error: Option<String>,
}

pub fn run_picker(url: String, source: Option<String>) {
    let cfg = config::load();
    let targets: Vec<Target> = browsers::detect(&cfg).into_iter().filter(|t| !t.hidden).collect();
    let rows = targets.len().clamp(1, 8) as f32;
    let height = 178.0 + rows * 50.0;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Open link with\u{2026}")
            .with_inner_size([460.0, height])
            .with_resizable(false)
            .with_decorations(false)
            .with_always_on_top()
            .with_active(true)
            .with_icon(icon()),
        centered: true,
        ..Default::default()
    };
    let app = Picker {
        host: router::host_of(&url),
        url,
        source,
        targets,
        selected: 0,
        remember: Remember::Once,
        error: None,
    };
    let _ = eframe::run_native(
        "BrowserProfiler",
        options,
        Box::new(|cc| {
            style(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    );
}

impl Picker {
    fn choose(&mut self, ctx: &egui::Context, i: usize) {
        let Some(t) = self.targets.get(i) else { return };
        if let Err(e) = launch::open(t, &self.url) {
            self.error = Some(e);
            return;
        }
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
            let _ = config::save(&cfg);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

impl eframe::App for Picker {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let n = self.targets.len();
        let digits = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        let mut chosen = None;
        ctx.input(|i| {
            if i.key_pressed(Key::Escape) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            if n > 0 {
                if i.key_pressed(Key::ArrowDown) || (i.key_pressed(Key::Tab) && !i.modifiers.shift) {
                    self.selected = (self.selected + 1) % n;
                }
                if i.key_pressed(Key::ArrowUp) || (i.key_pressed(Key::Tab) && i.modifiers.shift) {
                    self.selected = (self.selected + n - 1) % n;
                }
                if i.key_pressed(Key::Enter) {
                    chosen = Some(self.selected);
                }
            }
            for (k, key) in digits.iter().enumerate() {
                if i.key_pressed(*key) && k < n {
                    chosen = Some(k);
                }
            }
        });

        let visuals = ui.visuals().clone();
        let frame = egui::Frame::new()
            .fill(visuals.panel_fill)
            .stroke(Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color))
            .inner_margin(Margin::same(16));
        frame.show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            // The whole background drags the borderless window.
            let drag = ui.interact(ui.max_rect(), Id::new("drag"), Sense::drag());
            if drag.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }

            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width(330.0);
                    let host = if self.host.is_empty() { "Local file" } else { &self.host };
                    ui.label(RichText::new(host).size(18.0).strong());
                    ui.add(egui::Label::new(RichText::new(&self.url).small().weak()).truncate())
                        .on_hover_text(&self.url);
                });
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if ui.small_button("\u{2715}").on_hover_text("Cancel (Esc)").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if ui.small_button("Copy").on_hover_text("Copy link").clicked() {
                        ctx.copy_text(self.url.clone());
                    }
                });
            });
            if let Some(src) = &self.source {
                ui.label(RichText::new(format!("from {src}")).small().color(ACCENT));
            }
            ui.add_space(4.0);

            egui::ScrollArea::vertical().max_height(8.0 * 50.0).show(ui, |ui| {
                if self.targets.is_empty() {
                    ui.weak("No browsers found. Add one in Settings.");
                }
                let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
                for (i, t) in self.targets.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.0), Sense::click());
                    if resp.hovered() && moved {
                        self.selected = i;
                    }
                    let p = ui.painter();
                    if i == self.selected {
                        p.rect_filled(rect, 8.0, visuals.widgets.hovered.weak_bg_fill);
                    }
                    paint_avatar(p, rect.left_center() + Vec2::new(22.0, 0.0), 15.0, t);
                    let x = rect.left() + 48.0;
                    p.text(
                        egui::pos2(x, rect.center().y - 8.0),
                        Align2::LEFT_CENTER,
                        title(t),
                        FontId::proportional(14.5),
                        visuals.strong_text_color(),
                    );
                    p.text(
                        egui::pos2(x, rect.center().y + 9.0),
                        Align2::LEFT_CENTER,
                        subtitle(t),
                        FontId::proportional(11.5),
                        visuals.weak_text_color(),
                    );
                    if i < 9 {
                        p.text(
                            rect.right_center() - Vec2::new(14.0, 0.0),
                            Align2::RIGHT_CENTER,
                            (i + 1).to_string(),
                            FontId::monospace(12.0),
                            visuals.weak_text_color(),
                        );
                    }
                    if resp.clicked() {
                        chosen = Some(i);
                    }
                }
            });

            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.remember, Remember::Once, "Just once");
                if !self.host.is_empty() {
                    let site = self.host.trim_start_matches("www.").to_string();
                    ui.selectable_value(&mut self.remember, Remember::Site, format!("Always for {site}"));
                }
                if let Some(src) = &self.source {
                    ui.selectable_value(&mut self.remember, Remember::App, format!("Always from {src}"));
                }
            });
            if let Some(e) = &self.error {
                ui.colored_label(visuals.error_fg_color, e);
            }
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                ui.horizontal(|ui| {
                    ui.weak(RichText::new("1\u{2013}9 or \u{2191}\u{2193} Enter \u{b7} Esc to cancel").small());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Settings").clicked() {
                            platform::spawn_self(&["--settings"]);
                        }
                    });
                });
            });
        });

        if let Some(i) = chosen {
            self.choose(&ctx, i);
        }
    }
}

// ---------------------------------------------------------------- settings

#[derive(PartialEq, Clone)]
enum Page {
    Profile(String),
    General,
}

struct AppsPicker {
    target: String,
    apps: Vec<String>,
    filter: String,
}

struct Settings {
    cfg: Config,
    saved: String,
    targets: Vec<Target>,
    page: Page,
    is_default: bool,
    message: Option<(String, bool)>,
    apps: Option<AppsPicker>,
    login_text: String,
    test_url: String,
    test_app: String,
    test_result: Option<String>,
}

pub fn run_settings() {
    let cfg = config::load();
    // Write defaults on first run so the file is there to inspect.
    if !config::dir().join("config.json").exists() {
        let _ = config::save(&cfg);
    }
    let targets = browsers::detect(&cfg);
    let page = targets.first().map(|t| Page::Profile(t.id.clone())).unwrap_or(Page::General);
    let app = Settings {
        saved: serde_json::to_string(&cfg).unwrap_or_default(),
        login_text: cfg.login_hosts.join("\n"),
        cfg,
        targets,
        page,
        is_default: platform::is_default(),
        message: None,
        apps: None,
        test_url: String::new(),
        test_app: String::new(),
        test_result: None,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("BrowserProfiler")
            .with_inner_size([820.0, 600.0])
            .with_min_inner_size([640.0, 440.0])
            .with_icon(icon()),
        centered: true,
        ..Default::default()
    };
    let _ = eframe::run_native(
        "BrowserProfiler",
        options,
        Box::new(|cc| {
            style(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    );
}

fn kind_name(k: RuleKind) -> &'static str {
    match k {
        RuleKind::Domain => "Domain",
        RuleKind::Wildcard => "Wildcard",
        RuleKind::Regex => "Regex",
        RuleKind::Contains => "Contains",
        RuleKind::Source => "App",
    }
}

fn kind_hint(k: RuleKind) -> &'static str {
    match k {
        RuleKind::Domain => "github.com (includes subdomains)",
        RuleKind::Wildcard => "*.atlassian.net/jira/*",
        RuleKind::Regex => r"^https://(www\.)?example\.(com|org)/",
        RuleKind::Contains => "utm_source=work",
        RuleKind::Source => "Slack",
    }
}

fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).strong().size(15.0));
}

impl Settings {
    fn target_label(&self, id: &str) -> String {
        self.targets.iter().find(|t| t.id == id).map(|t| t.label()).unwrap_or_else(|| format!("{id} (missing)"))
    }

    fn nav(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add(egui::Image::new(egui::include_image!("../assets/icon-256.png")).fit_to_exact_size(Vec2::splat(26.0)));
            ui.label(RichText::new("BrowserProfiler").size(17.0).strong());
        });
        ui.add_space(6.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(ui.available_height() - 44.0).show(
            ui,
            |ui| {
                let mut last_browser = String::new();
                for t in &self.targets {
                    if t.browser != last_browser {
                        last_browser = t.browser.clone();
                        ui.add_space(4.0);
                        ui.label(RichText::new(&t.browser).small().weak());
                    }
                    let selected = self.page == Page::Profile(t.id.clone());
                    let count = self.cfg.rules.iter().filter(|r| r.target == t.id).count();
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
                    let v = ui.visuals();
                    if selected {
                        ui.painter().rect_filled(rect, 6.0, v.selection.bg_fill.gamma_multiply(0.25));
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, 6.0, v.widgets.hovered.weak_bg_fill);
                    }
                    paint_avatar(ui.painter(), rect.left_center() + Vec2::new(16.0, 0.0), 11.0, t);
                    let mut text_color = v.text_color();
                    if t.hidden {
                        text_color = v.weak_text_color();
                    }
                    ui.painter().text(
                        rect.left_center() + Vec2::new(34.0, 0.0),
                        Align2::LEFT_CENTER,
                        title(t),
                        FontId::proportional(13.5),
                        text_color,
                    );
                    if count > 0 {
                        ui.painter().text(
                            rect.right_center() - Vec2::new(10.0, 0.0),
                            Align2::RIGHT_CENTER,
                            count.to_string(),
                            FontId::proportional(11.5),
                            v.weak_text_color(),
                        );
                    }
                    if resp.clicked() {
                        self.page = Page::Profile(t.id.clone());
                    }
                }
                if self.targets.is_empty() {
                    ui.weak("No browsers found.");
                }
            },
        );
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(8.0);
            if ui.selectable_label(self.page == Page::General, "\u{2699}  General").clicked() {
                self.page = Page::General;
            }
        });
    }

    fn profile_page(&mut self, ui: &mut egui::Ui, id: &str) {
        let Some(t) = self.targets.iter().find(|t| t.id == id).cloned() else {
            self.page = Page::General;
            return;
        };
        ui.horizontal(|ui| {
            avatar(ui, &t, 44.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(title(&t)).size(20.0).strong());
                ui.weak(subtitle(&t));
            });
        });
        ui.horizontal(|ui| {
            let mut shown = !t.hidden;
            if ui.checkbox(&mut shown, "Show in picker").changed() {
                self.cfg.hidden.retain(|h| h != id);
                if !shown {
                    self.cfg.hidden.push(id.to_string());
                }
                for x in &mut self.targets {
                    x.hidden = self.cfg.hidden.contains(&x.id);
                }
            }
            let mut fallback = self.cfg.default_target.as_deref() == Some(id);
            if ui
                .checkbox(&mut fallback, "Use when no rule matches")
                .on_hover_text("Otherwise the picker opens for links no rule catches")
                .changed()
            {
                self.cfg.default_target = fallback.then(|| id.to_string());
            }
            if ui.small_button("Test open").on_hover_text("Open example.com here").clicked() {
                let _ = launch::open(&t, "https://example.com");
            }
        });
        ui.add(egui::Label::new(RichText::new(format!("id: {id}")).small().weak().monospace()));
        ui.separator();

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            section(ui, "Sites that open here");
            ui.weak("Checked before app rules. First match wins.");
            let mut remove = None;
            let site_rules: Vec<usize> = (0..self.cfg.rules.len())
                .filter(|&i| self.cfg.rules[i].target == id && self.cfg.rules[i].kind != RuleKind::Source)
                .collect();
            for i in site_rules {
                let r = &mut self.cfg.rules[i];
                ui.horizontal(|ui| {
                    ui.checkbox(&mut r.enabled, "");
                    egui::ComboBox::from_id_salt(("kind", i)).width(96.0).selected_text(kind_name(r.kind)).show_ui(
                        ui,
                        |ui| {
                            for k in [RuleKind::Domain, RuleKind::Wildcard, RuleKind::Contains, RuleKind::Regex] {
                                ui.selectable_value(&mut r.kind, k, kind_name(k));
                            }
                        },
                    );
                    let bad_regex = r.kind == RuleKind::Regex && regex::Regex::new(&r.pattern).is_err();
                    ui.add(
                        egui::TextEdit::singleline(&mut r.pattern)
                            .hint_text(kind_hint(r.kind))
                            .desired_width(ui.available_width() - 70.0),
                    );
                    if bad_regex {
                        ui.colored_label(ui.visuals().error_fg_color, "\u{26a0}").on_hover_text("Invalid regex");
                    }
                    if ui.small_button("\u{2715}").on_hover_text("Remove rule").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if ui.button("+ Add site").clicked() {
                self.cfg.rules.push(Rule { kind: RuleKind::Domain, pattern: String::new(), target: id.into(), enabled: true });
            }

            section(ui, "Apps whose links open here");
            ui.weak("Any link clicked in these apps, unless a site rule says otherwise.");
            let app_rules: Vec<usize> = (0..self.cfg.rules.len())
                .filter(|&i| self.cfg.rules[i].target == id && self.cfg.rules[i].kind == RuleKind::Source)
                .collect();
            for i in app_rules {
                let r = &mut self.cfg.rules[i];
                ui.horizontal(|ui| {
                    ui.checkbox(&mut r.enabled, "");
                    ui.add(
                        egui::TextEdit::singleline(&mut r.pattern)
                            .hint_text(kind_hint(RuleKind::Source))
                            .desired_width(ui.available_width() - 40.0),
                    );
                    if ui.small_button("\u{2715}").on_hover_text("Remove rule").clicked() {
                        remove = Some(i);
                    }
                });
            }
            ui.horizontal(|ui| {
                if ui.button("+ Pick a running app\u{2026}").clicked() {
                    self.apps = Some(AppsPicker { target: id.into(), apps: platform::running_apps(), filter: String::new() });
                }
                if ui.button("+ Type a name").clicked() {
                    self.cfg.rules.push(Rule { kind: RuleKind::Source, pattern: String::new(), target: id.into(), enabled: true });
                }
            });
            if let Some(i) = remove {
                self.cfg.rules.remove(i);
            }
            ui.add_space(12.0);
            ui.weak(if cfg!(target_os = "linux") {
                "Tip: run with --pick <url> to force the picker."
            } else {
                "Tip: hold Shift while clicking a link to always get the picker."
            });
        });
    }

    fn general_page(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.label(RichText::new("General").size(20.0).strong());

            section(ui, "Default browser");
            ui.horizontal(|ui| {
                if self.is_default {
                    ui.colored_label(Color32::from_rgb(0x2b, 0x8a, 0x3e), "\u{2714} BrowserProfiler is your default browser");
                    if ui.small_button("Stop being default").clicked() {
                        self.message = Some(flip(platform::unregister()));
                    }
                } else {
                    ui.label("BrowserProfiler is not the default browser yet.");
                    if ui.add(egui::Button::new(RichText::new("Make default").color(Color32::WHITE)).fill(ACCENT)).clicked() {
                        self.message = Some(flip(platform::register()));
                    }
                }
                if ui.small_button("\u{21bb}").on_hover_text("Check again").clicked() {
                    self.is_default = platform::is_default();
                }
            });
            if let Some((m, ok)) = &self.message {
                let c = if *ok { ui.visuals().text_color() } else { ui.visuals().error_fg_color };
                ui.colored_label(c, m);
            }

            section(ui, "When no rule matches");
            let current = match &self.cfg.default_target {
                Some(id) => self.target_label(id),
                None => "Show the picker".into(),
            };
            egui::ComboBox::from_id_salt("fallback").width(320.0).selected_text(current).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.cfg.default_target, None, "Show the picker");
                for t in &self.targets {
                    ui.selectable_value(&mut self.cfg.default_target, Some(t.id.clone()), t.label());
                }
            });

            section(ui, "Login flows");
            ui.checkbox(&mut self.cfg.follow_login, "Keep login pages in the profile the app just used");
            ui.weak(
                "When an app (e.g. Kiro) opens a sign-in page or a localhost callback shortly after another link, \
                 it goes to the same profile instead of asking again.",
            );
            ui.add_enabled_ui(self.cfg.follow_login, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Within");
                    ui.add(egui::DragValue::new(&mut self.cfg.follow_minutes).range(1..=120).suffix(" min"));
                });
                ui.label("Login pages (one per line; *.example.com, paths allowed)");
                if ui
                    .add(egui::TextEdit::multiline(&mut self.login_text).desired_rows(5).desired_width(f32::INFINITY))
                    .changed()
                {
                    self.cfg.login_hosts =
                        self.login_text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
                }
            });

            section(ui, "Links");
            ui.checkbox(&mut self.cfg.unwrap_links, "Unwrap Outlook Safe Links and Google/Facebook/YouTube redirects");

            section(ui, "Other browsers");
            ui.weak("Any program that takes a link. {url} marks where the link goes; otherwise it is added last.");
            let mut remove = None;
            let mut changed = false;
            for (i, c) in self.cfg.custom_browsers.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    changed |= ui.add(egui::TextEdit::singleline(&mut c.name).hint_text("Name").desired_width(110.0)).changed();
                    changed |= ui
                        .add(egui::TextEdit::singleline(&mut c.path).hint_text("Path to program or .app").desired_width(250.0))
                        .changed();
                    changed |= ui
                        .add(egui::TextEdit::singleline(&mut c.args).hint_text("--incognito {url}").desired_width(ui.available_width() - 40.0))
                        .changed();
                    if ui.small_button("\u{2715}").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                self.cfg.custom_browsers.remove(i);
                changed = true;
            }
            if ui.button("+ Add browser").clicked() {
                self.cfg.custom_browsers.push(CustomBrowser { name: "Custom".into(), path: String::new(), args: String::new() });
                changed = true;
            }
            if changed || ui.small_button("Rescan browsers").clicked() {
                self.targets = browsers::detect(&self.cfg);
            }

            section(ui, "Try a link");
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.test_url).hint_text("https://\u{2026}").desired_width(330.0));
                ui.add(egui::TextEdit::singleline(&mut self.test_app).hint_text("from app (optional)").desired_width(150.0));
                if ui.button("Test").clicked() {
                    self.test_result = Some(self.test());
                }
            });
            if let Some(r) = &self.test_result {
                ui.label(r);
            }

            section(ui, "Files");
            ui.horizontal(|ui| {
                if ui.button("Edit config.json").clicked() {
                    platform::open_in_editor(&config::dir().join("config.json"));
                }
                if ui.button("Open folder").clicked() {
                    let _ = std::fs::create_dir_all(config::dir());
                    platform::open_path(&config::dir());
                }
            });
            ui.add_space(10.0);
            ui.weak(format!("BrowserProfiler {} \u{b7} MIT License", env!("CARGO_PKG_VERSION")));
        });
    }

    fn test(&self) -> String {
        let Some(url) = router::normalize_input(&self.test_url) else {
            return "Enter a full http(s) link.".into();
        };
        let ids: Vec<String> = self.targets.iter().map(|t| t.id.clone()).collect();
        let app = Some(self.test_app.trim()).filter(|s| !s.is_empty());
        let d = router::decide(&self.cfg, &ids, &config::State::default(), &url, app, config::now());
        let to = d.target.as_deref().map(|id| self.target_label(id)).unwrap_or_else(|| "the picker".into());
        let unwrapped = if d.url != url { format!("\n(unwrapped to {})", d.url) } else { String::new() };
        format!("\u{2192} {to}   \u{b7} {}{unwrapped}", d.reason)
    }

    fn apps_modal(&mut self, ctx: &egui::Context) {
        let Some(picker) = &mut self.apps else { return };
        let mut pick = None;
        let resp = egui::Modal::new(Id::new("apps")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(RichText::new("Links from which app?").size(16.0).strong());
            ui.weak("Apps running now. Start the app first if it is missing.");
            ui.add(egui::TextEdit::singleline(&mut picker.filter).hint_text("Search").desired_width(f32::INFINITY))
                .request_focus();
            let f = picker.filter.to_lowercase();
            egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                for name in picker.apps.iter().filter(|a| a.to_lowercase().contains(&f)) {
                    if ui.add(egui::Button::selectable(false, name).min_size(Vec2::new(ui.available_width(), 26.0))).clicked() {
                        pick = Some(name.clone());
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    ui.close();
                }
                if ui.button("Refresh").clicked() {
                    picker.apps = platform::running_apps();
                }
            });
        });
        if let Some(name) = pick {
            let target = picker.target.clone();
            self.cfg.rules.push(Rule { kind: RuleKind::Source, pattern: name, target, enabled: true });
            self.apps = None;
        } else if resp.should_close() {
            self.apps = None;
        }
    }
}

fn flip(r: Result<String, String>) -> (String, bool) {
    match r {
        Ok(m) => (m, true),
        Err(m) => (m, false),
    }
}

impl eframe::App for Settings {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::Panel::left("nav").exact_size(220.0).show(ui, |ui| self.nav(ui));
        egui::CentralPanel::default().show(ui, |ui| {
            egui::Frame::new().inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| match self.page.clone() {
                Page::Profile(id) => self.profile_page(ui, &id),
                Page::General => self.general_page(ui),
            });
        });
        self.apps_modal(&ctx);

        // Save as you go.
        let now = serde_json::to_string(&self.cfg).unwrap_or_default();
        if now != self.saved {
            match config::save(&self.cfg) {
                Ok(()) => self.saved = now,
                Err(e) => self.message = Some((format!("Could not save settings: {e}"), false)),
            }
        }
    }
}
