//! Finds installed browsers and their profiles.

use crate::config::{Config, CustomBrowser};
use std::path::{Path, PathBuf};

/// One thing the user can open a link in: a browser, or a browser profile.
#[derive(Clone, Debug)]
pub struct Target {
    pub id: String,
    pub browser: String,
    pub profile: Option<String>,
    pub email: Option<String>,
    /// CSS colour for the avatar.
    pub color: String,
    pub hidden: bool,
    pub launch: Launch,
    /// The account picture (Chrome and Edge profiles), a PNG.
    pub picture: Option<PathBuf>,
}

impl Target {
    pub fn label(&self) -> String {
        match &self.profile {
            Some(p) => format!("{p} \u{2014} {}", self.browser),
            None => self.browser.clone(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Launch {
    pub exe: PathBuf,
    /// Arguments; `{url}` is replaced with the link, otherwise it is appended.
    pub args: Vec<String>,
    /// macOS: the .app bundle, launched through `open`.
    pub app_bundle: Option<PathBuf>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Chromium,
    Firefox,
    Plain,
}

struct Spec {
    id: &'static str,
    name: &'static str,
    kind: Kind,
    exes: Vec<PathBuf>,
    data: Vec<PathBuf>,
}

pub fn detect(cfg: &Config) -> Vec<Target> {
    let mut out: Vec<Target> = Vec::new();
    let specs = crate::trace::time(|| "browser list".into(), specs);
    for spec in specs {
        let t0 = std::time::Instant::now();
        let Some(exe) = spec.exes.iter().find(|p| present(p)) else { continue };
        let (exe, bundle) = split_bundle(exe);
        let launch = |args: Vec<String>| Launch { exe: exe.clone(), args, app_bundle: bundle.clone() };
        let before = out.len();
        match spec.kind {
            Kind::Chromium => {
                if let Some(dir) = spec.data.iter().find(|d| d.join("Local State").exists()) {
                    for p in chromium_profiles(dir) {
                        out.push(Target {
                            id: format!("{}:{}", spec.id, p.dir),
                            browser: spec.name.into(),
                            profile: Some(p.name),
                            email: p.email,
                            color: p.color.unwrap_or_else(|| hash_color(&p.dir)),
                            hidden: false,
                            launch: launch(vec![format!("--profile-directory={}", p.dir)]),
                            picture: p.picture,
                        });
                    }
                }
            }
            Kind::Firefox => {
                if let Some(dir) = spec.data.iter().find(|d| d.join("profiles.ini").exists()) {
                    for (name, label, email) in firefox_profiles(dir) {
                        let label = firefox_name(label, email.as_deref());
                        out.push(Target {
                            id: format!("{}:{}", spec.id, name),
                            browser: spec.name.into(),
                            color: hash_color(&name),
                            profile: Some(label),
                            email,
                            hidden: false,
                            launch: launch(vec!["-P".into(), name]),
                            picture: None,
                        });
                    }
                }
            }
            Kind::Plain => {}
        }
        if out.len() == before {
            out.push(Target {
                id: spec.id.into(),
                browser: spec.name.into(),
                profile: None,
                email: None,
                color: hash_color(spec.id),
                hidden: false,
                launch: launch(vec![]),
                picture: None,
            });
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        if ms >= 1.0 {
            crate::trace::mark(&format!("{} ({} profiles, {ms:.1} ms)", spec.name, out.len() - before));
        }
    }

    #[cfg(windows)]
    crate::trace::time(|| "browsers in the registry".into(), || windows_registry_browsers(&mut out));
    #[cfg(windows)]
    crate::trace::time(|| "Store browsers".into(), || store_browsers(&mut out));

    for c in &cfg.custom_browsers {
        out.push(custom_target(c));
    }
    for t in &mut out {
        t.hidden = cfg.hidden.contains(&t.id);
    }
    out
}

/// Microsoft Store app aliases are reparse points that `exists` can't follow.
fn present(p: &Path) -> bool {
    p.exists() || cfg!(windows) && p.symlink_metadata().is_ok()
}

fn custom_target(c: &CustomBrowser) -> Target {
    let path = PathBuf::from(c.path.trim());
    let (exe, bundle) = split_bundle(&path);
    Target {
        id: format!("custom:{}", c.name),
        browser: c.name.clone(),
        profile: None,
        email: None,
        color: hash_color(&c.name),
        hidden: false,
        launch: Launch { exe, args: split_args(&c.args), app_bundle: bundle },
        picture: None,
    }
}

/// On macOS a spec points at the .app bundle; elsewhere at the executable.
fn split_bundle(p: &Path) -> (PathBuf, Option<PathBuf>) {
    if p.extension().is_some_and(|e| e == "app") {
        (PathBuf::from("/usr/bin/open"), Some(p.to_path_buf()))
    } else {
        (p.to_path_buf(), None)
    }
}

/// Splits on whitespace, keeping "double quoted" parts together.
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut any = false;
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

struct ChromiumProfile {
    dir: String,
    name: String,
    email: Option<String>,
    color: Option<String>,
    picture: Option<PathBuf>,
}

fn chromium_profiles(data: &Path) -> Vec<ChromiumProfile> {
    let Ok(text) = std::fs::read_to_string(data.join("Local State")) else { return vec![] };
    let Some(json) = crate::json::parse(&text) else { return vec![] };
    let Some(cache) = json.path("profile/info_cache").and_then(|v| v.as_object()) else {
        return vec![];
    };
    let mut list: Vec<ChromiumProfile> = cache
        .iter()
        .filter(|(dir, v)| {
            data.join(dir).is_dir()
                && !v.get("is_ephemeral").and_then(|b| b.as_bool()).unwrap_or(false)
                && !v.get("is_omitted_from_profile_list").and_then(|b| b.as_bool()).unwrap_or(false)
        })
        .map(|(dir, v)| {
            let s = |k: &str| v.get(k).and_then(|x| x.as_str()).filter(|x| !x.is_empty()).map(str::to_string);
            let color = v
                .get("profile_highlight_color")
                .and_then(|c| c.as_i64())
                .map(|c| format!("#{:06x}", c & 0xFF_FFFF));
            let pic_names = [s("gaia_picture_file_name"), Some("Google Profile Picture.png".into()), Some("Edge Profile Picture.png".into())];
            let picture = pic_names.into_iter().flatten().map(|n| data.join(dir).join(n)).find(|p| p.is_file());
            ChromiumProfile {
                picture,
                dir: dir.clone(),
                name: s("name").or_else(|| s("gaia_name")).unwrap_or_else(|| dir.clone()),
                email: s("user_name"),
                color,
            }
        })
        .collect();
    let order = |d: &str| -> (u32, String) {
        if d == "Default" {
            (0, String::new())
        } else {
            let n = d.rsplit(' ').next().and_then(|n| n.parse().ok()).unwrap_or(u32::MAX);
            (n.saturating_add(1), d.to_string())
        }
    };
    list.sort_by_key(|p| order(&p.dir));
    list
}

/// Profile names in profiles.ini order, each with its label ("Default"
/// for the one Firefox opens by itself, the name for the rest) and the
/// Mozilla account signed in to it.
fn firefox_profiles(data: &Path) -> Vec<(String, String, Option<String>)> {
    let Ok(text) = std::fs::read_to_string(data.join("profiles.ini")) else { return vec![] };
    // (name, path, Default=1, IsRelative=1)
    let mut profiles: Vec<(String, String, bool, bool)> = Vec::new();
    let mut install_defaults = Vec::new();
    let (mut in_profile, mut in_install) = (false, false);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_profile = line.starts_with("[Profile");
            in_install = line.starts_with("[Install");
            if in_profile {
                profiles.push(Default::default());
            }
        } else if let Some((key, value)) = line.split_once('=') {
            if in_install && key == "Default" {
                install_defaults.push(value.to_string());
            } else if in_profile && let Some(p) = profiles.last_mut() {
                match key {
                    "Name" => p.0 = value.to_string(),
                    "Path" => p.1 = value.to_string(),
                    "Default" => p.2 = value == "1",
                    "IsRelative" => p.3 = value == "1",
                    _ => {}
                }
            }
        }
    }
    // Since Firefox 67 each install picks its own default ([Install...]);
    // older files mark one profile Default=1.
    let is_default = |p: &(String, String, bool, bool)| {
        if install_defaults.is_empty() { p.2 } else { install_defaults.contains(&p.1) }
    };
    profiles
        .iter()
        .filter(|p| !p.0.is_empty())
        .map(|p| {
            let label = if is_default(p) { "Default".into() } else { p.0.clone() };
            let dir = if p.3 { data.join(&p.1) } else { PathBuf::from(&p.1) };
            (p.0.clone(), label, firefox_account(&dir))
        })
        .collect()
}

/// What to call a Firefox profile: "Default" says nothing, so a signed-in
/// default profile goes by its account's email.
fn firefox_name(label: String, email: Option<&str>) -> String {
    match email {
        Some(e) if label == "Default" => e.to_string(),
        _ => label,
    }
}

/// The email of the Mozilla account a Firefox profile is signed in to.
/// (Only that field is read; the file also holds the account's tokens.)
fn firefox_account(profile: &Path) -> Option<String> {
    let text = std::fs::read_to_string(profile.join("signedInUser.json")).ok()?;
    let json = crate::json::parse(&text)?;
    json.path("accountData/email")?.as_str().filter(|e| !e.is_empty()).map(str::to_string)
}

fn hash_color(s: &str) -> String {
    const PALETTE: [&str; 8] = [
        "#4f6bed", "#0f9d8a", "#d9480f", "#ae3ec9", "#e8590c", "#1c7ed6", "#2b8a3e", "#c2255c",
    ];
    let h = s.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    PALETTE[(h as usize) % PALETTE.len()].into()
}

#[cfg(not(windows))]
fn home() -> PathBuf {
    crate::dirs::home_dir().unwrap_or_default()
}

#[cfg(windows)]
fn specs() -> Vec<Spec> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from).unwrap_or_default();
    let local = env("LOCALAPPDATA");
    let roaming = env("APPDATA");
    let bases = [local.clone(), env("ProgramFiles"), env("ProgramFiles(x86)")];
    let installed = |rel: &str| bases.iter().map(|b| b.join(rel)).collect::<Vec<_>>();
    let s = |id, name, kind, rel: &str, data: Vec<PathBuf>| Spec { id, name, kind, exes: installed(rel), data };
    use Kind::*;
    let mut list = vec![
        s("chrome", "Chrome", Chromium, r"Google\Chrome\Application\chrome.exe", vec![local.join(r"Google\Chrome\User Data")]),
        s("edge", "Edge", Chromium, r"Microsoft\Edge\Application\msedge.exe", vec![local.join(r"Microsoft\Edge\User Data")]),
        s("brave", "Brave", Chromium, r"BraveSoftware\Brave-Browser\Application\brave.exe", vec![local.join(r"BraveSoftware\Brave-Browser\User Data")]),
        s("vivaldi", "Vivaldi", Chromium, r"Vivaldi\Application\vivaldi.exe", vec![local.join(r"Vivaldi\User Data")]),
        s("yandex", "Yandex", Chromium, r"Yandex\YandexBrowser\Application\browser.exe", vec![local.join(r"Yandex\YandexBrowser\User Data")]),
        s("chromium", "Chromium", Chromium, r"Chromium\Application\chrome.exe", vec![local.join(r"Chromium\User Data")]),
        s("opera", "Opera", Plain, r"Programs\Opera\opera.exe", vec![]),
        s("operagx", "Opera GX", Plain, r"Programs\Opera GX\opera.exe", vec![]),
        s("firefox", "Firefox", Firefox, r"Mozilla Firefox\firefox.exe", vec![roaming.join(r"Mozilla\Firefox")]),
        s("firefoxdev", "Firefox Developer", Firefox, r"Firefox Developer Edition\firefox.exe", vec![roaming.join(r"Mozilla\Firefox")]),
        s("nightly", "Firefox Nightly", Firefox, r"Firefox Nightly\firefox.exe", vec![roaming.join(r"Mozilla\Firefox")]),
        s("zen", "Zen", Firefox, r"Zen Browser\zen.exe", vec![roaming.join("zen")]),
        s("librewolf", "LibreWolf", Firefox, r"LibreWolf\librewolf.exe", vec![roaming.join("librewolf")]),
        s("floorp", "Floorp", Firefox, r"Ablaze Floorp\floorp.exe", vec![roaming.join("Floorp")]),
        s("waterfox", "Waterfox", Firefox, r"Waterfox\waterfox.exe", vec![roaming.join("Waterfox")]),
    ];
    if let Some(ff) = list.iter_mut().find(|s| s.id == "firefox") {
        // Installed somewhere else: its App Paths entry says where.
        ff.exes.extend(app_path("firefox.exe").filter(|p| !in_store(p)));
        // The Microsoft Store build runs through its app alias, inside its
        // package, which keeps the profiles under LocalCache.
        ff.exes.push(local.join(r"Microsoft\WindowsApps\firefox.exe"));
        ff.data.extend(packages(&local, "Mozilla.Firefox_", r"LocalCache\Roaming\Mozilla\Firefox"));
    }
    list
}

/// Where Windows says `name` is installed (`App Paths`).
#[cfg(windows)]
pub(crate) fn app_path(name: &str) -> Option<PathBuf> {
    use crate::win32::reg::*;
    let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{name}");
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|hive| {
        let path: String = RegKey::predef(hive).open_subkey(&key).ok()?.get_value("").ok()?;
        let path = path.trim().trim_matches('"');
        (!path.is_empty()).then(|| PathBuf::from(path))
    })
}

