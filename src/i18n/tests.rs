use super::*;

#[test]
fn keys_are_sorted_and_found() {
    assert!(table::KEYS.windows(2).all(|w| w[0] < w[1]), "sorted, unique");
    for (i, k) in table::KEYS.iter().enumerate() {
        assert_eq!(find(k), Some(i), "{k}");
    }
    assert_eq!(find("no.such.key"), None);
    assert_eq!(key!("settings.language").name(), "settings.language");
}

#[test]
fn english_is_first_and_complete() {
    assert_eq!(registry()[0].code, "en");
    assert_eq!(languages()[0].code, "en");
    for (i, v) in values(0).iter().enumerate() {
        assert!(!v.is_empty(), "English lacks {}", table::KEYS[i]);
    }
    assert_eq!(tr!("settings.language"), "Language");
    assert_eq!(current(), "en", "tests run in English");
}

#[test]
fn placeholders_are_filled() {
    assert_eq!(fmt("Saved {name} to {dir}", &[("name", &"a.png"), ("dir", &"D:")]), "Saved a.png to D:");
    assert_eq!(fmt("{x} {missing} {", &[("x", &1)]), "1 {missing} {");
    assert_eq!(fmt("{}", &[]), "{}");
    assert_eq!(tr!("welcome.step", n = 2, total = 3), "Step 2 of 3");
}

#[test]
fn pseudo_languages_derive_from_english() {
    let en = tr!("settings.language");
    let qps = with_lang("qps", || tr!("settings.language"));
    assert_eq!(qps, pseudo::pseudo(en, pseudo::Script::Accented));
    assert!(with_lang("qps-ar", is_rtl));
    assert!(with_lang("qps-ar", || tr!("settings.language")).chars().any(|c| ('\u{600}'..='\u{6ff}').contains(&c)));
    assert!(with_lang("qps-rtl", is_rtl));
    assert!(!with_lang("qps", is_rtl));
    assert_eq!(tr!("settings.language"), en, "back to English after with_lang");
    // Settings lists the real languages only.
    assert!(languages().iter().all(|l| !l.code.starts_with("qps")));
}

/// Headings' capitals: Turkish dotted and dotless i, other scripts as
/// they are; only ASCII capitals are tracked letter by letter.
#[test]
fn headings_upper_case_by_language() {
    assert_eq!(upper("profiles"), "PROFILES");
    assert_eq!(with_lang("tr", || upper("dil ayarı")), "D\u{130}L AYARI");
    assert_eq!(with_lang("de", || upper("größe")), "GRÖSSE");
    assert_eq!(with_lang("ar", || upper("عام")), "عام");
    assert!(tracks("APPEARANCE"));
    assert!(!tracks("GRÖSSE") && !tracks("عام"));
    // Right to left, letters one by one would run backwards.
    assert!(!with_rtl(|| tracks("APPEARANCE")));
}

#[test]
fn system_tags_match_languages() {
    let tags = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let codes = ["en", "de", "pt-BR", "pt-PT", "zh-Hans", "zh-Hant", "nb", "sr-Latn", "ar"];
    let m = |t: &[&str]| codes[best_in(&tags(t), &codes)];
    assert_eq!(m(&["en-US"]), "en");
    assert_eq!(m(&["C", "POSIX"]), "en");
    assert_eq!(m(&["xx-YY"]), "en", "unknown: English");
    assert_eq!(m(&["de_AT.UTF-8"]), "de");
    assert_eq!(m(&["xx", "de-CH"]), "de", "the first one known");
    assert_eq!(m(&["pt-PT"]), "pt-PT");
    assert_eq!(m(&["pt"]), "pt-BR");
    assert_eq!(m(&["zh-TW"]), "zh-Hant");
    assert_eq!(m(&["zh-CN"]), "zh-Hans");
    assert_eq!(m(&["no_NO"]), "nb");
    assert_eq!(m(&["sr-Cyrl-RS"]), "sr-Latn");
    assert_eq!(m(&["ar-EG"]), "ar");
    for c in codes {
        assert_eq!(m(&[c]), c);
    }
    // The real list: every embedded language is found by its own tag.
    for (i, k) in registry().iter().enumerate().filter(|(_, k)| !k.code.starts_with("qps")) {
        assert_eq!(best_match(&tags(&[k.code])), i, "{}", k.code);
    }
}

