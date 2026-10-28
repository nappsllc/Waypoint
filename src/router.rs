//! Decides where a link goes: rules first, then login-flow follow, then the default.

use crate::config::{Config, Rule, RuleKind, State};
/// Scheme of a URL-looking string, lowercased (`https`, `file`, ...).
fn scheme_of(s: &str) -> Option<String> {
    let (scheme, _) = s.split_once(':')?;
    let mut chars = scheme.chars();
    let ok = chars.next()?.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    ok.then(|| scheme.to_ascii_lowercase())
}

/// Our own scheme, which a bookmarklet or extension uses to hand over
/// the page or link it is on: `waypoint:<url>` (also
/// `waypoint://<url>`, and the link percent-encoded).
pub const OWN_SCHEME: &str = "waypoint";

fn strip_own_scheme(raw: &str) -> Option<String> {
    if scheme_of(raw).as_deref() != Some(OWN_SCHEME) {
        return None;
    }
    let rest = &raw[OWN_SCHEME.len() + 1..];
    // `waypoint://https://x` and `waypoint://https//x` (some
    // apps drop the colon after the second scheme).
    let rest = rest.strip_prefix("//").filter(|r| scheme_of(r).is_some() || r.starts_with("http")).unwrap_or(rest);
    let rest = if rest.len() > 6 && rest[..6].eq_ignore_ascii_case("http%3") || rest.len() > 7 && rest[..7].eq_ignore_ascii_case("https%3") {
        percent_decode(rest)
    } else {
        rest.to_string()
    };
    let fixed = ["https//", "http//"].iter().find_map(|p| rest.strip_prefix(p).map(|r| format!("{}://{r}", &p[..p.len() - 2])));
    Some(fixed.unwrap_or(rest))
}

/// Turn a command-line argument into a URL we are willing to route.
pub fn normalize_input(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if let Some(inner) = strip_own_scheme(raw) {
        return normalize_input(&inner).filter(|u| !u.starts_with("file:"));
    }
    match scheme_of(raw).as_deref() {
        // Pass the text through untouched: OAuth state and signatures must
        // reach the browser byte for byte.
        Some("http" | "https") if !host_of(raw).is_empty() => return Some(raw.to_string()),
        Some("file") => return Some(raw.to_string()),
        // A Windows path like C:\x.html looks like scheme "c".
        Some(s) if s.len() > 1 => return None,
        _ => {}
    }
    let path = std::path::Path::new(raw);
    if !path.is_file() {
        return None;
    }
    let abs = std::fs::canonicalize(path).ok()?;
    let s = abs.to_string_lossy();
    // canonicalize() on Windows yields \\?\C:\..., which file URLs dislike.
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s).replace('\\', "/");
    let mut out = String::from(if s.starts_with('/') { "file://" } else { "file:///" });
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"/:-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    Some(out)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() && s.is_char_boundary(i + 1) && s.is_char_boundary(i + 3) => {
                match u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Path part (from the first `/` after the host, before `?`/`#`).
fn path_of(url: &str) -> &str {
    let rest = without_scheme(url);
    let rest = &rest[rest.find(['/', '?', '#']).unwrap_or(rest.len())..];
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    &rest[..end]
}

/// Decoded value of a query parameter.
fn query_param(url: &str, key: &str) -> Option<String> {
    let q = url.split_once('?')?.1;
    let q = q.split('#').next().unwrap_or("");
    q.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        (percent_decode(k) == key).then(|| percent_decode(v))
    })
}

/// Follow well-known redirect wrappers to the real destination.
pub fn unwrap(url: &str) -> String {
    let mut current = url.to_string();
    for _ in 0..3 {
        let host = host_of(&current);
        let path = path_of(&current);
        let params: &[&str] = if host.ends_with("safelinks.protection.outlook.com") {
            &["url"]
        } else if (host.starts_with("www.google.") || host.starts_with("google.")) && path == "/url" {
            &["q", "url"]
        } else if matches!(host.as_str(), "l.facebook.com" | "lm.facebook.com" | "l.instagram.com") {
            &["u"]
        } else if host.ends_with("youtube.com") && path == "/redirect" {
            &["q"]
        } else if host == "slack-redir.net" {
            &["url"]
        } else {
            break;
        };
        let Some(inner) = params.iter().find_map(|p| query_param(&current, p)) else { break };
        if !(inner.starts_with("http://") || inner.starts_with("https://")) {
            break;
        }
        current = inner;
    }
    current
}