#[cfg(windows)]
fn in_store(p: &Path) -> bool {
    p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"))
}

/// `rel` inside each Store package whose folder starts with `prefix`.
#[cfg(windows)]
fn packages(local: &Path, prefix: &str, rel: &str) -> Vec<PathBuf> {
    let Ok(dir) = std::fs::read_dir(local.join("Packages")) else { return vec![] };
    dir.flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .map(|e| e.path().join(rel))
        .collect()
}

/// The file to take a browser's icon from: a Store alias has none of its
/// own, so this is the exe inside the package.
#[cfg(windows)]
pub fn icon_exe(exe: &Path) -> PathBuf {
    if in_store(exe)
        && let Some(real) = exe.file_name().and_then(|n| app_path(&n.to_string_lossy()))
    {
        return real;
    }
    exe.to_path_buf()
}

/// Picks up any other browser registered with Windows (Arc, Thorium, ...).
#[cfg(windows)]
fn windows_registry_browsers(out: &mut Vec<Target>) {
    use crate::win32::reg::*;
    let roots = [
        (HKEY_CURRENT_USER, r"Software\Clients\StartMenuInternet"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Clients\StartMenuInternet"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Clients\StartMenuInternet"),
    ];
    let me = std::env::current_exe().ok().map(|p| p.to_string_lossy().to_lowercase());
    for (hive, path) in roots {
        let Ok(root) = RegKey::predef(hive).open_subkey(path) else { continue };
        for name in root.enum_keys().flatten() {
            let Ok(key) = root.open_subkey(&name) else { continue };
            let Ok(cmd) = key.open_subkey(r"shell\open\command").and_then(|k| k.get_value::<String, _>("")) else {
                continue;
            };
            let exe = first_token(&cmd);
            let lower = exe.to_lowercase();
            let known = out.iter().any(|t| t.launch.exe.to_string_lossy().to_lowercase() == lower);
            if known || me.as_deref() == Some(lower.as_str()) || is_us(&name, &exe) || !Path::new(&exe).exists() {
                continue;
            }
            let display: String = key.get_value("").unwrap_or_else(|_| name.clone());
            let id = format!("sys:{}", name.to_lowercase().replace(' ', "-"));
            if out.iter().any(|t| t.id == id) {
                continue;
            }
            out.push(Target {
                color: hash_color(&id),
                id,
                browser: display,
                profile: None,
                email: None,
                hidden: false,
                launch: Launch { exe: exe.into(), args: vec![], app_bundle: None },
                picture: None,
            });
        }
    }
}

