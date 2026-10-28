// No console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browsers;
mod config;
mod launch;
mod platform;
mod router;

use browsers::Target;
use config::{Config, Rule, RuleKind};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

struct Pending {
    url: String,
    source: Option<String>,
}

#[derive(Default)]
struct AppState {
    pending: Mutex<HashMap<String, Pending>>,
    next_id: AtomicUsize,
    /// macOS: a link arrived, so don't pop up settings on launch.
    got_url: AtomicBool,
}

enum Start {
    Settings,
    Pick(String, Option<String>),
    /// macOS: links arrive as events after launch.
    #[allow(dead_code)]
    Wait,
}

/// Opens the link straight away when a rule decides; `Err(url)` means ask.
fn route(url: &str, source: Option<&str>, force_picker: bool) -> Result<(), String> {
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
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

    // Anything that is not a flag is the link (macOS may add -psn_...).
    let start = match args.iter().find(|a| !a.starts_with('-')) {
        Some(raw) => {
            let Some(url) = router::normalize_input(raw) else {
                eprintln!("Not a web link: {raw}");
                std::process::exit(2);
            };
            let source = platform::source_app();
            // Fast path: a rule matched, the browser is starting, no window needed.
            match route(&url, source.as_deref(), platform::force_picker()) {
                Ok(()) => return,
                Err(url) => Start::Pick(url, source),
            }
        }
        None if cfg!(target_os = "macos") && !flag("--settings") => Start::Wait,
        None => Start::Settings,
    };
    run_app(start);
}

fn run_app(start: Start) {
    let app = tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            picker_context,
            pick,
            close_window,
            get_settings,
            save_config,
            test_url,
            set_default_browser,
            unset_default_browser,
            open_config_dir,
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let handle = app.handle().clone();
            match start {
                Start::Settings => open_settings(&handle)?,
                Start::Pick(url, source) => open_picker(&handle, url, source)?,
                Start::Wait => {
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(700));
                        let st = handle.state::<AppState>();
                        if !st.got_url.load(Ordering::SeqCst) && handle.webview_windows().is_empty() {
                            let _ = open_settings(&handle);
                        }
                    });
                }
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to start BrowserProfiler");

    app.run(|app, event| match event {
        // macOS keeps running in the background to receive links.
        tauri::RunEvent::ExitRequested { api, code: None, .. } if cfg!(target_os = "macos") => {
            api.prevent_exit();
        }
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Opened { urls } => {
            app.state::<AppState>().got_url.store(true, Ordering::SeqCst);
            let source = platform::source_app();
            for u in urls {
                if let Some(url) = router::normalize_input(u.as_str()) {
                    if let Err(url) = route(&url, source.as_deref(), platform::force_picker()) {
                        let _ = open_picker(app, url, source.clone());
                    }
                }
            }
        }
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => {
            let _ = open_settings(app);
        }
        _ => {
            let _ = app;
        }
    });
}

fn open_settings(app: &AppHandle) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window("settings") {
        w.unminimize()?;
        w.show()?;
        return w.set_focus();
    }
    WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
        .title("BrowserProfiler")
        .inner_size(760.0, 600.0)
        .min_inner_size(560.0, 420.0)
        .center()
        .focused(true)
        .build()?;
    Ok(())
}

fn open_picker(app: &AppHandle, url: String, source: Option<String>) -> tauri::Result<()> {
    let st = app.state::<AppState>();
    let label = format!("picker-{}", st.next_id.fetch_add(1, Ordering::SeqCst));
    st.pending.lock().unwrap().insert(label.clone(), Pending { url, source });

    let cfg = config::load();
    let rows = browsers::detect(&cfg).iter().filter(|t| !t.hidden).count().clamp(1, 8) as f64;
    let w = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("picker.html".into()))
        .title("Open link with\u{2026}")
        .inner_size(460.0, 132.0 + rows * 56.0 + 64.0)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .center()
        .focused(true)
        .build()?;
    let _ = w.set_focus();
    Ok(())
}

// ---------------------------------------------------------------- commands

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PickerContext {
    url: String,
    host: String,
    source: Option<String>,
    targets: Vec<Target>,
}

