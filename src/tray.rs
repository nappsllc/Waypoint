//! "Keep in tray" (off by default). Waypoint normally lives only while a
//! window is open: the OS starts it for each link and it leaves again.
//! With this on, `waypoint --tray` starts at login and keeps an icon in the
//! notification area (Windows), the menu bar (macOS) or the panel (Linux,
//! StatusNotifierItem) with "Open link from clipboard", Settings and Quit.
//! The icon process draws no windows: each item starts a copy of the app,
//! so it stays at a couple of MB. On macOS it is also the link agent, so
//! links skip the start-up. It leaves when the setting is turned off.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How often the icon process looks at the setting.
pub const POLL: Duration = Duration::from_secs(2);

static QUIT: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuItem {
    /// Enabled while the clipboard holds a link.
    OpenClipboard(bool),
    Settings,
    /// A newer version was found: opens Settings, which installs it.
    Update,
    Separator,
    Quit,
}

impl MenuItem {
    pub fn label(self) -> &'static str {
        match self {
            MenuItem::OpenClipboard(_) => tr!("tray.open_clipboard"),
            MenuItem::Settings => tr!("tray.settings"),
            MenuItem::Update => tr!("tray.update"),
            MenuItem::Separator => "",
            MenuItem::Quit => tr!("tray.quit"),
        }
    }

    pub fn id(self) -> i32 {
        match self {
            MenuItem::OpenClipboard(_) => 1,
            MenuItem::Settings => 2,
            MenuItem::Separator => 3,
            MenuItem::Quit => 4,
            MenuItem::Update => 5,
        }
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn checked(self) -> Option<bool> {
        None
    }

    pub fn grayed(self) -> bool {
        self == MenuItem::OpenClipboard(false)
    }
}

/// The menu as it is now.
pub fn current_menu() -> Vec<MenuItem> {
    let mut m = vec![MenuItem::OpenClipboard(clipboard_link().is_some()), MenuItem::Settings];
    if crate::update::known_newer().is_some() {
        m.push(MenuItem::Update);
    }
    m.extend([MenuItem::Separator, MenuItem::Quit]);
    m
}

/// The items with their menu ids.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn with_ids(menu: &[MenuItem]) -> Vec<(i32, MenuItem)> {
    menu.iter().map(|m| (m.id(), *m)).collect()
}

/// Each item with its submenu's items (Waypoint has none).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn nest(menu: &[MenuItem]) -> Vec<(usize, Vec<usize>)> {
    (0..menu.len()).map(|i| (i, Vec::new())).collect()
}

pub fn tip_text() -> String {
    "Waypoint".into()
}

/// Rustshot's tray shows a recording; Waypoint never records.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn is_recording() -> bool {
    false
}

/// The app icon at `size` px, straight-alpha RGBA.
pub fn tray_icon_rgba(size: u32, _recording: bool) -> Vec<u8> {
    static SRC: OnceLock<Option<crate::appicon::Img>> = OnceLock::new();
    let src = SRC.get_or_init(|| {
        let img = crate::pngfile::decode(include_bytes!("../assets/icon-48.png")).ok()?;
        Some(crate::appicon::Img { w: img.w, h: img.h, rgba: img.rgba })
    });
    match src {
        Some(img) => crate::appicon::resample(img, size).rgba,
        None => vec![0; (size * size * 4) as usize],
    }
}

/// The clipboard's text when it is a web link (a bare `example.com/x`
/// counts, as https).
pub fn clipboard_link() -> Option<String> {
    let text = crate::clip::text()?;
    let t = text.trim();
    if t.is_empty() || t.len() > 8192 || t.contains(char::is_whitespace) {
        return None;
    }
    let web = |u: String| (u.starts_with("http://") || u.starts_with("https://")).then_some(u);
    if let Some(u) = crate::router::normalize_input(t).and_then(web) {
        return Some(u);
    }
    let host = t.split('/').next().unwrap_or("");
    if !t.contains("://") && host.contains('.') && !host.starts_with('.') && !host.ends_with('.') {
        return crate::router::normalize_input(&format!("https://{t}")).and_then(web);
    }
    None
}

