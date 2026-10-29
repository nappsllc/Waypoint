//! UI translations, after Rustshot's. Every user-visible string goes
//! through [`tr!`] (or [`trn!`] for a count, [`key!`] where a constant
//! needs to hold one) with a key of `lang/en.txt`. English is the source
//! and the fallback, and the only language in the binary (build.rs packs
//! it). The others are downloaded when picked or when they are the
//! system's ([`files`]), and English shows until one is here. A key a
//! language lacks, or gets wrong (its `{placeholders}` differ), shows in
//! English. Keys are checked at compile
//! time: an unknown key, or a named argument the English string has no
//! `{placeholder}` for, does not build.
//!
//! The language is Settings › General › Language (`language` in
//! config.json): empty for the system's, else a tag. Switching it bumps
//! [`generation`]; open windows lay themselves out again on their next
//! timer tick, and right-to-left languages mirror them ([`is_rtl`]).
//!
//! Tests stay in English unless they pick a language ([`with_lang`]), and
//! have three pseudo-languages made from English (never shipped): `qps`
//! (accented, 40 % longer, bracketed: overflow and pieced-together strings
//! show), `qps-rtl` (Hebrew letters, right to left) and `qps-ar` (Arabic
//! letters: shaping).

mod files;
pub mod plural;
#[cfg(test)]
pub mod pseudo;
mod sys;

use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// A language as build.rs packed it.
#[allow(dead_code)]
struct Lang {
    code: &'static str,
    /// Its own name for itself ("Deutsch").
    name: &'static str,
    rtl: bool,
    /// Its plural rule ([`plural::Rule::from_name`]).
    plural: &'static str,
    /// Where its compressed table is in `table::BLOB`, and its size
    /// inflated (English; the others are files: `len` 0).
    at: usize,
    len: usize,
    raw_len: usize,
    /// Its `lang/<tag>.txt`: size and SHA-256 (a download is checked).
    size: usize,
    sha256: &'static str,
}

#[allow(dead_code, clippy::all)]
mod table {
    use super::Lang;
    include!(concat!(env!("OUT_DIR"), "/i18n_table.rs"));
}

/// A translatable string: an index into the key table, checked when the
/// constant is evaluated ([`Key::of`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Key(u16);

const fn cmp(a: &str, b: &str) -> i32 {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut i = 0;
    while i < a.len() && i < b.len() {
        if a[i] != b[i] {
            return a[i] as i32 - b[i] as i32;
        }
        i += 1;
    }
    a.len() as i32 - b.len() as i32
}

const fn find(k: &str) -> Option<usize> {
    let (mut lo, mut hi) = (0usize, table::N);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let c = cmp(table::KEYS[mid], k);
        if c == 0 {
            return Some(mid);
        }
        if c < 0 {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    None
}

impl Key {
    /// The plain (not plural) key `k`: a compile error in a constant when
    /// lang/en.txt has no such key.
    pub const fn of(k: &str) -> Key {
        match find(k) {
            Some(i) if !table::PLURAL[i] => Key(i as u16),
            Some(_) => panic!("a plural i18n key: use trn!"),
            None => panic!("unknown i18n key: add it to lang/en.txt"),
        }
    }

    /// The plural key `k` (`k[one]`, `k[other]`... in lang/en.txt).
    pub const fn of_plural(k: &str) -> Key {
        match find(k) {
            Some(i) if table::PLURAL[i] => Key(i as u16),
            Some(_) => panic!("not a plural i18n key: use tr!"),
            None => panic!("unknown i18n key: add it to lang/en.txt"),
        }
    }

    /// Whether the English string has `{name}` (compile-time argument checks).
    pub const fn has_ph(self, name: &str) -> bool {
        let ph = table::PH[self.0 as usize];
        let mut i = 0;
        while i < ph.len() {
            if cmp(ph[i], name) == 0 {
                return true;
            }
            i += 1;
        }
        false
    }

    /// The key's name (`settings.general.language`).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn name(self) -> &'static str {
        table::KEYS[self.0 as usize]
    }

    /// The string in the current language (English when it has none).
    /// (Never inlined: hundreds of call sites stay a call each.)
    #[inline(never)]
    pub fn get(self) -> &'static str {
        let v = values(current_index())[self.0 as usize];
        if v.is_empty() { values(0)[self.0 as usize] } else { v }
    }

    /// The plural form for `n` in the current language (its `other`, then
    /// English, when it lacks that form).
    #[inline(never)]
    pub fn plural(self, n: i64) -> &'static str {
        let pick = |lang: usize| -> &'static str {
            let v = values(lang)[self.0 as usize];
            if v.is_empty() {
                return "";
            }
            let c = plural::Rule::from_name(known(lang).plural).category(n.unsigned_abs()) as usize;
            match v.split('\u{1f}').nth(c) {
                Some(f) if !f.is_empty() => f,
                _ => v.split('\u{1f}').nth(5).unwrap_or(""),
            }
        };
        let s = pick(current_index());
        if s.is_empty() { pick(0) } else { s }
    }
}

