//! The Microsoft Store's screenshots, in every language: the picker, Settings,
//! a profile's rules and the Add rule sheet, over made-up profiles and
//! rules (nobody's real ones), each window centred on a 1920x1080 canvas.
//!
//! `cargo test --release store_shots -- --ignored`, on Windows (its text
//! stack shapes every script). PNGs go to `RUSTSHOT_PREVIEW_DIR`/LANG/.

use crate::browsers::{Launch, Target};
use crate::config::{Config, Rule, RuleKind};
use crate::pixbuf::PixBuf;
use std::path::PathBuf;

const CANVAS: (u32, u32) = (1920, 1080);
/// Settings (780x560) fits the canvas with room for its shadow.
const SCALE: f32 = 1.75;

/// The browsers' own programs, for their icons only (never started).
fn exe(rel: &str) -> PathBuf {
    let user = std::env::var("USERNAME").unwrap_or_default();
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
    PathBuf::from(rel.replace("{pf}", &pf).replace("{pf86}", &pf86).replace("{local}", &format!(r"C:\Users\{user}\AppData\Local")))
}

fn target(id: &str, browser: &str, profile: Option<&str>, email: Option<&str>, color: &str, exe_path: &str) -> Target {
    Target {
        id: id.into(),
        browser: browser.into(),
        profile: profile.map(Into::into),
        email: email.map(Into::into),
        color: color.into(),
        hidden: false,
        launch: Launch { exe: exe(exe_path), args: vec![], app_bundle: None },
        picture: None,
    }
}

/// The demo profiles' names in each language: Personal, Work, Banking,
/// Research, Private (as people would name their own).
const NAMES: &[(&str, [&str; 5])] = &[
    ("en", ["Personal", "Work", "Banking", "Research", "Private"]),
    ("ar", ["شخصي", "العمل", "البنك", "أبحاث", "خاص"]),
    ("bg", ["Лично", "Работа", "Банка", "Проучване", "Частно"]),
    ("cs", ["Osobní", "Práce", "Banka", "Výzkum", "Soukromé"]),
    ("da", ["Privat", "Arbejde", "Netbank", "Research", "Hemmelig"]),
    ("de", ["Privat", "Arbeit", "Banking", "Recherche", "Inkognito"]),
    ("el", ["Προσωπικό", "Εργασία", "Τράπεζα", "Έρευνα", "Ιδιωτικό"]),
    ("es", ["Personal", "Trabajo", "Banco", "Investigación", "Privado"]),
    ("fi", ["Oma", "Työ", "Pankki", "Tutkimus", "Yksityinen"]),
    ("fr", ["Perso", "Travail", "Banque", "Recherche", "Privé"]),
    ("he", ["אישי", "עבודה", "בנק", "מחקר", "פרטי"]),
    ("hi", ["निजी", "काम", "बैंकिंग", "रिसर्च", "प्राइवेट"]),
    ("hr", ["Osobno", "Posao", "Banka", "Istraživanje", "Privatno"]),
    ("hu", ["Személyes", "Munka", "Bank", "Kutatás", "Privát"]),
    ("id", ["Pribadi", "Kerja", "Bank", "Riset", "Privat"]),
    ("it", ["Personale", "Lavoro", "Banca", "Ricerca", "Privato"]),
    ("ja", ["個人", "仕事", "銀行", "リサーチ", "プライベート"]),
    ("ko", ["개인", "업무", "은행", "리서치", "비공개"]),
    ("lt", ["Asmeninis", "Darbas", "Bankas", "Tyrimai", "Privatus"]),
    ("nb", ["Privat", "Jobb", "Nettbank", "Research", "Skjult"]),
    ("nl", ["Persoonlijk", "Werk", "Bankieren", "Onderzoek", "Privé"]),
    ("pl", ["Osobisty", "Praca", "Bank", "Research", "Prywatny"]),
    ("pt-BR", ["Pessoal", "Trabalho", "Banco", "Pesquisa", "Privado"]),
    ("pt-PT", ["Pessoal", "Trabalho", "Banco", "Investigação", "Privado"]),
    ("ro", ["Personal", "Serviciu", "Bancă", "Cercetare", "Privat"]),
    ("ru", ["Личный", "Работа", "Банк", "Исследования", "Приватный"]),
    ("sl", ["Osebno", "Služba", "Banka", "Raziskave", "Zasebno"]),
    ("sr-Latn", ["Lično", "Posao", "Banka", "Istraživanje", "Privatno"]),
    ("sv", ["Privat", "Jobb", "Bank", "Research", "Hemlig"]),
    ("th", ["ส่วนตัว", "งาน", "ธนาคาร", "ค้นคว้า", "ส่วนบุคคล"]),
    ("tr", ["Kişisel", "İş", "Banka", "Araştırma", "Gizli"]),
    ("uk", ["Особистий", "Робота", "Банк", "Дослідження", "Приватний"]),
    ("vi", ["Cá nhân", "Công việc", "Ngân hàng", "Nghiên cứu", "Riêng tư"]),
    ("zh-Hans", ["个人", "工作", "银行", "研究", "私密"]),
    ("zh-Hant", ["個人", "工作", "銀行", "研究", "私密"]),
];