/// The icon itself was clicked.
pub fn click() {
    crate::platform::spawn_self(&["--settings"]);
}

/// A menu item was chosen.
pub fn activate(item: MenuItem) {
    match item {
        MenuItem::OpenClipboard(_) => {
            if let Some(url) = clipboard_link() {
                crate::platform::spawn_self(&["--pick", &url]);
            }
        }
        MenuItem::Settings | MenuItem::Update => click(),
        MenuItem::Separator => {}
        MenuItem::Quit => QUIT.store(true, Ordering::SeqCst),
    }
}

/// Quit was chosen in the menu.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn quitting() -> bool {
    QUIT.load(Ordering::SeqCst)
}

/// The icon should stay: not quit from its menu, and the setting is on.
/// (Looked at every few seconds, so the daily update check and a new
/// language for the menu ride on it.)
pub fn wanted() -> bool {
    let cfg = crate::config::load();
    let on = !QUIT.load(Ordering::SeqCst) && cfg.keep_in_tray && !replaced();
    if on {
        crate::i18n::set_language(&cfg.language);
        crate::i18n::fetch_wanted(false);
        crate::update::check_if_due();
    }
    on
}

/// This program's file and its time when the icon started.
static STARTED_AS: OnceLock<Option<(std::path::PathBuf, std::time::SystemTime)>> = OnceLock::new();

fn exe_stamp() -> Option<(std::path::PathBuf, std::time::SystemTime)> {
    let exe = std::env::current_exe().ok()?;
    let t = std::fs::metadata(&exe).and_then(|m| m.modified()).ok()?;
    Some((exe, t))
}

/// An update put a new program in place: the icon starts it and leaves.
fn replaced() -> bool {
    let Some(Some((exe, t))) = STARTED_AS.get() else {
        return false;
    };
    std::fs::metadata(exe).and_then(|m| m.modified()).is_ok_and(|now| now != *t)
}

/// Start the updated program's icon (its lock waits for this one's).
pub fn hand_over() {
    if let Some(Some((exe, _))) = STARTED_AS.get()
        && replaced()
        && !QUIT.load(Ordering::SeqCst)
    {
        let _ = std::process::Command::new(exe).arg("--tray").spawn();
    }
}