/// A key reads as its string: `&key` passes for a `&str`, `key.len()`,
/// `format!("{key}")` and comparisons with strings work.
impl std::ops::Deref for Key {
    type Target = str;
    fn deref(&self) -> &str {
        self.get()
    }
}

impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.get())
    }
}

/// Right to left, a run of numbers joined by separators (`1180 × 760`,
/// `3/4`, `10–20`), a signed number (`-5`) or one grouped by thin spaces
/// (`1 234`) is wrapped in a left-to-right isolate (LRI … PDI), so it
/// keeps its order inside right-to-left text instead of reading backwards.
/// Strings that already hold an isolate are left as they are. [`fmt`] does
/// this for every filled-in string while the UI runs right to left; the
/// text renderers draw the isolates as nothing.
pub fn isolate_numbers(s: &str) -> String {
    const LRI: char = '\u{2066}';
    const PDI: char = '\u{2069}';
    if !s.bytes().any(|b| b.is_ascii_digit()) || s.contains([LRI, '\u{2067}', '\u{2068}', PDI]) {
        return s.to_string();
    }
    let c: Vec<char> = s.chars().collect();
    let digit = |i: usize| c.get(i).is_some_and(|c| c.is_ascii_digit());
    let space = |i: usize| c.get(i).is_some_and(|&c| matches!(c, ' ' | '\u{a0}' | '\u{2009}' | '\u{202f}'));
    // A number from `i` (digits, inner `.`/`,`/thin-space groups, a `%`):
    // its end and whether it holds a group space.
    let number = |i: usize| -> Option<(usize, bool)> {
        if !digit(i) {
            return None;
        }
        let (mut j, mut grouped) = (i, false);
        loop {
            while digit(j) {
                j += 1;
            }
            match c.get(j) {
                Some('.' | ',') if digit(j + 1) => j += 1,
                Some('\u{2009}' | '\u{202f}') if digit(j + 1) => {
                    grouped = true;
                    j += 1;
                }
                _ => break,
            }
        }
        if c.get(j) == Some(&'%') {
            j += 1;
        }
        Some((j, grouped))
    };
    // A separator from `i` and the number after it: that number's end.
    let joined = |i: usize| -> Option<(usize, bool)> {
        let mut j = i;
        while space(j) && j < i + 2 {
            j += 1;
        }
        if !c.get(j).is_some_and(|&c| matches!(c, '×' | 'x' | ',' | ':' | '/' | '–' | '-')) {
            return None;
        }
        j += 1;
        while space(j) && j < i + 4 {
            j += 1;
        }
        number(j)
    };
    let mut out = String::with_capacity(s.len() + 8);
    let mut i = 0;
    while i < c.len() {
        let word = i > 0 && (c[i - 1].is_alphanumeric() || c[i - 1] == '_');
        let sign = matches!(c[i], '-' | '+' | '\u{2212}') && digit(i + 1) && !word;
        let start = if sign { i + 1 } else { i };
        let Some((mut end, mut grouped)) = (!word || sign).then(|| number(start)).flatten() else {
            // Not a number's start: the character, or a word's whole digit run.
            let alnum = c[i].is_alphanumeric();
            out.push(c[i]);
            i += 1;
            while alnum && digit(i) {
                out.push(c[i]);
                i += 1;
            }
            continue;
        };
        let mut n = 1;
        while let Some((e, g)) = joined(end) {
            (end, grouped, n) = (e, grouped || g, n + 1);
        }
        let wrap = sign || grouped || n > 1;
        if wrap {
            out.push(LRI);
        }
        out.extend(&c[i..end]);
        if wrap {
            out.push(PDI);
        }
        i = end;
    }
    out
}