/// A setting names a language (any case) or means the system's.
#[test]
fn settings_pick_a_language() {
    let de = index_of("de").expect("German is built in");
    assert_eq!(resolve("de"), de);
    assert_eq!(resolve(" DE "), de);
    assert_eq!(resolve("qps"), resolve(""), "a test language is never a setting");
    assert_eq!(resolve("xx"), resolve(""));
}

/// The 35 languages are all here, each complete: every key, the plural
/// forms its rule uses, the English placeholders (build.rs drops a value
/// with others, which this catches as missing), and a name of its own.
#[test]
fn every_language_is_complete() {
    let langs = languages();
    assert_eq!(langs.len(), 35, "{:?}", langs.iter().map(|l| l.code).collect::<Vec<_>>());
    let mut missing = Vec::new();
    for (li, k) in registry().iter().enumerate().skip(1).filter(|(_, k)| k.packed.is_some()) {
        assert!(k.name != k.code, "{}: @name", k.code);
        let rule = plural::Rule::from_name(k.plural);
        assert!(rule != plural::Rule::OneOther || k.plural == "one_other", "{}: unknown @plural {}", k.code, k.plural);
        for (i, v) in values(li).iter().enumerate() {
            if v.is_empty() {
                missing.push(format!("{}: {}", k.code, table::KEYS[i]));
                continue;
            }
            if table::PLURAL[i] {
                let forms: Vec<&str> = v.split('\u{1f}').collect();
                let used: std::collections::BTreeSet<usize> = (0..200u64).map(|n| rule.category(n) as usize).collect();
                for c in used {
                    if forms.get(c).is_none_or(|f| f.is_empty()) {
                        missing.push(format!("{}: {}[{c}]", k.code, table::KEYS[i]));
                    }
                }
            }
        }
    }
    assert!(missing.is_empty(), "{} missing:\n{}", missing.len(), missing.join("\n"));
}

/// Every key of lang/en.txt is used somewhere in the code (a key left
/// behind costs every translator a line).
#[test]
fn every_key_is_used() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut all = String::new();
    let mut stack = vec![root];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("i18n/tests.rs") {
                all.push_str(&non_test(&std::fs::read_to_string(&p).unwrap()));
            }
        }
    }
    let unused: Vec<&str> = table::KEYS.iter().copied().filter(|k| !all.contains(&format!("\"{k}\""))).collect();
    assert!(unused.is_empty(), "keys no code uses: {unused:?}");
}

#[test]
fn plurals_pick_forms() {
    assert_eq!(trn!("profile.minutes", 1), "1 min");
    assert_eq!(trn!("profile.seconds", 45), "45 s");
    let p = with_lang("qps", || trn!("profile.minutes", 2));
    assert!(p.contains('2') && p.starts_with('['), "{p}");
    // A language with many forms picks the one its rule says.
    let ru = |n: u64| with_lang("ru", || trn!("profile.minutes", n));
    assert!(ru(1).contains('1') && ru(5).contains('5'));
}

