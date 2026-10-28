//! OS specific bits: who opened the link, modifier keys, default-browser registration.

#[allow(unused_imports)]
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "BrowserProfiler";

/// Best-effort name of the app the link came from (e.g. "Kiro", "Slack").
#[cfg(windows)]
pub fn source_app() -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    // The window that had focus when the link was clicked is the most
    // reliable signal: apps often open links via a broker process.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let stem = Path::new(&path).file_stem()?.to_string_lossy().to_string();
        Some(stem)
    }
}

#[cfg(target_os = "macos")]
pub fn source_app() -> Option<String> {
    // Frontmost visible app other than us.
    let out = std::process::Command::new("/usr/bin/lsappinfo")
        .arg("visibleProcessList")
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.split('"')
        .skip(1)
        .step_by(2)
        .map(|s| s.replace("\\x20", " ").replace('_', " "))
        .find(|name| !name.is_empty() && name != APP_NAME)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn source_app() -> Option<String> {
    // Walk up the process tree past shells and URL openers.
    const SKIP: &[&str] = &[
        "sh", "bash", "dash", "zsh", "fish", "env", "xdg-open", "gio", "gio-launch-desktop", "kde-open",
        "kde-open5", "kioclient", "kioclient5", "exo-open", "gvfs-open", "gnome-open", "sensible-browser",
        "x-www-browser", "flatpak-spawn", "browserprofiler",
    ];
    let mut pid = std::process::id();
    for _ in 0..12 {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // Fields after the ")" of the command name: state ppid ...
        let ppid: u32 = stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()?;
        if ppid <= 1 {
            return None;
        }
        pid = ppid;
        let name = std::fs::read_link(format!("/proc/{pid}/exe"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .or_else(|| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok())?;
        let name = name.trim().trim_end_matches(" (deleted)").to_string();
        if name.starts_with("systemd") || name.starts_with("xdg-desktop-portal") {
            return None;
        }
        if !SKIP.contains(&name.as_str()) {
            return Some(name);
        }
    }
    None
}

/// Holding Shift while clicking a link always shows the picker.
#[cfg(windows)]
pub fn force_picker() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
    unsafe { GetAsyncKeyState(VK_SHIFT as i32) < 0 }
}

#[cfg(target_os = "macos")]
pub fn force_picker() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceFlagsState(state: i32) -> u64;
    }
    const HID_SYSTEM_STATE: i32 = 1;
    const SHIFT: u64 = 0x0002_0000;
    unsafe { CGEventSourceFlagsState(HID_SYSTEM_STATE) & SHIFT != 0 }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn force_picker() -> bool {
    false
}

/// Lets the browser we start take focus (Windows blocks it otherwise).
#[cfg(windows)]
pub fn allow_foreground() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
    }
}

pub fn open_path(p: &Path) {
    #[cfg(windows)]
    let cmd = "explorer";
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let cmd = "xdg-open";
    let _ = std::process::Command::new(cmd).arg(p).spawn();
}

/// Starts another copy of ourselves (picker or settings window).
pub fn spawn_self(args: &[&str]) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).args(args).spawn();
    }
}

/// Opens the settings file in a text editor.
pub fn open_in_editor(p: &Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("notepad").arg(p).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg("-t").arg(p).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    open_path(p);
}

/// Names of apps running right now, for the "links from app" picker.
pub fn running_apps() -> Vec<String> {
    let mut names = running_apps_raw();
    names.retain(|n| !n.is_empty() && !n.eq_ignore_ascii_case(APP_NAME) && n != "browserprofiler");
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    names
}

#[cfg(windows)]
fn running_apps_raw() -> Vec<String> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
    };
    // Apps = processes that own a visible, titled window.
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        let pids = &mut *(data as *mut Vec<u32>);
        if IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != 0 && !pids.contains(&pid) {
                pids.push(pid);
            }
        }
        1
    }
    let mut pids: Vec<u32> = Vec::new();
    unsafe { EnumWindows(Some(each), &mut pids as *mut Vec<u32> as LPARAM) };
    pids.into_iter().filter_map(process_name).collect()
}