/// Microsoft Store browsers `specs` doesn't know: each package registered
/// for https links, started through its app alias (the only way to give it
/// a link; the exe in WindowsApps can't be run directly).
#[cfg(windows)]
fn store_browsers(out: &mut Vec<Target>) {
    use crate::win32::reg::*;
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else { return };
    let aliases = local.join(r"Microsoft\WindowsApps");
    // Only a package with an app alias can be handed a link; its folder
    // under WindowsApps is named after its family.
    let Ok(dirs) = std::fs::read_dir(&aliases) else { return };
    let families: Vec<String> = dirs
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    // The installed packages' own keys. (RegisteredApplications also lists
    // every version an update left behind, and can take seconds to read.)
    let Ok(repo) = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages")
    else {
        return;
    };
    let own = crate::win32::package_aumid();
    for full in repo.enum_keys().flatten() {
        let Some(family) = package_family(&full) else { continue };
        if !families.iter().any(|f| f.eq_ignore_ascii_case(&family)) {
            continue;
        }
        let Ok(pkg) = repo.open_subkey(&full) else { continue };
        let Some(caps) = pkg.enum_keys().flatten().find_map(|app| {
            let caps = pkg.open_subkey(format!(r"{app}\Capabilities")).ok()?;
            caps.open_subkey("URLAssociations").and_then(|k| k.get_value::<String, _>("https")).ok()?;
            Some(caps)
        }) else {
            continue;
        };
        let Some(exe) = store_alias(&aliases, &family) else { continue };
        if is_own_package(&family, &exe, own.as_deref()) {
            continue;
        }
        let lower = exe.to_string_lossy().to_lowercase();
        let id = format!("store:{}", family.to_lowercase());
        if out.iter().any(|t| t.id == id || t.launch.exe.to_string_lossy().to_lowercase() == lower) {
            continue;
        }
        let display = caps
            .get_value::<String, _>("ApplicationName")
            .ok()
            .filter(|n| !n.is_empty() && !n.starts_with('@'))
            .unwrap_or_else(|| family.split(['_', '.']).nth(1).unwrap_or(&family).to_string());
        out.push(Target {
            color: hash_color(&id),
            id,
            browser: display,
            profile: None,
            email: None,
            hidden: false,
            launch: Launch { exe, args: vec![], app_bundle: None },
            picture: None,
        });
    }
}

