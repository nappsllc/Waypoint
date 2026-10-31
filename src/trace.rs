//! `WAYPOINT_TRACE=1`, or a file named `trace` in the config folder (for
//! the Store build, which Windows starts without the shell's variables):
//! how long starting takes, one line per phase
//! appended to `startup.log` in the config folder: milliseconds since the
//! process was created (so the time Windows spends loading and scanning
//! the exe counts too), then the phase. Off (one load per mark) when the
//! variable is unset.

use std::io::Write;
use std::sync::OnceLock;
use std::time::Instant;

struct Log {
    file: std::sync::Mutex<std::fs::File>,
    /// When the first mark was made, and how long after the process was
    /// created that was.
    first: Instant,
    lead_ms: f64,
}

fn log() -> Option<&'static Log> {
    static LOG: OnceLock<Option<Log>> = OnceLock::new();
    LOG.get_or_init(|| {
        let dir = crate::config::dir();
        let on = std::env::var_os("WAYPOINT_TRACE").is_some_and(|v| !v.is_empty() && v != "0");
        if !on && !dir.join("trace").exists() {
            return None;
        }
        let _ = std::fs::create_dir_all(&dir);
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("startup.log")).ok()?;
        let args: Vec<String> = std::env::args().skip(1).collect();
        let _ = writeln!(file, "-- pid {} {}", std::process::id(), args.join(" "));
        Some(Log { file: std::sync::Mutex::new(file), first: Instant::now(), lead_ms: since_created() })
    })
    .as_ref()
}

/// Milliseconds from the process's creation to now (Windows; else 0).
#[cfg(windows)]
fn since_created() -> f64 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64 / 10_000.0;
    // Now, in FILETIME's milliseconds (since 1601).
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0) + 11_644_473_600_000.0;
    unsafe {
        let (mut created, mut exited, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        if GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user).is_err() {
            return 0.0;
        }
        (now - ft(created)).max(0.0)
    }
}

#[cfg(not(windows))]
fn since_created() -> f64 {
    0.0
}

/// Note that `what` is done now.
pub fn mark(what: &str) {
    if let Some(l) = log() {
        let ms = l.lead_ms + l.first.elapsed().as_secs_f64() * 1000.0;
        if let Ok(mut f) = l.file.lock() {
            let _ = writeln!(f, "{ms:8.1} ms  {what}");
        }
    }
}

/// `f`, noted as `what` with how long it took when that is 1 ms or more.
pub fn time<T>(what: impl FnOnce() -> String, f: impl FnOnce() -> T) -> T {
    if log().is_none() {
        return f();
    }
    let t = Instant::now();
    let out = f();
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    if ms >= 1.0 {
        mark(&format!("{} ({ms:.1} ms)", what()));
    }
    out
}

/// [`mark`], the first time only (per `what`).
pub fn once(what: &'static str) {
    static SEEN: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    if log().is_some()
        && let Ok(mut seen) = SEEN.lock()
        && !seen.contains(&what)
    {
        seen.push(what);
        mark(what);
    }
}
