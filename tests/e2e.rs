//! End to end: the real `waypoint` binary, run the way the OS runs it, in
//! a made-up home with two fake browsers (Chrome: Personal and Work;
//! Firefox: default-release and dev) that only write down how they were
//! started. Linux only (the fakes are shell scripts; the app finds the
//! app that opened a link in /proc). The window tests also need an X
//! display and xdotool, and are skipped without them.
#![cfg(target_os = "linux")]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_waypoint");

struct Home {
    root: PathBuf,
}

fn script(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

impl Home {
    fn new() -> Home {
        static N: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!("waypoint-e2e-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let chrome = home.join(".config/google-chrome");
        for p in ["Default", "Profile 1"] {
            std::fs::create_dir_all(chrome.join(p)).unwrap();
        }
        std::fs::write(
            chrome.join("Local State"),
            r#"{"profile":{"info_cache":{"Default":{"name":"Personal"},"Profile 1":{"name":"Work","user_name":"me@work.example"}}}}"#,
        )
        .unwrap();
        let ff = home.join(".mozilla/firefox");
        std::fs::create_dir_all(&ff).unwrap();
        std::fs::write(ff.join("profiles.ini"), "[Profile0]\nName=default-release\n[Profile1]\nName=dev\n").unwrap();
        let log = root.join("launched.log");
        for b in ["google-chrome", "firefox"] {
            script(&bin.join(b), &format!("echo \"{b} $*\" >> '{}'", log.display()));
        }
        let def = root.join("default-browser");
        script(
            &bin.join("xdg-settings"),
            &format!("f='{}'\ncase \"$1\" in\n get) if [ -f \"$f\" ]; then read l < \"$f\"; echo \"$l\"; else echo firefox.desktop; fi;;\n set) echo \"$3\" > \"$f\";;\nesac", def.display()),
        );
        script(&bin.join("xdg-mime"), &format!("f='{}'\nif [ \"$1\" = query ] && [ -f \"$f\" ]; then read l < \"$f\"; echo \"$l\"; fi", def.display()));
        Home { root }
    }

    fn config_dir(&self) -> PathBuf {
        self.root.join("home/.config/Waypoint")
    }

    fn config(&self, json: &str) {
        std::fs::create_dir_all(self.config_dir()).unwrap();
        std::fs::write(self.config_dir().join("config.json"), json).unwrap();
    }

    fn state(&self) -> String {
        std::fs::read_to_string(self.config_dir().join("state.json")).unwrap_or_default()
    }

    fn cmd(&self, exe: &str) -> Command {
        let mut c = Command::new(exe);
        c.env_clear()
            .env("HOME", self.root.join("home"))
            .env("XDG_CONFIG_HOME", self.root.join("home/.config"))
            .env("XDG_DATA_HOME", self.root.join("home/.local/share"))
            .env("PATH", self.root.join("bin"))
            .stdin(Stdio::null());
        for v in ["LLVM_PROFILE_FILE", "CARGO_LLVM_COV_TARGET_DIR"] {
            if let Some(x) = std::env::var_os(v) {
                c.env(v, x);
            }
        }
        c
    }

    /// Like [`Home::cmd`], on the X display.
    fn gui(&self) -> Command {
        let mut c = self.cmd(BIN);
        for v in ["DISPLAY", "XAUTHORITY"] {
            if let Some(x) = std::env::var_os(v) {
                c.env(v, x);
            }
        }
        c
    }

    /// `waypoint args…`, run straight from the test.
    fn run(&self, args: &[&str]) -> Output {
        self.cmd(BIN).args(args).output().unwrap()
    }

    /// `waypoint url` started by an app called `app` (a copy of sh by
    /// that name), as a link clicked in that app.
    fn run_from(&self, app: &str, url: &str) -> Output {
        let sh = self.root.join("bin").join(app);
        if !sh.exists() {
            std::fs::copy("/bin/sh", &sh).unwrap();
        }
        // `exec`-less: the app stays the parent while waypoint runs.
        // (A fresh copy can be "text file busy" for a moment: another
        // test's fork may still hold it open for writing.)
        for _ in 0..50 {
            match self.cmd(sh.to_str().unwrap()).args(["-c", &format!("'{BIN}' '{url}'; true")]).output() {
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => std::thread::sleep(Duration::from_millis(20)),
                r => return r.unwrap(),
            }
        }
        panic!("{} stayed busy", sh.display())
    }

    /// The browsers started so far, waiting up to 3 s for `n` of them.
    fn launched(&self, n: usize) -> Vec<String> {
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            let l: Vec<String> =
                std::fs::read_to_string(self.root.join("launched.log")).unwrap_or_default().lines().map(str::to_string).collect();
            if l.len() >= n || Instant::now() >= until {
                return l;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn ok(o: &Output) -> String {
    assert!(o.status.success(), "exit {:?}\n{}\n{}", o.status, String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).to_string()
}

#[test]
fn help() {
    let h = Home::new();
    assert!(ok(&h.run(&["--help"])).contains("--pick <url>"));
}

#[test]
fn not_a_web_link() {
    let h = Home::new();
    let o = h.run(&["mailto:me@example.com"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("Not a web link"));
    assert_eq!(h.run(&["--pick", "javascript:alert(1)"]).status.code(), Some(2));
    assert!(h.launched(0).is_empty());
}

#[test]
fn a_site_rule_opens_its_profile() {
    let h = Home::new();
    h.config(r#"{"rules":[{"kind":"domain","pattern":"github.com","target":"chrome:Profile 1","enabled":true}]}"#);
    ok(&h.run(&["https://www.github.com/acme/repo"]));
    assert_eq!(h.launched(1), vec!["google-chrome --profile-directory=Profile 1 https://www.github.com/acme/repo"]);
    assert!(h.state().contains("chrome:Profile 1"));
}

#[test]
fn waypoint_links_carry_a_web_link() {
    let h = Home::new();
    h.config(r#"{"rules":[{"kind":"contains","pattern":"example.com","target":"firefox:dev","enabled":true}]}"#);
    ok(&h.run(&["waypoint:https://example.com/b"]));
    ok(&h.run(&["waypoint://https%3A%2F%2Fexample.com%2Fc"]));
    let l = h.launched(2);
    assert_eq!(l[0], "firefox -P dev https://example.com/b");
    assert_eq!(l[1], "firefox -P dev https://example.com/c");
}

#[test]
fn safe_links_open_as_the_real_link() {
    let h = Home::new();
    h.config(r#"{"rules":[{"kind":"domain","pattern":"example.com","target":"chrome:Default","enabled":true}]}"#);
    ok(&h.run(&["https://nam12.safelinks.protection.outlook.com/?url=https%3A%2F%2Fexample.com%2Fdoc%3Fa%3D1&data=x"]));
    assert_eq!(h.launched(1), vec!["google-chrome --profile-directory=Default https://example.com/doc?a=1"]);
}

#[test]
fn no_rule_goes_to_the_default_profile() {
    let h = Home::new();
    h.config(r#"{"defaultTarget":"firefox:default-release"}"#);
    ok(&h.run(&["https://news.example.org"]));
    assert_eq!(h.launched(1), vec!["firefox -P default-release https://news.example.org"]);
}

#[test]
fn a_disabled_rule_or_a_missing_profile_is_skipped() {
    let h = Home::new();
    h.config(
        r#"{"defaultTarget":"chrome:Default","rules":[
            {"kind":"domain","pattern":"a.com","target":"firefox:dev","enabled":false},
            {"kind":"domain","pattern":"a.com","target":"chrome:Profile 9","enabled":true}]}"#,
    );
    ok(&h.run(&["https://a.com"]));
    assert_eq!(h.launched(1), vec!["google-chrome --profile-directory=Default https://a.com"]);
}

#[test]
fn an_app_rule_and_its_sign_in_series() {
    let h = Home::new();
    h.config(
        r#"{"rules":[
            {"kind":"contains","pattern":"app.kiro.dev/signin","target":"chrome:Profile 1","enabled":true,"routeAll":true,"routeMinutes":2},
            {"kind":"source","pattern":"kiro","target":"chrome:Default","enabled":true,"routeAll":false}]}"#,
    );
    // An everyday link from Kiro: the app rule, no timer.
    ok(&h.run_from("kiro", "https://kiro.dev/docs"));
    assert!(h.state().contains(r#""follow": 0"#), "{}", h.state());
    // Sign in: the URL rule starts the series; AWS follows it.
    ok(&h.run_from("kiro", "https://app.kiro.dev/signin?state=x"));
    ok(&h.run_from("kiro", "https://oidc.us-east-2.amazonaws.com/authorize?client_id=y"));
    // Another app is not caught by Kiro's series.
    h.config(
        r#"{"defaultTarget":"firefox:dev","rules":[
            {"kind":"contains","pattern":"app.kiro.dev/signin","target":"chrome:Profile 1","enabled":true,"routeAll":true,"routeMinutes":2},
            {"kind":"source","pattern":"kiro","target":"chrome:Default","enabled":true,"routeAll":false}]}"#,
    );
    ok(&h.run_from("slack", "https://example.com/from-slack"));
    assert_eq!(
        h.launched(4),
        vec![
            "google-chrome --profile-directory=Default https://kiro.dev/docs",
            "google-chrome --profile-directory=Profile 1 https://app.kiro.dev/signin?state=x",
            "google-chrome --profile-directory=Profile 1 https://oidc.us-east-2.amazonaws.com/authorize?client_id=y",
            "firefox -P dev https://example.com/from-slack",
        ]
    );
    assert!(h.state().contains("slack"), "{}", h.state());
}

#[test]
fn the_series_ends_with_its_time() {
    let h = Home::new();
    h.config(
        r#"{"rules":[{"kind":"source","pattern":"kiro","target":"chrome:Profile 1","enabled":true,"routeAll":true,"routeMinutes":2},
                     {"kind":"domain","pattern":"amazonaws.com","target":"firefox:dev","enabled":true}]}"#,
    );
    // A series that started three minutes ago, in another profile.
    let past = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() - 180;
    std::fs::write(
        h.config_dir().join("state.json"),
        format!(r#"{{"welcomed":true,"last":{{"target":"chrome:Default","source":"kiro","at":{past},"follow":120,"rule":"source:kiro:chrome:Profile 1"}}}}"#),
    )
    .unwrap();
    ok(&h.run_from("kiro", "https://oidc.us-east-2.amazonaws.com/authorize"));
    assert_eq!(h.launched(1), vec!["firefox -P dev https://oidc.us-east-2.amazonaws.com/authorize"]);
}

#[test]
fn a_custom_browser_with_its_arguments() {
    let h = Home::new();
    let tool = h.root.join("bin/mybrowser");
    script(&tool, &format!("echo \"mybrowser $*\" >> '{}'", h.root.join("launched.log").display()));
    h.config(&format!(
        r#"{{"customBrowsers":[{{"name":"Mine","path":"{}","args":"--new-window {{url}} --x"}}],
            "rules":[{{"kind":"startsWith","pattern":"intranet.example","target":"custom:Mine","enabled":true}}]}}"#,
        tool.display()
    ));
    ok(&h.run(&["https://intranet.example/page"]));
    assert_eq!(h.launched(1), vec!["mybrowser --new-window https://intranet.example/page --x"]);
}

#[test]
fn register_and_unregister_as_the_default_browser() {
    let h = Home::new();
    let out = ok(&h.run(&["--register"]));
    assert!(out.contains("default browser"), "{out}");
    let desktop = h.root.join("home/.local/share/applications/waypoint.desktop");
    let entry = std::fs::read_to_string(&desktop).unwrap();
    assert!(entry.contains("x-scheme-handler/https") && entry.contains(BIN));
    assert!(h.state().contains("firefox.desktop"));
    let out = ok(&h.run(&["--unregister"]));
    assert!(out.contains("Restored firefox.desktop"), "{out}");
    assert!(!desktop.exists());
}

#[test]
fn check_update_reads_the_release_feed() {
    let h = Home::new();
    let feed = h.root.join("feed.json");
    std::fs::write(&feed, r#"{"tag_name":"v99.1.0","assets":[]}"#).unwrap();
    let o = h.cmd(BIN).arg("--check-update").env("WAYPOINT_UPDATE_FEED", &feed).output().unwrap();
    assert!(ok(&o).contains("Waypoint 99.1.0 is available"));
    std::fs::write(&feed, r#"{"tag_name":"v0.0.1","assets":[]}"#).unwrap();
    let o = h.cmd(BIN).arg("--check-update").env("WAYPOINT_UPDATE_FEED", &feed).output().unwrap();
    assert!(ok(&o).contains("is up to date"));
    let o = h.cmd(BIN).arg("--check-update").env("WAYPOINT_UPDATE_FEED", h.root.join("missing.json")).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(h.state().contains("updateChecked") || h.state().contains("update"), "{}", h.state());
}

// --- Windows (X11) ------------------------------------------------------------

/// An X display and xdotool to drive it, or None (the test is skipped).
fn display() -> Option<String> {
    let d = std::env::var("DISPLAY").ok().filter(|d| !d.is_empty())?;
    let ok = Command::new("xdotool").arg("version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if !ok {
        eprintln!("skipped: no xdotool");
        return None;
    }
    Some(d)
}

/// Wait for a window titled `title`; its id.
fn window(title: &str) -> String {
    let until = Instant::now() + Duration::from_secs(15);
    while Instant::now() < until {
        let o = Command::new("xdotool").args(["search", "--name", &format!("^{title}$")]).output().unwrap();
        let id = String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("").to_string();
        if !id.is_empty() {
            std::thread::sleep(Duration::from_millis(400));
            return id;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("no window {title:?}");
}

fn xdo(args: &[&str]) {
    let _ = Command::new("xdotool").args(args).status();
}

/// Wait for `child` to end (it must, within 10 s).
fn ends(mut child: std::process::Child) -> std::process::ExitStatus {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            return s;
        }
        if Instant::now() >= until {
            let _ = child.kill();
            panic!("the window did not close");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// One window test at a time (they share the display and its focus).
static X: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn the_picker_opens_for_a_link_no_rule_decides() {
    let Some(_) = display() else { return };
    let _x = X.lock().unwrap_or_else(|e| e.into_inner());
    let h = Home::new();
    let child = h.gui().arg("https://example.com/pick-me").spawn().unwrap();
    let w = window("Open with");
    xdo(&["windowactivate", "--sync", &w]);
    xdo(&["windowfocus", "--sync", &w]);
    xdo(&["key", "--window", &w, "2"]);
    assert!(ends(child).success());
    assert_eq!(h.launched(1), vec!["google-chrome --profile-directory=Profile 1 https://example.com/pick-me"]);
}

#[test]
fn the_picker_with_the_mouse_and_esc() {
    let Some(_) = display() else { return };
    let _x = X.lock().unwrap_or_else(|e| e.into_inner());
    let h = Home::new();
    // Esc: nothing opens.
    let child = h.gui().args(["--pick", "https://example.com/esc", "--source", "thunderbird"]).spawn().unwrap();
    let w = window("Open with");
    xdo(&["windowactivate", "--sync", &w]);
    xdo(&["mousemove", "--window", &w, "200", "120"]);
    xdo(&["key", "--window", &w, "Right", "Left", "Escape"]);
    assert!(ends(child).success());
    assert!(h.launched(0).is_empty());
    // Arrows and Enter.
    let child = h.gui().args(["--pick", "https://example.com/enter"]).spawn().unwrap();
    let w = window("Open with");
    xdo(&["windowactivate", "--sync", &w]);
    xdo(&["key", "--window", &w, "End", "Return"]);
    assert!(ends(child).success());
    assert_eq!(h.launched(1).len(), 1);
    assert!(h.launched(1)[0].starts_with("firefox -P "), "{:?}", h.launched(1));
}

#[test]
fn settings_open_and_close() {
    let Some(_) = display() else { return };
    let _x = X.lock().unwrap_or_else(|e| e.into_inner());
    let h = Home::new();
    // The first time: the welcome, skipped with Esc.
    let child = h.gui().arg("--settings").spawn().unwrap();
    let w = window("Welcome to Waypoint");
    xdo(&["windowactivate", "--sync", &w]);
    xdo(&["key", "--window", &w, "Escape"]);
    assert!(ends(child).success());
    assert!(h.state().contains("\"welcomed\": true"), "{}", h.state());
    // Then Settings: a click on About, Tab around, Esc.
    let child = h.gui().arg("--settings").spawn().unwrap();
    let w = window("Waypoint");
    xdo(&["windowactivate", "--sync", &w]);
    xdo(&["mousemove", "--window", &w, "100", "530", "click", "1"]);
    xdo(&["mousemove", "--window", &w, "500", "300"]);
    xdo(&["key", "--window", &w, "Tab", "Tab", "Escape"]);
    assert!(ends(child).success());
}

// --- The Linux tray (a StatusNotifierItem on a private session bus) ----------

/// A private session bus (dbus-daemon), or None (the test is skipped).
struct Bus {
    daemon: std::process::Child,
    addr: String,
}

impl Bus {
    fn start() -> Option<Bus> {
        use std::io::BufRead;
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut line = String::new();
        std::io::BufReader::new(daemon.stdout.take()?).read_line(&mut line).ok()?;
        Some(Bus { daemon, addr: line.trim().to_string() })
    }

    /// `dbus-send` to `dest`; its printed reply.
    fn send(&self, dest: &str, path: &str, method: &str, args: &[&str]) -> String {
        let o = Command::new("dbus-send")
            .arg(format!("--bus={}", self.addr))
            .args(["--print-reply", "--reply-timeout=3000", &format!("--dest={dest}"), path, method])
            .args(args)
            .output()
            .unwrap();
        format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

#[test]
fn the_tray_icon_on_the_session_bus() {
    let Some(bus) = Bus::start() else {
        eprintln!("skipped: no dbus-daemon");
        return;
    };
    let h = Home::new();
    h.config(r#"{"keepInTray":true}"#);
    let mut child = h.cmd(BIN).arg("--tray").env("DBUS_SESSION_BUS_ADDRESS", &bus.addr).stderr(Stdio::piped()).spawn().unwrap();
    let name = format!("org.kde.StatusNotifierItem-{}-1", child.id());
    let until = Instant::now() + Duration::from_secs(10);
    while !bus.send("org.freedesktop.DBus", "/", "org.freedesktop.DBus.ListNames", &[]).contains(&name) {
        assert!(Instant::now() < until, "the icon never took its name");
        std::thread::sleep(Duration::from_millis(100));
    }
    // A second icon leaves: one is running.
    let second = h.cmd(BIN).arg("--tray").env("DBUS_SESSION_BUS_ADDRESS", &bus.addr).output().unwrap();
    assert!(second.status.success());
    // The item, its icon and tooltip; the menu.
    let props = bus.send(&name, "/StatusNotifierItem", "org.freedesktop.DBus.Properties.GetAll", &["string:org.kde.StatusNotifierItem"]);
    assert!(props.contains("Waypoint") && props.contains("IconPixmap") && props.contains("/MenuBar"), "{props}");
    let title = bus.send(&name, "/StatusNotifierItem", "org.freedesktop.DBus.Properties.Get", &["string:org.kde.StatusNotifierItem", "string:Title"]);
    assert!(title.contains("Waypoint"), "{title}");
    let intro = bus.send(&name, "/StatusNotifierItem", "org.freedesktop.DBus.Introspectable.Introspect", &[]);
    assert!(intro.contains("org.kde.StatusNotifierItem"), "{intro}");
    let layout = bus.send(&name, "/MenuBar", "com.canonical.dbusmenu.GetLayout", &["int32:0", "int32:-1", "array:string:"]);
    assert!(layout.contains("Open link from clipboard") && layout.contains("Quit Waypoint"), "{layout}");
    let group = bus.send(&name, "/MenuBar", "com.canonical.dbusmenu.GetGroupProperties", &["array:int32:1,2,4", "array:string:"]);
    assert!(group.contains("Settings"), "{group}");
    let prop = bus.send(&name, "/MenuBar", "com.canonical.dbusmenu.GetProperty", &["int32:4", "string:label"]);
    assert!(prop.contains("Quit"), "{prop}");
    let menu_props = bus.send(&name, "/MenuBar", "org.freedesktop.DBus.Properties.GetAll", &["string:com.canonical.dbusmenu"]);
    assert!(menu_props.contains("Version"), "{menu_props}");
    bus.send(&name, "/MenuBar", "com.canonical.dbusmenu.AboutToShow", &["int32:0"]);
    let unknown = bus.send(&name, "/StatusNotifierItem", "org.example.Nope.Nothing", &[]);
    assert!(unknown.contains("Error"), "{unknown}");
    bus.send(&name, "/StatusNotifierItem", "org.freedesktop.DBus.Peer.Ping", &[]);
    // Quit from the menu: the icon leaves.
    bus.send(&name, "/MenuBar", "com.canonical.dbusmenu.Event", &["int32:4", "string:clicked", "variant:int32:0", "uint32:0"]);
    let until = Instant::now() + Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < until, "Quit did not end the icon");
        std::thread::sleep(Duration::from_millis(100));
    }
    let mut err = String::new();
    std::io::Read::read_to_string(child.stderr.as_mut().unwrap(), &mut err).unwrap();
    assert!(err.contains("no tray on this desktop"), "{err}");
}

#[test]
fn the_tray_leaves_when_the_setting_goes_off() {
    let Some(bus) = Bus::start() else { return };
    let h = Home::new();
    // Off: nothing starts.
    assert!(h.cmd(BIN).arg("--tray").env("DBUS_SESSION_BUS_ADDRESS", &bus.addr).output().unwrap().status.success());
    h.config(r#"{"keepInTray":true}"#);
    let mut child = h.cmd(BIN).arg("--tray").env("DBUS_SESSION_BUS_ADDRESS", &bus.addr).stderr(Stdio::null()).spawn().unwrap();
    let name = format!("org.kde.StatusNotifierItem-{}-1", child.id());
    let until = Instant::now() + Duration::from_secs(10);
    while !bus.send("org.freedesktop.DBus", "/", "org.freedesktop.DBus.ListNames", &[]).contains(&name) {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(100));
    }
    // Clicking the icon or Settings starts Settings (a separate copy).
    bus.send(&name, "/StatusNotifierItem", "org.kde.StatusNotifierItem.Activate", &["int32:0", "int32:0"]);
    bus.send(&name, "/MenuBar", "com.canonical.dbusmenu.Event", &["int32:2", "string:clicked", "variant:int32:0", "uint32:0"]);
    bus.send(&name, "/MenuBar", "com.canonical.dbusmenu.Event", &["int32:1", "string:clicked", "variant:int32:0", "uint32:0"]);
    h.config(r#"{"keepInTray":false}"#);
    let until = Instant::now() + Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < until, "the icon stayed");
        std::thread::sleep(Duration::from_millis(100));
    }
}
