//! English-only stand-in for Rustshot's i18n: the drawing kit asks for a few
//! strings and for the text direction.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key(&'static str);

impl Key {
    pub const fn of(k: &'static str) -> Key {
        Key(k)
    }
    pub const fn of_plural(k: &'static str) -> Key {
        Key(k)
    }
    pub const fn has_ph(self, _name: &str) -> bool {
        true
    }
    pub fn name(self) -> &'static str {
        self.0
    }
    pub fn get(self) -> &'static str {
        en(self.0)
    }
}

impl std::ops::Deref for Key {
    type Target = str;
    fn deref(&self) -> &str {
        self.get()
    }
}

fn en(k: &'static str) -> &'static str {
    match k {
        "font.sans" => "Sans",
        "font.serif" => "Serif",
        "font.mono" => "Mono",
        "uisize.auto" => "Auto",
        "uisize.p75" => "75 %",
        "uisize.p90" => "90 %",
        "uisize.p100" => "100 %",
        "uisize.p125" => "125 %",
        "uisize.p150" => "150 %",
        "uisize.p200" => "200 %",
        "uisize.toast_auto" => "UI size Auto",
        "uisize.toast" => "UI size {n} %",
        "ui.key.press" => "Press shortcut…",
        "ui.key.esc_cancel" => "Esc to cancel",
        "ui.key.row_slot" => "{label} · {name}",
        "ui.key.press_a" => "Press a shortcut…",
        "ui.key.none" => "None",
        _ => k,
    }
}

/// `s` with each `{name}` replaced by its argument (unknown ones kept).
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
    out
}

pub fn current() -> &'static str {
    "en"
}
pub fn is_rtl() -> bool {
    false
}
pub fn generation() -> u64 {
    0
}
pub fn bump() {}
pub fn upper(s: &str) -> String {
    s.to_uppercase()
}
pub fn tracks(up: &str) -> bool {
    up.is_ascii()
}
pub fn is_catalog_text(_s: &str) -> bool {
    false
}
pub fn fit_langs() -> Vec<&'static str> {
    vec![]
}
pub fn isolate_numbers(s: &str) -> String {
    s.to_string()
}

#[macro_export]
macro_rules! key {
    ($k:literal) => {{
        const K: $crate::i18n::Key = $crate::i18n::Key::of($k);
        K
    }};
}

#[macro_export]
macro_rules! tr {
    ($k:literal) => {
        $crate::key!($k).get()
    };
    ($k:literal, $($name:ident $(= $v:expr)?),+ $(,)?) => {{
        $crate::i18n::fmt($crate::key!($k).get(), &[$((stringify!($name), &$crate::__tr_arg!($name $(= $v)?) as &dyn ::std::fmt::Display)),+])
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
