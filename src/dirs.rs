//! Where the user's files go (the `dirs` crate's few calls we need).

use std::path::PathBuf;

fn env(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub fn home_dir() -> Option<PathBuf> {
    if cfg!(windows) { env("USERPROFILE") } else { env("HOME") }
}

/// Settings: %APPDATA%, ~/Library/Application Support, $XDG_CONFIG_HOME.
pub fn config_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        home_dir().map(|h| h.join("Library/Application Support"))
    } else {
        env("XDG_CONFIG_HOME").filter(|p| p.is_absolute()).or_else(|| home_dir().map(|h| h.join(".config")))
    }
}

/// App data: like [`config_dir`], but $XDG_DATA_HOME on Linux.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
pub fn data_dir() -> Option<PathBuf> {
    if cfg!(any(windows, target_os = "macos")) {
        config_dir()
    } else {
        env("XDG_DATA_HOME").filter(|p| p.is_absolute()).or_else(|| home_dir().map(|h| h.join(".local/share")))
    }
}
