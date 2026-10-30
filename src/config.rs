//! Settings (config.json) and small runtime state (state.json).

use crate::json::{self, Value};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RuleKind {
    /// Host equals the pattern or is a subdomain of it.
    Domain,
    /// `*` / `?` glob over the URL (scheme optional).
    Wildcard,
    /// Regular expression over the full URL.
    Regex,
    /// Case-insensitive substring of the full URL.
    Contains,
    /// Name of the app that opened the link (glob).
    Source,
    /// The URL (scheme and `www.` ignored) starts with the pattern.
    StartsWith,
    /// The URL without its query and fragment, or the host, ends with the pattern.
    EndsWith,
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub kind: RuleKind,
    pub pattern: String,
    pub target: String,
    pub enabled: bool,
    /// After this rule opens a link, every link the same app (or a
    /// browser) opens in the next `minutes` goes to its target too: a
    /// series of links like a corporate login.
    pub route_all: bool,
    pub minutes: u64,
}

/// The minutes a rule routes all links for, unless set.
pub const ROUTE_MINUTES: u64 = 2;

impl Rule {
    pub fn new(kind: RuleKind, pattern: String, target: String) -> Rule {
        Rule { kind, pattern, target, enabled: true, route_all: false, minutes: ROUTE_MINUTES }
    }

    /// Names the rule in `state.json` while it routes all links.
    pub fn key(&self) -> String {
        format!("{}:{}:{}", self.kind.name(), self.pattern.trim().to_lowercase(), self.target)
    }
}

#[derive(Clone, Debug)]
pub struct CustomBrowser {
    pub name: String,
    pub path: String,
    /// Arguments; `{url}` is replaced with the link, otherwise the link is appended.
    pub args: String,
}

#[derive(Clone, Debug)]
pub struct Config {
    /// Target used when no rule matches. `None` shows the picker.
    pub default_target: Option<String>,
    pub rules: Vec<Rule>,
    pub custom_browsers: Vec<CustomBrowser>,
    /// Target ids hidden from the picker.
    pub hidden: Vec<String>,
    /// Browsers (by name) whose tiles start a new line in the picker
    /// grouped by browser.
    pub new_line: Vec<String>,
    /// Unwrap Outlook Safe Links, Google/Facebook/YouTube redirects.
    pub unwrap_links: bool,
    /// "system", "dark" or "light".
    pub theme: String,
    /// Accent colour `#rrggbb`; empty for the theme's own.
    pub accent: String,
    /// Picker tiles: "small", "medium" or "large".
    pub picker_size: String,
    /// Picker order: "browser" (grouped by browser) or "name" (A to Z).
    pub picker_group: String,
    /// Stay in the tray between links (off: start per link, then exit).
    pub keep_in_tray: bool,
    /// Look for a new version once a day (installing always asks).
    pub auto_update: bool,
    /// The UI language's tag (`de`, `pt-BR`); empty for the system's.
    pub language: String,
}


impl Default for Config {
    fn default() -> Self {
        Config {
            default_target: None,
            rules: vec![],
            custom_browsers: vec![],
            hidden: vec![],
            new_line: vec![],
            unwrap_links: true,
            theme: "system".into(),
            accent: String::new(),
            picker_size: "medium".into(),
            picker_group: "browser".into(),
            keep_in_tray: false,
            auto_update: true,
            language: String::new(),
        }
    }
}

pub fn dir() -> PathBuf {
    crate::dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Waypoint")
}

fn read(name: &str) -> Option<Value> {
    json::parse(&std::fs::read_to_string(dir().join(name)).ok()?)
}

fn write(name: &str, value: Value) -> Result<(), String> {
    let d = dir();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let json = value.pretty();
    // Write then rename so a crash never leaves a half-written file.
    let tmp = d.join(format!("{name}.tmp"));
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, d.join(name)).map_err(|e| e.to_string())
}

pub fn load() -> Config {
    read("config.json").map(|v| Config::from_json(&v)).unwrap_or_default()
}

pub fn save(cfg: &Config) -> Result<(), String> {
    write("config.json", cfg.to_json())
}

/// Running as the Store (MSIX) build.
pub fn store_build() -> bool {
    #[cfg(windows)]
    return crate::win32::package_aumid().is_some();
    #[cfg(not(windows))]
    false
}

impl State {
    /// This build has shown its welcome.
    pub fn welcomed_here(&self) -> bool {
        self.welcomed_for(store_build())
    }

    fn welcomed_for(&self, store: bool) -> bool {
        if store { self.welcomed_store } else { self.welcomed }
    }

