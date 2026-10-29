//! Updates from the GitHub releases of nappsllc/waypoint.
//!
//! A check asks the releases API for the latest release (at most once a
//! day in the background, when "Check for updates" is on, or by hand in
//! Settings) and remembers the newest version in the state file; Settings
//! and the tray menu offer it. Nothing installs without the user's click.
//!
//! An install downloads `SHA256SUMS` and the one asset for this kind of
//! install, checks the asset's SHA-256, and puts it in place:
//! - Windows, installed: the setup runs silently over the install
//!   (`/S`), signed setup first, the unsigned one otherwise.
//! - Windows, portable: the new exe replaces this one (a running exe can
//!   be renamed, not overwritten: it moves aside to `.old` first).
//! - macOS: the new Waypoint.app from the zip replaces this bundle.
//! - Linux, from the tarball in a folder of the user's: the new binary
//!   replaces this one. A package install (`/usr`) only opens the release
//!   page, since the package manager owns those files.
//! - The Microsoft Store build never checks: the Store updates it.
//!
//! The network goes through the OS's own `curl` (in Windows since 10 1803,
//! in macOS and in every desktop Linux), https only, and assets come only
//! from this repo's release downloads.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_API: &str = "https://api.github.com/repos/nappsllc/waypoint/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/nappsllc/waypoint/releases/latest";
pub(crate) const DOWNLOAD_PREFIX: &str = "https://github.com/nappsllc/waypoint/releases/download/";
const USER_AGENT: &str = concat!("waypoint/", env!("CARGO_PKG_VERSION"));
const SUMS: &str = "SHA256SUMS";
/// Larger than any Waypoint download will ever be.
const MAX_ASSET: u64 = 100 << 20;
/// Between background checks.
pub const DAY: u64 = 24 * 60 * 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub assets: Vec<Asset>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
}

/// How this copy of Waypoint was installed.
#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)] // each system makes some of them
pub enum Kind {
    /// Microsoft Store: the Store updates it.
    Store,
    /// The NSIS setup (`uninstall.exe` beside the exe).
    WinSetup(PathBuf),
    /// A lone exe.
    WinPortable(PathBuf),
    /// The `.app` bundle.
    MacApp(PathBuf),
    /// A binary in a folder the user can write (the tarball).
    LinuxFile(PathBuf),
    /// Owned by a package manager, or a platform without a download: the
    /// release page opens instead.
    Manual,
}

