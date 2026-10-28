//! Plain-text clipboard for the text fields (from Rustshot's export code).

#[cfg(windows)]
mod imp {
    use crate::anyhow::{anyhow, Context, Result};
    use std::time::Duration;

    fn with_clipboard<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
        use windows::Win32::System::DataExchange::{CloseClipboard, OpenClipboard};
        let mut last = String::new();
        for attempt in 0..6 {
            match unsafe { OpenClipboard(None) } {
                Ok(()) => {
                    let r = f();
                    let _ = unsafe { CloseClipboard() };
                    return r;
                }
                Err(e) => {
                    last = e.to_string();
                    if attempt < 5 {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                }
            }
        }
        Err(anyhow!("open clipboard: {last}"))
    }

    pub fn set_text(text: &str) -> Result<()> {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::DataExchange::{EmptyClipboard, SetClipboardData};
        use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
        use windows::Win32::System::Ole::CF_UNICODETEXT;
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes: Vec<u8> = wide.iter().flat_map(|u| u.to_le_bytes()).collect();
        with_clipboard(|| unsafe {
            EmptyClipboard().context("empty clipboard")?;
            let hglb = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).context("GlobalAlloc")?;
            let ptr = GlobalLock(hglb);
            if ptr.is_null() {
                return Err(anyhow!("GlobalLock failed"));
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
            let _ = GlobalUnlock(hglb);
            SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(hglb.0))).context("SetClipboardData")?;
            Ok(())
        })
    }

    pub fn text() -> Option<String> {
        use windows::Win32::Foundation::HGLOBAL;
        use windows::Win32::System::DataExchange::{GetClipboardData, IsClipboardFormatAvailable};
        use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
        use windows::Win32::System::Ole::CF_UNICODETEXT;
        let fmt = CF_UNICODETEXT.0 as u32;
        unsafe { IsClipboardFormatAvailable(fmt) }.ok()?;
        with_clipboard(|| unsafe {
            let h = GetClipboardData(fmt).context("GetClipboardData")?;
            let hg = HGLOBAL(h.0);
            let ptr = GlobalLock(hg) as *const u16;
            if ptr.is_null() {
                return Err(anyhow!("GlobalLock failed"));
            }
            let max = GlobalSize(hg) / 2;
            let units = std::slice::from_raw_parts(ptr, max);
            let len = units.iter().position(|&u| u == 0).unwrap_or(max);
            let s = String::from_utf16_lossy(&units[..len]);
            let _ = GlobalUnlock(hg);
            Ok(s)
        })
        .ok()
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use crate::wind::{msg0, msg1, msg2, ns_string, objc_cls, objc_sel};
    use crate::anyhow::{anyhow, Result};
    use core::ffi::{c_char, c_void, CStr};

    fn pasteboard() -> Option<*mut c_void> {
        unsafe {
            let cls = objc_cls(c"NSPasteboard");
            if cls.is_null() {
                return None;
            }
            let pb: *mut c_void = msg0(cls, objc_sel(c"generalPasteboard"));
            (!pb.is_null()).then_some(pb)
        }
    }

    pub fn set_text(text: &str) -> Result<()> {
        let pb = pasteboard().ok_or_else(|| anyhow!("failed to reach the system pasteboard"))?;
        unsafe {
            let _: i64 = msg0(pb, objc_sel(c"clearContents"));
            let ok: i8 = msg2(pb, objc_sel(c"setString:forType:"), ns_string(text), ns_string("public.utf8-plain-text"));
            if ok == 0 {
                return Err(anyhow!("pasteboard rejected text"));
            }
        }
        Ok(())
    }

    pub fn text() -> Option<String> {
        let pb = pasteboard()?;
        unsafe {
            let s: *mut c_void = msg1(pb, objc_sel(c"stringForType:"), ns_string("public.utf8-plain-text"));
            if s.is_null() {
                return None;
            }
            let p: *const c_char = msg0(s, objc_sel(c"UTF8String"));
            (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use crate::anyhow::{anyhow, Result};
    use std::io::Write;
    use std::process::{Command, Stdio};

    /// The desktop's clipboard tools: Wayland first, then X11.
    pub fn set_text(text: &str) -> Result<()> {
        let tools: [(&str, &[&str]); 3] =
            [("wl-copy", &[]), ("xclip", &["-selection", "clipboard"]), ("xsel", &["--clipboard", "--input"])];
        for (cmd, args) in tools {
            let Ok(mut child) = Command::new(cmd).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).spawn() else {
                continue;
            };
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            // xclip keeps serving the selection in the background.
            std::thread::spawn(move || child.wait());
            return Ok(());
        }
        Err(anyhow!("no clipboard tool (install wl-clipboard or xclip)"))
    }

    /// The clipboard's text, through the same tools.
    pub fn text() -> Option<String> {
        let tools: [(&str, &[&str]); 3] = [
            ("wl-paste", &["--no-newline"]),
            ("xclip", &["-selection", "clipboard", "-o"]),
            ("xsel", &["--clipboard", "--output"]),
        ];
        for (cmd, args) in tools {
            if cmd == "wl-paste" && std::env::var_os("WAYLAND_DISPLAY").is_none() {
                continue;
            }
            let Ok(out) = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output() else { continue };
            if out.status.success() {
                return String::from_utf8(out.stdout).ok();
            }
        }
        None
    }
}

pub use imp::{set_text, text};
