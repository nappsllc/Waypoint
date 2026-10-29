//! Site icons for domain and URL rules. Fetched only from the site itself
//! (`https://HOST/favicon.ico`, else the home page's `<link rel="icon">`),
//! on a thread, and kept in the config folder as the site sent it:
//! `favicons/HOST.icon` (a PNG or an ICO), or `HOST.none` when there was
//! none (tried again after a week).

use crate::appicon::Img;
use crate::config::RuleKind;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

const MAX_ICON: u64 = 64 * 1024;
const MAX_PAGE: u64 = 256 * 1024;
const RETRY: Duration = Duration::from_secs(7 * 24 * 3600);

/// Counts finished fetches, so a window showing icons draws again.
pub static FETCHED: AtomicU64 = AtomicU64::new(0);
/// Hosts asked for in this process (each is fetched once).
static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The host a rule's pattern names: `atlassian.net`, `github.com/acme`,
/// `*.example.org/*`. None for regexes, app rules and plain words.
pub fn host_of(kind: RuleKind, pattern: &str) -> Option<String> {
    if matches!(kind, RuleKind::Regex | RuleKind::Source) {
        return None;
    }
    let p = pattern.trim().to_ascii_lowercase();
    let rest = p.split_once("://").map_or(p.as_str(), |(_, r)| r);
    let host = rest.split(['/', '?', '#', ':']).next()?.trim_start_matches("*.").trim_start_matches('.');
    let ok = host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        && host.rsplit('.').next().is_some_and(|tld| tld.chars().any(|c| c.is_ascii_alphabetic()));
    ok.then(|| host.to_string())
}

fn dir() -> PathBuf {
    crate::config::dir().join("favicons")
}

/// `host`'s icon if it is here. Otherwise it is fetched in the background
/// (once, and not again within a week of finding none).
pub fn icon(host: &str) -> Option<Img> {
    if let Ok(b) = std::fs::read(dir().join(format!("{host}.icon"))) {
        return decode(&b);
    }
    let none = dir().join(format!("{host}.none"));
    let recent = std::fs::metadata(&none)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < RETRY);
    if !recent {
        ask(host);
    }
    None
}

fn ask(host: &str) {
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    if asked.iter().any(|h| h == host) {
        return;
    }
    asked.push(host.to_string());
    let host = host.to_string();
    std::thread::spawn(move || {
        fetch(&host);
        FETCHED.fetch_add(1, Ordering::SeqCst);
    });
}

/// Get `host`'s icon and keep it (or a mark that there is none).
fn fetch(host: &str) {
    let _ = std::fs::create_dir_all(dir());
    let _ = match from_site(host) {
        Some(b) => std::fs::write(dir().join(format!("{host}.icon")), b),
        None => std::fs::write(dir().join(format!("{host}.none")), b""),
    };
}

/// The icon file's bytes, once one decodes.
fn from_site(host: &str) -> Option<Vec<u8>> {
    let base = format!("https://{host}");
    let usable = |b: Vec<u8>| decode(&b).is_some().then_some(b);
    if let Some(b) = crate::update::fetch(&format!("{base}/favicon.ico"), MAX_ICON).ok().and_then(usable) {
        return Some(b);
    }
    let page = crate::update::fetch(&format!("{base}/"), MAX_PAGE).ok()?;
    let url = resolve(host, &icon_link(&String::from_utf8_lossy(&page))?)?;
    crate::update::fetch(&url, MAX_ICON).ok().and_then(usable)
}

/// The `href` of the page's first `<link rel="icon">` (or "shortcut icon").
fn icon_link(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut at = 0;
    while let Some(i) = lower[at..].find("<link") {
        let start = at + i;
        let end = start + lower[start..].find('>')?;
        let tag = &lower[start..end];
        let rel = attr(tag, "rel").unwrap_or_default();
        if rel.split_whitespace().any(|w| w == "icon") {
            // (The value from the original text: paths are case-sensitive.)
            let href = attr(tag, "href")?;
            let i = tag.find(&href)?;
            return Some(html[start + i..start + i + href.len()].to_string());
        }
        at = end;
    }
    None
}

/// An attribute's value in a (lowercased) tag, quoted or not.
fn attr(tag: &str, name: &str) -> Option<String> {
    let mut from = 0;
    while let Some(i) = tag[from..].find(name) {
        let at = from + i;
        from = at + name.len();
        let before = tag[..at].chars().last();
        let after = tag[from..].trim_start();
        if !before.is_some_and(char::is_whitespace) || !after.starts_with('=') {
            continue;
        }
        let v = after[1..].trim_start();
        return Some(match v.chars().next()? {
            q @ ('"' | '\'') => v[1..].split(q).next()?.to_string(),
            _ => v.split(|c: char| c.is_whitespace() || c == '>').next()?.to_string(),
        });
    }
    None
}

