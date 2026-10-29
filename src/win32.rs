//! The few Win32 calls Waypoint makes outside the window kit,
//! declared by hand, and a small registry key type over advapi32.

#![allow(non_snake_case, clippy::upper_case_acronyms)]

use std::ffi::c_void;

pub type HWND = *mut c_void;
pub type HANDLE = *mut c_void;
pub type BOOL = i32;
pub type LPARAM = isize;

pub const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
pub const PROCESS_NAME_WIN32: u32 = 0;
pub const VK_SHIFT: u16 = 0x10;
pub const ASFW_ANY: u32 = u32::MAX;
pub const HWND_TOPMOST: HWND = -1isize as HWND;
pub const SWP_NOSIZE: u32 = 0x1;
pub const SWP_NOMOVE: u32 = 0x2;
pub const SHCNE_ASSOCCHANGED: u32 = 0x0800_0000;
pub const SHCNF_IDLIST: u32 = 0;

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn OpenProcess(access: u32, inherit: BOOL, pid: u32) -> HANDLE;
    pub fn QueryFullProcessImageNameW(h: HANDLE, flags: u32, name: *mut u16, size: *mut u32) -> BOOL;
    pub fn CloseHandle(h: HANDLE) -> BOOL;
    pub fn GetCurrentApplicationUserModelId(len: *mut u32, id: *mut u16) -> i32;
    pub fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> HANDLE;
    pub fn Process32FirstW(snap: HANDLE, entry: *mut PROCESSENTRY32W) -> BOOL;
    pub fn Process32NextW(snap: HANDLE, entry: *mut PROCESSENTRY32W) -> BOOL;
}

pub const TH32CS_SNAPPROCESS: u32 = 0x2;
pub const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;

#[repr(C)]
pub struct PROCESSENTRY32W {
    pub dwSize: u32,
    pub cntUsage: u32,
    pub th32ProcessID: u32,
    pub th32DefaultHeapID: usize,
    pub th32ModuleID: u32,
    pub cntThreads: u32,
    pub th32ParentProcessID: u32,
    pub pcPriClassBase: i32,
    pub dwFlags: u32,
    pub szExeFile: [u16; 260],
}

#[link(name = "user32")]
unsafe extern "system" {
    pub fn GetForegroundWindow() -> HWND;
    pub fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut u32) -> u32;
    pub fn GetAsyncKeyState(vk: i32) -> i16;
    pub fn AllowSetForegroundWindow(pid: u32) -> BOOL;
    pub fn EnumWindows(f: Option<unsafe extern "system" fn(HWND, LPARAM) -> BOOL>, data: LPARAM) -> BOOL;
    pub fn IsWindowVisible(hwnd: HWND) -> BOOL;
    pub fn GetWindowTextLengthW(hwnd: HWND) -> i32;
    pub fn SetWindowPos(hwnd: HWND, after: HWND, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> BOOL;
    pub fn SetForegroundWindow(hwnd: HWND) -> BOOL;
}