#[cfg(windows)]
fn process_name(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        Some(Path::new(&path).file_stem()?.to_string_lossy().to_string())
    }
}

#[cfg(target_os = "macos")]
fn running_apps_raw() -> Vec<String> {
    // GUI apps live inside .app bundles; name them by the bundle.
    let Ok(out) = std::process::Command::new("/bin/ps").args(["-axo", "comm="]).output() else {
        return vec![];
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let i = l.find(".app/Contents/MacOS/")?;
            let bundle = &l[..i];
            Some(bundle.rsplit('/').next()?.to_string())
        })
        .filter(|n| !n.contains("Helper"))
        .collect()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn running_apps_raw() -> Vec<String> {
    use std::os::unix::fs::MetadataExt;
    let me = std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(0);
    let Ok(dir) = std::fs::read_dir("/proc") else { return vec![] };
    dir.flatten()
        .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        .filter(|e| e.metadata().is_ok_and(|m| m.uid() == me))
        .filter_map(|e| {
            let exe = std::fs::read_link(e.path().join("exe")).ok()?;
            let name = exe.file_name()?.to_string_lossy().trim_end_matches(" (deleted)").to_string();
            // Skip shells and plumbing nobody opens links from.
            const NOISE: &[&str] = &["sh", "bash", "dash", "zsh", "fish", "dbus-daemon", "systemd", "pipewire",
                "wireplumber", "gvfsd", "at-spi-bus-launcher", "at-spi2-registryd", "xdg-desktop-portal",
                "xdg-document-portal", "xdg-permission-store", "ssh-agent", "gpg-agent"];
            (!NOISE.contains(&name.as_str()) && !exe.starts_with("/usr/libexec")).then_some(name)
        })
        .collect()
}

/// Whether the OS is in dark mode.
pub fn is_dark() -> bool {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        winreg::RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
            .is_ok_and(|v| v == 0)
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("defaults")
            .args(["read", "-g", "AppleInterfaceStyle"])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("Dark"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "color-scheme"])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("dark"))
    }
}

/// Keeps the picker above other windows and gives it focus.
#[cfg(windows)]
pub fn bring_to_front(hwnd: *mut std::ffi::c_void) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetForegroundWindow, SetWindowPos, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE,
    };
    unsafe {
        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        SetForegroundWindow(hwnd);
    }
}