impl Kind {
    pub fn now() -> Kind {
        // (Tests never replace the test binary.)
        if cfg!(test) {
            return Kind::Manual;
        }
        let Ok(exe) = std::env::current_exe() else {
            return Kind::Manual;
        };
        #[cfg(windows)]
        {
            if crate::win32::package_aumid().is_some() {
                return Kind::Store;
            }
            if exe.parent().is_some_and(|d| d.join("uninstall.exe").is_file()) {
                return Kind::WinSetup(exe);
            }
            Kind::WinPortable(exe)
        }
        #[cfg(target_os = "macos")]
        {
            // …/Waypoint.app/Contents/MacOS/waypoint
            match exe.ancestors().nth(3) {
                Some(app) if app.extension().is_some_and(|e| e == "app") => Kind::MacApp(app.to_path_buf()),
                _ => Kind::Manual,
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
            let system = exe.starts_with("/usr") || exe.starts_with("/opt") || exe.starts_with("/snap");
            if system || !cfg!(target_arch = "x86_64") || !dir_writable(exe.parent()) {
                return Kind::Manual;
            }
            Kind::LinuxFile(exe)
        }
    }

    /// Updates are this app's business (not the Store's).
    pub fn checks(&self) -> bool {
        *self != Kind::Store
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn dir_writable(dir: Option<&Path>) -> bool {
    let Some(dir) = dir else { return false };
    let probe = dir.join(format!(".waypoint-probe-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

// --- Versions and the release ----------------------------------------------

/// `v1.2.3` / `1.2.3` → (1, 2, 3); pre-releases (`1.2.3-rc1`) are not offered.
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let mut it = s.split('.').map(|p| p.parse::<u32>().ok());
    let v = (it.next()??, it.next()??, it.next()??);
    it.next().is_none().then_some(v)
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// A download URL of this repo's releases, nothing odd after the prefix.
fn safe_asset_url(u: &str) -> bool {
    u.len() <= 512
        && u.len() > DOWNLOAD_PREFIX.len()
        && u.is_char_boundary(DOWNLOAD_PREFIX.len())
        && u[..DOWNLOAD_PREFIX.len()].eq_ignore_ascii_case(DOWNLOAD_PREFIX)
        && !u.contains("..")
        && !u.contains(['\\', '%', '?', '#'])
        && !u.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// The `releases/latest` answer.
pub fn parse_latest(json: &str) -> Option<Release> {
    let v = crate::json::parse(json)?;
    if v.get("draft").and_then(|d| d.as_bool()) == Some(true) || v.get("prerelease").and_then(|d| d.as_bool()) == Some(true) {
        return None;
    }
    let tag = v.get("tag_name")?.as_str()?;
    parse_version(tag)?;
    let assets = v
        .get("assets")
        .and_then(|a| a.as_array())
        .unwrap_or(&[])
        .iter()
        .filter_map(|a| {
            let name = a.get("name")?.as_str()?.to_string();
            let url = a.get("browser_download_url")?.as_str()?.to_string();
            (safe_asset_url(&url) && !name.contains(['/', '\\'])).then_some(Asset { name, url })
        })
        .collect();
    Some(Release { version: tag.trim_start_matches(['v', 'V']).to_string(), assets })
}

/// The asset for `kind` in `rel`.
pub fn pick<'a>(kind: &Kind, rel: &'a Release) -> Option<&'a Asset> {
    let v = &rel.version;
    let names: Vec<String> = match kind {
        Kind::WinSetup(_) => vec![format!("waypoint-{v}-setup.exe"), format!("waypoint-{v}-setup-unsigned.exe")],
        Kind::WinPortable(_) => vec![format!("waypoint-{v}-windows-x64.exe")],
        Kind::MacApp(_) => vec![format!("waypoint-{v}-macos-universal.zip")],
        Kind::LinuxFile(_) => vec![format!("waypoint-{v}-linux-x86_64.tar.gz")],
        Kind::Store | Kind::Manual => vec![],
    };
    names.iter().find_map(|n| rel.assets.iter().find(|a| &a.name == n))
}

/// `SHA256SUMS` lines: `<hex>  <name>` (`*name` for binary mode).
pub fn parse_sums(text: &str) -> Vec<(String, [u8; 32])> {
    text.lines()
        .filter_map(|l| {
            let (hex, name) = l.trim().split_once(char::is_whitespace)?;
            Some((name.trim().trim_start_matches('*').to_string(), crate::sha256::parse_hex(hex)?))
        })
        .collect()
}

// --- Network (the OS's curl) -------------------------------------------------

fn curl() -> Command {
    // (Tests: the made-up home's curl, which serves local files.)
    if cfg!(test) {
        #[cfg(test)]
        return Command::new(crate::testenv::root().join("bin/curl"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        let mut c = Command::new(root.join(r"System32\curl.exe"));
        c.creation_flags(CREATE_NO_WINDOW);
        c
    }
    #[cfg(not(windows))]
    {
        let sys = Path::new("/usr/bin/curl");
        Command::new(if sys.exists() { sys } else { Path::new("curl") })
    }
}

const HTTPS_ONLY: [&str; 7] = ["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--max-redirs", "5"];

fn run(mut c: Command) -> Result<Vec<u8>, String> {
    let out = c.stdin(Stdio::null()).output().map_err(|e| tr!("update.err.curl", error = e))?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let err = err.trim().trim_start_matches("curl: ");
    Err(if err.is_empty() { format!("curl failed ({})", out.status) } else { err.to_string() })
}

fn get(url: &str) -> Result<Vec<u8>, String> {
    let mut c = curl();
    c.args(HTTPS_ONLY).args(["--max-time", "20", "--max-filesize", "4000000", "-A", USER_AGENT]);
    c.args(["-H", "Accept: application/vnd.github+json", url]);
    run(c)
}

pub(crate) fn download(url: &str, dest: &Path) -> Result<(), String> {
    if !safe_asset_url(url) {
        return Err(tr!("update.err.address").into());
    }
    let mut c = curl();
    c.args(HTTPS_ONLY).args(["--max-time", "900", "--speed-limit", "1024", "--speed-time", "30", "-A", USER_AGENT]);
    c.args(["--max-filesize", &MAX_ASSET.to_string(), "-o"]).arg(dest).arg(url);
    c.stdout(Stdio::null());
    run(c).map(drop)
}

/// A small file from a web site (a rule's site icon): HTTPS only, at most
/// `max` bytes, within 5 s.
pub(crate) fn fetch(url: &str, max: u64) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") || url.len() > 512 || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(tr!("update.err.address").into());
    }
    let mut c = curl();
    c.args(HTTPS_ONLY).args(["--max-time", "5", "--max-filesize", &max.to_string(), "-A", USER_AGENT, url]);
    let body = run(c)?;
    if body.len() as u64 > max {
        return Err(format!("{url}: over {max} bytes"));
    }
    Ok(body)
}

/// The latest release (`Ok(None)`: none is published yet).
pub fn latest() -> Result<Option<Release>, String> {
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("WAYPOINT_UPDATE_FEED") {
        let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
        return Ok(parse_latest(&text));
    }
    match get(LATEST_API) {
        Ok(body) => Ok(parse_latest(&String::from_utf8_lossy(&body))),
        Err(e) if e.contains("404") => Ok(None),
        Err(e) => Err(tr!("update.err.check", error = e)),
    }
}

// --- Checking ----------------------------------------------------------------

static CHECKING: AtomicBool = AtomicBool::new(false);

/// A check runs now.
pub fn checking() -> bool {
    CHECKING.load(Ordering::SeqCst)
}

/// Check now (blocking); remembers the newest version in the state file.
pub fn check() -> Result<Option<Release>, String> {
    CHECKING.store(true, Ordering::SeqCst);
    let r = latest();
    CHECKING.store(false, Ordering::SeqCst);
    // A failed check counts too: the next try is a day later.
    let mut st = crate::config::load_state();
    st.update_checked = crate::config::now();
    if let Ok(rel) = &r {
        st.update_latest = rel.as_ref().map(|r| r.version.clone());
    }
    let _ = crate::config::save_state(&st);
    Ok(r?.filter(|r| is_newer(&r.version, VERSION)))
}

/// The background check: at most daily, only when it is on, never in the
/// Store build. Runs on a thread of its own.
pub fn check_if_due() {
    if !crate::config::load().auto_update || !Kind::now().checks() || checking() {
        return;
    }
    let last = crate::config::load_state().update_checked;
    if crate::config::now().saturating_sub(last) < DAY {
        return;
    }
    std::thread::spawn(|| {
        let _ = check();
    });
}

/// A newer version found by an earlier check.
pub fn known_newer() -> Option<String> {
    let v = crate::config::load_state().update_latest?;
    is_newer(&v, VERSION).then_some(v)
}

// --- Installing --------------------------------------------------------------

/// What `install` did.
pub enum Installed {
    /// In place: start the new version.
    Restart(PathBuf),
    /// The release page opened (a package install).
    PageOpened,
}

/// Download, verify and put `rel` in place for this kind of install.
pub fn install(rel: &Release) -> Result<Installed, String> {
    install_as(Kind::now(), rel)
}

fn install_as(kind: Kind, rel: &Release) -> Result<Installed, String> {
    if matches!(kind, Kind::Manual | Kind::Store) {
        open_release_page();
        return Ok(Installed::PageOpened);
    }
    let asset = pick(&kind, rel).ok_or_else(|| tr!("update.err.no_asset", version = rel.version))?;
    let sums = rel.assets.iter().find(|a| a.name == SUMS).ok_or(tr!("update.err.no_sums"))?;
    let dir = std::env::temp_dir().join(format!("waypoint-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let r = (|| {
        let sums_file = dir.join(SUMS);
        download(&sums.url, &sums_file)?;
        let text = std::fs::read_to_string(&sums_file).map_err(|e| e.to_string())?;
        let want = parse_sums(&text)
            .into_iter()
            .find(|(n, _)| *n == asset.name)
            .map(|(_, h)| h)
            .ok_or_else(|| tr!("update.err.not_listed", name = asset.name))?;
        let file = dir.join(&asset.name);
        download(&asset.url, &file)?;
        let got = crate::sha256::file_digest(&file).map_err(|e| e.to_string())?;
        if got != want {
            return Err(tr!("update.err.checksum", name = asset.name));
        }
        apply(&kind, &file, &dir)
    })();
    // The setup may still be finishing on Windows: leave the folder then.
    if !matches!(kind, Kind::WinSetup(_)) || r.is_err() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    r
}

fn apply(kind: &Kind, file: &Path, dir: &Path) -> Result<Installed, String> {
    let _ = dir;
    let io = |what: &str, e: std::io::Error| format!("{what}: {e}");
    match kind {
        Kind::WinSetup(exe) => {
            let inst = exe.parent().ok_or("no install folder")?;
            let old = aside(exe);
            // A running exe cannot be overwritten, but it can move.
            std::fs::rename(exe, &old).map_err(|e| io(tr!("update.err.move_aside"), e))?;
            let status = Command::new(file).arg("/S").arg(format!("/D={}", inst.display())).status();
            match status {
                Ok(s) if s.success() && exe.is_file() => Ok(Installed::Restart(exe.clone())),
                Ok(s) => {
                    let _ = std::fs::rename(&old, exe);
                    Err(tr!("update.err.setup_unfinished", status = s))
                }
                Err(e) => {
                    let _ = std::fs::rename(&old, exe);
                    Err(io(tr!("update.err.setup_start"), e))
                }
            }
        }
        Kind::WinPortable(exe) => {
            let old = aside(exe);
            std::fs::rename(exe, &old).map_err(|e| io(tr!("update.err.move_aside"), e))?;
            if let Err(e) = std::fs::copy(file, exe) {
                let _ = std::fs::rename(&old, exe);
                return Err(io(tr!("update.err.put_in_place"), e));
            }
            Ok(Installed::Restart(exe.clone()))
        }
        Kind::MacApp(app) => {
            let out = dir.join("unzipped");
            let ok = Command::new("/usr/bin/ditto").arg("-x").arg("-k").arg(file).arg(&out).status().is_ok_and(|s| s.success());
            let new = out.join("Waypoint.app");
            if !ok || !new.join("Contents/MacOS/waypoint").is_file() {
                return Err(tr!("update.err.no_app").into());
            }
            let old = app.with_extension(format!("app.old-{}", std::process::id()));
            std::fs::rename(app, &old).map_err(|e| io(&tr!("update.err.replace", path = app.display()), e))?;
            let moved = std::fs::rename(&new, app).is_ok() || Command::new("/usr/bin/ditto").arg(&new).arg(app).status().is_ok_and(|s| s.success());
            if !moved {
                let _ = std::fs::remove_dir_all(app);
                let _ = std::fs::rename(&old, app);
                return Err(tr!("update.err.put_app", path = app.display()));
            }
            let _ = std::fs::remove_dir_all(&old);
            Ok(Installed::Restart(app.join("Contents/MacOS/waypoint")))
        }
        Kind::LinuxFile(exe) => {
            let ok = Command::new("tar").arg("-xzf").arg(file).arg("-C").arg(dir).status().is_ok_and(|s| s.success());
            let new = std::fs::read_dir(dir)
                .ok()
                .and_then(|rd| rd.flatten().map(|e| e.path().join("waypoint")).find(|p| p.is_file()))
                .filter(|_| ok)
                .ok_or(tr!("update.err.no_binary"))?;
            let tmp = exe.with_file_name(".waypoint-new");
            std::fs::copy(&new, &tmp).map_err(|e| io(tr!("update.err.write"), e))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
            }
            // Renaming over a running binary is fine on Linux.
            std::fs::rename(&tmp, exe).map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                io(tr!("update.err.put_in_place"), e)
            })?;
            Ok(Installed::Restart(exe.clone()))
        }
        Kind::Store | Kind::Manual => Ok(Installed::PageOpened),
    }
}

/// Where the running exe moves during an update.
fn aside(exe: &Path) -> PathBuf {
    let mut s = exe.as_os_str().to_owned();
    s.push(".old");
    PathBuf::from(s)
}

/// After an update on Windows: the copy moved aside is no longer running.
pub fn clean_up() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(aside(&exe));
    }
}

