use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

// Hotkey modes: 0 = Alt+Enter (default), 1 = Alt+Space, 2 = Ctrl+Space
pub const HK_ALT_ENTER: u8 = 0;
pub const HK_ALT_SPACE: u8 = 1;
pub const HK_CTRL_SPACE: u8 = 2;

pub fn hotkey_label(mode: u8) -> &'static str {
    match mode {
        HK_ALT_SPACE => "Alt+Space",
        HK_CTRL_SPACE => "Ctrl+Space",
        _ => "Alt+Enter",
    }
}

#[derive(Clone)]
pub struct IndexedApp {
    pub name: String,
    pub path: PathBuf,
}

#[cfg(windows)]
pub fn screen_size() -> (f32, f32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN).max(800) as f32;
        let h = GetSystemMetrics(SM_CYSCREEN).max(600) as f32;
        (w, h)
    }
}

#[cfg(not(windows))]
pub fn screen_size() -> (f32, f32) {
    (1920.0_f32, 1080.0_f32)
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Applies native Windows 11 rounded corners (DWMWCP_ROUND = 2) to the FlowRS window.
#[cfg(windows)]
pub fn apply_rounded_corners(title: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut core::ffi::c_void,
            dw_attribute: u32,
            pv_attribute: *const core::ffi::c_void,
            cb_attribute: u32,
        ) -> i32;
    }

    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_ROUND: u32 = 2;

    unsafe {
        let wtitle = to_wide_null(title);
        let hwnd = FindWindowW(std::ptr::null(), wtitle.as_ptr());
        if !hwnd.is_null() {
            let pref: u32 = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd as *mut core::ffi::c_void,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &pref as *const u32 as *const core::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
}

#[cfg(not(windows))]
pub fn apply_rounded_corners(_title: &str) {}

#[cfg(windows)]
const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
#[cfg(windows)]
const RUN_VALUE: &str = "FlowRS";

#[cfg(windows)]
pub fn is_startup_enabled() -> bool {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    };
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        let subkey = to_wide_null(RUN_SUBKEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return false;
        }
        let val_name = to_wide_null(RUN_VALUE);
        let mut val_type: u32 = 0;
        let mut data_len: u32 = 0;
        let q = RegQueryValueExW(
            key,
            val_name.as_ptr(),
            std::ptr::null_mut(),
            &mut val_type,
            std::ptr::null_mut(),
            &mut data_len,
        );
        RegCloseKey(key);
        q == 0 && data_len > 0
    }
}

#[cfg(not(windows))]
pub fn is_startup_enabled() -> bool {
    false
}

#[cfg(windows)]
pub fn set_startup_enabled(enable: bool) -> bool {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_SET_VALUE, REG_SZ,
    };
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        let subkey = to_wide_null(RUN_SUBKEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_SET_VALUE, &mut key) != 0 {
            return false;
        }
        let val_name = to_wide_null(RUN_VALUE);
        let ok = if enable {
            let exe = match std::env::current_exe() {
                Ok(path) => format!("\"{}\"", path.display()),
                Err(_) => {
                    RegCloseKey(key);
                    return false;
                }
            };
            let wide = to_wide_null(&exe);
            let byte_len = (wide.len() * 2) as u32;
            RegSetValueExW(
                key,
                val_name.as_ptr(),
                0,
                REG_SZ,
                wide.as_ptr() as *const u8,
                byte_len,
            ) == 0
        } else {
            let status = RegDeleteValueW(key, val_name.as_ptr());
            status == 0 || status == 2
        };
        RegCloseKey(key);
        ok
    }
}

#[cfg(not(windows))]
pub fn set_startup_enabled(_enable: bool) -> bool {
    false
}

pub fn index_start_menu_apps() -> Vec<IndexedApp> {
    let mut apps = Vec::new();
    let mut roots = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        roots.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(progdata) = std::env::var("ProgramData") {
        roots.push(PathBuf::from(progdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    for root in roots {
        scan_dir(&root, 0, &mut apps);
    }
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    apps
}

fn scan_dir(dir: &Path, depth: usize, out: &mut Vec<IndexedApp>) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_dir(&path, depth + 1, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if ext.eq_ignore_ascii_case("lnk") || ext.eq_ignore_ascii_case("url") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    let low = stem.to_lowercase();
                    if low.contains("uninstall") || low.contains("readme") || low.contains("help") {
                        continue;
                    }
                    out.push(IndexedApp {
                        name: stem.to_string(),
                        path,
                    });
                }
            }
        }
    }
}