pub fn host_of(url: &str) -> String {
    let Some((_, rest)) = url.split_once("://") else { return String::new() };
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let hostport = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
    let host = if let Some(v6) = hostport.strip_prefix('[') {
        v6.split(']').next().unwrap_or("")
    } else {
        hostport.split(':').next().unwrap_or("")
    };
    host.trim_end_matches('.').to_ascii_lowercase()
}

fn without_scheme(url: &str) -> &str {
    url.split_once("://").map(|(_, r)| r).unwrap_or(url)
}

/// Case-insensitive glob with `*` (any run) and `?` (one char).
pub fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

fn domain_matches(pattern: &str, host: &str) -> bool {
    let p = pattern
        .trim()
        .trim_start_matches("*.")
        .trim_start_matches('.')
        .to_ascii_lowercase();
    !p.is_empty() && (host == p || host.ends_with(&format!(".{p}")))
}

/// App names compare in lowercase, without a folder or an `.exe` /
/// `.app` suffix.
pub fn app_name(s: &str) -> String {
    app_label(s).to_lowercase()
}

/// An app's name to show: the file name without `.exe` / `.app`.
pub fn app_label(s: &str) -> String {
    let s = s.trim().trim_end_matches(['/', '\\']);
    let s = s.rsplit(['/', '\\']).next().unwrap_or(s);
    let lower = s.to_lowercase();
    let cut = if lower.ends_with(".exe") || lower.ends_with(".app") { s.len() - 4 } else { s.len() };
    s[..cut].to_string()
}

pub fn rule_matches(rule: &Rule, url: &str, host: &str, source: Option<&str>) -> bool {
    let pat = rule.pattern.trim();
    if pat.is_empty() {
        return false;
    }
    match rule.kind {
        RuleKind::Domain => domain_matches(pat, host),
        RuleKind::Wildcard => {
            if pat.contains("://") {
                glob(pat, url)
            } else {
                glob(pat, without_scheme(url))
            }
        }
        RuleKind::Regex => crate::regex::Regex::new(pat).is_ok_and(|r| r.is_match(url)),
        RuleKind::Contains => url.to_lowercase().contains(&pat.to_lowercase()),
        RuleKind::Source => source.is_some_and(|s| glob(&app_name(pat), &app_name(s))),
        RuleKind::StartsWith => bare(url).starts_with(&bare(pat)),
        RuleKind::EndsWith => {
            let p = pat.to_lowercase();
            let p = p.trim_end_matches('/');
            let path = url.split(['?', '#']).next().unwrap_or(url).to_lowercase();
            path.trim_end_matches('/').ends_with(p) || host.ends_with(p)
        }
    }
}

/// Lowercase, without the scheme and a leading `www.`.
fn bare(s: &str) -> String {
    let s = s.trim().to_lowercase();
    let s = s.split_once("://").map_or(s.as_str(), |(_, r)| r);
    s.strip_prefix("www.").unwrap_or(s).to_string()
}

/// Whether an app (as `source_app` names it) is a web browser.
pub fn is_browser(app: &str) -> bool {
    const BROWSERS: &[&str] = &[
        "msedge", "microsoft edge", "microsoft-edge", "microsoft-edge-stable", "chrome", "google chrome",
        "google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "firefox", "firefox-esr",
        "brave", "brave browser", "brave-browser", "opera", "vivaldi", "vivaldi-bin", "arc", "safari",
        "librewolf", "waterfox", "floorp", "zen", "thorium", "browser", "iexplore",
    ];
    BROWSERS.contains(&app_name(app).as_str())
}

pub fn is_loopback(host: &str) -> bool {
    host == "localhost" || host.ends_with(".localhost") || host.starts_with("127.") || host == "::1"
}

/// Login hosts: `*.example.com` covers the apex too; a `/` adds a path glob.
pub fn is_login_url(cfg: &Config, url: &str, host: &str) -> bool {
    if is_loopback(host) {
        return true;
    }
    let rest = without_scheme(url);
    cfg.login_hosts.iter().any(|p| {
        let p = p.trim();
        if p.is_empty() {
            false
        } else if p.contains('/') {
            glob(p, rest)
        } else if let Some(base) = p.strip_prefix("*.") {
            (!base.contains('*') && domain_matches(base, host)) || glob(p, host)
        } else {
            glob(p, host)
        }
    })
}