#[link(name = "shell32")]
unsafe extern "system" {
    pub fn SHChangeNotify(event: i32, flags: u32, a: *const c_void, b: *const c_void);
    pub fn ShellExecuteW(hwnd: HWND, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize;
}

pub const SW_SHOWNORMAL: i32 = 1;

#[link(name = "runtimeobject")]
unsafe extern "system" {
    fn RoInitialize(kind: i32) -> i32;
    fn RoUninitialize();
    fn RoGetActivationFactory(class: *mut c_void, iid: *const Guid, factory: *mut *mut c_void) -> i32;
    fn WindowsCreateString(s: *const u16, len: u32, out: *mut *mut c_void) -> i32;
    fn WindowsDeleteString(s: *mut c_void) -> i32;
}

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

/// Whether the Store build's startup task started this process (at sign-in):
/// `AppInstance.GetActivatedEventArgs().Kind == StartupTask`, called through
/// the Windows Runtime by hand. Any failure reads as no.
pub fn started_by_startup_task() -> bool {
    // On a thread of its own, so this thread's COM apartment stays as it was.
    std::thread::spawn(|| unsafe {
        const IAPP_INSTANCE_STATICS: Guid = Guid(0x9d11e77f, 0x9ea6, 0x47af, [0xa6, 0xec, 0x46, 0x78, 0x4c, 0x5b, 0xa2, 0x54]);
        const STARTUP_TASK: i32 = 1020;
        const RO_INIT_MULTITHREADED: i32 = 1;
        // A WinRT object's vtable: IUnknown (0-2), IInspectable (3-5), then its own.
        let slot = |obj: *mut c_void, i: usize| *(*(obj as *const *const *const c_void)).add(i);
        let release = |obj: *mut c_void| {
            let f: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(slot(obj, 2));
            f(obj);
        };
        if RoInitialize(RO_INIT_MULTITHREADED) < 0 {
            return false;
        }
        let name: Vec<u16> = "Windows.ApplicationModel.AppInstance".encode_utf16().collect();
        let mut class = std::ptr::null_mut();
        let mut statics = std::ptr::null_mut();
        let mut kind = 0;
        if WindowsCreateString(name.as_ptr(), name.len() as u32, &mut class) >= 0 {
            if RoGetActivationFactory(class, &IAPP_INSTANCE_STATICS, &mut statics) >= 0 && !statics.is_null() {
                // IAppInstanceStatics: RecommendedInstance (6), GetActivatedEventArgs (7).
                let get: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 = std::mem::transmute(slot(statics, 7));
                let mut args = std::ptr::null_mut();
                if get(statics, &mut args) >= 0 && !args.is_null() {
                    // IActivatedEventArgs: Kind (6).
                    let get_kind: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32 = std::mem::transmute(slot(args, 6));
                    if get_kind(args, &mut kind) < 0 {
                        kind = 0;
                    }
                    release(args);
                }
                release(statics);
            }
            WindowsDeleteString(class);
        }
        RoUninitialize();
        kind == STARTUP_TASK
    })
    .join()
    .unwrap_or(false)
}

/// The app's AppUserModelID when it runs from its MSIX package (the Store
/// build), else None.
pub fn package_aumid() -> Option<String> {
    let mut buf = [0u16; 256];
    let mut len = buf.len() as u32;
    // APPMODEL_ERROR_NO_PACKAGE (15700) for a plain exe.
    if unsafe { GetCurrentApplicationUserModelId(&mut len, buf.as_mut_ptr()) } != 0 {
        return None;
    }
    let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]))
}

/// Registry keys, shaped like the `winreg` crate's calls we used.
pub mod reg {
    use std::ffi::c_void;
    use std::io;

