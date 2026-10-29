//! Languages other than English: their `lang/<tag>.txt` file, read the
//! way build.rs reads it, and getting that file. Each is the release asset
//! `lang-<tag>.txt` of this version, downloaded (through the OS's curl,
//! as updates are) when it is picked or is the system's, checked against
//! the size and SHA-256 build.rs saw, and kept beside config.json
//! (`lang/<tag>.txt`). Tests read the repository's files instead.

use super::table;
use std::path::PathBuf;

/// The CLDR plural forms, in a packed value's order.
const FORMS: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

/// `\n`, `\t`, `\\` and `\s` (a space); `None` for an unknown escape.
fn unescape(v: &str) -> Option<String> {
    let mut out = String::new();
    let mut it = v.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match it.next()? {
            'n' => '\n',
            't' => '\t',
            's' => ' ',
            '\\' => '\\',
            _ => return None,
        });
    }
    Some(out)
}

/// The `{name}` placeholders of `s`.
fn placeholders(s: &str) -> Vec<&str> {
    let mut v = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find('{') {
        rest = &rest[i + 1..];
        if let Some(j) = rest.find('}') {
            let name = &rest[..j];
            if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                v.push(name);
                rest = &rest[j + 1..];
            }
        }
    }
    v
}

/// A catalog file's values in key order (empty: the key is missing, so
/// English shows), a plural entry's forms joined by 0x1F. Lines build.rs
/// would warn about are left out: unknown keys, plain where English is
/// plural (or the other way), a `{placeholder}` English has not, a plain
/// string that leaves one out, a control character, a bad escape.
pub fn parse(text: &str) -> Vec<String> {
    let mut forms: Vec<[Option<String>; 6]> = vec![Default::default(); table::N];
    for line in text.lines() {
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('@') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let (k, Some(v)) = (k.trim(), unescape(v.trim())) else { continue };
        if v.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
            continue;
        }
        let (base, form) = match k.split_once('[') {
            Some((b, f)) => match FORMS.iter().position(|&p| Some(p) == f.strip_suffix(']')) {
                Some(i) => (b, Some(i)),
                None => continue,
            },
            None => (k, None),
        };
        let Ok(i) = table::KEYS.binary_search(&base) else { continue };
        if table::PLURAL[i] != form.is_some() {
            continue;
        }
        let mine = placeholders(&v);
        if mine.iter().any(|p| !table::PH[i].contains(p)) || (form.is_none() && table::PH[i].iter().any(|p| !mine.contains(p))) {
            continue;
        }
        forms[i][form.unwrap_or(5)] = Some(v);
    }
    forms
        .into_iter()
        .enumerate()
        .map(|(i, f)| {
            if table::PLURAL[i] {
                if f.iter().all(Option::is_none) {
                    return String::new();
                }
                f.map(Option::unwrap_or_default).join("\u{1f}")
            } else {
                f[5].clone().unwrap_or_default()
            }
        })
        .collect()
}

/// Where language `tag`'s downloaded file is kept.
pub fn cache_path(tag: &str) -> PathBuf {
    crate::config::dir().join("lang").join(format!("{tag}.txt"))
}

/// Whether `bytes` are the file build.rs saw (`size` bytes, `sha256`).
fn matches(bytes: &[u8], size: usize, sha256: &str) -> bool {
    bytes.len() == size && crate::sha256::hex(&crate::sha256::digest(bytes)) == sha256
}

/// Language `tag`'s file, if it is in the cache and is the one build.rs
/// saw (any other is ignored, and downloaded again).
#[cfg_attr(all(test, not(target_os = "linux")), allow(dead_code))]
pub fn cached(tag: &str, size: usize, sha256: &str) -> Option<String> {
    let bytes = std::fs::read(cache_path(tag)).ok()?;
    if !matches(&bytes, size, sha256) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// Why a language's file could not be had.
#[derive(Debug, PartialEq, Eq)]
pub enum Fail {
    /// This version's release has no file for it.
    NotPublished,
    /// The release's file is not the one this build was made with.
    Different,
    Other(String),
}

/// Download language `tag`'s file from this version's release into the
/// cache: written beside it, checked, then renamed over it.
pub fn download(tag: &str, size: usize, sha256: &str) -> Result<(), Fail> {
    let dest = cache_path(tag);
    let dir = dest.parent().expect("a folder");
    std::fs::create_dir_all(dir).map_err(|e| Fail::Other(e.to_string()))?;
    let tmp = dir.join(format!("{tag}.txt.{}.part", std::process::id()));
    let url = format!("{}v{}/lang-{tag}.txt", crate::update::DOWNLOAD_PREFIX, env!("CARGO_PKG_VERSION"));
    let got = crate::update::download(&url, &tmp)
        .map_err(|e| if e.contains("404") { Fail::NotPublished } else { Fail::Other(e) })
        .and_then(|()| std::fs::read(&tmp).map_err(|e| Fail::Other(e.to_string())));
    let done = match got {
        Ok(bytes) if matches(&bytes, size, sha256) => std::fs::rename(&tmp, &dest).map_err(|e| Fail::Other(e.to_string())),
        Ok(_) => Err(Fail::Different),
        Err(e) => Err(e),
    };
    let _ = std::fs::remove_file(&tmp);
    done
}

/// The repository's `lang/<tag>.txt` (tests).
#[cfg(test)]
pub fn repo(tag: &str) -> Option<String> {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("lang").join(format!("{tag}.txt"))).ok()
}