/// Held while the icon runs: a second `--tray` leaves (after waiting a
/// moment for one that is handing over).
fn single_instance() -> Option<std::fs::File> {
    let dir = crate::config::dir();
    let _ = std::fs::create_dir_all(&dir);
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("tray.lock")).ok()?;
    for _ in 0..15 {
        if f.try_lock().is_ok() {
            return Some(f);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    None
}

/// `waypoint --tray`.
pub fn run() {
    if !wanted() {
        return;
    }
    let Some(lock) = single_instance() else {
        return;
    };
    STARTED_AS.get_or_init(exe_stamp);
    #[cfg(windows)]
    crate::tray_win::run();
    #[cfg(target_os = "macos")]
    crate::mac::run_tray();
    #[cfg(target_os = "linux")]
    crate::tray_linux::run();
    drop(lock);
    hand_over();
}

/// The Settings switch: start or stop at login, and start the icon now
/// (it leaves by itself once the setting is off).
pub fn apply(on: bool) -> Result<(), String> {
    let r = autostart::set(on);
    if on {
        crate::platform::spawn_self(&["--tray"]);
    }
    r
}

pub mod autostart {
    use std::path::{Path, PathBuf};

    /// What the login item starts.
    fn exe() -> Result<PathBuf, String> {
        std::env::current_exe().map_err(|e| tr!("tray.err.own_path", error = e))
    }

    #[cfg(windows)]
    pub fn set(on: bool) -> Result<(), String> {
        use crate::win32::reg::{HKEY_CURRENT_USER, RegKey};
        const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
        // The Store build starts its icon from the package's startup task
        // (its Run key would stay inside the package); that icon leaves at
        // once while the setting is off.
        if crate::win32::package_aumid().is_some() {
            return Ok(());
        }
        let e = |e: std::io::Error| tr!("tray.err.login_item", error = e);
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN).map_err(e)?;
        if on {
            k.set_value("Waypoint", &format!("\"{}\" --tray", exe()?.display())).map_err(e)
        } else {
            match k.delete_value("Waypoint") {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(e(err)),
                _ => Ok(()),
            }
        }
    }

    #[cfg(not(windows))]
    pub fn set(on: bool) -> Result<(), String> {
        let path = file().ok_or(tr!("tray.err.no_home"))?;
        if !on {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(tr!("tray.err.remove", path = path.display(), error = e)),
                _ => Ok(()),
            };
        }
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(&path, contents(&exe()?)).map_err(|e| tr!("tray.err.write", path = path.display(), error = e))
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn file() -> Option<PathBuf> {
        Some(crate::dirs::home_dir()?.join("Library/LaunchAgents/com.powernapps.waypoint.tray.plist"))
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    pub(crate) fn file() -> Option<PathBuf> {
        Some(crate::dirs::config_dir()?.join("autostart/waypoint-tray.desktop"))
    }

    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }

    /// The LaunchAgent: `<exe> --tray` at login.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn launch_agent(exe: &Path) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n<dict>\n\
\t<key>Label</key>\n\t<string>com.powernapps.waypoint.tray</string>\n\
\t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>{}</string>\n\t\t<string>--tray</string>\n\t</array>\n\
\t<key>RunAtLoad</key>\n\t<true/>\n\
</dict>\n</plist>\n",
            xml_escape(&exe.display().to_string())
        )
    }

    /// The XDG autostart entry, `Exec` quoted per the Desktop Entry spec.
    #[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
    pub fn desktop_entry(exe: &Path) -> String {
        // `%` starts a field code in Exec, so it is always doubled.
        let p = exe.display().to_string().replace('%', "%%");
        let exec = if p.chars().any(|c| c.is_whitespace() || "\"'\\><~|&;$*?#()`".contains(c)) {
            // A quoted argument escapes `"`, `` ` ``, `$`, `\`; the value is a
            // string too, so each backslash doubles again.
            let mut q = String::from("\"");
            for c in p.chars() {
                match c {
                    '\\' => q.push_str("\\\\\\\\"),
                    '"' | '`' | '$' => {
                        q.push_str("\\\\");
                        q.push(c);
                    }
                    _ => q.push(c),
                }
            }
            q.push('"');
            q
        } else {
            p
        };
        format!(
            "[Desktop Entry]\nType=Application\nName=Waypoint\nComment=Keeps Waypoint in the tray\n\
Exec={exec} --tray\nIcon=waypoint\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n"
        )
    }

    #[cfg(not(windows))]
    fn contents(exe: &Path) -> String {
        if cfg!(target_os = "macos") { launch_agent(exe) } else { desktop_entry(exe) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn menu_ids_and_gray() {
        let m = [MenuItem::OpenClipboard(false), MenuItem::Settings, MenuItem::Separator, MenuItem::Quit];
        assert_eq!(with_ids(&m).iter().map(|(i, _)| *i).collect::<Vec<_>>(), [1, 2, 3, 4]);
        assert!(m[0].grayed());
        assert!(!MenuItem::OpenClipboard(true).grayed());
        assert_eq!(nest(&m).len(), 4);
    }

    #[test]
    fn icon_sizes() {
        for n in [16, 22, 32, 48, 64] {
            let px = tray_icon_rgba(n, false);
            assert_eq!(px.len(), (n * n * 4) as usize);
            assert!(px.as_chunks::<4>().0.iter().any(|p| p[3] > 200), "{n}px icon is empty");
        }
    }

    #[test]
    fn login_items() {
        let d = autostart::desktop_entry(Path::new("/opt/my apps/waypoint"));
        assert!(d.contains("Exec=\"/opt/my apps/waypoint\" --tray\n"), "{d}");
        assert!(autostart::desktop_entry(Path::new("/usr/bin/waypoint")).contains("Exec=/usr/bin/waypoint --tray\n"));
        let p = autostart::launch_agent(Path::new("/Applications/A&B.app/Contents/MacOS/waypoint"));
        assert!(p.contains("<string>/Applications/A&amp;B.app/Contents/MacOS/waypoint</string>"));
        assert!(p.contains("<string>--tray</string>"));
    }
}