/// `s` with each `{name}` replaced by its argument (unknown ones kept);
/// right to left, number pairs kept in order ([`isolate_numbers`]).
#[inline(never)]
pub fn fmt(s: &str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(s.len() + 16);
    let mut rest = s;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let hit = after.find('}').and_then(|j| args.iter().find(|(n, _)| *n == &after[..j]).map(|(_, v)| (v, j)));
        match hit {
            Some((v, j)) => {
                let _ = write!(out, "{v}");
                rest = &after[j + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    if is_rtl() { isolate_numbers(&out) } else { out }
}

/// The key `$k` as a [`Key`] constant (for tables of strings).
#[macro_export]
macro_rules! key {
    ($k:literal) => {{
        const K: $crate::i18n::Key = $crate::i18n::Key::of($k);
        K
    }};
}

/// The string of key `$k` in the current language (`&'static str`), or
/// with `{name}` placeholders filled (`name = value` or just `name` for a
/// variable of that name; a `String`).
#[macro_export]
macro_rules! tr {
    ($k:literal) => {
        $crate::key!($k).get()
    };
    ($k:literal, $($name:ident $(= $v:expr)?),+ $(,)?) => {{
        const K: $crate::i18n::Key = $crate::i18n::Key::of($k);
        const _: () = { $( assert!(K.has_ph(stringify!($name)), concat!("i18n: no {{", stringify!($name), "}} in ", $k)); )+ };
        $crate::i18n::fmt(K.get(), &[$((stringify!($name), &$crate::__tr_arg!($name $(= $v)?) as &dyn ::std::fmt::Display)),+])
    }};
}

/// The plural form of key `$k` for count `$n` (also `{n}` in the string),
/// placeholders filled as in [`tr!`]; a `String`.
#[macro_export]
macro_rules! trn {
    ($k:literal, $n:expr $(, $name:ident $(= $v:expr)?)* $(,)?) => {{
        const K: $crate::i18n::Key = $crate::i18n::Key::of_plural($k);
        const _: () = { $( assert!(K.has_ph(stringify!($name)), concat!("i18n: no {{", stringify!($name), "}} in ", $k)); )* };
        let n = $n;
        $crate::i18n::fmt(K.plural(n as i64), &[("n", &n as &dyn ::std::fmt::Display) $(, (stringify!($name), &$crate::__tr_arg!($name $(= $v)?) as &dyn ::std::fmt::Display))*])
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tr_arg {
    ($name:ident) => {
        $name
    };
    ($name:ident = $v:expr) => {
        $v
    };
}

// ---------------------------------------------------------------- tables

/// A language this build knows: build.rs's, then (tests) the pseudo-languages.
struct Known {
    code: &'static str,
    name: &'static str,
    rtl: bool,
    plural: &'static str,
    /// Its build.rs entry (None: a pseudo-language, made from English).
    packed: Option<&'static Lang>,
    values: OnceLock<Vec<&'static str>>,
    /// Where getting its file stands (languages other than English).
    fetch: Mutex<Fetch>,
}

/// Where getting a language's file stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetch {
    /// Not looked for yet (or downloaded since: look again).
    Unknown,
    /// Not in the cache.
    #[cfg_attr(test, allow(dead_code))]
    Missing,
    Downloading,
    /// This version's release has no file for it (not published yet).
    Unavailable,
    Failed(String),
}

fn registry() -> &'static [Known] {
    static R: OnceLock<Vec<Known>> = OnceLock::new();
    R.get_or_init(|| {
        let known = |l: &'static Lang| Known {
            code: l.code,
            name: l.name,
            rtl: l.rtl,
            plural: l.plural,
            packed: Some(l),
            values: OnceLock::new(),
            fetch: Mutex::new(Fetch::Unknown),
        };
        #[allow(unused_mut)]
        let mut v: Vec<Known> = table::LANGS.iter().map(known).collect();
        #[cfg(test)]
        for (code, name, rtl) in
            [("qps", "Pseudo (accented, long)", false), ("qps-rtl", "Pseudo (right to left)", true), ("qps-ar", "Pseudo (Arabic letters)", true)]
        {
            v.push(Known { code, name, rtl, plural: "one_other", packed: None, values: OnceLock::new(), fetch: Mutex::new(Fetch::Unknown) });
        }
        v
    })
}

fn known(i: usize) -> &'static Known {
    let r = registry();
    &r[i.min(r.len() - 1)]
}

/// Language `i`'s values in key order (empty: English's): English's
/// inflated on first use, another's read from its file once it is here
/// (until then all empty, so English shows).
fn values(i: usize) -> &'static [&'static str] {
    let k = known(i);
    if let Some(v) = k.values.get() {
        return v;
    }
    match load(k) {
        Some(v) => k.values.get_or_init(|| v),
        None => {
            static NONE: OnceLock<Vec<&'static str>> = OnceLock::new();
            NONE.get_or_init(|| vec![""; table::N])
        }
    }
}

/// Language `k`'s values, if they can be had now.
fn load(k: &Known) -> Option<Vec<&'static str>> {
    let Some(l) = k.packed else {
        #[cfg(test)]
        {
            let sc = pseudo::Script::of(k.code);
            return Some(
                values(0)
                    .iter()
                    .map(|v| -> &'static str {
                        let forms: Vec<String> =
                            v.split('\u{1f}').map(|f| if f.is_empty() { String::new() } else { pseudo::pseudo(f, sc) }).collect();
                        Box::leak(forms.join("\u{1f}").into_boxed_str())
                    })
                    .collect(),
            );
        }
        #[cfg(not(test))]
        return None;
    };
    if l.len > 0 {
        let raw = match crate::deflate::inflate(&table::BLOB[l.at..l.at + l.len], l.raw_len) {
            Ok((b, _)) if b.len() == l.raw_len => b,
            _ => vec![0; table::N],
        };
        let s: &'static str = Box::leak(String::from_utf8(raw).unwrap_or_else(|_| "\0".repeat(table::N)).into_boxed_str());
        let mut v: Vec<&'static str> = s.split('\0').take(table::N).collect();
        v.resize(table::N, "");
        return Some(v);
    }
    // Tests read the repository's file; the app its downloaded copy.
    #[cfg(test)]
    let text = files::repo(k.code);
    #[cfg(not(test))]
    let text = {
        let mut f = k.fetch.lock().unwrap_or_else(|e| e.into_inner());
        if *f != Fetch::Unknown {
            return None;
        }
        let t = files::cached(k.code, l.size, l.sha256);
        if t.is_none() {
            *f = Fetch::Missing;
        }
        t
    };
    let text = text?;
    // The fonts its characters need, looked up before they are drawn.
    crate::text::prefetch_fonts(&text);
    Some(files::parse(&text).into_iter().map(|v| -> &'static str { if v.is_empty() { "" } else { Box::leak(v.into_boxed_str()) } }).collect())
}

/// Whether language `i`'s strings are here (English's always are).
fn is_loaded(i: usize) -> bool {
    values(i);
    known(i).values.get().is_some()
}

// ---------------------------------------------------------------- language

/// A language Settings offers: its tag and its own name for itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language {
    pub code: &'static str,
    pub name: &'static str,
}

