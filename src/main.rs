// No console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browsers;
mod config;
mod launch;
#[cfg(target_os = "macos")]
mod mac;
mod platform;
mod router;
mod ui;

const HELP: &str = "BrowserProfiler — open every link in the right browser and profile

Usage:
  browserprofiler <url>          route a link (this is what the OS calls)
  browserprofiler --pick <url> [--source <app>]   always show the picker
  browserprofiler --settings     open settings
  browserprofiler --register     make BrowserProfiler the default browser
  browserprofiler --unregister   stop being the default browser
";

/// Opens the link if a rule decides; `Err(url)` means the user must pick.
pub fn route(url: &str, source: Option<&str>, force_picker: bool) -> Result<(), String> {
    let cfg = config::load();
    let targets = browsers::detect(&cfg);
    let ids: Vec<String> = targets.iter().map(|t| t.id.clone()).collect();
    let d = router::decide(&cfg, &ids, &config::load_state(), url, source, config::now());
    if !force_picker {
        if let Some(t) = d.target.as_deref().and_then(|id| targets.iter().find(|t| t.id == id)) {
            if launch::open(t, &d.url).is_ok() {
                config::remember_last(&t.id, source);
                return Ok(());
            }
        }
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let value = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();

    if flag("--help") || flag("-h") {
        print!("{HELP}");
        return;
    }
    if flag("--register") || flag("--unregister") {
        let r = if flag("--register") { platform::register() } else { platform::unregister() };
        match r {
            Ok(m) => println!("{m}"),
            Err(m) => {
                eprintln!("{m}");
                std::process::exit(1);
            }
        }
        return;
    }
    if flag("--settings") {
        #[cfg(target_os = "macos")]
        mac::install_handler();
        ui::run_settings();
        return;
    }
    if let Some(raw) = value("--pick") {
        let Some(url) = router::normalize_input(&raw) else { std::process::exit(2) };
        #[cfg(target_os = "macos")]
        mac::install_handler();
        ui::run_picker(url, value("--source"));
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
                ui::run_picker(url, source);
            }
        }
        #[cfg(target_os = "macos")]
        None => mac::run_agent(),
        #[cfg(not(target_os = "macos"))]
        None => ui::run_settings(),
    }
}