/// Waypoint's own package (this one, from its app model id `family!App`,
/// or another Waypoint package installed beside a plain copy): picking it
/// would only bring the link back here.
#[cfg(windows)]
fn is_own_package(family: &str, alias: &Path, aumid: Option<&str>) -> bool {
    aumid.and_then(|a| a.split('!').next()).is_some_and(|f| f.eq_ignore_ascii_case(family))
        || is_us(family, &alias.to_string_lossy())
}

/// `Mozilla.Firefox_n80bbvh6b1yt2` from the package full name
/// `Mozilla.Firefox_158.0.1.0_x64__n80bbvh6b1yt2`.
#[cfg(windows)]
fn package_family(full: &str) -> Option<String> {
    let (name, publisher) = (full.split('_').next()?, full.rsplit_once("__")?.1);
    (!name.is_empty() && !publisher.is_empty()).then(|| format!("{name}_{publisher}"))
}

/// The package's app alias: the one on PATH when there is one (the same
/// file `specs` looks for), else the copy in the package's own folder.
#[cfg(windows)]
fn store_alias(aliases: &Path, family: &str) -> Option<PathBuf> {
    let mut exes: Vec<PathBuf> = std::fs::read_dir(aliases.join(family))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))
        .collect();
    exes.sort();
    let exe = exes.into_iter().next()?;
    let top = aliases.join(exe.file_name()?);
    Some(if present(&top) { top } else { exe })
}