    /// Mark this build's welcome shown (or due again).
    pub fn set_welcomed(&mut self, on: bool) {
        self.set_welcomed_for(store_build(), on);
    }

    fn set_welcomed_for(&mut self, store: bool, on: bool) {
        if store {
            self.welcomed_store = on;
        } else {
            self.welcomed = on;
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub last: Option<LastOpen>,
    /// Linux: the default browser before we took over, restored on unregister.
    pub previous_default: Option<String>,
    /// The first-run welcome was shown (finished or skipped) by the
    /// unsigned build.
    pub welcomed: bool,
    /// Likewise by the Store build, which shares this file but has to be
    /// made the default browser on its own.
    pub welcomed_store: bool,
    /// The picker's size as the user last dragged it (logical px).
    pub picker_window: Option<(u32, u32)>,
    /// When updates were last looked for (Unix seconds) and the newest
    /// version seen then.
    pub update_checked: u64,
    pub update_latest: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct LastOpen {
    pub target: String,
    pub source: Option<String>,
    pub at: u64,
    /// Seconds after `at` that all links follow (0: none), and the rule
    /// that started it ([`Rule::key`]).
    pub follow: u64,
    pub rule: Option<String>,
}

impl LastOpen {
    /// Seconds left at `now` of all links following.
    pub fn follow_left(&self, now: u64) -> u64 {
        (self.at + self.follow).saturating_sub(now)
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn load_state() -> State {
    read("state.json").map(|v| State::from_json(&v)).unwrap_or_default()
}

pub fn save_state(state: &State) -> Result<(), String> {
    write("state.json", state.to_json())
}

/// Record the target a link was just opened in, and the routing of all
/// links it starts (`follow` seconds, by `rule`; 0 and `None` for none).
pub fn remember_last(target: &str, source: Option<&str>, follow: u64, rule: Option<String>) {
    let mut st = load_state();
    // A browser in front is not where a series of links started: keep
    // the app that did, so its later links still follow.
    let source = match source {
        Some(s) if crate::router::is_browser(s) => st.last.as_ref().and_then(|l| l.source.clone()),
        s => s.map(str::to_string),
    };
    st.last = Some(LastOpen { target: target.to_string(), source, at: now(), follow, rule });
    let _ = save_state(&st);
}

// --- JSON (camelCase keys; missing or mistyped keys keep their defaults) ----

fn obj(members: Vec<(&str, Value)>) -> Value {
    Value::Obj(members.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn strings(v: &[String]) -> Value {
    Value::Arr(v.iter().map(|s| Value::from(s.as_str())).collect())
}

fn str_of(v: &Value, k: &str) -> Option<String> {
    v.get(k)?.as_str().map(str::to_string)
}

fn list_of<T>(v: &Value, k: &str, f: impl Fn(&Value) -> Option<T>) -> Option<Vec<T>> {
    Some(v.get(k)?.as_array()?.iter().filter_map(f).collect())
}

impl RuleKind {
    pub fn name(self) -> &'static str {
        match self {
            RuleKind::Domain => "domain",
            RuleKind::Wildcard => "wildcard",
            RuleKind::Regex => "regex",
            RuleKind::Contains => "contains",
            RuleKind::Source => "source",
            RuleKind::StartsWith => "startsWith",
            RuleKind::EndsWith => "endsWith",
        }
    }

    /// How the rule reads in the UI: "<label> <pattern>".
    pub fn label(self) -> &'static str {
        match self {
            RuleKind::Domain => tr!("rule.kind.domain"),
            RuleKind::Contains => tr!("rule.kind.contains"),
            RuleKind::StartsWith => tr!("rule.kind.starts_with"),
            RuleKind::EndsWith => tr!("rule.kind.ends_with"),
            RuleKind::Wildcard => tr!("rule.kind.wildcard"),
            RuleKind::Regex => tr!("rule.kind.regex"),
            RuleKind::Source => tr!("rule.kind.source"),
        }
    }

    /// An example pattern, shown in an empty field.
    pub fn example(self) -> &'static str {
        match self {
            RuleKind::Domain => "powernapps.net",
            RuleKind::Contains => "powernapps.net/r/",
            RuleKind::StartsWith => "https://powernapps.net/r/",
            RuleKind::EndsWith => ".pdf",
            RuleKind::Wildcard => "*.powernapps.net/*",
            RuleKind::Regex => r"^https://(www\.)?powernapps\.net/",
            RuleKind::Source => "chrome",
        }
    }

    /// Every kind, in the order the UI lists them.
    pub const ALL: [RuleKind; 7] = [
        RuleKind::Domain,
        RuleKind::Contains,
        RuleKind::StartsWith,
        RuleKind::EndsWith,
        RuleKind::Wildcard,
        RuleKind::Regex,
        RuleKind::Source,
    ];

    fn parse(s: &str) -> Option<RuleKind> {
        RuleKind::ALL.into_iter().find(|k| k.name() == s)
    }
}

impl Rule {
    fn to_json(&self) -> Value {
        obj(vec![
            ("kind", self.kind.name().into()),
            ("pattern", self.pattern.as_str().into()),
            ("target", self.target.as_str().into()),
            ("enabled", self.enabled.into()),
            ("routeAll", self.route_all.into()),
            ("routeMinutes", self.minutes.into()),
        ])
    }

    /// `legacy`: whether an app rule saved before rules had "routeAll"
    /// gets it, and for how long (the old global "followLogin" /
    /// "followMinutes").
    fn from_json(v: &Value, legacy: (bool, u64)) -> Option<Rule> {
        let kind = RuleKind::parse(v.get("kind")?.as_str()?)?;
        let route_all = v.get("routeAll").and_then(Value::as_bool).unwrap_or(kind == RuleKind::Source && legacy.0);
        let minutes = v.get("routeMinutes").and_then(Value::as_i64).and_then(|n| u64::try_from(n).ok()).filter(|n| *n > 0);
        Some(Rule {
            kind,
            pattern: str_of(v, "pattern")?,
            target: str_of(v, "target")?,
            enabled: v.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            route_all,
            minutes: minutes.unwrap_or(legacy.1),
        })
    }
}

impl CustomBrowser {
    fn to_json(&self) -> Value {
        obj(vec![("name", self.name.as_str().into()), ("path", self.path.as_str().into()), ("args", self.args.as_str().into())])
    }

    fn from_json(v: &Value) -> Option<CustomBrowser> {
        Some(CustomBrowser { name: str_of(v, "name")?, path: str_of(v, "path")?, args: str_of(v, "args").unwrap_or_default() })
    }
}

impl Config {
    pub fn to_json(&self) -> Value {
        obj(vec![
            ("defaultTarget", self.default_target.clone().into()),
            ("rules", Value::Arr(self.rules.iter().map(Rule::to_json).collect())),
            ("customBrowsers", Value::Arr(self.custom_browsers.iter().map(CustomBrowser::to_json).collect())),
            ("hidden", strings(&self.hidden)),
            ("newLine", strings(&self.new_line)),
            ("unwrapLinks", self.unwrap_links.into()),
            ("theme", self.theme.as_str().into()),
            ("accent", self.accent.as_str().into()),
            ("pickerSize", self.picker_size.as_str().into()),
            ("pickerGroup", self.picker_group.as_str().into()),
            ("keepInTray", self.keep_in_tray.into()),
            ("autoUpdate", self.auto_update.into()),
            ("language", self.language.as_str().into()),
        ])
    }

    pub fn from_json(v: &Value) -> Config {
        let d = Config::default();
        let b = |k: &str, def: bool| v.get(k).and_then(Value::as_bool).unwrap_or(def);
        let s = |v: &Value| v.as_str().map(str::to_string);
        let minutes = v.get("followMinutes").and_then(Value::as_i64).and_then(|n| u64::try_from(n).ok());
        let legacy = (b("followLogin", true), minutes.filter(|n| *n > 0).unwrap_or(ROUTE_MINUTES));
        Config {
            default_target: str_of(v, "defaultTarget"),
            rules: list_of(v, "rules", |r| Rule::from_json(r, legacy)).unwrap_or(d.rules),
            custom_browsers: list_of(v, "customBrowsers", CustomBrowser::from_json).unwrap_or(d.custom_browsers),
            hidden: list_of(v, "hidden", s).unwrap_or(d.hidden),
            new_line: list_of(v, "newLine", s).unwrap_or(d.new_line),
            unwrap_links: b("unwrapLinks", d.unwrap_links),
            theme: str_of(v, "theme").unwrap_or(d.theme),
            accent: str_of(v, "accent").unwrap_or(d.accent),
            picker_size: str_of(v, "pickerSize").unwrap_or(d.picker_size),
            picker_group: str_of(v, "pickerGroup").unwrap_or(d.picker_group),
            keep_in_tray: b("keepInTray", d.keep_in_tray),
            auto_update: b("autoUpdate", d.auto_update),
            language: str_of(v, "language").unwrap_or(d.language),
        }
    }
}

impl State {
    fn to_json(&self) -> Value {
        let last = self.last.as_ref().map_or(Value::Null, |l| {
            obj(vec![
                ("target", l.target.as_str().into()),
                ("source", l.source.clone().into()),
                ("at", l.at.into()),
                ("follow", l.follow.into()),
                ("rule", l.rule.clone().into()),
            ])
        });
        let win = self.picker_window.map_or(Value::Null, |(w, h)| obj(vec![("w", u64::from(w).into()), ("h", u64::from(h).into())]));
        obj(vec![
            ("last", last),
            ("previousDefault", self.previous_default.clone().into()),
            ("welcomed", self.welcomed.into()),
            ("welcomedStore", self.welcomed_store.into()),
            ("pickerWindow", win),
            ("updateChecked", self.update_checked.into()),
            ("updateLatest", self.update_latest.clone().into()),
        ])
    }

    fn from_json(v: &Value) -> State {
        let last = v.get("last").and_then(|l| {
            Some(LastOpen {
                target: str_of(l, "target")?,
                source: str_of(l, "source"),
                at: u64::try_from(l.get("at")?.as_i64()?).ok()?,
                follow: l.get("follow").and_then(Value::as_i64).and_then(|n| u64::try_from(n).ok()).unwrap_or(0),
                rule: str_of(l, "rule"),
            })
        });
        State {
            last,
            previous_default: str_of(v, "previousDefault"),
            welcomed: v.get("welcomed").and_then(Value::as_bool).unwrap_or(false),
            welcomed_store: v.get("welcomedStore").and_then(Value::as_bool).unwrap_or(false),
            picker_window: v.get("pickerWindow").and_then(|p| {
                let n = |k: &str| u32::try_from(p.get(k)?.as_i64()?).ok();
                Some((n("w")?, n("h")?))
            }),
            update_checked: v.get("updateChecked").and_then(Value::as_i64).and_then(|n| u64::try_from(n).ok()).unwrap_or(0),
            update_latest: str_of(v, "updateLatest"),
        }
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trips() {
        let mut c = Config::default();
        c.default_target = Some("chrome:Default".into());
        c.rules.push(Rule { kind: RuleKind::Source, pattern: "outlook".into(), target: "x".into(), enabled: false, route_all: true, minutes: 5 });
        c.custom_browsers.push(CustomBrowser { name: "N".into(), path: "/p".into(), args: "--a {url}".into() });
        c.new_line = vec!["Edge".into(), "Firefox".into()];
        let back = Config::from_json(&json::parse(&c.to_json().pretty()).unwrap());
        assert_eq!(back.to_json(), c.to_json());
        // Unknown and missing keys: defaults.
        let d = Config::from_json(&json::parse(r#"{"theme":"dark","x":1}"#).unwrap());
        assert_eq!(d.theme, "dark");
    }

    #[test]
    fn old_follow_setting_moves_to_app_rules() {
        let rules = r#""rules":[{"kind":"source","pattern":"kiro","target":"x"},{"kind":"domain","pattern":"a.com","target":"x"}]"#;
        let c = Config::from_json(&json::parse(&format!("{{{rules},\"followMinutes\":5}}")).unwrap());
        assert_eq!((c.rules[0].route_all, c.rules[0].minutes, c.rules[1].route_all), (true, 5, false));
        let c = Config::from_json(&json::parse(&format!("{{{rules},\"followLogin\":false}}")).unwrap());
        assert!(!c.rules[0].route_all);
        let c = Config::from_json(&json::parse(&format!("{{{rules}}}")).unwrap());
        assert_eq!((c.rules[0].route_all, c.rules[0].minutes), (true, ROUTE_MINUTES));
        // Saved with the new keys: as saved.
        let c = Config::from_json(&json::parse(r#"{"rules":[{"kind":"source","pattern":"k","target":"x","routeAll":false,"routeMinutes":1}]}"#).unwrap());
        assert_eq!((c.rules[0].route_all, c.rules[0].minutes), (false, 1));
    }

    #[test]
    fn each_build_shows_its_own_welcome() {
        // State written before the Store build: welcomed by the unsigned one.
        let mut st = State::from_json(&json::parse(r#"{"welcomed":true}"#).unwrap());
        assert!(st.welcomed_for(false));
        assert!(!st.welcomed_for(true), "the Store build still welcomes");
        st.set_welcomed_for(true, true);
        let back = State::from_json(&json::parse(&st.to_json().pretty()).unwrap());
        assert!(back.welcomed_for(true) && back.welcomed_for(false));
        // --welcome in one build leaves the other's as it was.
        let mut st = back;
        st.set_welcomed_for(true, false);
        assert!(!st.welcomed_for(true) && st.welcomed_for(false));
    }
}
