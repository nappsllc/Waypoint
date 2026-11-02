//! OS specific bits: who opened the link, modifier keys, default-browser registration.

#[allow(unused_imports)]
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "Waypoint";

/// The program file of the app found by `source_app` (Windows, Linux),
/// for its icon in the picker.
static SOURCE_PATH: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn source_path() -> Option<PathBuf> {
    SOURCE_PATH.lock().ok()?.clone()
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn set_source_path(p: PathBuf) {
    if let Ok(mut g) = SOURCE_PATH.lock() {
        *g = Some(p);
    }
}

/// Best-effort name of the app the link came from (e.g. "Kiro", "Slack").
#[cfg(windows)]
pub fn source_app() -> Option<String> {
    // An app that opens a link starts us itself (ShellExecute): our
    // parent, past shells, is the most exact signal, whichever window is
    // in front. When the shell or a system broker started us, the window
    // that had the focus is the best guess.
    match win_parent_app() {
        Some(path) => Some(win_app_from(path)),
        None => win_foreground_app().map(win_app_from),
    }
}

/// The app's name from its program file, which also gives the picker
/// its icon.
#[cfg(windows)]
fn win_app_from(path: PathBuf) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    set_source_path(path);
    stem
}

/// Programs between an app and us that did not decide anything.
#[cfg(windows)]
const WIN_PASS: &[&str] = &["cmd", "powershell", "pwsh", "conhost", "rundll32", "waypoint"];
/// The shell and system brokers: whoever asked them is unknown here.
#[cfg(windows)]
const WIN_SHELL: &[&str] = &[
    "explorer", "svchost", "sihost", "runtimebroker", "dllhost", "openwith", "applicationframehost",
    "browser_broker", "launchwinapp", "services", "wininit", "winlogon", "taskhostw", "userinit",
];

#[cfg(windows)]
fn win_parent_app() -> Option<PathBuf> {
    let parents = win_parents();
    let mut pid = std::process::id();
    for _ in 0..8 {
        pid = *parents.get(&pid)?;
        if pid == 0 {
            return None;
        }
        let path = win_image(pid)?;
        let name = path.file_stem()?.to_string_lossy().to_lowercase();
        if WIN_SHELL.contains(&name.as_str()) {
            return None;
        }
        if !WIN_PASS.contains(&name.as_str()) {
            return Some(path);
        }
    }
    None
}

/// Every process's parent id.
#[cfg(windows)]
fn win_parents() -> std::collections::HashMap<u32, u32> {
    use crate::win32::*;
    let mut out = std::collections::HashMap::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            out.insert(e.th32ProcessID, e.th32ParentProcessID);
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    out
}

/// A process's program file.
#[cfg(windows)]
fn win_image(pid: u32) -> Option<PathBuf> {
    use crate::win32::{CloseHandle, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

/// The program of the window that has the focus.
#[cfg(windows)]
fn win_foreground_app() -> Option<PathBuf> {
    use crate::win32::{GetForegroundWindow, GetWindowThreadProcessId};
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
        win_image(pid)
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
        "x-www-browser", "flatpak-spawn", "waypoint",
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
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok();
        let name = exe
            .as_ref()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .or_else(|| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok())?;
        let name = name.trim().trim_end_matches(" (deleted)").to_string();
        if name.starts_with("systemd") || name.starts_with("xdg-desktop-portal") {
            return None;
        }
        if !SKIP.contains(&name.as_str()) {
            if let Some(exe) = exe {
                set_source_path(exe);
            }
            return Some(name);
        }
    }
    None
}

/// Holding Shift while clicking a link always shows the picker.
#[cfg(windows)]
pub fn force_picker() -> bool {
    use crate::win32::{GetAsyncKeyState, VK_SHIFT};
    unsafe { GetAsyncKeyState(VK_SHIFT as i32) < 0 }
}

#[cfg(target_os = "macos")]
pub fn force_picker() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceFlagsState(state: u32) -> u64;
    }
    const HID_SYSTEM_STATE: u32 = 1;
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
    use crate::win32::{ASFW_ANY, AllowSetForegroundWindow};
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_path(p: &Path) {
    let _ = std::process::Command::new("xdg-open").arg(p).spawn();
}