/// Waypoint's own registration (from this copy or any other, under its
/// old name too): picking it would only bring the link back here.
#[cfg(windows)]
fn is_us(key: &str, exe: &str) -> bool {
    let stem = Path::new(exe).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    [key.to_lowercase(), stem].iter().any(|n| n == "waypoint" || n == "browserprofiler")
}

#[cfg(windows)]
fn first_token(cmd: &str) -> String {
    let cmd = cmd.trim();
    if let Some(rest) = cmd.strip_prefix('"') {
        rest.split('"').next().unwrap_or("").to_string()
    } else {
        cmd.split_whitespace().next().unwrap_or("").to_string()
    }
}

#[cfg(target_os = "macos")]
fn specs() -> Vec<Spec> {
    let support = home().join("Library/Application Support");
    let apps = |names: &[&str]| {
        let mut v = Vec::new();
        for n in names {
            v.push(PathBuf::from("/Applications").join(n));
            v.push(home().join("Applications").join(n));
        }
        v
    };
    let s = |id, name, kind, bundles: &[&str], data: Vec<PathBuf>| Spec { id, name, kind, exes: apps(bundles), data };
    use Kind::*;
    vec![
        s("safari", "Safari", Plain, &["Safari.app"], vec![]),
        s("chrome", "Chrome", Chromium, &["Google Chrome.app"], vec![support.join("Google/Chrome")]),
        s("edge", "Edge", Chromium, &["Microsoft Edge.app"], vec![support.join("Microsoft Edge")]),
        s("brave", "Brave", Chromium, &["Brave Browser.app"], vec![support.join("BraveSoftware/Brave-Browser")]),
        s("vivaldi", "Vivaldi", Chromium, &["Vivaldi.app"], vec![support.join("Vivaldi")]),
        s("yandex", "Yandex", Chromium, &["Yandex.app"], vec![support.join("Yandex/YandexBrowser")]),
        s("chromium", "Chromium", Chromium, &["Chromium.app"], vec![support.join("Chromium")]),
        s("arc", "Arc", Plain, &["Arc.app"], vec![]),
        s("opera", "Opera", Plain, &["Opera.app"], vec![]),
        s("orion", "Orion", Plain, &["Orion.app"], vec![]),
        s("firefox", "Firefox", Firefox, &["Firefox.app"], vec![support.join("Firefox")]),
        s("firefoxdev", "Firefox Developer", Firefox, &["Firefox Developer Edition.app"], vec![support.join("Firefox")]),
        s("nightly", "Firefox Nightly", Firefox, &["Firefox Nightly.app"], vec![support.join("Firefox")]),
        s("zen", "Zen", Firefox, &["Zen.app", "Zen Browser.app"], vec![support.join("zen")]),
        s("librewolf", "LibreWolf", Firefox, &["LibreWolf.app"], vec![support.join("librewolf")]),
        s("floorp", "Floorp", Firefox, &["Floorp.app"], vec![support.join("Floorp")]),
        s("waterfox", "Waterfox", Firefox, &["Waterfox.app"], vec![support.join("Waterfox")]),
    ]
}

