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
    /// Minutes after this rule opens a link during which the same app's
    /// sign-in pages and `localhost` callbacks follow it (0: off).
    pub follow: u64,
    /// The host whose link ends the follow (learned by recording a
    /// sign-in); empty: only sign-in sites follow, until the time is up.
    pub ends: String,
}

/// How long a new app rule keeps its sign-ins (minutes).
pub const FOLLOW_DEFAULT: u64 = 5;

impl Rule {
    pub fn new(kind: RuleKind, pattern: String, target: String) -> Rule {
        let follow = if kind == RuleKind::Source { FOLLOW_DEFAULT } else { 0 };
        Rule { kind, pattern, target, enabled: true, follow, ends: String::new() }
    }

    /// Names the rule in `state.json` while its sign-in follow runs.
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
    /// Pages that count as a sign-in step for a rule's follow.
    pub login_hosts: Vec<String>,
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
}


impl Default for Config {
    fn default() -> Self {
        Config {
            default_target: None,
            rules: vec![],
            custom_browsers: vec![],
            hidden: vec![],
            login_hosts: [
                "accounts.google.com",
                "login.microsoftonline.com",
                "login.microsoft.com",
                "login.live.com",
                "*.awsapps.com",
                "*.signin.aws",
                "signin.aws.amazon.com",
                "*.amazoncognito.com",
                "oidc.*.amazonaws.com",
                "*.auth0.com",
                "*.okta.com",
                "appleid.apple.com",
                "github.com/login*",
                "*.kiro.dev",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
            unwrap_links: true,
            theme: "system".into(),
            accent: String::new(),
            picker_size: "medium".into(),
            picker_group: "browser".into(),
            keep_in_tray: false,
            auto_update: true,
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

#[derive(Clone, Debug, Default)]
pub struct State {
    pub last: Option<LastOpen>,
    /// Linux: the default browser before we took over, restored on unregister.
    pub previous_default: Option<String>,
    /// The first-run welcome was shown (finished or skipped).
    pub welcomed: bool,
    /// The picker's size as the user last dragged it (logical px).
    pub picker_window: Option<(u32, u32)>,
    /// When updates were last looked for (Unix seconds) and the newest
    /// version seen then.
    pub update_checked: u64,
    pub update_latest: Option<String>,
    /// A sign-in being recorded (Settings > a rule > Record).
    pub recording: Option<Recording>,
}

#[derive(Clone, Debug, Default)]
pub struct Recording {
    /// The rule's [`Rule::key`].
    pub rule: String,
    /// The hosts of the links it opened, in order.
    pub hosts: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct LastOpen {
    pub target: String,
    pub source: Option<String>,
    pub at: u64,
    /// Seconds after `at` that sign-ins follow (0: no follow), and the
    /// rule that started it ([`Rule::key`]).
    pub follow: u64,
    pub rule: Option<String>,
}

impl LastOpen {
    /// Seconds of the follow left at `now`.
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

/// Add a host to the sign-in being recorded for `rule`.
pub fn note_recorded(rule: &str, host: &str) {
    let mut st = load_state();
    if let Some(r) = st.recording.as_mut().filter(|r| r.rule == rule) {
        r.hosts.push(host.to_string());
        let _ = save_state(&st);
    }
}

/// Record the target a link was just opened in, and the sign-in follow
/// it starts (`follow` seconds, by `rule`; 0 and `None` for none).
pub fn remember_last(target: &str, source: Option<&str>, follow: u64, rule: Option<String>) {
    let mut st = load_state();
    // A browser in front is not where a login flow started: keep the app
    // that did, so its later hops still follow.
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
            RuleKind::Domain => "Site is",
            RuleKind::Contains => "URL contains",
            RuleKind::StartsWith => "URL starts with",
            RuleKind::EndsWith => "URL ends with",
            RuleKind::Wildcard => "URL matches pattern",
            RuleKind::Regex => "URL matches regex",
            RuleKind::Source => "App is",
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
            ("follow", self.follow.into()),
            ("endsAt", self.ends.as_str().into()),
        ])
    }

    /// `legacy`: the follow an app rule gets when it was saved before
    /// rules had one (the old global "followLogin" / "followMinutes").
    fn from_json(v: &Value, legacy: u64) -> Option<Rule> {
        let kind = RuleKind::parse(v.get("kind")?.as_str()?)?;
        let follow = match v.get("follow").and_then(Value::as_i64) {
            Some(n) => u64::try_from(n).unwrap_or(0),
            None if kind == RuleKind::Source => legacy,
            None => 0,
        };
        Some(Rule {
            kind,
            pattern: str_of(v, "pattern")?,
            target: str_of(v, "target")?,
            enabled: v.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            follow,
            ends: str_of(v, "endsAt").unwrap_or_default(),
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
            ("loginHosts", strings(&self.login_hosts)),
            ("unwrapLinks", self.unwrap_links.into()),
            ("theme", self.theme.as_str().into()),
            ("accent", self.accent.as_str().into()),
            ("pickerSize", self.picker_size.as_str().into()),
            ("pickerGroup", self.picker_group.as_str().into()),
            ("keepInTray", self.keep_in_tray.into()),
            ("autoUpdate", self.auto_update.into()),
        ])
    }

    pub fn from_json(v: &Value) -> Config {
        let d = Config::default();
        let b = |k: &str, def: bool| v.get(k).and_then(Value::as_bool).unwrap_or(def);
        let s = |v: &Value| v.as_str().map(str::to_string);
        let minutes = v.get("followMinutes").and_then(Value::as_i64).and_then(|n| u64::try_from(n).ok());
        let legacy = if b("followLogin", true) { minutes.unwrap_or(FOLLOW_DEFAULT) } else { 0 };
        Config {
            default_target: str_of(v, "defaultTarget"),
            rules: list_of(v, "rules", |r| Rule::from_json(r, legacy)).unwrap_or(d.rules),
            custom_browsers: list_of(v, "customBrowsers", CustomBrowser::from_json).unwrap_or(d.custom_browsers),
            hidden: list_of(v, "hidden", s).unwrap_or(d.hidden),
            login_hosts: list_of(v, "loginHosts", s).unwrap_or(d.login_hosts),
            unwrap_links: b("unwrapLinks", d.unwrap_links),
            theme: str_of(v, "theme").unwrap_or(d.theme),
            accent: str_of(v, "accent").unwrap_or(d.accent),
            picker_size: str_of(v, "pickerSize").unwrap_or(d.picker_size),
            picker_group: str_of(v, "pickerGroup").unwrap_or(d.picker_group),
            keep_in_tray: b("keepInTray", d.keep_in_tray),
            auto_update: b("autoUpdate", d.auto_update),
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
            ("pickerWindow", win),
            ("updateChecked", self.update_checked.into()),
            ("updateLatest", self.update_latest.clone().into()),
            ("recording", self.recording.as_ref().map_or(Value::Null, |r| obj(vec![("rule", r.rule.as_str().into()), ("hosts", strings(&r.hosts))]))),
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
            picker_window: v.get("pickerWindow").and_then(|p| {
                let n = |k: &str| u32::try_from(p.get(k)?.as_i64()?).ok();
                Some((n("w")?, n("h")?))
            }),
            update_checked: v.get("updateChecked").and_then(Value::as_i64).and_then(|n| u64::try_from(n).ok()).unwrap_or(0),
            update_latest: str_of(v, "updateLatest"),
            recording: v.get("recording").and_then(|r| {
                Some(Recording { rule: str_of(r, "rule")?, hosts: list_of(r, "hosts", |h| h.as_str().map(str::to_string)).unwrap_or_default() })
            }),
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
        c.rules.push(Rule { kind: RuleKind::Source, pattern: "outlook".into(), target: "x".into(), enabled: false, follow: 15, ends: "a.b".into() });
        c.custom_browsers.push(CustomBrowser { name: "N".into(), path: "/p".into(), args: "--a {url}".into() });
        let back = Config::from_json(&json::parse(&c.to_json().pretty()).unwrap());
        assert_eq!(back.to_json(), c.to_json());
        // Unknown and missing keys: defaults.
        let d = Config::from_json(&json::parse(r#"{"theme":"dark","x":1}"#).unwrap());
        assert_eq!(d.theme, "dark");
        assert_eq!(d.login_hosts, Config::default().login_hosts);
    }

    #[test]
    fn old_follow_setting_moves_to_app_rules() {
        let rules = r#""rules":[{"kind":"source","pattern":"kiro","target":"x"},{"kind":"domain","pattern":"a.com","target":"x"}]"#;
        let c = Config::from_json(&json::parse(&format!("{{{rules},\"followMinutes\":15}}")).unwrap());
        assert_eq!((c.rules[0].follow, c.rules[1].follow), (15, 0));
        let c = Config::from_json(&json::parse(&format!("{{{rules},\"followLogin\":false}}")).unwrap());
        assert_eq!(c.rules[0].follow, 0);
        let c = Config::from_json(&json::parse(&format!("{{{rules}}}")).unwrap());
        assert_eq!(c.rules[0].follow, FOLLOW_DEFAULT);
        // Saved with the new key: as saved.
        let c = Config::from_json(&json::parse(r#"{"rules":[{"kind":"source","pattern":"k","target":"x","follow":0}]}"#).unwrap());
        assert_eq!(c.rules[0].follow, 0);
    }
}