#[cfg(target_os = "macos")]
pub fn bring_to_front(nswindow: *mut std::ffi::c_void) {
    crate::mac::float_window(nswindow);
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn bring_to_front(_window: u64) {}

// ---------------------------------------------------------------- Windows

#[cfg(windows)]
const PROG_ID: &str = "BrowserProfilerURL";
#[cfg(windows)]
const HTML_PROG_ID: &str = "BrowserProfilerHTML";

#[cfg(windows)]
pub fn register() -> Result<String, String> {
    use winreg::enums::*;
    use winreg::RegKey;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_string_lossy().to_string();
    let open_cmd = format!("\"{exe}\" \"%1\"");
    let icon = format!("\"{exe}\",0");
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let e = |e: std::io::Error| e.to_string();

    for (prog, desc) in [(PROG_ID, "BrowserProfiler URL"), (HTML_PROG_ID, "BrowserProfiler HTML document")] {
        let (k, _) = hkcu.create_subkey(format!(r"Software\Classes\{prog}")).map_err(e)?;
        k.set_value("", &desc).map_err(e)?;
        if prog == PROG_ID {
            k.set_value("URL Protocol", &"").map_err(e)?;
        }
        let (i, _) = k.create_subkey("DefaultIcon").map_err(e)?;
        i.set_value("", &icon).map_err(e)?;
        let (c, _) = k.create_subkey(r"shell\open\command").map_err(e)?;
        c.set_value("", &open_cmd).map_err(e)?;
    }

    let base = format!(r"Software\Clients\StartMenuInternet\{APP_NAME}");
    let (k, _) = hkcu.create_subkey(&base).map_err(e)?;
    k.set_value("", &APP_NAME).map_err(e)?;
    let (i, _) = k.create_subkey("DefaultIcon").map_err(e)?;
    i.set_value("", &icon).map_err(e)?;
    let (c, _) = k.create_subkey(r"shell\open\command").map_err(e)?;
    c.set_value("", &format!("\"{exe}\"")).map_err(e)?;
    let (cap, _) = k.create_subkey("Capabilities").map_err(e)?;
    cap.set_value("ApplicationName", &APP_NAME).map_err(e)?;
    cap.set_value("ApplicationDescription", &"Opens every link in the right browser and profile").map_err(e)?;
    cap.set_value("ApplicationIcon", &icon).map_err(e)?;
    let (urls, _) = cap.create_subkey("URLAssociations").map_err(e)?;
    for s in ["http", "https"] {
        urls.set_value(s, &PROG_ID).map_err(e)?;
    }
    let (files, _) = cap.create_subkey("FileAssociations").map_err(e)?;
    for ext in [".htm", ".html", ".xhtml"] {
        files.set_value(ext, &HTML_PROG_ID).map_err(e)?;
    }
    let (reg, _) = hkcu.create_subkey(r"Software\RegisteredApplications").map_err(e)?;
    reg.set_value(APP_NAME, &format!(r"{base}\Capabilities")).map_err(e)?;

    notify_assoc_changed();
    // Windows only lets the user pick the default browser, so open the page for it.
    open_uri(&format!("ms-settings:defaultapps?registeredAppUser={APP_NAME}"));
    Ok("Registered. In the Settings page that opened, click \u{201c}Set default\u{201d} for BrowserProfiler.".into())
}

#[cfg(windows)]
pub fn unregister() -> Result<String, String> {
    use winreg::enums::*;
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(format!(r"Software\Clients\StartMenuInternet\{APP_NAME}"));
    let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{PROG_ID}"));
    let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{HTML_PROG_ID}"));
    if let Ok(k) = hkcu.open_subkey_with_flags(r"Software\RegisteredApplications", KEY_WRITE) {
        let _ = k.delete_value(APP_NAME);
    }
    notify_assoc_changed();
    open_uri("ms-settings:defaultapps");
    Ok("Removed. Pick another default browser in the Settings page that opened.".into())
}

#[cfg(windows)]
pub fn is_default() -> bool {
    use winreg::enums::*;
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    ["UserChoiceLatest", "UserChoice"].iter().any(|leaf| {
        hkcu.open_subkey(format!(r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\{leaf}"))
            .and_then(|k| k.get_value::<String, _>("ProgId"))
            .is_ok_and(|v| v == PROG_ID)
    })
}

#[cfg(windows)]
fn notify_assoc_changed() {
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
}

#[cfg(windows)]
fn open_uri(uri: &str) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", "", uri])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

// ---------------------------------------------------------------- macOS

#[cfg(target_os = "macos")]
mod ls {
    use core_foundation::base::TCFType;
    use core_foundation::string::{CFString, CFStringRef};

    #[link(name = "CoreServices", kind = "framework")]
    extern "C" {
        fn LSSetDefaultHandlerForURLScheme(scheme: CFStringRef, bundle: CFStringRef) -> i32;
        fn LSCopyDefaultHandlerForURLScheme(scheme: CFStringRef) -> CFStringRef;
    }

    pub fn set(scheme: &str, bundle: &str) -> i32 {
        let s = CFString::new(scheme);
        let b = CFString::new(bundle);
        unsafe { LSSetDefaultHandlerForURLScheme(s.as_concrete_TypeRef(), b.as_concrete_TypeRef()) }
    }

    pub fn get(scheme: &str) -> Option<String> {
        let s = CFString::new(scheme);
        let r = unsafe { LSCopyDefaultHandlerForURLScheme(s.as_concrete_TypeRef()) };
        if r.is_null() {
            None
        } else {
            Some(unsafe { CFString::wrap_under_create_rule(r) }.to_string())
        }
    }
}

#[cfg(target_os = "macos")]
const BUNDLE_ID: &str = "dev.browserprofiler.app";

#[cfg(target_os = "macos")]
pub fn register() -> Result<String, String> {
    for s in ["http", "https"] {
        let rc = ls::set(s, BUNDLE_ID);
        if rc != 0 {
            return Err(format!("macOS refused ({rc}). Move BrowserProfiler.app to Applications and try again."));
        }
    }
    Ok("Confirm \u{201c}Use BrowserProfiler\u{201d} in the dialog macOS shows.".into())
}

#[cfg(target_os = "macos")]
pub fn unregister() -> Result<String, String> {
    let _ = ls::set("http", "com.apple.safari");
    let _ = ls::set("https", "com.apple.safari");
    Ok("Safari is the default browser again (confirm in the macOS dialog).".into())
}

#[cfg(target_os = "macos")]
pub fn is_default() -> bool {
    ls::get("https").is_some_and(|b| b.eq_ignore_ascii_case(BUNDLE_ID))
}

// ---------------------------------------------------------------- Linux

#[cfg(all(unix, not(target_os = "macos")))]
const DESKTOP_ID: &str = "browserprofiler.desktop";

#[cfg(all(unix, not(target_os = "macos")))]
fn desktop_path() -> PathBuf {
    dirs::data_dir().unwrap_or_default().join("applications").join(DESKTOP_ID)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(cmd).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn register() -> Result<String, String> {
    // Inside an AppImage the real path is $APPIMAGE, not the mounted binary.
    let exe = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
        .ok_or("Cannot find my own executable")?;
    let exe = exe.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName={APP_NAME}\nGenericName=Web Browser\n\
         Comment=Open every link in the right browser and profile\nExec=\"{exe}\" %u\nIcon=web-browser\n\
         Terminal=false\nStartupNotify=false\nCategories=Network;WebBrowser;\n\
         MimeType=x-scheme-handler/http;x-scheme-handler/https;text/html;application/xhtml+xml;\n"
    );
    let path = desktop_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, entry).map_err(|e| e.to_string())?;
    let apps = path.parent().unwrap().to_string_lossy().to_string();
    let _ = run("update-desktop-database", &[&apps]);

    let mut st = crate::config::load_state();
    if let Some(prev) = run("xdg-settings", &["get", "default-web-browser"]).filter(|p| p != DESKTOP_ID && !p.is_empty()) {
        st.previous_default = Some(prev);
        let _ = crate::config::save_state(&st);
    }
    let ok = run("xdg-settings", &["set", "default-web-browser", DESKTOP_ID]).is_some();
    for mime in ["x-scheme-handler/http", "x-scheme-handler/https", "text/html"] {
        let _ = run("xdg-mime", &["default", DESKTOP_ID, mime]);
    }
    if ok || is_default() {
        Ok("BrowserProfiler is now the default browser.".into())
    } else {
        Err("Could not set the default (is xdg-utils installed?). Pick BrowserProfiler in your desktop's Default Applications.".into())
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn unregister() -> Result<String, String> {
    let st = crate::config::load_state();
    let msg = match st.previous_default.as_deref() {
        Some(prev) => {
            let _ = run("xdg-settings", &["set", "default-web-browser", prev]);
            for mime in ["x-scheme-handler/http", "x-scheme-handler/https", "text/html"] {
                let _ = run("xdg-mime", &["default", prev, mime]);
            }
            format!("Restored {prev} as the default browser.")
        }
        None => "Removed. Pick another default browser in your desktop settings.".into(),
    };
    let _ = std::fs::remove_file(desktop_path());
    Ok(msg)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn is_default() -> bool {
    run("xdg-settings", &["get", "default-web-browser"]).as_deref() == Some(DESKTOP_ID)
        || run("xdg-mime", &["query", "default", "x-scheme-handler/https"]).as_deref() == Some(DESKTOP_ID)
}