#[cfg(windows)]
pub fn open_target(target: &str) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = Command::new("cmd")
        .args(["/C", "start", "", target])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

#[cfg(not(windows))]
pub fn open_target(_target: &str) {}

#[cfg(windows)]
pub fn launch_path(path: &Path) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let p = path.to_string_lossy().to_string();
    let _ = Command::new("cmd")
        .args(["/C", "start", "", &p])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

#[cfg(not(windows))]
pub fn launch_path(_path: &Path) {}

#[cfg(windows)]
pub fn run_system_cmd(cmd: &str) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = match cmd {
        "calc" => Command::new("calc.exe").spawn(),
        "taskmgr" => Command::new("taskmgr.exe").spawn(),
        "explorer" => Command::new("explorer.exe").spawn(),
        "term" => Command::new("cmd")
            .args(["/C", "start", "", "wt.exe"])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn(),
        "settings" => Command::new("cmd")
            .args(["/C", "start", "", "ms-settings:"])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn(),
        "lock" => Command::new("rundll32.exe")
            .args(["user32.dll,LockWorkStation"])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn(),
        "sleep" => Command::new("rundll32.exe")
            .args(["powrprof.dll,SetSuspendState", "0,1,0"])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn(),
        _ => return,
    };
}

#[cfg(not(windows))]
pub fn run_system_cmd(_cmd: &str) {}

#[cfg(windows)]
static FLOW_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

#[cfg(windows)]
unsafe extern "system" fn enum_find_own_window(
    hwnd: windows_sys::Win32::Foundation::HWND,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::BOOL {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowTextW, GetWindowThreadProcessId};
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != GetCurrentProcessId() {
        return 1; // keep searching
    }
    let mut buf = [0u16; 64];
    let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if len > 0 {
        let title = String::from_utf16_lossy(&buf[..len as usize]);
        if title.contains("FlowRS") {
            let out = lparam as *mut isize;
            *out = hwnd as isize;
            return 0; // found exact own FlowRS window
        }
    }
    1
}

#[cfg(windows)]
fn resolve_own_hwnd(_title: &str) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, IsWindow};
    unsafe {
        let cached = FLOW_HWND.load(Ordering::SeqCst);
        if cached != 0 {
            let h = cached as windows_sys::Win32::Foundation::HWND;
            if IsWindow(h) != 0 {
                return h;
            }
        }
        let mut found: isize = 0;
        EnumWindows(
            Some(enum_find_own_window),
            (&mut found as *mut isize) as windows_sys::Win32::Foundation::LPARAM,
        );
        if found != 0 {
            FLOW_HWND.store(found, Ordering::SeqCst);
        }
        found as windows_sys::Win32::Foundation::HWND
    }
}

#[cfg(windows)]
pub fn cache_own_hwnd(title: &str) -> bool {
    !resolve_own_hwnd(title).is_null()
}

#[cfg(not(windows))]
pub fn cache_own_hwnd(_title: &str) -> bool {
    false
}

#[cfg(windows)]
static IS_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

#[cfg(windows)]
pub fn is_window_visible(_title: &str) -> bool {
    IS_SHOWN.load(Ordering::SeqCst)
}

#[cfg(not(windows))]
pub fn is_window_visible(_title: &str) -> bool {
    true
}

#[cfg(windows)]
pub fn hide_window(title: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_BOTTOM, SWP_NOACTIVATE,
    };
    unsafe {
        let hwnd = resolve_own_hwnd(title);
        if !hwnd.is_null() {
            // Park 1x1 off-screen instead of SW_HIDE so AMD OpenGL/winit stays
            // in normal vsync/idle mode and does NOT spin a CPU core at 12.5%.
            SetWindowPos(hwnd, HWND_BOTTOM, -10000, -10000, 1, 1, SWP_NOACTIVATE);
            IS_SHOWN.store(false, Ordering::SeqCst);
            true
        } else {
            false
        }
    }
}

#[cfg(not(windows))]
pub fn hide_window(_title: &str) -> bool {
    false
}

