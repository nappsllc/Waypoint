//! Decides where a link goes: a series of links a rule is routing, then rules, then the default.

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
        let Some(inner) = params.iter().find_map(|p| query_param(&current, p)) else {
            break;
        };
        if !(inner.starts_with("http://") || inner.starts_with("https://")) {
            break;
        }
        current = inner;
    }
    current
}

pub fn host_of(url: &str) -> String {
    let Some((_, rest)) = url.split_once("://") else {
        return String::new();
    };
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

#[derive(Debug, Clone, Default)]
pub struct Decision {
    /// The URL to open (after unwrapping).
    pub url: String,
    /// `None` means: ask with the picker.
    pub target: Option<String>,
    pub reason: String,
    /// The routing of all links opening it starts or extends: seconds,
    /// and the rule's [`Rule::key`].
    pub follow: u64,
    pub rule: Option<String>,
}

/// The rule routing all links at `now`, if a link from `source` is one
/// of them: the same app as the link that started it, a browser (the
/// user clicking through the previous link there) or an unknown app.
fn following<'a>(cfg: &'a Config, state: &State, source: Option<&str>, now: u64) -> Option<&'a Rule> {
    let last = state.last.as_ref()?;
    if last.follow_left(now) == 0 {
        return None;
    }
    let source = source.filter(|s| !is_browser(s));
    if let (Some(a), Some(b)) = (source, last.source.as_deref())
        && app_name(a) != app_name(b)
    {
        return None;
    }
    // The rule is still there and routing (turning it off stops it).
    // Its window goes to the profile the series started in, which is the
    // rule's own or the one picked for it (Shift).
    cfg.rules.iter().find(|r| r.enabled && r.route_all && last.rule.as_deref() == Some(&r.key()))
}

/// The routing a link opened in a profile picked by hand (Shift) starts:
/// the series of the rule that would have opened it, in the picked profile.
pub fn routing_for_pick(cfg: &Config, url: &str, source: Option<&str>) -> (u64, Option<String>) {
    let host = host_of(url);
    in_order(cfg).find(|(_, r)| r.enabled && rule_matches(r, url, &host, source)).map_or((0, None), |(_, r)| routing(r))
}

/// The rules as they are tried, numbered: site rules win over app rules;
/// within each group the first match wins.
fn in_order(cfg: &Config) -> impl Iterator<Item = (usize, &Rule)> {
    let site = cfg.rules.iter().enumerate().filter(|(_, r)| r.kind != RuleKind::Source);
    site.chain(cfg.rules.iter().enumerate().filter(|(_, r)| r.kind == RuleKind::Source))
}