/// `href` as an https address on `host` itself; None if it points elsewhere.
fn resolve(host: &str, href: &str) -> Option<String> {
    let href = href.trim();
    if href.is_empty() || href.starts_with("data:") {
        return None;
    }
    let same = |rest: &str| {
        let h = rest.split(['/', '?', '#']).next()?;
        h.eq_ignore_ascii_case(host).then(|| format!("https://{rest}"))
    };
    if let Some(rest) = href.strip_prefix("https://").or_else(|| href.strip_prefix("//")) {
        return same(rest);
    }
    if href.contains("://") {
        return None;
    }
    Some(match href.strip_prefix('/') {
        Some(path) => format!("https://{host}/{path}"),
        None => format!("https://{host}/{href}"),
    })
}

/// A PNG, or the best entry of an ICO that holds a PNG or a 32-bit bitmap.
pub fn decode(b: &[u8]) -> Option<Img> {
    if b.starts_with(b"\x89PNG") {
        let p = crate::pngfile::decode(b).ok()?;
        return Some(Img { w: p.w, h: p.h, rgba: p.rgba });
    }
    if b.len() < 6 || b[..4] != [0, 0, 1, 0] {
        return None;
    }
    let n = u16::from_le_bytes([b[4], b[5]]) as usize;
    let u32_at = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?));
    (0..n)
        .filter_map(|e| {
            let d = 6 + e * 16;
            let (size, off) = (u32_at(d + 8)? as usize, u32_at(d + 12)? as usize);
            ico_entry(b.get(off..off.checked_add(size)?)?)
        })
        // The largest up to 64 px, else the smallest.
        .max_by_key(|i| if i.w <= 64 { i.w as i64 } else { -(i.w as i64) })
}