/// Starts another copy of ourselves (picker or settings window).
pub fn spawn_self(args: &[&str]) {
    if cfg!(test) {
        #[cfg(test)]
        crate::testenv::spawned(args);
        return;
    }
    // While we are in front, so that its window may come to the front.
    #[cfg(windows)]
    allow_foreground();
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
pub fn running_apps() -> Vec<RunningApp> {
    let mut apps = running_apps_raw();
    apps.retain(|a| !a.name.is_empty() && !a.name.eq_ignore_ascii_case(APP_NAME) && a.name != "waypoint");
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    apps
}

/// The program of the app an "App is" rule names: a running copy's, else
/// where it is installed (App Paths on Windows, the Applications folders
/// on macOS). None for a pattern, or when it can't be found.
pub fn program_of(name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains(['*', '?']) {
        return None;
    }
    if let Some(a) = running_apps().into_iter().find(|a| a.name.eq_ignore_ascii_case(name)) {
        return Some(a.path);
    }
    #[cfg(windows)]
    {
        crate::browsers::app_path(&format!("{name}.exe"))
    }
    #[cfg(target_os = "macos")]
    {
        let home = crate::dirs::home_dir().unwrap_or_default();
        let dirs = [PathBuf::from("/Applications"), "/System/Applications".into(), home.join("Applications")];
        dirs.iter().map(|d| d.join(format!("{name}.app"))).find(|p| p.exists())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        None
    }
}

/// A running app: its name (as `source_app` names apps) and its program
/// (the exe, or the .app bundle on macOS), for its icon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunningApp {
    pub name: String,
    pub path: PathBuf,
}

impl From<&str> for RunningApp {
    fn from(name: &str) -> RunningApp {
        RunningApp { name: name.into(), path: PathBuf::new() }
    }
}

#[cfg(windows)]
fn running_apps_raw() -> Vec<RunningApp> {
    use crate::win32::{BOOL, HWND, LPARAM};
    use crate::win32::{
        EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
    };
    // Apps = processes that own a visible, titled window.
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        unsafe {
            let pids = &mut *(data as *mut Vec<u32>);
            if IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, &mut pid);
                if pid != 0 && !pids.contains(&pid) {
                    pids.push(pid);
                }
            }
        }
        1
    }
    let mut pids: Vec<u32> = Vec::new();
    unsafe { EnumWindows(Some(each), &mut pids as *mut Vec<u32> as LPARAM) };
    pids.into_iter()
        .filter_map(process_path)
        .filter_map(|path| Some(RunningApp { name: path.file_stem()?.to_string_lossy().to_string(), path }))
        .collect()
}

#[cfg(windows)]
fn process_path(pid: u32) -> Option<PathBuf> {
    use crate::win32::CloseHandle;
    use crate::win32::{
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
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

#[cfg(target_os = "macos")]
fn running_apps_raw() -> Vec<RunningApp> {
    // GUI apps live inside .app bundles; name them by the bundle.
    let Ok(out) = std::process::Command::new("/bin/ps").args(["-axo", "comm="]).output() else {
        return vec![];
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let i = l.find(".app/Contents/MacOS/")?;
            let bundle = &l[..i];
            let name = bundle.rsplit('/').next()?.to_string();
            Some(RunningApp { name, path: PathBuf::from(format!("{bundle}.app")) })
        })
        .filter(|a| !a.name.contains("Helper"))
        .collect()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn running_apps_raw() -> Vec<RunningApp> {
    use std::os::unix::fs::MetadataExt;
    let me = std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(0);
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return vec![];
    };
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
            (!NOISE.contains(&name.as_str()) && !exe.starts_with("/usr/libexec")).then_some(RunningApp { name, path: exe })
        })
        .collect()
}