/// What opening a link by `rule` starts: seconds of routing all links.
fn routing(rule: &Rule) -> (u64, Option<String>) {
    if rule.route_all { (rule.minutes * 60, Some(rule.key())) } else { (0, None) }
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

    // A series of links running wins: it is the same login, in the
    // profile it started in.
    if let Some(rule) = following(cfg, state, source, now)
        && let Some(last) = state.last.as_ref().filter(|l| exists(&l.target))
    {
        let reason = tr!("route.after", kind = rule.kind.label(), pattern = rule.pattern);
        let (follow, rule_key) = routing(rule);
        return Decision { url, target: Some(last.target.clone()), reason, follow, rule: rule_key };
    }

    for (i, rule) in in_order(cfg) {
        if rule.enabled && exists(&rule.target) && rule_matches(rule, &url, &host, source) {
            let reason = tr!("route.rule", n = i + 1, kind = rule.kind.label(), pattern = rule.pattern);
            let (follow, rule_key) = routing(rule);
            return Decision { url, target: Some(rule.target.clone()), reason, follow, rule: rule_key };
        }
    }

    if let Some(t) = cfg.default_target.as_deref().filter(|t| exists(t)) {
        return Decision { url, target: Some(t.to_string()), reason: tr!("route.default").into(), ..Default::default() };
    }
    if known.len() == 1 {
        return Decision { url, target: Some(known[0].clone()), reason: tr!("route.only_browser").into(), ..Default::default() };
    }
    Decision { url, target: None, reason: tr!("route.ask").into(), ..Default::default() }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use crate::config::LastOpen;

    fn rule(kind: RuleKind, pattern: &str, target: &str) -> Rule {
        Rule { kind, pattern: pattern.into(), target: target.into(), enabled: true, route_all: false, minutes: 2 }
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
    fn a_rule_routes_all_links_for_a_while() {
        let mut cfg = Config::default();
        let mut kiro = rule(RuleKind::Source, "kiro", "chrome:Profile 1");
        kiro.route_all = true;
        cfg.rules = vec![kiro];
        let known = vec!["chrome:Default".to_string(), "chrome:Profile 1".to_string()];

        // The rule opens Kiro's first link and starts 2 minutes of routing.
        let d = decide(&cfg, &known, &State::default(), "https://app.kiro.dev/signin?state=x", Some("Kiro"), 1000);
        assert_eq!((d.target.as_deref(), d.follow), (Some("chrome:Profile 1"), 120));
        let mut st = State::default();
        st.last = Some(LastOpen { target: d.target.unwrap(), source: Some("Kiro".into()), at: 1000, follow: d.follow, rule: d.rule });

        // Any link: an unknown app, or a browser in front (Kiro's AWS step).
        for (url, from) in [
            ("https://mfa.example.com/x", None),
            ("https://oidc.us-east-2.amazonaws.com/authorize?x=1", Some("msedge")),
            ("https://login.microsoftonline.com/x", Some("Microsoft Edge")),
        ] {
            let d = decide(&cfg, &known, &st, url, from, 1100);
            assert_eq!((d.target.as_deref(), d.follow), (Some("chrome:Profile 1"), 120), "{url}");
        }
        // Another app, or too late: ask.
        assert!(decide(&cfg, &known, &st, "https://x.com", Some("Slack"), 1100).target.is_none());
        assert!(decide(&cfg, &known, &st, "https://x.com", None, 1000 + 121).target.is_none());
        // The rule turned off, or not routing all links: neither.
        let mut off = cfg.clone();
        off.rules[0].enabled = false;
        assert!(decide(&off, &known, &st, "https://x.com", None, 1100).target.is_none());
        off.rules[0].enabled = true;
        off.rules[0].route_all = false;
        assert!(decide(&off, &known, &st, "https://x.com", None, 1100).target.is_none());
        assert_eq!(decide(&off, &known, &State::default(), "https://a.kiro.dev", Some("Kiro"), 1000).follow, 0);
        // A profile picked by hand routes nothing more.
        st.last = Some(LastOpen { target: "chrome:Profile 1".into(), source: Some("Kiro".into()), at: 1000, ..Default::default() });
        assert!(decide(&cfg, &known, &st, "https://x.com", Some("msedge"), 1100).target.is_none());
    }

    #[test]
    fn a_profile_picked_for_an_app_rule_takes_its_series() {
        let mut cfg = Config::default();
        let mut kiro = rule(RuleKind::Source, "kiro", "free");
        kiro.route_all = true;
        cfg.rules = vec![kiro, rule(RuleKind::Domain, "amazonaws.com", "other")];
        let known = vec!["free".to_string(), "corp".to_string(), "other".to_string()];
        // Shift: the picker; corp is picked for Kiro's first link.
        let (follow, key) = routing_for_pick(&cfg, "https://app.kiro.dev/signin", Some("Kiro"));
        assert_eq!(follow, 120);
        let mut st = State::default();
        st.last = Some(LastOpen { target: "corp".into(), source: Some("Kiro".into()), at: 1000, follow, rule: key });
        // The AWS step goes to corp, over the Kiro rule and a site rule.
        let d = decide(&cfg, &known, &st, "https://oidc.us-east-2.amazonaws.com/authorize", Some("Kiro"), 1010);
        assert_eq!(d.target.as_deref(), Some("corp"));
        // Afterwards the rule is back.
        let d = decide(&cfg, &known, &st, "https://app.kiro.dev/signin", Some("Kiro"), 1000 + 121);
        assert_eq!(d.target.as_deref(), Some("free"));
        // Picked for another app: no series.
        assert_eq!(routing_for_pick(&cfg, "https://x.com", Some("Slack")), (0, None));
    }

    #[test]
    fn a_sign_in_url_rule_times_the_series_and_a_pick_takes_it() {
        let mut cfg = Config::default();
        let mut signin = rule(RuleKind::Contains, "https://app.kiro.dev/signin", "free");
        signin.route_all = true;
        cfg.rules = vec![rule(RuleKind::Source, "kiro", "free"), signin];
        let known = vec!["free".to_string(), "corp".to_string()];
        // Sign in by the rule: the AWS step from Kiro follows it.
        let d = decide(&cfg, &known, &State::default(), "https://app.kiro.dev/signin?x=1", Some("Kiro"), 1000);
        assert_eq!((d.target.as_deref(), d.follow), (Some("free"), 120));
        // Shift: corp is picked for the sign-in link; the series is corp's.
        let (follow, key) = routing_for_pick(&cfg, "https://app.kiro.dev/signin?x=1", Some("Kiro"));
        assert_eq!(follow, 120);
        let mut st = State::default();
        st.last = Some(LastOpen { target: "corp".into(), source: Some("Kiro".into()), at: 1000, follow, rule: key });
        let d = decide(&cfg, &known, &st, "https://oidc.us-east-2.amazonaws.com/authorize", Some("Kiro"), 1010);
        assert_eq!(d.target.as_deref(), Some("corp"));
        // After it, Kiro's other links: the app rule, no timer.
        let d = decide(&cfg, &known, &st, "https://kiro.dev/docs", Some("Kiro"), 1000 + 121);
        assert_eq!((d.target.as_deref(), d.follow), (Some("free"), 0));
        // A pick for a link only the app rule matches starts nothing.
        assert_eq!(routing_for_pick(&cfg, "https://kiro.dev/docs", Some("Kiro")), (0, None));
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