#[cfg(all(unix, not(target_os = "macos")))]
fn specs() -> Vec<Spec> {
    let h = home();
    let cfg = h.join(".config");
    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let bins = |names: &[&str]| {
        names
            .iter()
            .flat_map(|n| path_dirs.iter().map(move |d| d.join(n)))
            .collect::<Vec<_>>()
    };
    let flatpak = |app: &str| {
        vec![
            PathBuf::from("/var/lib/flatpak/exports/bin").join(app),
            h.join(".local/share/flatpak/exports/bin").join(app),
        ]
    };
    let var = |app: &str, rel: &str| h.join(".var/app").join(app).join(rel);
    let s = |id, name, kind, exes, data| Spec { id, name, kind, exes, data };
    use Kind::*;
    vec![
        s("chrome", "Chrome", Chromium, bins(&["google-chrome-stable", "google-chrome"]), vec![cfg.join("google-chrome")]),
        s("edge", "Edge", Chromium, bins(&["microsoft-edge-stable", "microsoft-edge"]), vec![cfg.join("microsoft-edge")]),
        s("brave", "Brave", Chromium, bins(&["brave-browser", "brave"]), vec![cfg.join("BraveSoftware/Brave-Browser")]),
        s("vivaldi", "Vivaldi", Chromium, bins(&["vivaldi-stable", "vivaldi"]), vec![cfg.join("vivaldi")]),
        s("yandex", "Yandex", Chromium, bins(&["yandex-browser-stable", "yandex-browser", "yandex-browser-beta"]),
          vec![cfg.join("yandex-browser"), cfg.join("yandex-browser-beta")]),
        s("chromium", "Chromium", Chromium, bins(&["chromium", "chromium-browser"]),
          vec![cfg.join("chromium"), h.join("snap/chromium/common/chromium")]),
        s("opera", "Opera", Plain, bins(&["opera"]), vec![]),
        s("firefox", "Firefox", Firefox, bins(&["firefox", "firefox-esr"]),
          vec![h.join(".mozilla/firefox"), h.join("snap/firefox/common/.mozilla/firefox")]),
        s("firefoxdev", "Firefox Developer", Firefox, bins(&["firefox-developer-edition"]), vec![h.join(".mozilla/firefox")]),
        s("nightly", "Firefox Nightly", Firefox, bins(&["firefox-nightly"]), vec![h.join(".mozilla/firefox")]),
        s("zen", "Zen", Firefox, bins(&["zen-browser", "zen"]), vec![h.join(".zen")]),
        s("librewolf", "LibreWolf", Firefox, bins(&["librewolf"]), vec![h.join(".librewolf")]),
        s("floorp", "Floorp", Firefox, bins(&["floorp"]), vec![h.join(".floorp")]),
        s("waterfox", "Waterfox", Firefox, bins(&["waterfox"]), vec![h.join(".waterfox")]),
        s("chrome-flatpak", "Chrome (Flatpak)", Chromium, flatpak("com.google.Chrome"),
          vec![var("com.google.Chrome", "config/google-chrome")]),
        s("edge-flatpak", "Edge (Flatpak)", Chromium, flatpak("com.microsoft.Edge"),
          vec![var("com.microsoft.Edge", "config/microsoft-edge")]),
        s("brave-flatpak", "Brave (Flatpak)", Chromium, flatpak("com.brave.Browser"),
          vec![var("com.brave.Browser", "config/BraveSoftware/Brave-Browser")]),
        s("chromium-flatpak", "Chromium (Flatpak)", Chromium, flatpak("org.chromium.Chromium"),
          vec![var("org.chromium.Chromium", "config/chromium")]),
        s("firefox-flatpak", "Firefox (Flatpak)", Firefox, flatpak("org.mozilla.firefox"),
          vec![var("org.mozilla.firefox", ".mozilla/firefox")]),
        s("zen-flatpak", "Zen (Flatpak)", Firefox, flatpak("app.zen_browser.zen"),
          vec![var("app.zen_browser.zen", ".zen")]),
        s("librewolf-flatpak", "LibreWolf (Flatpak)", Firefox, flatpak("io.gitlab.librewolf-community"),
          vec![var("io.gitlab.librewolf-community", ".librewolf")]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_split() {
        assert_eq!(split_args(r#"--new-window "{url}" -x"#), vec!["--new-window", "{url}", "-x"]);
        assert_eq!(split_args(r#"--a="b c""#), vec!["--a=b c"]);
        assert!(split_args("  ").is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn finds_store_firefox() {
        let local = std::env::temp_dir().join(format!("bp-store-{}", std::process::id()));
        std::fs::create_dir_all(local.join(r"Packages\Mozilla.Firefox_n80bbvh6b1yt2")).unwrap();
        std::fs::create_dir_all(local.join(r"Packages\Mozilla.FirefoxNightly_x")).unwrap();
        let found = packages(&local, "Mozilla.Firefox_", r"LocalCache\Roaming\Mozilla\Firefox");
        assert_eq!(found, vec![local.join(r"Packages\Mozilla.Firefox_n80bbvh6b1yt2\LocalCache\Roaming\Mozilla\Firefox")]);
        assert!(in_store(Path::new(r"C:\Users\a\AppData\Local\Microsoft\WindowsApps\firefox.exe")));
        assert!(!in_store(Path::new(r"C:\Program Files\Mozilla Firefox\firefox.exe")));
        let _ = std::fs::remove_dir_all(&local);
    }

    #[cfg(windows)]
    #[test]
    fn leaves_out_our_own_package() {
        let ours = Path::new(r"C:\Users\a\AppData\Local\Microsoft\WindowsApps\waypoint.exe");
        let fox = Path::new(r"C:\Users\a\AppData\Local\Microsoft\WindowsApps\firefox.exe");
        assert!(is_own_package("nappsllc.waypoint.dev_3685br7djnvvc", ours, None), "by its alias");
        assert!(is_own_package("Nappsllc.Waypoint_x", fox, Some("nappsllc.waypoint_x!Waypoint")), "by our own identity");
        assert!(!is_own_package("Mozilla.Firefox_n80bbvh6b1yt2", fox, Some("nappsllc.waypoint_x!Waypoint")));
    }

    #[cfg(windows)]
    #[test]
    fn finds_store_packages_by_family() {
        assert_eq!(package_family("Mozilla.Firefox_158.0.1.0_x64__n80bbvh6b1yt2").as_deref(), Some("Mozilla.Firefox_n80bbvh6b1yt2"));
        assert_eq!(package_family("Brave"), None);

        let aliases = std::env::temp_dir().join(format!("bp-alias-{}", std::process::id()));
        std::fs::create_dir_all(aliases.join("TheBrowserCompany.Arc_ttt1ap7aakyb4")).unwrap();
        std::fs::write(aliases.join(r"TheBrowserCompany.Arc_ttt1ap7aakyb4\arc.exe"), "").unwrap();
        let own = aliases.join(r"TheBrowserCompany.Arc_ttt1ap7aakyb4\arc.exe");
        assert_eq!(store_alias(&aliases, "TheBrowserCompany.Arc_ttt1ap7aakyb4"), Some(own));
        std::fs::write(aliases.join("arc.exe"), "").unwrap();
        assert_eq!(store_alias(&aliases, "TheBrowserCompany.Arc_ttt1ap7aakyb4"), Some(aliases.join("arc.exe")));
        assert_eq!(store_alias(&aliases, "Nope_x"), None);
        let _ = std::fs::remove_dir_all(&aliases);
    }

    #[test]
    fn reads_profiles() {
        let dir = std::env::temp_dir().join(format!("bp-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Default")).unwrap();
        std::fs::create_dir_all(dir.join("Profile 2")).unwrap();
        std::fs::write(
            dir.join("Local State"),
            r#"{"profile":{"info_cache":{
                "Profile 2":{"name":"Work","user_name":"me@work.com","profile_highlight_color":-16752385},
                "Default":{"name":"Personal"},
                "Profile 9":{"name":"Deleted"}}}}"#,
        )
        .unwrap();
        let p = chromium_profiles(&dir);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].name, "Personal");
        assert_eq!(p[1].email.as_deref(), Some("me@work.com"));
        assert_eq!(p[1].color.as_deref(), Some("#0060ff"));

        std::fs::write(dir.join("profiles.ini"), "[General]\nStartWithLastProfile=1\n[Profile1]\nName=dev\nPath=x\n[Profile0]\nName=default-release\n[Install123]\nDefault=x\n").unwrap();
        let pairs = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        let ff = |d: &Path| firefox_profiles(d).into_iter().map(|(n, l, _)| (n, l)).collect::<Vec<_>>();
        assert_eq!(ff(&dir), pairs(&[("dev", "Default"), ("default-release", "default-release")]));
        // Store Firefox on Krot: an old "default" next to the install's "default-release".
        std::fs::write(dir.join("profiles.ini"), "[Install368329B7A5AE0CE7]\nDefault=Profiles/g.default-release\nLocked=1\n\n[Profile1]\nName=default\nIsRelative=1\nPath=Profiles/f.default\nDefault=1\n\n[Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/g.default-release\n").unwrap();
        assert_eq!(ff(&dir), pairs(&[("default", "default"), ("default-release", "Default")]));
        // The signed-in Mozilla account's email, from the profile's own folder.
        std::fs::create_dir_all(dir.join("Profiles/g.default-release")).unwrap();
        std::fs::write(dir.join("Profiles/g.default-release/signedInUser.json"), r#"{"version":1,"accountData":{"email":"me@mozilla.test","sessionToken":"x"}}"#).unwrap();
        let emails: Vec<_> = firefox_profiles(&dir).into_iter().map(|(_, _, e)| e).collect();
        assert_eq!(emails, vec![None, Some("me@mozilla.test".to_string())]);
        // A signed-in default profile goes by its email; the rest keep their names.
        assert_eq!(firefox_name("Default".into(), Some("me@mozilla.test")), "me@mozilla.test");
        assert_eq!(firefox_name("Default".into(), None), "Default");
        assert_eq!(firefox_name("work".into(), Some("me@mozilla.test")), "work");
        // No [Install] section: Default=1 decides.
        std::fs::write(dir.join("profiles.ini"), "[Profile0]\nName=default\nPath=a\nDefault=1\n[Profile1]\nName=work\nPath=b\n").unwrap();
        assert_eq!(ff(&dir), pairs(&[("default", "Default"), ("work", "work")]));
        let _ = std::fs::remove_dir_all(&dir);
    }

}