fn demo(lang: &str) -> (Vec<Target>, Config) {
    let n = NAMES.iter().find(|(l, _)| *l == lang).map_or(NAMES[0].1, |(_, n)| *n);
    let [personal, work, banking, research, private] = n;
    let chrome = r"{pf}\Google\Chrome\Application\chrome.exe";
    let edge = r"{pf86}\Microsoft\Edge\Application\msedge.exe";
    let firefox = r"{local}\Microsoft\WindowsApps\firefox.exe";
    let brave = r"{local}\BraveSoftware\Brave-Browser\Application\brave.exe";
    let targets = vec![
        target("chrome:Default", "Chrome", Some(personal), Some("alex.morgan@example.com"), "#4f6bed", chrome),
        target("chrome:Profile 1", "Chrome", Some(work), Some("alex@contoso.example"), "#0f9d8a", chrome),
        target("edge:Profile 1", "Edge", Some(work), Some("a.morgan@fabrikam.example"), "#1c7ed6", edge),
        target("edge:Profile 2", "Edge", Some(banking), None, "#2b8a3e", edge),
        target("firefox:default-release", "Firefox", Some("alex.morgan@example.com"), Some("alex.morgan@example.com"), "#e8590c", firefox),
        target("firefox:research", "Firefox", Some(research), None, "#ae3ec9", firefox),
        target("brave:Default", "Brave", Some(private), None, "#c2255c", brave),
    ];
    let rule = |k, p: &str, t: &str| Rule::new(k, p.into(), t.into());
    let cfg = Config {
        rules: vec![
            rule(RuleKind::Domain, "github.com", "chrome:Profile 1"),
            rule(RuleKind::Domain, "bank.example", "edge:Profile 2"),
            rule(RuleKind::Source, "Slack", "edge:Profile 1"),
            rule(RuleKind::Contains, "docs.google.com", "chrome:Default"),
        ],
        auto_update: false,
        ..Config::default()
    };
    (targets, cfg)
}