/// The languages Settings offers: English, then every other language by tag.
pub fn languages() -> Vec<Language> {
    registry().iter().filter(|k| k.packed.is_some()).map(|k| Language { code: k.code, name: k.name }).collect()
}

/// The index of language `code` (exact, case-insensitive).
fn index_of(code: &str) -> Option<usize> {
    registry().iter().position(|k| k.code.eq_ignore_ascii_case(code))
}

/// The language the system's settings pick (its tag).
pub fn system_language() -> &'static str {
    known(best_match(&sys::preferred())).code
}

/// The best language for BCP 47 tags in preference order (`de-AT`,
/// `pt_BR.UTF-8`, `zh-Hant-TW`): an exact match, then the script or
/// region forms of Chinese, Portuguese, Norwegian and Serbian, then the
/// first language of the same primary subtag; English when none matches.
pub fn best_match(tags: &[String]) -> usize {
    best_in(tags, &registry().iter().map(|k| k.code).collect::<Vec<_>>())
}

/// [`best_match`] among `codes` (English first).
pub fn best_in(tags: &[String], codes: &[&str]) -> usize {
    let real = || codes.iter().copied().enumerate().filter(|(_, c)| !c.starts_with("qps"));
    for t in tags {
        let t = t.split(['.', '@']).next().unwrap_or("").replace('_', "-").to_ascii_lowercase();
        if t.is_empty() || t == "c" || t == "posix" {
            continue;
        }
        if let Some((i, _)) = real().find(|(_, c)| c.eq_ignore_ascii_case(&t)) {
            return i;
        }
        let parts: Vec<&str> = t.split('-').collect();
        let want: Option<&str> = match parts[0] {
            "zh" if parts.iter().any(|p| matches!(*p, "hant" | "tw" | "hk" | "mo")) => Some("zh-hant"),
            "zh" => Some("zh-hans"),
            "pt" if parts.get(1) == Some(&"pt") => Some("pt-pt"),
            "pt" => Some("pt-br"),
            "no" | "nn" => Some("nb"),
            "sr" | "sh" => Some("sr-latn"),
            _ => None,
        };
        if let Some(w) = want
            && let Some((i, _)) = real().find(|(_, c)| c.eq_ignore_ascii_case(w))
        {
            return i;
        }
        if let Some((i, _)) = real().find(|(_, c)| c.split('-').next().is_some_and(|p| p.eq_ignore_ascii_case(parts[0]))) {
            return i;
        }
    }
    0
}