fn ico_entry(e: &[u8]) -> Option<Img> {
    if e.starts_with(b"\x89PNG") {
        let p = crate::pngfile::decode(e).ok()?;
        return Some(Img { w: p.w, h: p.h, rgba: p.rgba });
    }
    // BITMAPINFOHEADER: 32 bits, no compression; height counts the mask too.
    let i32_at = |i: usize| Some(i32::from_le_bytes(e.get(i..i + 4)?.try_into().ok()?));
    let header = i32_at(0)? as usize;
    let (w, h) = (i32_at(4)?, i32_at(8)? / 2);
    let bits = u16::from_le_bytes(e.get(14..16)?.try_into().ok()?);
    if !(1..=256).contains(&w) || !(1..=256).contains(&h) || bits != 32 || i32_at(16)? != 0 {
        return None;
    }
    let (w, h) = (w as usize, h as usize);
    let px = e.get(header..header + w * h * 4)?;
    let mut rgba = vec![0u8; w * h * 4];
    // Rows bottom to top, BGRA.
    for y in 0..h {
        for x in 0..w {
            let s = ((h - 1 - y) * w + x) * 4;
            let d = (y * w + x) * 4;
            rgba[d..d + 4].copy_from_slice(&[px[s + 2], px[s + 1], px[s], px[s + 3]]);
        }
    }
    // Old icons leave alpha at 0 everywhere: then they are opaque.
    if rgba.chunks(4).all(|p| p[3] == 0) {
        rgba.chunks_mut(4).for_each(|p| p[3] = 255);
    }
    Some(Img { w: w as u32, h: h as u32, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_from_rule_patterns() {
        let h = |k, p| host_of(k, p);
        assert_eq!(h(RuleKind::Domain, "atlassian.net").as_deref(), Some("atlassian.net"));
        assert_eq!(h(RuleKind::StartsWith, "https://github.com/acme").as_deref(), Some("github.com"));
        assert_eq!(h(RuleKind::Contains, "app.kiro.dev/signin").as_deref(), Some("app.kiro.dev"));
        assert_eq!(h(RuleKind::Wildcard, "*.example.org/*").as_deref(), Some("example.org"));
        assert_eq!(h(RuleKind::Domain, "Example.COM:8443").as_deref(), Some("example.com"));
        assert_eq!(h(RuleKind::Contains, "kiro"), None);
        assert_eq!(h(RuleKind::EndsWith, ".pdf"), None);
        assert_eq!(h(RuleKind::Wildcard, "*github*"), None);
        assert_eq!(h(RuleKind::Domain, "10.0.0.1"), None);
        assert_eq!(h(RuleKind::Regex, "github\\.com"), None);
        assert_eq!(h(RuleKind::Source, "slack.app"), None);
    }

    #[test]
    fn the_icon_link_and_where_it_points() {
        let html = r#"<head><LINK rel="stylesheet" href="a.css"><link href="/Static/Fav.PNG" rel="shortcut icon"></head>"#;
        assert_eq!(icon_link(html).as_deref(), Some("/Static/Fav.PNG"));
        assert_eq!(icon_link("<link rel=icon href=fav.ico>").as_deref(), Some("fav.ico"));
        assert_eq!(icon_link(r#"<link rel="apple-touch-icon" href="t.png">"#), None);
        assert_eq!(resolve("a.com", "/i.png").as_deref(), Some("https://a.com/i.png"));
        assert_eq!(resolve("a.com", "i.png").as_deref(), Some("https://a.com/i.png"));
        assert_eq!(resolve("a.com", "https://a.com/x/i.png").as_deref(), Some("https://a.com/x/i.png"));
        assert_eq!(resolve("a.com", "//A.com/i.png").as_deref(), Some("https://A.com/i.png"));
        assert_eq!(resolve("a.com", "https://cdn.other.net/i.png"), None, "only the site itself");
        assert_eq!(resolve("a.com", "http://a.com/i.png"), None);
        assert_eq!(resolve("a.com", "data:image/png;base64,AA"), None);
    }

    fn png(w: u32, c: [u8; 4]) -> Vec<u8> {
        let rgba: Vec<u8> = (0..w * w).flat_map(|_| c).collect();
        crate::pngfile::encode(w, w, crate::pngfile::Color::Rgba, &rgba).unwrap()
    }

    fn ico(entries: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![0, 0, 1, 0];
        out.extend((entries.len() as u16).to_le_bytes());
        let mut off = 6 + 16 * entries.len();
        for e in entries {
            out.extend([0u8; 8]);
            out.extend((e.len() as u32).to_le_bytes());
            out.extend((off as u32).to_le_bytes());
            off += e.len();
        }
        entries.iter().for_each(|e| out.extend(e));
        out
    }

    fn bmp32(w: i32, bgra: [u8; 4]) -> Vec<u8> {
        let mut e = Vec::new();
        for v in [40, w, w * 2] {
            e.extend(v.to_le_bytes());
        }
        e.extend(1u16.to_le_bytes());
        e.extend(32u16.to_le_bytes());
        e.extend([0u8; 24]);
        (0..w * w).for_each(|_| e.extend(bgra));
        e.extend(vec![0u8; (w * w / 8) as usize]);
        e
    }

    #[test]
    fn pngs_and_ico_entries_decode() {
        let p = decode(&png(4, [1, 2, 3, 255])).unwrap();
        assert_eq!((p.w, p.h, &p.rgba[..4]), (4, 4, &[1, 2, 3, 255][..]));
        // A 32-bit bitmap entry: BGRA rows, made opaque when alpha is all 0.
        let b = decode(&ico(&[bmp32(16, [10, 20, 30, 0])])).unwrap();
        assert_eq!((b.w, b.h, &b.rgba[..4]), (16, 16, &[30, 20, 10, 255][..]));
        // Of a 16 px bitmap and a 32 px PNG, the 32 px one.
        let best = decode(&ico(&[bmp32(16, [0, 0, 0, 255]), png(32, [9, 9, 9, 255])])).unwrap();
        assert_eq!(best.w, 32);
        // An 8-bit bitmap, or anything else, isn't read.
        let mut eight = bmp32(16, [0; 4]);
        eight[14] = 8;
        assert!(decode(&ico(&[eight])).is_none());
        assert!(decode(b"GIF89a").is_none());
        assert!(decode(&[0, 0, 1, 0, 9, 0]).is_none(), "entries past the end");
    }

    /// The icon comes from the site itself, through the test curl.
    #[cfg(target_os = "linux")]
    #[test]
    fn fetched_from_the_site_and_kept() {
        let _g = crate::testenv::lock();
        crate::testenv::serve("https://fav.example/favicon.ico", &ico(&[png(16, [5, 6, 7, 255])]));
        fetch("fav.example");
        let kept = icon("fav.example").unwrap();
        assert_eq!((kept.w, &kept.rgba[..4]), (16, &[5, 6, 7, 255][..]));
        // Nothing at all: a mark, and no new try for a week.
        fetch("none.example");
        assert!(dir().join("none.example.none").exists());
        assert!(icon("none.example").is_none());
        assert!(!ASKED.lock().unwrap().iter().any(|h| h == "none.example"));
    }
}