#[derive(Debug, Clone)]
pub struct Decision {
    /// The URL to open (after unwrapping).
    pub url: String,
    /// `None` means: ask with the picker.
    pub target: Option<String>,
    pub reason: String,
}

pub fn decide(
    cfg: &Config,
    known: &[String],
    state: &State,
    url: &str,
    source: Option<&str>,
    now: u64,
) -> Decision {
    let url = if cfg.unwrap_links { unwrap(url) } else { url.to_string() };
    let host = host_of(&url);
    let exists = |id: &str| known.iter().any(|k| k == id);

    // Site rules win over app rules; within each group the first match wins.
    let ordered = cfg
        .rules
        .iter()
        .enumerate()
        .filter(|(_, r)| r.kind != RuleKind::Source)
        .chain(cfg.rules.iter().enumerate().filter(|(_, r)| r.kind == RuleKind::Source));
    for (i, rule) in ordered {
        if rule.enabled && exists(&rule.target) && rule_matches(rule, &url, &host, source) {
            let reason = format!("Rule {}: {} \u{201c}{}\u{201d}", i + 1, rule.kind.label(), rule.pattern);
            return Decision { url, target: Some(rule.target.clone()), reason };
        }
    }

    if cfg.follow_login
        && let Some(last) = &state.last {
            let fresh = now.saturating_sub(last.at) <= cfg.follow_minutes * 60;
            // Only follow the app that started the flow, when we know it.
            // A browser in front tells us nothing: the user just clicked
            // through the previous hop there (Kiro's AWS step starts while
            // Edge has the focus).
            let source = source.filter(|s| !is_browser(s));
            let same_app = match (source, last.source.as_deref()) {
                (Some(a), Some(b)) => app_name(a) == app_name(b),
                _ => true,
            };
            if fresh && same_app && exists(&last.target) && is_login_url(cfg, &url, &host) {
                return Decision {
                    url,
                    target: Some(last.target.clone()),
                    reason: "Login flow: same profile as the previous link".into(),
                };
            }
        }

    if let Some(t) = cfg.default_target.as_deref().filter(|t| exists(t)) {
        return Decision { url, target: Some(t.to_string()), reason: "Default".into() };
    }
    if known.len() == 1 {
        return Decision { url, target: Some(known[0].clone()), reason: "Only browser".into() };
    }
    Decision { url, target: None, reason: "No rule matched: ask".into() }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use crate::config::LastOpen;

    fn rule(kind: RuleKind, pattern: &str, target: &str) -> Rule {
        Rule { kind, pattern: pattern.into(), target: target.into(), enabled: true }
    }

    #[test]
    fn globbing() {
        assert!(glob("*.github.com/*", "api.github.com/x"));
        assert!(glob("github.com/acme/*", "GitHub.com/acme/repo"));
        assert!(!glob("github.com/acme/*", "github.com/other/repo"));
        assert!(glob("a?c", "abc"));
    }

    #[test]
    fn rules() {
        let u = "https://docs.github.com/en?x=1";
        let h = host_of(u);
        assert!(rule_matches(&rule(RuleKind::Domain, "github.com", "t"), u, &h, None));
        assert!(!rule_matches(&rule(RuleKind::Domain, "hub.com", "t"), u, &h, None));
        assert!(rule_matches(&rule(RuleKind::Wildcard, "*.github.com/en*", "t"), u, &h, None));
        assert!(rule_matches(&rule(RuleKind::Regex, r"docs\.github", "t"), u, &h, None));
        assert!(rule_matches(&rule(RuleKind::Source, "kiro", "t"), u, &h, Some("Kiro.exe")));
        assert!(!rule_matches(&rule(RuleKind::Source, "kiro", "t"), u, &h, None));
        assert!(rule_matches(&rule(RuleKind::StartsWith, "docs.github.com/en", "t"), u, &h, None));
        assert!(rule_matches(&rule(RuleKind::StartsWith, "https://www.Docs.GitHub.com/", "t"), u, &h, None));
        assert!(!rule_matches(&rule(RuleKind::StartsWith, "github.com", "t"), u, &h, None));
        assert!(rule_matches(&rule(RuleKind::EndsWith, "/en", "t"), u, &h, None));
        assert!(rule_matches(&rule(RuleKind::EndsWith, "github.com", "t"), u, &h, None));
        assert!(!rule_matches(&rule(RuleKind::EndsWith, "x=1", "t"), u, &h, None));
    }

    #[test]
    fn unwraps_safelinks() {
        let s = "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fexample.com%2Fa%3Fb%3D1&data=x";
        assert_eq!(unwrap(s), "https://example.com/a?b=1");
        assert_eq!(unwrap("https://www.google.com/url?q=https://x.org/&sa=D"), "https://x.org/");
        assert_eq!(unwrap("https://example.com/?url=https://x.org"), "https://example.com/?url=https://x.org");
    }

    #[test]
    fn keeps_oauth_url_intact() {
        let u = "https://view.awsapps.com/start/#/device?user_code=ABCD-EFGH&state=a%2Bb%3D";
        assert_eq!(normalize_input(u).unwrap(), u);
        assert!(normalize_input("kiro://callback").is_none());
        assert!(normalize_input("--evil-flag").is_none());
    }

    #[test]
    fn login_flow_follows_last_profile() {
        let cfg = Config::default();
        let known = vec!["chrome:Default".to_string(), "chrome:Profile 1".to_string()];
        let mut st = State::default();
        st.last = Some(LastOpen { target: "chrome:Profile 1".into(), source: Some("Kiro".into()), at: 1000 });

        let d = decide(&cfg, &known, &st, "http://127.0.0.1:53111/oauth/callback?code=x", Some("Kiro"), 1100);
        assert_eq!(d.target.as_deref(), Some("chrome:Profile 1"));
        let d = decide(&cfg, &known, &st, "https://login.microsoftonline.com/common/oauth2", Some("kiro.exe"), 1100);
        assert_eq!(d.target.as_deref(), Some("chrome:Profile 1"));
        let d = decide(&cfg, &known, &st, "https://d-123.awsapps.com/start", None, 1100);
        assert_eq!(d.target.as_deref(), Some("chrome:Profile 1"));
        // Another app, too late, or not a login page: ask.
        assert!(decide(&cfg, &known, &st, "http://localhost:1/cb", Some("Slack"), 1100).target.is_none());
        assert!(decide(&cfg, &known, &st, "http://localhost:1/cb", Some("Kiro"), 1000 + 301).target.is_none());
        assert!(decide(&cfg, &known, &st, "https://news.ycombinator.com", Some("Kiro"), 1100).target.is_none());
        // Kiro's second hop opens while the browser has the focus.
        let d = decide(&cfg, &known, &st, "https://oidc.us-east-2.amazonaws.com/authorize?x=1", Some("msedge"), 1100);
        assert_eq!(d.target.as_deref(), Some("chrome:Profile 1"));
        let d = decide(&cfg, &known, &st, "https://oidc.us-east-2.amazonaws.com/authorize?x=1", Some("Microsoft Edge"), 1100);
        assert_eq!(d.target.as_deref(), Some("chrome:Profile 1"));
    }

    #[test]
    fn rules_beat_default_and_skip_missing_targets() {
        let mut cfg = Config::default();
        cfg.default_target = Some("b".into());
        cfg.rules = vec![rule(RuleKind::Domain, "x.com", "gone"), rule(RuleKind::Domain, "x.com", "a")];
        let known = vec!["a".to_string(), "b".to_string()];
        let st = State::default();
        assert_eq!(decide(&cfg, &known, &st, "https://x.com", None, 0).target.as_deref(), Some("a"));
        assert_eq!(decide(&cfg, &known, &st, "https://y.com", None, 0).target.as_deref(), Some("b"));
    }

    #[test]
    fn site_rules_beat_app_rules() {
        let mut cfg = Config::default();
        cfg.rules = vec![rule(RuleKind::Source, "Slack", "a"), rule(RuleKind::Domain, "github.com", "b")];
        let known = vec!["a".to_string(), "b".to_string()];
        let st = State::default();
        let d = decide(&cfg, &known, &st, "https://github.com/x", Some("slack.exe"), 0);
        assert_eq!(d.target.as_deref(), Some("b"));
        let d = decide(&cfg, &known, &st, "https://example.com", Some("slack.exe"), 0);
        assert_eq!(d.target.as_deref(), Some("a"));
    }
}
