//! Tests: one made-up home for the whole test process. Its config and
//! data folders, and two browsers on PATH that only write down how they
//! were started: Chrome with a Personal and a Work profile, Firefox with
//! "default-release" and "dev". Tests that read or write settings take
//! [`lock`] so they run one at a time.

// (Used by the Linux-only tests.)
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

static LOCK: Mutex<()> = Mutex::new(());
static ROOT: OnceLock<PathBuf> = OnceLock::new();

/// The made-up home's root (set up on first use).
pub fn root() -> &'static Path {
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!("waypoint-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        // Chrome: two profiles with folders, one gone from disk.
        let chrome = home.join(".config/google-chrome");
        for p in ["Default", "Profile 1"] {
            std::fs::create_dir_all(chrome.join(p)).unwrap();
        }
        std::fs::write(
            chrome.join("Local State"),
            r#"{"profile":{"info_cache":{
                "Default":{"name":"Personal","user_name":"me@home.example"},
                "Profile 1":{"name":"Work","user_name":"me@work.example","profile_highlight_color":-16752385},
                "Profile 7":{"name":"Gone"}}}}"#,
        )
        .unwrap();
        let ff = home.join(".mozilla/firefox");
        std::fs::create_dir_all(&ff).unwrap();
        std::fs::write(ff.join("profiles.ini"), "[Profile0]\nName=default-release\nPath=a\n[Profile1]\nName=dev\nPath=b\n").unwrap();
        let log = root.join("launched.log");
        for b in ["google-chrome", "firefox"] {
            let script = format!("#!/bin/sh\necho \"{b} $*\" >> '{}'\n", log.display());
            let path = bin.join(b);
            std::fs::write(&path, script).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        // xdg-settings and xdg-mime: the default browser kept in a file.
        let def = root.join("default-browser");
        let xdg = [
            // (Shell built-ins only: PATH holds nothing else.)
            ("xdg-settings", format!("#!/bin/sh\nf='{0}'\ncase \"$1\" in\n get) if [ -f \"$f\" ]; then read l < \"$f\"; echo \"$l\"; else echo firefox.desktop; fi;;\n set) echo \"$3\" > \"$f\";;\nesac\n", def.display())),
            ("xdg-mime", format!("#!/bin/sh\nf='{0}'\nif [ \"$1\" = query ] && [ -f \"$f\" ]; then read l < \"$f\"; echo \"$l\"; fi\n", def.display())),
        ];
        for (b, script) in xdg {
            let path = bin.join(b);
            std::fs::write(&path, script).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        // Plain tools the fakes and the updater use (not browsers).
        #[cfg(unix)]
        for t in ["cat", "cp", "tar", "gzip", "mkdir", "dirname", "fc-match"] {
            if let Some(real) = ["/usr/bin", "/bin"].iter().map(|d| Path::new(d).join(t)).find(|p| p.exists()) {
                let _ = std::os::unix::fs::symlink(real, bin.join(t));
            }
        }
        // curl: serves files from www/<host>/<path>; xdg-open: writes down
        // what it would open.
        let www = root.join("www");
        let fakes = [
            (
                "curl",
                format!(
                    "#!/bin/sh\nout=\nurl=\nwhile [ $# -gt 0 ]; do case \"$1\" in -o) out=\"$2\"; shift;; https://*) url=\"$1\";; esac; shift; done\n\
                     f='{}'/\"${{url#https://}}\"\nif [ -d \"$f\" ]; then echo 'curl: (7) Failed to connect' >&2; exit 7; fi\nif [ ! -f \"$f\" ]; then echo 'curl: (22) The requested URL returned error: 404' >&2; exit 22; fi\n\
                     if [ -n \"$out\" ]; then cat \"$f\" > \"$out\"; else cat \"$f\"; fi\n",
                    www.display()
                ),
            ),
            ("xdg-open", format!("#!/bin/sh\necho \"xdg-open $*\" >> '{}'\n", log.display())),
        ];
        for (b, script) in fakes {
            let path = bin.join(b);
            std::fs::write(&path, script).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        // SAFETY: set once, before any test reads them (all go through here).
        unsafe {
            std::env::set_var("HOME", &home);
            // (Windows: settings under %APPDATA%; never the real ones.)
            std::env::set_var("USERPROFILE", &home);
            std::env::set_var("APPDATA", home.join("AppData/Roaming"));
            std::env::set_var("LOCALAPPDATA", home.join("AppData/Local"));
            std::env::set_var("XDG_CONFIG_HOME", home.join(".config"));
            std::env::set_var("XDG_DATA_HOME", home.join(".local/share"));
            std::env::set_var("PATH", &bin);
            std::env::remove_var("DISPLAY");
            std::env::remove_var("WAYLAND_DISPLAY");
        }
        root
    })
}

/// Run alone, with no settings, no state and nothing launched yet.
pub fn lock() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    root();
    // Only ever the made-up home's settings.
    assert!(crate::config::dir().starts_with(root()), "settings outside the test home");
    let _ = std::fs::remove_dir_all(crate::config::dir());
    let _ = std::fs::remove_file(log());
    let _ = std::fs::remove_file(root().join("default-browser"));
    let _ = std::fs::remove_dir_all(root().join("www"));
    let _ = std::fs::remove_dir_all(crate::dirs::data_dir().unwrap().join("applications"));
    g
}

/// Serve `body` at `url` to the fake curl (https://host/path).
pub fn serve(url: &str, body: &[u8]) {
    let path = root().join("www").join(url.strip_prefix("https://").unwrap());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

/// Waypoint started itself with `args` (written down, not run).
pub fn spawned(args: &[&str]) {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(log()).unwrap();
    writeln!(f, "waypoint {}", args.join(" ")).unwrap();
}

fn log() -> PathBuf {
    root().join("launched.log")
}

/// The browsers started so far ("google-chrome --profile-directory=... url"),
/// waiting up to two seconds for `n` of them.
pub fn launched(n: usize) -> Vec<String> {
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let lines: Vec<String> = std::fs::read_to_string(log()).unwrap_or_default().lines().map(str::to_string).collect();
        if lines.len() >= n || Instant::now() >= until {
            return lines;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