/// Right to left, number pairs, signed and grouped numbers are wrapped in
/// a left-to-right isolate; single numbers, numbers in words and text
/// without digits are left alone.
#[test]
fn isolates_number_runs() {
    let iso = |s: &str| isolate_numbers(s).replace('\u{2066}', "<").replace('\u{2069}', ">");
    assert_eq!(iso("1180 × 760"), "<1180 × 760>");
    assert_eq!(iso("שמור 320 × 92 · 724, 120"), "שמור <320 × 92> · <724, 120>");
    assert_eq!(iso("{x}: 12:30, 3/4, 10–20"), "{x}: <12:30, 3/4, 10–20>");
    assert_eq!(iso("1\u{2009}234 px² · -5° · +3"), "<1\u{2009}234> px² · <-5>° · <+3>");
    assert_eq!(iso("50% · 1,234 · 2.5 · 7"), "50% · 1,234 · 2.5 · 7");
    assert_eq!(iso("no digits"), "no digits");
    let done = "\u{2066}1 × 2\u{2069}";
    assert_eq!(isolate_numbers(done), done, "already isolated");
    // tr! does it right to left only.
    assert!(with_rtl(|| tr!("welcome.step", n = 1, total = 3)).contains('1'));
}

/// Switching the language moves the generation on (windows lay
/// themselves out again) only when it changes.
#[test]
fn switching_bumps_the_generation() {
    let g = generation();
    bump();
    assert!(generation() > g);
}