/// Keeps the picker above other windows and gives it focus.
#[cfg(windows)]
pub fn bring_to_front(hwnd: *mut std::ffi::c_void) {
    use crate::win32::{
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
const PROG_ID: &str = "WaypointURL";
#[cfg(windows)]
const HTML_PROG_ID: &str = "WaypointHTML";

#[cfg(windows)]
pub fn register() -> Result<String, String> {
    // The Store build declares http, https, waypoint: and the HTML types in
    // its package manifest, so there is nothing to write: only the user's pick.
    if let Some(aumid) = crate::win32::package_aumid() {
        open_uri(&format!("ms-settings:defaultapps?registeredAUMID={aumid}"));
        return Ok(tr!("register.win.confirm").into());
    }
    write_registration()?;
    // Windows only lets the user pick the default browser, so open the page for it.
    open_uri(&format!("ms-settings:defaultapps?registeredAppUser={APP_NAME}"));
    Ok(tr!("register.win.registered").into())
}

/// Lists Waypoint among the browsers without opening Settings (the installer).
#[cfg(windows)]
pub fn register_quiet() -> Result<String, String> {
    if crate::win32::package_aumid().is_some() {
        return Ok(String::new());
    }
    write_registration()?;
    Ok(tr!("register.registered").into())
}

#[cfg(windows)]
fn write_registration() -> Result<(), String> {
    use crate::win32::reg::*;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_string_lossy().to_string();
    let open_cmd = format!("\"{exe}\" \"%1\"");
    let icon = format!("\"{exe}\",0");
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let e = |e: std::io::Error| e.to_string();

    for (prog, desc) in [(PROG_ID, "Waypoint URL"), (HTML_PROG_ID, "Waypoint HTML document")] {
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

    // waypoint:<url>, for the bookmarklet and extensions.
    let (k, _) = hkcu.create_subkey(format!(r"Software\Classes\{}", crate::router::OWN_SCHEME)).map_err(e)?;
    k.set_value("", &"URL:Waypoint").map_err(e)?;
    k.set_value("URL Protocol", &"").map_err(e)?;
    let (i, _) = k.create_subkey("DefaultIcon").map_err(e)?;
    i.set_value("", &icon).map_err(e)?;
    let (c, _) = k.create_subkey(r"shell\open\command").map_err(e)?;
    c.set_value("", &open_cmd).map_err(e)?;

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
    Ok(())
}

#[cfg(windows)]
pub fn unregister() -> Result<String, String> {
    use crate::win32::reg::*;
    if crate::win32::package_aumid().is_some() {
        open_uri("ms-settings:defaultapps");
        return Ok(tr!("register.win.pick_other").into());
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(format!(r"Software\Clients\StartMenuInternet\{APP_NAME}"));
    let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{PROG_ID}"));
    let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{HTML_PROG_ID}"));
    let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{}", crate::router::OWN_SCHEME));
    if let Ok(k) = hkcu.open_subkey_with_flags(r"Software\RegisteredApplications", KEY_WRITE) {
        let _ = k.delete_value(APP_NAME);
    }
    notify_assoc_changed();
    open_uri("ms-settings:defaultapps");
    Ok(tr!("register.win.removed").into())
}

#[cfg(windows)]
pub fn is_default() -> bool {
    use crate::win32::reg::*;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let base = r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https";
    let read = |key: &str, value: &str| hkcu.open_subkey(format!(r"{base}\{key}")).and_then(|k| k.get_value::<String, _>(value)).ok();
    let Some(prog) = default_prog(read) else { return false };
    match crate::win32::package_aumid() {
        // A packaged handler's ProgId is AppX<hash>; its Application key
        // names the app it belongs to.
        Some(id) => RegKey::predef(HKEY_CLASSES_ROOT)
            .open_subkey(format!(r"{prog}\Application"))
            .and_then(|k| k.get_value::<String, _>("AppUserModelID"))
            .is_ok_and(|v| v.eq_ignore_ascii_case(&id)),
        None => prog == PROG_ID,
    }
}

/// The ProgId Windows opens https links with, from the keys under
/// `UrlAssociations\https` (`read(key, value)`): newer Windows 11 keeps it
/// in `UserChoiceLatest\ProgId` and leaves the older `UserChoice` (often
/// still Edge) behind, which no longer counts once that is there.
#[cfg_attr(not(windows), allow(dead_code))]
fn default_prog(read: impl Fn(&str, &str) -> Option<String>) -> Option<String> {
    [(r"UserChoiceLatest\ProgId", "ProgId"), ("UserChoiceLatest", "ProgId"), ("UserChoice", "ProgId")]
        .iter()
        .find_map(|(key, value)| read(key, value).filter(|p| !p.is_empty()))
}


#[cfg(windows)]
fn notify_assoc_changed() {
    use crate::win32::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
}

#[cfg(windows)]
fn open_uri(uri: &str) {
    use crate::win32::{SW_SHOWNORMAL, ShellExecuteW};
    let w = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (open, uri) = (w("open"), w(uri));
    let null = std::ptr::null();
    unsafe { ShellExecuteW(std::ptr::null_mut(), open.as_ptr(), uri.as_ptr(), null, null, SW_SHOWNORMAL) };
}

// ---------------------------------------------------------------- macOS

#[cfg(target_os = "macos")]
mod ls {
    use crate::wind::{msg0, ns_string, objc_sel};
    use core::ffi::{CStr, c_char, c_void};

    // NSString and CFString are toll-free bridged.
    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn LSSetDefaultHandlerForURLScheme(scheme: *mut c_void, bundle: *mut c_void) -> i32;
        fn LSCopyDefaultHandlerForURLScheme(scheme: *mut c_void) -> *mut c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    pub fn set(scheme: &str, bundle: &str) -> i32 {
        unsafe { LSSetDefaultHandlerForURLScheme(ns_string(scheme), ns_string(bundle)) }
    }

    pub fn get(scheme: &str) -> Option<String> {
        unsafe {
            let r = LSCopyDefaultHandlerForURLScheme(ns_string(scheme));
            if r.is_null() {
                return None;
            }
            let p: *const c_char = msg0(r, objc_sel(c"UTF8String"));
            let out = (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned());
            CFRelease(r);
            out
        }
    }
}

#[cfg(target_os = "macos")]
const BUNDLE_ID: &str = "com.powernapps.waypoint";

#[cfg(target_os = "macos")]
pub fn register() -> Result<String, String> {
    for s in ["http", "https"] {
        let rc = ls::set(s, BUNDLE_ID);
        if rc != 0 {
            return Err(format!("macOS refused ({rc}). Move Waypoint.app to Applications and try again."));
        }
    }
    let _ = ls::set(crate::router::OWN_SCHEME, BUNDLE_ID);
    Ok(tr!("register.mac.confirm").into())
}

#[cfg(target_os = "macos")]
pub fn unregister() -> Result<String, String> {
    let _ = ls::set("http", "com.apple.safari");
    let _ = ls::set("https", "com.apple.safari");
    Ok(tr!("register.mac.safari").into())
}

#[cfg(target_os = "macos")]
pub fn is_default() -> bool {
    ls::get("https").is_some_and(|b| b.eq_ignore_ascii_case(BUNDLE_ID))
}

// ---------------------------------------------------------------- Linux

#[cfg(all(unix, not(target_os = "macos")))]
const DESKTOP_ID: &str = "waypoint.desktop";

#[cfg(all(unix, not(target_os = "macos")))]
fn desktop_path() -> PathBuf {
    crate::dirs::data_dir().unwrap_or_default().join("applications").join(DESKTOP_ID)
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
    let exe = std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| std::env::current_exe().ok()).ok_or(tr!("register.no_exe"))?;
    let exe = exe.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName={APP_NAME}\nGenericName=Web Browser\n\
         Comment=Open every link in the right browser and profile\nExec=\"{exe}\" %u\nIcon=web-browser\n\
         Terminal=false\nStartupNotify=false\nCategories=Network;WebBrowser;\n\
         MimeType=x-scheme-handler/http;x-scheme-handler/https;x-scheme-handler/waypoint;text/html;application/xhtml+xml;\n"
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
    let _ = run("xdg-mime", &["default", DESKTOP_ID, "x-scheme-handler/waypoint"]);
    for mime in ["x-scheme-handler/http", "x-scheme-handler/https", "text/html"] {
        let _ = run("xdg-mime", &["default", DESKTOP_ID, mime]);
    }
    if ok || is_default() { Ok(tr!("register.linux.done").into()) } else { Err(tr!("register.linux.failed").into()) }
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
            tr!("register.linux.restored", name = prev)
        }
        None => tr!("register.linux.removed").into(),
    };
    let _ = std::fs::remove_file(desktop_path());
    Ok(msg)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn is_default() -> bool {
    run("xdg-settings", &["get", "default-web-browser"]).as_deref() == Some(DESKTOP_ID)
        || run("xdg-mime", &["query", "default", "x-scheme-handler/https"]).as_deref() == Some(DESKTOP_ID)
}

#[cfg(test)]
mod default_tests {
    use super::default_prog;

    fn reg<'a>(keys: &'a [(&'a str, &'a str)]) -> impl Fn(&str, &str) -> Option<String> + 'a {
        move |key, value| keys.iter().find(|(k, _)| *k == format!(r"{key}\{value}")).map(|(_, v)| v.to_string())
    }

    #[test]
    fn newer_windows_keeps_the_choice_under_user_choice_latest() {
        // Krot (Windows 11, build 26300): Waypoint chosen, the old key still Edge.
        let keys = [(r"UserChoiceLatest\ProgId\ProgId", "WaypointURL"), (r"UserChoice\ProgId", "MSEdgeHTM")];
        assert_eq!(default_prog(reg(&keys)).as_deref(), Some("WaypointURL"));
    }

    #[test]
    fn older_windows_keeps_it_in_user_choice() {
        let keys = [(r"UserChoice\ProgId", "WaypointURL")];
        assert_eq!(default_prog(reg(&keys)).as_deref(), Some("WaypointURL"));
        let keys = [(r"UserChoiceLatest\ProgId", "ChromeHTML"), (r"UserChoice\ProgId", "WaypointURL")];
        assert_eq!(default_prog(reg(&keys)).as_deref(), Some("ChromeHTML"));
        assert_eq!(default_prog(reg(&[])), None);
    }
}
