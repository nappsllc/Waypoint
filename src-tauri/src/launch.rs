//! Starts a browser with a link.

use crate::browsers::Target;
use std::process::{Command, Stdio};

/// Final argument list for a target and URL.
pub fn args_for(target: &Target, url: &str) -> Vec<String> {
    let l = &target.launch;
    let mut args: Vec<String> = l.args.iter().map(|a| a.replace("{url}", url)).collect();
    if !l.args.iter().any(|a| a.contains("{url}")) {
        args.push(url.to_string());
    }
    args
}

pub fn open(target: &Target, url: &str) -> Result<(), String> {
    let l = &target.launch;
    let args = args_for(target, url);
    let mut cmd = Command::new(&l.exe);
    if let Some(bundle) = &l.app_bundle {
        // `open -n` starts a fresh process for profile flags; the browser
        // hands the link to its running instance by itself.
        if !l.args.is_empty() {
            cmd.arg("-n");
        }
        cmd.arg("-a").arg(bundle);
        if l.args.is_empty() {
            cmd.args(&args);
        } else {
            cmd.arg("--args").args(&args);
        }
    } else {
        cmd.args(&args);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
        crate::platform::allow_foreground();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // Leave our session so the browser outlives us cleanly.
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
        // WebKitGTK sets these for itself; a browser must not inherit them.
        for v in ["GDK_BACKEND", "WEBKIT_DISABLE_COMPOSITING_MODE"] {
            cmd.env_remove(v);
        }
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start {}: {e}", target.browser))?;
    // `open` exits right away; reap it so it does not linger as a zombie.
    if l.app_bundle.is_some() {
        std::thread::spawn(move || child.wait());
    }
    Ok(())
}