#[cfg(windows)]
pub fn bring_to_front(title: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetSystemMetrics, SetForegroundWindow, SetWindowPos,
        HWND_TOPMOST, SM_CXSCREEN, SM_CYSCREEN, SWP_SHOWWINDOW,
    };
    unsafe {
        let hwnd = resolve_own_hwnd(title);
        if !hwnd.is_null() {
            let sw = GetSystemMetrics(SM_CXSCREEN).max(640);
            let sh = GetSystemMetrics(SM_CYSCREEN).max(480);
            let w = 620;
            let h = 286;
            let x = ((sw - w) / 2).max(0);
            let y = (((sh - h) as f32) * 0.34).max(40.0) as i32;
            SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW);
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
            IS_SHOWN.store(true, Ordering::SeqCst);
        }
    }
}

#[cfg(not(windows))]
pub fn bring_to_front(_title: &str) {}

/// Background thread polling the global hotkey via GetAsyncKeyState.
/// Uses PID-verified EnumWindows HWND so it never targets a browser tab or Explorer folder.
/// hotkey_action: 0 = idle, 1 = just shown, 2 = just hidden.
#[cfg(windows)]
pub fn spawn_global_hotkey(
    ctx: egui::Context,
    hotkey_action: Arc<AtomicU8>,
    hotkey_mode: Arc<AtomicU8>,
) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_CONTROL, VK_LMENU, VK_MENU, VK_RETURN, VK_RMENU, VK_SPACE,
    };

    std::thread::spawn(move || unsafe {
        let mut was_down = false;
        loop {
            let mode = hotkey_mode.load(Ordering::SeqCst);
            let alt = ((GetAsyncKeyState(VK_MENU as i32) as u16) & 0x8000) != 0
                || ((GetAsyncKeyState(VK_LMENU as i32) as u16) & 0x8000) != 0
                || ((GetAsyncKeyState(VK_RMENU as i32) as u16) & 0x8000) != 0;
            let ctrl = ((GetAsyncKeyState(VK_CONTROL as i32) as u16) & 0x8000) != 0;
            let enter = ((GetAsyncKeyState(VK_RETURN as i32) as u16) & 0x8000) != 0;
            let space = ((GetAsyncKeyState(VK_SPACE as i32) as u16) & 0x8000) != 0;

            let combo_down = match mode {
                HK_ALT_SPACE => alt && space,
                HK_CTRL_SPACE => ctrl && space,
                _ => alt && enter,
            };

            if combo_down && !was_down {
                if is_window_visible("FlowRS") {
                    hide_window("FlowRS");
                    hotkey_action.store(2, Ordering::SeqCst);
                } else {
                    bring_to_front("FlowRS");
                    hotkey_action.store(1, Ordering::SeqCst);
                }
                ctx.request_repaint();
            }
            was_down = combo_down;
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    });
}

#[cfg(not(windows))]
pub fn spawn_global_hotkey(
    _ctx: egui::Context,
    _hotkey_action: Arc<AtomicU8>,
    _hotkey_mode: Arc<AtomicU8>,
) {
}

pub fn expand_env_path(raw: &str) -> String {
    let mut out = raw.to_string();
    if let Ok(profile) = std::env::var("USERPROFILE") {
        out = out.replace("%USERPROFILE%", &profile);
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        out = out.replace("%APPDATA%", &appdata);
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        out = out.replace("%LOCALAPPDATA%", &local);
    }
    out
}

#[cfg(windows)]
pub fn run_winget_install(pkg: &str) {
    let safe = pkg.replace('"', "").replace('\'', "").trim().to_string();
    if safe.is_empty() {
        return;
    }
    let _ = Command::new("cmd")
        .args([
            "/C",
            "start",
            "Winget Install",
            "cmd",
            "/K",
            &format!("winget install --query \"{}\"", safe),
        ])
        .spawn();
}

#[cfg(not(windows))]
pub fn run_winget_install(_pkg: &str) {}

#[cfg(windows)]
pub fn local_date_time(kind: &str) -> String {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let fmt = match kind {
        "time" => "HH:mm:ss",
        _ => "yyyy-MM-dd",
    };
    Command::new("powershell")
        .args(["-NoProfile", "-Command", &format!("Get-Date -Format '{}'", fmt)])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

#[cfg(not(windows))]
pub fn local_date_time(_kind: &str) -> String {
    String::new()
}

#[cfg(windows)]
pub fn edit_file_in_notepad(path: &std::path::Path) {
    let _ = Command::new("notepad.exe").arg(path).spawn();
}

#[cfg(not(windows))]
pub fn edit_file_in_notepad(_path: &std::path::Path) {}