    type HKEY = *mut c_void;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegCreateKeyExW(k: HKEY, sub: *const u16, r: u32, class: *const u16, opt: u32, sam: u32, sec: *const c_void, out: *mut HKEY, disp: *mut u32) -> i32;
        fn RegOpenKeyExW(k: HKEY, sub: *const u16, opt: u32, sam: u32, out: *mut HKEY) -> i32;
        fn RegSetValueExW(k: HKEY, name: *const u16, r: u32, kind: u32, data: *const u8, len: u32) -> i32;
        fn RegQueryValueExW(k: HKEY, name: *const u16, r: *mut u32, kind: *mut u32, data: *mut u8, len: *mut u32) -> i32;
        fn RegDeleteTreeW(k: HKEY, sub: *const u16) -> i32;
        fn RegDeleteValueW(k: HKEY, name: *const u16) -> i32;
        fn RegEnumKeyExW(k: HKEY, i: u32, name: *mut u16, len: *mut u32, r: *mut u32, class: *mut u16, clen: *mut u32, time: *mut c_void) -> i32;
        fn RegCloseKey(k: HKEY) -> i32;
    }

    pub const HKEY_CLASSES_ROOT: isize = 0x8000_0000u32 as i32 as isize;
    pub const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    pub const HKEY_LOCAL_MACHINE: isize = 0x8000_0002u32 as i32 as isize;
    const KEY_READ: u32 = 0x2_0019;
    pub const KEY_WRITE: u32 = 0x2_0006;
    const REG_SZ: u32 = 1;
    const REG_EXPAND_SZ: u32 = 2;
    const REG_DWORD: u32 = 4;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn check(rc: i32) -> io::Result<()> {
        if rc == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(rc)) }
    }

    pub struct RegKey {
        h: HKEY,
        owned: bool,
    }

    impl Drop for RegKey {
        fn drop(&mut self) {
            if self.owned {
                unsafe { RegCloseKey(self.h) };
            }
        }
    }

    /// What `get_value` can read.
    pub trait FromReg: Sized {
        fn from_reg(kind: u32, data: &[u8]) -> io::Result<Self>;
    }

    impl FromReg for String {
        fn from_reg(kind: u32, data: &[u8]) -> io::Result<String> {
            if kind != REG_SZ && kind != REG_EXPAND_SZ {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let w: Vec<u16> = data.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
            Ok(String::from_utf16_lossy(&w))
        }
    }

    impl FromReg for u32 {
        fn from_reg(kind: u32, data: &[u8]) -> io::Result<u32> {
            match (kind, data) {
                (REG_DWORD, [a, b, c, d, ..]) => Ok(u32::from_le_bytes([*a, *b, *c, *d])),
                _ => Err(io::ErrorKind::InvalidData.into()),
            }
        }
    }

    impl RegKey {
        pub fn predef(h: isize) -> RegKey {
            RegKey { h: h as HKEY, owned: false }
        }

        pub fn create_subkey(&self, path: impl AsRef<str>) -> io::Result<(RegKey, ())> {
            let mut h = std::ptr::null_mut();
            let p = wide(path.as_ref());
            check(unsafe { RegCreateKeyExW(self.h, p.as_ptr(), 0, std::ptr::null(), 0, KEY_READ | KEY_WRITE, std::ptr::null(), &mut h, std::ptr::null_mut()) })?;
            Ok((RegKey { h, owned: true }, ()))
        }

        pub fn open_subkey_with_flags(&self, path: impl AsRef<str>, sam: u32) -> io::Result<RegKey> {
            let mut h = std::ptr::null_mut();
            let p = wide(path.as_ref());
            check(unsafe { RegOpenKeyExW(self.h, p.as_ptr(), 0, sam, &mut h) })?;
            Ok(RegKey { h, owned: true })
        }

        pub fn open_subkey(&self, path: impl AsRef<str>) -> io::Result<RegKey> {
            self.open_subkey_with_flags(path, KEY_READ)
        }

        pub fn set_value<V: AsRef<str> + ?Sized>(&self, name: &str, v: &V) -> io::Result<()> {
            let n = wide(name);
            let d = wide(v.as_ref());
            check(unsafe { RegSetValueExW(self.h, n.as_ptr(), 0, REG_SZ, d.as_ptr().cast(), (d.len() * 2) as u32) })
        }

        pub fn get_value<T: FromReg, N: AsRef<str>>(&self, name: N) -> io::Result<T> {
            let n = wide(name.as_ref());
            let (mut kind, mut len) = (0u32, 0u32);
            check(unsafe { RegQueryValueExW(self.h, n.as_ptr(), std::ptr::null_mut(), &mut kind, std::ptr::null_mut(), &mut len) })?;
            let mut buf = vec![0u8; len as usize + 2];
            len = buf.len() as u32;
            check(unsafe { RegQueryValueExW(self.h, n.as_ptr(), std::ptr::null_mut(), &mut kind, buf.as_mut_ptr(), &mut len) })?;
            buf.truncate(len as usize);
            T::from_reg(kind, &buf)
        }

        pub fn delete_subkey_all(&self, path: impl AsRef<str>) -> io::Result<()> {
            let p = wide(path.as_ref());
            check(unsafe { RegDeleteTreeW(self.h, p.as_ptr()) })
        }

        pub fn delete_value(&self, name: &str) -> io::Result<()> {
            let n = wide(name);
            check(unsafe { RegDeleteValueW(self.h, n.as_ptr()) })
        }

        /// The names of the subkeys.
        pub fn enum_keys(&self) -> impl Iterator<Item = io::Result<String>> {
            let mut out = Vec::new();
            for i in 0.. {
                let mut buf = [0u16; 256];
                let mut len = buf.len() as u32;
                let rc = unsafe { RegEnumKeyExW(self.h, i, buf.as_mut_ptr(), &mut len, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
                if rc != 0 {
                    break;
                }
                out.push(Ok(String::from_utf16_lossy(&buf[..len as usize])));
            }
            out.into_iter()
        }
    }
}
