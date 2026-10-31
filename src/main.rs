// No console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// UI translations: `tr!` and friends, for every module below.
#[macro_use]
mod i18n;
mod anyhow;
mod appicon;
mod browsers;
mod config;
#[cfg(target_os = "linux")]
#[allow(dead_code)]
mod dbus;
mod dirs;
mod favicon;
mod json;
mod launch;
#[cfg(target_os = "macos")]
mod mac;
mod platform;
mod regex;
mod router;
mod sha256;
#[cfg(target_os = "linux")]
#[allow(dead_code)]
mod sni;
#[cfg(test)]
mod testenv;
mod trace;
mod tray;
#[cfg(target_os = "linux")]
mod tray_linux;
#[cfg(target_os = "macos")]
mod tray_macos;
#[cfg(windows)]
mod tray_win;
mod update;
mod views;
#[cfg(windows)]
mod win32;

// The window and drawing kit, from Rustshot.
// (It carries more than these windows use.)
#[cfg(not(windows))]
#[allow(dead_code, unused_imports)]
mod capture;
#[allow(dead_code, unused_imports)]
mod chan;
#[allow(dead_code, unused_imports)]
mod clip;
mod deflate;
#[allow(dead_code, unused_imports)]
mod fonts;
#[allow(dead_code, unused_imports)]
mod icon_path;
#[cfg(target_os = "macos")]
#[allow(dead_code, unused_imports)]
mod macos_objc;
#[allow(dead_code, unused_imports)]
mod objects;
#[allow(dead_code, unused_imports)]
mod perf;
#[allow(dead_code, unused_imports)]
mod pixbuf;
#[allow(dead_code, unused_imports)]
mod pngfile;
#[allow(dead_code, unused_imports)]
mod raster;
#[allow(dead_code, unused_imports)]
mod sort;
#[allow(dead_code, unused_imports)]
mod style;
#[allow(dead_code, unused_imports)]
mod text;
#[allow(dead_code, unused_imports)]
mod theme;
#[allow(dead_code, unused_imports)]
mod ui;
#[allow(dead_code, unused_imports)]
mod uifb;
#[allow(dead_code, unused_imports)]
mod uisize;
#[allow(dead_code, unused_imports)]
mod uitext;
#[allow(dead_code, unused_imports)]
mod wind;

const HELP: &str = "Waypoint — open every link in the right browser and profile

Usage:
  waypoint <url>          route a link (this is what the OS calls)
  waypoint --pick <url> [--source <app>]   always show the picker
  waypoint --settings     open settings (the welcome the first time)
  waypoint --welcome      show the welcome again
  waypoint --tray         keep an icon in the tray (when Keep in tray is on)
  waypoint --check-update say whether a newer version is out
  waypoint --register     make Waypoint the default browser
  waypoint --unregister   stop being the default browser
  waypoint --register --quiet   (Windows) list Waypoint as a browser, open nothing
";

/// Opens the link if a rule decides; `Err(url)` means the user must pick.
pub fn route(url: &str, source: Option<&str>, force_picker: bool) -> Result<(), String> {
    let cfg = config::load();
    let targets = browsers::detect(&cfg);
    let ids: Vec<String> = targets.iter().map(|t| t.id.clone()).collect();
    let d = router::decide(&cfg, &ids, &config::load_state(), url, source, config::now());
    if !force_picker
        && let Some(t) = d.target.as_deref().and_then(|id| targets.iter().find(|t| t.id == id))
            && launch::open(t, &d.url).is_ok() {
                config::remember_last(&t.id, source, d.follow, d.rule.clone());
                return Ok(());
            }
    Err(d.url)
}

/// macOS path: route, or hand over to a picker process.
#[cfg(target_os = "macos")]
pub fn handle_link(url: &str, source: Option<String>) {
    if let Err(url) = route(url, source.as_deref(), platform::force_picker()) {
        let mut args = vec!["--pick", url.as_str()];
        if let Some(s) = source.as_deref() {
            args.extend(["--source", s]);
        }
        platform::spawn_self(&args);
    }
}

#[cfg(windows)]
fn register(quiet: bool) -> Result<String, String> {
    if quiet { platform::register_quiet() } else { platform::register() }
}

#[cfg(not(windows))]
fn register(_quiet: bool) -> Result<String, String> {
    platform::register()
}

fn main() {
    trace::mark("main");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let value = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();

    if flag("--help") || flag("-h") {
        print!("{HELP}");
        return;
    }
    if flag("--register") || flag("--unregister") {
        let r = if flag("--unregister") { platform::unregister() } else { register(flag("--quiet")) };
        match r {
            Ok(m) => println!("{m}"),
            Err(m) => {
                eprintln!("{m}");
                std::process::exit(1);
            }
        }
        return;
    }
    if flag("--check-update") {
        match update::check() {
            Ok(Some(r)) => println!("Waypoint {} is available (this is {}).", r.version, update::VERSION),
            Ok(None) => println!("Waypoint {} is up to date.", update::VERSION),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if flag("--tray") {
        tray::run();
        return;
    }
    if flag("--welcome") {
        let mut st = config::load_state();
        st.set_welcomed(false);
        let _ = config::save_state(&st);
    }
    if flag("--settings") || flag("--welcome") {
        #[cfg(target_os = "macos")]
        mac::install_handler();
        views::run_home();
        return;
    }
    if let Some(raw) = value("--pick") {
        let Some(url) = router::normalize_input(&raw) else { std::process::exit(2) };
        #[cfg(target_os = "macos")]
        mac::install_handler();
        views::run_picker(url, value("--source"));
        return;
    }

    // Anything that is not a flag is the link (old macOS adds -psn_...).
    match args.iter().find(|a| !a.starts_with('-')) {
        Some(raw) => {
            let Some(url) = router::normalize_input(raw) else {
                eprintln!("Not a web link: {raw}");
                std::process::exit(2);
            };
            let source = platform::source_app();
            // Fast path: a rule matched and the browser is starting; no window at all.
            if let Err(url) = route(&url, source.as_deref(), platform::force_picker()) {
                views::run_picker(url, source);
            }
        }
        #[cfg(target_os = "macos")]
        None => mac::run_agent(),
        #[cfg(not(target_os = "macos"))]
        None => {
            // The Store build's startup task starts us at sign-in, with no
            // arguments: that start is the tray icon's.
            #[cfg(windows)]
            if win32::package_aumid().is_some() && win32::started_by_startup_task() {
                tray::run();
                return;
            }
            views::run_home()
        }
    }
}