static CUR: AtomicUsize = AtomicUsize::new(usize::MAX);
static GEN: AtomicU64 = AtomicU64::new(0);

fn current_index() -> usize {
    #[cfg(test)]
    if let Some(i) = OVERRIDE.with(|o| o.get()) {
        return i;
    }
    let i = CUR.load(Ordering::Relaxed);
    if i != usize::MAX {
        return i;
    }
    // The first use in a process: config.json's `language` (tests stay
    // in English unless they pick one).
    let i = if cfg!(test) { 0 } else { resolve(&crate::config::load().language) };
    let _ = CUR.compare_exchange(usize::MAX, i, Ordering::SeqCst, Ordering::SeqCst);
    CUR.load(Ordering::Relaxed)
}

/// The language a `language` setting means: a known tag, else the
/// system's.
fn resolve(setting: &str) -> usize {
    let s = setting.trim();
    if !s.is_empty()
        && let Some(i) = index_of(s).filter(|&i| known(i).packed.is_some())
    {
        return i;
    }
    best_match(&sys::preferred())
}

/// Switch to the `language` setting (empty: the system's); returns
/// whether the language changed (and [`generation`] moved on).
pub fn set_language(setting: &str) -> bool {
    current_index();
    let i = resolve(setting);
    let old = CUR.swap(i, Ordering::SeqCst);
    if old != i {
        bump();
        true
    } else {
        false
    }
}

/// Download the language in use if its file is not here yet, in the
/// background (Settings, the welcome and the tray ask; a link's picker
/// never waits on the network). English shows until it lands, then
/// [`generation`] moves on. A failed download is tried again only for
/// `retry` (the language picked again).
pub fn fetch_wanted(retry: bool) {
    let i = current_index();
    let k = known(i);
    let Some(l) = k.packed else { return };
    if l.len > 0 || is_loaded(i) {
        return;
    }
    {
        let mut f = k.fetch.lock().unwrap_or_else(|e| e.into_inner());
        match *f {
            Fetch::Downloading => return,
            Fetch::Failed(_) | Fetch::Unavailable if !retry => return,
            _ => *f = Fetch::Downloading,
        }
    }
    bump();
    std::thread::spawn(move || {
        let r = files::download(k.code, l.size, l.sha256);
        *k.fetch.lock().unwrap_or_else(|e| e.into_inner()) = fetch_after(r);
        bump();
    });
}

/// Where a download leaves a language. A release whose file is not this
/// build's (a build ahead of its release) has no file for this version either.
fn fetch_after(r: Result<(), files::Fail>) -> Fetch {
    match r {
        Ok(()) => Fetch::Unknown,
        Err(files::Fail::NotPublished | files::Fail::Different) => Fetch::Unavailable,
        Err(files::Fail::Other(e)) => Fetch::Failed(e),
    }
}

/// Where getting the language in use stands ([`Fetch::Unknown`] once it
/// is here).
pub fn fetch_state() -> Fetch {
    let i = current_index();
    if is_loaded(i) { Fetch::Unknown } else { known(i).fetch.lock().unwrap_or_else(|e| e.into_inner()).clone() }
}

