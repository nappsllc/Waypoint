//! Settings (config.json) and small runtime state (state.json).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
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
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub kind: RuleKind,
    pub pattern: String,
    pub target: String,
    #[serde(default = "yes")]
    pub enabled: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CustomBrowser {
    pub name: String,
    pub path: String,
    /// Arguments; `{url}` is replaced with the link, otherwise the link is appended.
    #[serde(default)]
    pub args: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    /// Target used when no rule matches. `None` shows the picker.
    pub default_target: Option<String>,
    pub rules: Vec<Rule>,
    pub custom_browsers: Vec<CustomBrowser>,
    /// Target ids hidden from the picker.
    pub hidden: Vec<String>,
    /// Keep app-opened login links in the profile used just before.
    pub follow_login: bool,
    pub follow_minutes: u64,
    pub login_hosts: Vec<String>,
    /// Unwrap Outlook Safe Links, Google/Facebook/YouTube redirects.
    pub unwrap_links: bool,
}

fn yes() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Config {
            default_target: None,
            rules: vec![],
            custom_browsers: vec![],
            hidden: vec![],
            follow_login: true,
            follow_minutes: 5,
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
        }
    }
}

pub fn dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("BrowserProfiler")
}

fn read<T: for<'a> Deserialize<'a> + Default>(name: &str) -> T {
    std::fs::read_to_string(dir().join(name))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write<T: Serialize>(name: &str, value: &T) -> Result<(), String> {
    let d = dir();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    // Write then rename so a crash never leaves a half-written file.
    let tmp = d.join(format!("{name}.tmp"));
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, d.join(name)).map_err(|e| e.to_string())
}

pub fn load() -> Config {
    read("config.json")
}

pub fn save(cfg: &Config) -> Result<(), String> {
    write("config.json", cfg)
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    pub last: Option<LastOpen>,
    /// Linux: the default browser before we took over, restored on unregister.
    pub previous_default: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LastOpen {
    pub target: String,
    pub source: Option<String>,
    pub at: u64,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn load_state() -> State {
    read("state.json")
}

pub fn save_state(state: &State) -> Result<(), String> {
    write("state.json", state)
}

/// Record the target a link was just opened in.
pub fn remember_last(target: &str, source: Option<&str>) {
    let mut st = load_state();
    st.last = Some(LastOpen {
        target: target.to_string(),
        source: source.map(str::to_string),
        at: now(),
    });
    let _ = save_state(&st);
}