/// `win` centred on a soft gradient, with rounded corners and a shadow.
fn compose(win: &PixBuf) -> PixBuf {
    let (cw, ch) = CANVAS;
    let mut out = vec![0u8; (cw * ch * 4) as usize];
    for y in 0..ch {
        let t = y as f32 / ch as f32;
        for x in 0..cw {
            let u = x as f32 / cw as f32;
            // A light blue-grey, a little warmer at the bottom right.
            let r = 226.0 + 14.0 * (u + t) / 2.0;
            let g = 231.0 + 6.0 * t;
            let b = 241.0 - 8.0 * (u + t) / 2.0;
            let i = ((y * cw + x) * 4) as usize;
            out[i..i + 4].copy_from_slice(&[r as u8, g as u8, b as u8, 255]);
        }
    }
    let (ww, wh) = win.dimensions();
    let (ox, oy) = ((cw as i32 - ww as i32) / 2, (ch as i32 - wh as i32) / 2);
    let radius = 10.0 * SCALE;
    // How far inside the rounded window (x, y) is: < 0 outside.
    let inside = |x: f32, y: f32| {
        let (hw, hh) = (ww as f32 / 2.0, wh as f32 / 2.0);
        let (dx, dy) = ((x - hw).abs() - (hw - radius), (y - hh).abs() - (hh - radius));
        let out = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
        radius - out - dx.max(dy).min(0.0)
    };
    // The shadow: soft, a little below the window.
    let (blur, drop) = (28.0, 10.0);
    for y in 0..ch as i32 {
        for x in 0..cw as i32 {
            let d = inside((x - ox) as f32 + 0.5, (y - oy) as f32 + 0.5 - drop);
            if d >= blur || d < -blur {
                continue;
            }
            let a = (((d + blur) / (2.0 * blur)).clamp(0.0, 1.0)).powi(2) * 0.22;
            let i = ((y as u32 * cw + x as u32) * 4) as usize;
            for c in 0..3 {
                out[i + c] = (out[i + c] as f32 * (1.0 - a)) as u8;
            }
        }
    }
    let px = win.as_raw();
    for y in 0..wh {
        for x in 0..ww {
            let cov = (inside(x as f32 + 0.5, y as f32 + 0.5) + 0.5).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let s = ((y * ww + x) * 4) as usize;
            let d = (((oy + y as i32) as u32 * cw + (ox + x as i32) as u32) * 4) as usize;
            for c in 0..3 {
                out[d + c] = (px[s + c] as f32 * cov + out[d + c] as f32 * (1.0 - cov)).round() as u8;
            }
        }
    }
    // A hairline edge, as Windows draws around a window.
    for y in 0..wh as i32 {
        for x in 0..ww as i32 {
            let d = inside(x as f32 + 0.5, y as f32 + 0.5);
            if (0.0..1.0).contains(&d) {
                let i = (((oy + y) as u32 * cw + (ox + x) as u32) * 4) as usize;
                for c in 0..3 {
                    out[i + c] = (out[i + c] as f32 * 0.82) as u8;
                }
            }
        }
    }
    PixBuf::from_raw(cw, ch, out).unwrap()
}

/// The Store's language code for a catalog's.
fn store_code(lang: &str) -> String {
    if lang == "en" { "en-us".into() } else { lang.to_ascii_lowercase() }
}

#[test]
#[ignore]
fn store_shots() {
    let _g = crate::testenv::lock();
    let Some(dir) = std::env::var_os("RUSTSHOT_PREVIEW_DIR") else {
        panic!("set RUSTSHOT_PREVIEW_DIR to the listing folder");
    };
    let url = "https://github.com/powernapps/waypoint";
    for lang in std::iter::once("en").chain(crate::i18n::fit_langs()) {
        assert!(NAMES.iter().any(|(l, _)| *l == lang), "{lang}: no demo names");
        let (targets, cfg) = demo(lang);
        let work = targets.iter().position(|t| t.id == "chrome:Profile 1").unwrap() + 1;
        crate::i18n::with_lang(lang, || {
            let shots = [
                ("1-picker", super::picker::shot(url, "Slack", targets.clone(), &cfg, false, SCALE)),
                ("2-settings", super::settings::shot(targets.clone(), cfg.clone(), 0, SCALE)),
                ("3-rules", super::settings::shot(targets.clone(), cfg.clone(), work, SCALE)),
                ("4-add-rule", super::picker::shot(url, "Slack", targets.clone(), &cfg, true, SCALE)),
            ];
            let out = PathBuf::from(&dir).join(store_code(lang));
            std::fs::create_dir_all(&out).unwrap();
            for (name, win) in shots {
                let png = compose(&win).to_png().unwrap();
                assert!(png.len() < 2 << 20, "{lang} {name}: {} bytes", png.len());
                std::fs::write(out.join(format!("{name}.png")), png).unwrap();
            }
        });
    }
}