/// The language in use's own name for itself.
pub fn current_name() -> &'static str {
    known(current_index()).name
}

/// Something changed that windows show: they lay themselves out again.
pub fn bump() {
    GEN.fetch_add(1, Ordering::SeqCst);
}

/// Bumped by every language switch: a window that drew with another
/// generation lays itself out again.
pub fn generation() -> u64 {
    GEN.load(Ordering::Relaxed)
}

/// The tag of the language shown (English until the one in use is here).
pub fn current() -> &'static str {
    let i = current_index();
    known(if is_loaded(i) { i } else { 0 }).code
}

/// Whether the current language is written right to left (the windows
/// mirror).
pub fn is_rtl() -> bool {
    #[cfg(test)]
    if FORCE_RTL.with(|f| f.get()) {
        return true;
    }
    let i = current_index();
    known(i).rtl && is_loaded(i)
}

/// `s` in capitals for the current language (headings): Turkish and
/// Azerbaijani map i to İ and ı to I; scripts without case are unchanged.
pub fn upper(s: &str) -> String {
    let p = current().split('-').next().unwrap_or("");
    if p.eq_ignore_ascii_case("tr") || p.eq_ignore_ascii_case("az") {
        s.chars()
            .map(|c| match c {
                'i' => "\u{130}".to_string(),
                'ı' => "I".to_string(),
                c => c.to_uppercase().collect(),
            })
            .collect()
    } else {
        s.to_uppercase()
    }
}

/// A heading's capitals are tracked letter by letter only when they are
/// plain ASCII (the baked font); any other string is drawn whole, so the
/// OS shaper sees the word. Never right to left: letters placed one by one
/// there would run backwards.
pub fn tracks(up: &str) -> bool {
    up.is_ascii() && !is_rtl()
}

#[cfg(test)]
thread_local! {
    /// [`with_lang`]'s language on this thread (tests run in parallel).
    static OVERRIDE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    /// [`with_rtl`]: this thread lays out right to left in its language.
    static FORCE_RTL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` with this thread in language `code`, then switch back.
#[cfg(test)]
pub fn with_lang<R>(code: &str, f: impl FnOnce() -> R) -> R {
    let i = index_of(code).unwrap_or_else(|| panic!("no language {code}"));
    let old = OVERRIDE.with(|o| o.replace(Some(i)));
    struct Back(Option<usize>);
    impl Drop for Back {
        fn drop(&mut self) {
            OVERRIDE.with(|o| o.set(self.0));
        }
    }
    let _back = Back(old);
    values(i);
    crate::text::wait_fonts();
    f()
}

/// Run `f` with this thread laid out right to left in its own (English)
/// strings: a mirrored frame that can be compared pixel for pixel with
/// the left-to-right one.
#[cfg(test)]
#[allow(dead_code)]
pub fn with_rtl<R>(f: impl FnOnce() -> R) -> R {
    let old = FORCE_RTL.with(|o| o.replace(true));
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            FORCE_RTL.with(|o| o.set(self.0));
        }
    }
    let _back = Back(old);
    f()
}

/// Whether `s` is a whole string of the current language's catalog (its
/// own or the English one a missing key falls back to; every plural
/// form): the fit tests' cut labels.
#[cfg(test)]
pub fn is_catalog_text(s: &str) -> bool {
    thread_local!(static SETS: std::cell::RefCell<std::collections::HashMap<usize, std::collections::HashSet<&'static str>>> = Default::default());
    let lang = current_index();
    SETS.with(|m| {
        let mut m = m.borrow_mut();
        let set = m.entry(lang).or_insert_with(|| {
            let mut set = std::collections::HashSet::new();
            for i in 0..table::N {
                let v = values(lang)[i];
                let v = if v.is_empty() { values(0)[i] } else { v };
                set.extend(v.split('\u{1f}').filter(|f| !f.is_empty()));
            }
            set
        });
        set.contains(s)
    })
}

/// The real languages the fit tests run in besides English: all of them
/// (tests read each one's file from lang/).
#[cfg(test)]
pub fn fit_langs() -> Vec<&'static str> {
    registry().iter().skip(1).filter(|k| k.packed.is_some()).map(|k| k.code).collect()
}

#[cfg(test)]
mod tests;