/// Start the new version's Settings (this process then ends).
pub fn restart(exe: &Path) {
    #[cfg(target_os = "macos")]
    if let Some(app) = exe.ancestors().nth(3) {
        let _ = Command::new("/usr/bin/open").arg("-n").arg(app).args(["--args", "--settings"]).spawn();
        return;
    }
    let _ = Command::new(exe).arg("--settings").spawn();
}

pub fn open_release_page() {
    #[cfg(windows)]
    let _ = Command::new("rundll32.exe").args(["url.dll,FileProtocolHandler", RELEASES_PAGE]).spawn();
    #[cfg(target_os = "macos")]
    let _ = Command::new("/usr/bin/open").arg(RELEASES_PAGE).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = Command::new("xdg-open").arg(RELEASES_PAGE).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A release of version `v` whose Linux tarball holds `binary`, served
    /// by the test curl; `sums` overrides the SHA256SUMS text.
    #[cfg(target_os = "linux")]
    fn serve_release(v: &str, binary: &[u8], sums: Option<&str>) -> Release {
        let root = crate::testenv::root();
        let stage = root.join(format!("stage-{v}"));
        let _ = std::fs::remove_dir_all(&stage);
        std::fs::create_dir_all(stage.join(format!("waypoint-{v}"))).unwrap();
        std::fs::write(stage.join(format!("waypoint-{v}/waypoint")), binary).unwrap();
        let name = format!("waypoint-{v}-linux-x86_64.tar.gz");
        let tar = stage.join(&name);
        let ok = Command::new(root.join("bin/tar")).arg("-czf").arg(&tar).arg("-C").arg(&stage).arg(format!("waypoint-{v}")).status().unwrap();
        assert!(ok.success());
        let bytes = std::fs::read(&tar).unwrap();
        let hex: String = crate::sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        let base = format!("{DOWNLOAD_PREFIX}v{v}/");
        crate::testenv::serve(&format!("{base}{name}"), &bytes);
        let sums = sums.map_or_else(|| format!("{hex}  {name}\n"), str::to_string);
        crate::testenv::serve(&format!("{base}SHA256SUMS"), sums.as_bytes());
        let feed = format!(
            r#"{{"tag_name":"v{v}","assets":[{{"name":"SHA256SUMS","browser_download_url":"{base}SHA256SUMS"}},{{"name":"{name}","browser_download_url":"{base}{name}"}}]}}"#
        );
        crate::testenv::serve(LATEST_API, feed.as_bytes());
        parse_latest(&feed).unwrap()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_linux_update_is_checked_and_put_in_place() {
        let _g = crate::testenv::lock();
        let rel = serve_release("98.0.0", b"new waypoint", None);
        // The check finds it and remembers it.
        assert_eq!(check().unwrap().unwrap().version, "98.0.0");
        assert_eq!(known_newer().as_deref(), Some("98.0.0"));
        assert!(!checking());
        // Installed over a copy in a folder of the user's.
        let exe = crate::testenv::root().join("apps/waypoint");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"old").unwrap();
        match install_as(Kind::LinuxFile(exe.clone()), &rel).unwrap() {
            Installed::Restart(p) => assert_eq!(p, exe),
            Installed::PageOpened => panic!("installed in place"),
        }
        assert_eq!(std::fs::read(&exe).unwrap(), b"new waypoint");
        // A package install opens the release page instead.
        assert!(matches!(install_as(Kind::Manual, &rel).unwrap(), Installed::PageOpened));
        assert!(matches!(install(&rel).unwrap(), Installed::PageOpened));
        assert!(crate::testenv::launched(1).iter().any(|l| l.starts_with("xdg-open https://github.com/")));
        assert!(matches!(apply(&Kind::Store, &exe, &exe).unwrap(), Installed::PageOpened));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_bad_update_changes_nothing() {
        let _g = crate::testenv::lock();
        let exe = crate::testenv::root().join("apps2/waypoint");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"old").unwrap();
        // Wrong checksum.
        let name = "waypoint-97.0.0-linux-x86_64.tar.gz";
        let rel = serve_release("97.0.0", b"evil", Some(&format!("{}  {name}\n", "00".repeat(32))));
        let e = install_as(Kind::LinuxFile(exe.clone()), &rel).err().unwrap();
        assert!(e.contains("checksum"), "{e}");
        // Not listed in SHA256SUMS.
        let rel = serve_release("97.0.1", b"x", Some(""));
        assert!(install_as(Kind::LinuxFile(exe.clone()), &rel).err().unwrap().contains("does not list"));
        // No SHA256SUMS, no asset for this system, a tarball without the binary.
        let mut no_sums = rel.clone();
        no_sums.assets.retain(|a| a.name != SUMS);
        assert!(install_as(Kind::LinuxFile(exe.clone()), &no_sums).err().unwrap().contains("SHA256SUMS"));
        assert!(install_as(Kind::WinPortable(exe.clone()), &rel).err().unwrap().contains("no download"));
        let dir = crate::testenv::root().join("emptydir");
        std::fs::create_dir_all(&dir).unwrap();
        let junk = dir.join("junk.tar.gz");
        std::fs::write(&junk, b"not a tarball").unwrap();
        assert!(apply(&Kind::LinuxFile(exe.clone()), &junk, &dir).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        // Unsafe addresses are refused before curl runs.
        assert!(download("https://example.com/x", &dir.join("x")).is_err());
        // The feed is down; a 404 means nothing is published.
        let _ = std::fs::remove_file(crate::testenv::root().join("www/api.github.com/repos/nappsllc/waypoint/releases/latest"));
        assert_eq!(latest().unwrap(), None);
        std::fs::create_dir_all(crate::testenv::root().join("www/api.github.com/repos/nappsllc/waypoint/releases/latest")).unwrap();
        assert!(check().is_err());
        std::fs::remove_dir_all(crate::testenv::root().join("www/api.github.com/repos/nappsllc/waypoint/releases/latest")).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_daily_check_waits_a_day_and_the_store_never_checks() {
        let _g = crate::testenv::lock();
        let mut st = crate::config::load_state();
        st.update_checked = crate::config::now();
        crate::config::save_state(&st).unwrap();
        check_if_due();
        assert!(!checking());
        assert!(!Kind::Store.checks() && Kind::Manual.checks());
        assert_eq!(aside(Path::new("/a/w.exe")), PathBuf::from("/a/w.exe.old"));
        clean_up();
    }

    const FEED: &str = r#"{"tag_name":"v0.3.1","draft":false,"prerelease":false,"assets":[
        {"name":"SHA256SUMS","browser_download_url":"https://github.com/nappsllc/waypoint/releases/download/v0.3.1/SHA256SUMS"},
        {"name":"waypoint-0.3.1-setup-unsigned.exe","browser_download_url":"https://github.com/nappsllc/waypoint/releases/download/v0.3.1/waypoint-0.3.1-setup-unsigned.exe"},
        {"name":"waypoint-0.3.1-windows-x64.exe","browser_download_url":"https://github.com/nappsllc/waypoint/releases/download/v0.3.1/waypoint-0.3.1-windows-x64.exe"},
        {"name":"waypoint-0.3.1-macos-universal.zip","browser_download_url":"https://github.com/nappsllc/waypoint/releases/download/v0.3.1/waypoint-0.3.1-macos-universal.zip"},
        {"name":"waypoint-0.3.1-linux-x86_64.tar.gz","browser_download_url":"https://github.com/nappsllc/waypoint/releases/download/v0.3.1/waypoint-0.3.1-linux-x86_64.tar.gz"},
        {"name":"evil.exe","browser_download_url":"https://example.com/evil.exe"}
    ]}"#;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.2"), None);
        assert_eq!(parse_version("1.2.3-rc1"), None);
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("junk", "0.1.0"));
    }

    #[test]
    fn release_and_assets() {
        let rel = parse_latest(FEED).unwrap();
        assert_eq!(rel.version, "0.3.1");
        assert_eq!(rel.assets.len(), 5, "the foreign asset is dropped");
        let p = PathBuf::from("x");
        assert_eq!(pick(&Kind::WinSetup(p.clone()), &rel).unwrap().name, "waypoint-0.3.1-setup-unsigned.exe");
        assert_eq!(pick(&Kind::WinPortable(p.clone()), &rel).unwrap().name, "waypoint-0.3.1-windows-x64.exe");
        assert_eq!(pick(&Kind::MacApp(p.clone()), &rel).unwrap().name, "waypoint-0.3.1-macos-universal.zip");
        assert_eq!(pick(&Kind::LinuxFile(p), &rel).unwrap().name, "waypoint-0.3.1-linux-x86_64.tar.gz");
        assert!(pick(&Kind::Manual, &rel).is_none());
        let pre = FEED.replace(r#""prerelease":false"#, r#""prerelease":true"#);
        assert!(parse_latest(&pre).is_none());
    }

    #[test]
    fn asset_urls() {
        assert!(safe_asset_url("https://github.com/NappsLLC/Waypoint/releases/download/v1.0.0/a.zip"));
        assert!(!safe_asset_url("http://github.com/nappsllc/waypoint/releases/download/v1/a.zip"));
        assert!(!safe_asset_url("https://github.com/nappsllc/waypoint/releases/download/../x"));
        assert!(!safe_asset_url("https://github.com/nappsllc/waypoint/releases/download/v1/a b"));
        assert!(!safe_asset_url("https://github.com/other/waypoint/releases/download/v1/a.zip"));
    }

    #[test]
    fn sums() {
        let h = "a".repeat(64);
        let s = parse_sums(&format!("{h}  waypoint.zip\n{h} *b.exe\nbad line\n"));
        assert_eq!(s.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["waypoint.zip", "b.exe"]);
    }

    /// The tarball's binary replaces the running one's file.
    #[cfg(target_os = "linux")]
    #[test]
    fn linux_apply_replaces_the_binary() {
        let root = std::env::temp_dir().join(format!("waypoint-apply-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (bin, work, pkg) = (root.join("bin"), root.join("work"), root.join("pkg/waypoint-9.9.9"));
        for d in [&bin, &work, &pkg] {
            std::fs::create_dir_all(d).unwrap();
        }
        let exe = bin.join("waypoint");
        std::fs::write(&exe, b"old").unwrap();
        std::fs::write(pkg.join("waypoint"), b"new").unwrap();
        let tar = root.join("w.tar.gz");
        assert!(Command::new("tar").arg("-czf").arg(&tar).arg("-C").arg(root.join("pkg")).arg("waypoint-9.9.9").status().unwrap().success());
        let r = apply(&Kind::LinuxFile(exe.clone()), &tar, &work);
        assert!(matches!(r, Ok(Installed::Restart(ref p)) if *p == exe));
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777, 0o755);
        let _ = std::fs::remove_dir_all(&root);
    }
}