/// The code with the test modules cut off (`#[cfg(test)] mod ...` to the
/// end of the file, as the crate writes them).
fn non_test(src: &str) -> String {
    let mut out = String::new();
    let mut lines = src.lines().peekable();
    while let Some(l) = lines.next() {
        if l.trim() == "#[cfg(test)]" {
            // Past further attributes: a module is cut to its end (the
            // file's end: the crate puts test modules last).
            let mut look = lines.clone();
            while look.peek().is_some_and(|n| n.trim_start().starts_with("#[")) {
                look.next();
            }
            if look.peek().is_some_and(|n| {
                let t = n.trim_start();
                t.starts_with("mod ") || t.starts_with("pub mod ") || t.starts_with("pub(crate) mod ")
            }) {
                break;
            }
        }
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// Words that are the same in every language: product, format and
/// codec names, key caps.
const SAME_EVERYWHERE: &[&str] = &["Waypoint", "PowerNapps", "powernapps.net", "https"];

/// UI text passed straight to a drawing, control or notice call is a
/// `tr!`, never a literal: every UI code path is scanned for literals in
/// those shapes (`text(ui, 12.0, "…"`, `.cbutton("id", "…"`, `Toast::new("…"`,
/// `label: "…"`, `=> "…"` arms of `label`/`tip` functions, and any
/// `=> "Capitalised …"` arm ...).
#[test]
fn no_untranslated_ui_literals() {
    // (what comes before, arguments to skip): the literal follows.
    const SHAPES: &[(&str, usize)] = &[
        ("text(ui, ", 1),
        ("text(f, ui, ", 1),
        (".text_at(", 1),
        ("text_w(", 1),
        ("tw(ui, ", 1),
        ("tw(&ui, ", 1),
        ("draw_text(", 2),
        ("Toast::new(", 0),
        ("Note::plain(", 0),
        ("Note::new(", 0),
        ("notify(", 0),
        ("say(", 0),
        (".cbutton(", 1),
        (".cbutton_ex(", 1),
        (".clink(", 1),
        (".clink_in(", 1),
        (".checkbox(", 1),
        (".button(", 1),
        ("button(ui, ", 1),
        ("srow(ui, tok, ", 0),
        ("srow_ex(ui, tok, ", 0),
        (".sec(", 0),
        (".label(", 0),
        (".note(", 0),
        (".heading(", 0),
        (".paragraph(", 0),
        (".cbutton_width(", 0),
        (".button_width(", 0),
        ("Kind::Label(", 0),
        ("label: ", 0),
        ("tip: ", 0),
        ("title: ", 0),
        ("caption: ", 0),
        ("group(ui, ", 0),
    ];
    // The string literal at the start of `s` (after spaces), if any.
    fn literal(s: &str) -> Option<&str> {
        let s = s.trim_start();
        let body = s.strip_prefix('"')?;
        let mut esc = false;
        for (i, c) in body.char_indices() {
            match c {
                '\\' if !esc => esc = true,
                '"' if !esc => return Some(&body[..i]),
                _ => esc = false,
            }
        }
        None
    }
    // `s` after `n` top-level commas (quotes and brackets respected).
    fn skip_args(s: &str, n: usize) -> Option<&str> {
        let (mut depth, mut quote, mut esc, mut left) = (0i32, false, false, n);
        if n == 0 {
            return Some(s);
        }
        for (i, c) in s.char_indices() {
            match c {
                '\\' if quote && !esc => {
                    esc = true;
                    continue;
                }
                '"' if !esc => quote = !quote,
                '(' | '[' | '{' if !quote => depth += 1,
                ')' | ']' | '}' if !quote => {
                    depth -= 1;
                    if depth < 0 {
                        return None;
                    }
                }
                ',' if !quote && depth == 0 => {
                    left -= 1;
                    if left == 0 {
                        return Some(&s[i + 1..]);
                    }
                }
                _ => {}
            }
            esc = false;
        }
        None
    }
    let words = |s: &str| {
        let mut run = 0;
        s.chars().any(|c| {
            run = if c.is_ascii_alphabetic() { run + 1 } else { 0 };
            run >= 2
        })
    };
    let label_fns = ["fn label(", "fn fixed_label(", "fn tip(", "fn title("];
    // Any match arm that picks a capitalised word or phrase is UI copy
    // too, except in these functions (file, function): names that are
    // not copy — font names, browser and profile names.
    const NOT_COPY: &[(&str, &str)] = &[
        ("text_win.rs", "fn face_name("),
        ("text_win.rs", "fn family_label("),
        ("text_macos.rs", "fn family_label("),
        ("text_macos.rs", "fn new("),
        ("browsers.rs", "fn "),
        ("main.rs", "fn "),
    ];
    let copy_like = |s: &str| {
        let mut c = s.chars();
        c.next().is_some_and(|c| c.is_ascii_uppercase()) && c.next().is_some_and(|c| c.is_ascii_lowercase())
    };
    let mut bad = Vec::new();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut stack = vec![root.clone()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                if name != "tests" {
                    stack.push(p);
                }
                continue;
            }
            if !name.ends_with(".rs") || name.contains("test") {
                continue;
            }
            let src = std::fs::read_to_string(&p).unwrap();
            let rel = p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
            let mut in_label_fn = false;
            let mut copy_fn = true;
            let code = non_test(&src);
            for (i, line) in code.lines().enumerate() {
                let t = line.trim_start();
                if t.starts_with("//") {
                    continue;
                }
                if t.contains("fn ") && (t.starts_with("fn ") || t.starts_with("pub") || t.starts_with("const fn ")) {
                    in_label_fn = label_fns.iter().any(|f| t.contains(f));
                    copy_fn = !NOT_COPY.iter().any(|&(file, f)| rel == file && t.contains(f));
                }
                let mut found: Vec<&str> = Vec::new();
                for &(needle, skip) in SHAPES {
                    for (at, _) in line.match_indices(needle) {
                        // A whole word: `text(` is not `context(`.
                        let before = line[..at].chars().next_back();
                        if !needle.starts_with(['.', ' ']) && before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                            continue;
                        }
                        if let Some(l) = skip_args(&line[at + needle.len()..], skip).and_then(literal) {
                            found.push(l);
                        }
                        // A row's help: `srow(ui, tok, label, Some("…")`.
                        if needle.starts_with("srow")
                            && let Some(help) = skip_args(&line[at + needle.len()..], 1).and_then(|r| r.trim_start().strip_prefix("Some("))
                        {
                            found.extend(literal(help));
                        }
                    }
                }
                for (at, _) in line.match_indices("=> ") {
                    if let Some(l) = literal(&line[at + 3..])
                        && (in_label_fn || copy_fn && copy_like(l))
                    {
                        found.push(l);
                    }
                }
                for f in found {
                    let rest: String = SAME_EVERYWHERE.iter().fold(f.to_string(), |s, w| s.replace(w, ""));
                    if words(&rest) {
                        bad.push(format!("{}:{}: \"{f}\"", p.strip_prefix(&root).unwrap().display(), i + 1));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} UI literals not through tr!:\n{}", bad.len(), bad.join("\n"));
}

/// A language file reads as build.rs reads it: unknown keys, wrong
/// placeholders and bad escapes are left out (English shows).
#[test]
fn files_parse_like_the_build() {
    let i = |k: &str| find(k).unwrap();
    let v = files::parse(
        "# a comment\n@name = X\nsettings.language = Sprache\nno.such.key = x\nsettings.opened = {nope} offen\n\
         launch.failed = {name}\nprofile.minutes[one] = eine Minute\nprofile.minutes[other] = {n} Minuten\ncommon.add = a\\qb\n",
    );
    assert_eq!(v.len(), table::N);
    assert_eq!(v[i("settings.language")], "Sprache");
    assert_eq!(v[i("settings.opened")], "", "a placeholder English has not");
    assert_eq!(v[i("launch.failed")], "", "a plain string leaves out {{error}}");
    assert_eq!(v[i("common.add")], "", "an unknown escape");
    assert_eq!(v[i("profile.minutes")], "\u{1f}eine Minute\u{1f}\u{1f}\u{1f}\u{1f}{n} Minuten");
    // Every shipped file reads whole.
    for l in languages().iter().skip(1) {
        let v = files::parse(&files::repo(l.code).unwrap());
        assert!(v.iter().all(|s| !s.is_empty()), "{} lacks a key", l.code);
    }
}

/// A language's file comes from this version's release, checked against
/// the size and SHA-256 the build saw, and is kept for next time.
/// (The fake curl is a shell script, as in the update tests.)
#[cfg(target_os = "linux")]
#[test]
fn files_download_and_check() {
    let _g = crate::testenv::lock();
    let de = registry().iter().find(|k| k.code == "de").unwrap().packed.unwrap();
    let url = format!("{}v{}/lang-de.txt", crate::update::DOWNLOAD_PREFIX, env!("CARGO_PKG_VERSION"));
    let real = files::repo("de").unwrap();
    let _ = std::fs::remove_file(files::cache_path("de"));
    // Missing from the release: an error, nothing kept.
    assert_eq!(files::download("de", de.size, de.sha256), Err(files::Fail::NotPublished));
    assert_eq!(files::cached("de", de.size, de.sha256), None);
    // Changed on the way: refused.
    crate::testenv::serve(&url, real.replace("Sprache", "Sprachx").as_bytes());
    assert_eq!(files::download("de", de.size, de.sha256), Err(files::Fail::Different));
    assert_eq!(files::cached("de", de.size, de.sha256), None);
    // The real file: kept, and read from the cache.
    crate::testenv::serve(&url, real.as_bytes());
    files::download("de", de.size, de.sha256).unwrap();
    assert_eq!(files::cached("de", de.size, de.sha256).as_deref(), Some(real.as_str()));
    // A cached file that is not the build's is ignored.
    std::fs::write(files::cache_path("de"), "settings.language = X\n").unwrap();
    assert_eq!(files::cached("de", de.size, de.sha256), None);
}

/// A file missing from the release, or not this build's, reads as "not
/// available for this version"; anything else is a failed download.
#[test]
fn download_failures_map_to_fetch() {
    assert_eq!(fetch_after(Ok(())), Fetch::Unknown);
    assert_eq!(fetch_after(Err(files::Fail::NotPublished)), Fetch::Unavailable);
    assert_eq!(fetch_after(Err(files::Fail::Different)), Fetch::Unavailable);
    assert_eq!(fetch_after(Err(files::Fail::Other("timed out".into()))), Fetch::Failed("timed out".into()));
}