#[tauri::command]
fn picker_context(window: WebviewWindow, state: tauri::State<AppState>) -> Result<PickerContext, String> {
    let pending = state.pending.lock().unwrap();
    let p = pending.get(window.label()).ok_or("No link to open")?;
    let cfg = config::load();
    Ok(PickerContext {
        host: router::host_of(&p.url),
        url: p.url.clone(),
        source: p.source.clone(),
        targets: browsers::detect(&cfg).into_iter().filter(|t| !t.hidden).collect(),
    })
}

/// `remember`: "once", "host" (always this site) or "source" (always this app).
#[tauri::command]
fn pick(
    window: WebviewWindow,
    state: tauri::State<AppState>,
    target_id: String,
    remember: String,
) -> Result<(), String> {
    let (url, source) = {
        let pending = state.pending.lock().unwrap();
        let p = pending.get(window.label()).ok_or("No link to open")?;
        (p.url.clone(), p.source.clone())
    };
    let mut cfg = config::load();
    let target = browsers::detect(&cfg)
        .into_iter()
        .find(|t| t.id == target_id)
        .ok_or("That browser is gone")?;
    launch::open(&target, &url)?;
    config::remember_last(&target.id, source.as_deref());

    let host = router::host_of(&url);
    let new_rule = match remember.as_str() {
        "host" if !host.is_empty() => Some((RuleKind::Domain, host.trim_start_matches("www.").to_string())),
        "source" => source.clone().map(|s| (RuleKind::Source, s)),
        _ => None,
    };
    if let Some((kind, pattern)) = new_rule {
        cfg.rules.retain(|r| !(r.kind == kind && r.pattern.eq_ignore_ascii_case(&pattern)));
        cfg.rules.push(Rule { kind, pattern, target: target.id.clone(), enabled: true });
        config::save(&cfg)?;
    }
    state.pending.lock().unwrap().remove(window.label());
    let _ = window.close();
    Ok(())
}

#[tauri::command]
fn close_window(window: WebviewWindow, state: tauri::State<AppState>) {
    state.pending.lock().unwrap().remove(window.label());
    let _ = window.close();
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingsView {
    config: Config,
    targets: Vec<Target>,
    is_default: bool,
    platform: &'static str,
    version: &'static str,
    config_path: String,
}

#[tauri::command]
fn get_settings() -> SettingsView {
    let cfg = config::load();
    SettingsView {
        targets: browsers::detect(&cfg),
        config: cfg,
        is_default: platform::is_default(),
        platform: std::env::consts::OS,
        version: env!("CARGO_PKG_VERSION"),
        config_path: config::dir().join("config.json").to_string_lossy().to_string(),
    }
}

#[tauri::command]
fn save_config(config: Config) -> Result<Vec<Target>, String> {
    config::save(&config)?;
    Ok(browsers::detect(&config))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TestResult {
    url: String,
    target: Option<String>,
    label: String,
    reason: String,
}

#[tauri::command]
fn test_url(config: Config, url: String, source: Option<String>) -> Result<TestResult, String> {
    let url = router::normalize_input(&url).ok_or("Enter a full http(s) link")?;
    let source = source.filter(|s| !s.trim().is_empty());
    let targets = browsers::detect(&config);
    let ids: Vec<String> = targets.iter().map(|t| t.id.clone()).collect();
    // Test without the login-follow memory so results are predictable.
    let d = router::decide(&config, &ids, &config::State::default(), &url, source.as_deref(), config::now());
    let label = match &d.target {
        Some(id) => targets.iter().find(|t| &t.id == id).map(|t| t.label()).unwrap_or_default(),
        None => "Ask with the picker".into(),
    };
    Ok(TestResult { url: d.url, target: d.target, label, reason: d.reason })
}

#[tauri::command]
async fn set_default_browser() -> Result<String, String> {
    platform::register()
}

#[tauri::command]
async fn unset_default_browser() -> Result<String, String> {
    platform::unregister()
}

#[tauri::command]
fn open_config_dir() {
    let dir = config::dir();
    let _ = std::fs::create_dir_all(&dir);
    platform::open_path(&dir);
}
