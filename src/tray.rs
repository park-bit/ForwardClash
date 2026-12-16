use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::App;

const ICON_PNG: &[u8] = include_bytes!("icon.png");

const WM_APP: u32 = 0x8000;
const WM_TRAY: u32 = WM_APP + 1;
const WM_COMMAND: u32 = 0x0111;
const WM_DESTROY: u32 = 0x0002;
const WM_HOTKEY: u32 = 0x0312;
const WM_NULL: u32 = 0x0000;
const WM_LBUTTONUP: isize = 0x0202;
const WM_LBUTTONDBLCLK: isize = 0x0203;
const WM_RBUTTONUP: isize = 0x0205;

const MOD_ALT: u32 = 0x0001;
const MOD_CONTROL: u32 = 0x0002;
const MOD_NOREPEAT: u32 = 0x4000;
const HK_PALETTE: i32 = 1;
const HK_SHELF: i32 = 2;

const NIM_ADD: u32 = 0x0000_0000;
const NIM_MODIFY: u32 = 0x0000_0001;
const NIM_DELETE: u32 = 0x0000_0002;
const NIF_MESSAGE: u32 = 0x0000_0001;
const NIF_ICON: u32 = 0x0000_0002;
const NIF_TIP: u32 = 0x0000_0004;
const NIF_INFO: u32 = 0x0000_0010;

const MF_STRING: u32 = 0x0000_0000;
const TPM_BOTTOMALIGN: u32 = 0x0020;
const TPM_RIGHTBUTTON: u32 = 0x0002;

const SW_SHOWNORMAL: i32 = 1;
const SW_SHOW: i32 = 5;
const SW_RESTORE: i32 = 9;
const MB_OK: u32 = 0x0000_0000;
const MB_ICONINFORMATION: u32 = 0x0000_0040;
const IDI_APPLICATION: usize = 32512;

const HKEY_CURRENT_USER: isize = -2_147_483_647;
const KEY_READ: u32 = 0x0002_0019;
const KEY_SET_VALUE: u32 = 0x0002;
const REG_SZ: u32 = 1;
const ERROR_SUCCESS: i32 = 0;

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "ForwardClash";
const LEGACY_RUN_VALUE: &str = "LanLink";

const CMD_OPEN_UI: usize = 1001;
const CMD_QUIT: usize = 1002;

struct TrayState {
    app: Arc<App>,
}

static STATE: OnceLock<TrayState> = OnceLock::new();
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static WEB_UI_LAUNCH: Mutex<Option<Instant>> = Mutex::new(None);

#[repr(C)]
struct Guid {
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Msg {
    hwnd: *mut c_void,
    message: u32,
    w_param: usize,
    l_param: isize,
    time: u32,
    pt: Point,
}

type WndProc = unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize;

#[repr(C)]
struct WndClassW {
    style: u32,
    lpfn_wnd_proc: WndProc,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: *mut c_void,
    h_icon: *mut c_void,
    h_cursor: *mut c_void,
    hbr_background: *mut c_void,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
}

#[repr(C)]
struct NotifyIconDataW {
    cb_size: u32,
    h_wnd: *mut c_void,
    u_id: u32,
    u_flags: u32,
    u_callback_message: u32,
    h_icon: *mut c_void,
    sz_tip: [u16; 128],
    dw_state: u32,
    dw_state_mask: u32,
    sz_info: [u16; 256],
    u_timeout_or_version: u32,
    sz_info_title: [u16; 64],
    dw_info_flags: u32,
    guid_item: Guid,
    h_balloon_icon: *mut c_void,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(module_name: *const u16) -> *mut c_void;
}

type EnumWindowsProc = unsafe extern "system" fn(hwnd: *mut c_void, l_param: isize) -> i32;

#[link(name = "user32")]
extern "system" {
    fn AppendMenuW(menu: *mut c_void, flags: u32, new_item_id: usize, new_item: *const u16) -> i32;
    fn EnumWindows(callback: Option<EnumWindowsProc>, l_param: isize) -> i32;
    fn GetClassNameW(hwnd: *mut c_void, buffer: *mut u16, max_count: i32) -> i32;
    fn GetWindowTextW(hwnd: *mut c_void, buffer: *mut u16, max_count: i32) -> i32;
    fn CreateIconFromResourceEx(
        presbits: *const u8,
        res_size: u32,
        icon: i32,
        ver: u32,
        cx_desired: i32,
        cy_desired: i32,
        flags: u32,
    ) -> *mut c_void;
    fn CreatePopupMenu() -> *mut c_void;
    fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: *mut c_void,
        menu: *mut c_void,
        instance: *mut c_void,
        param: *mut c_void,
    ) -> *mut c_void;
    fn DefWindowProcW(hwnd: *mut c_void, msg: u32, w_param: usize, l_param: isize) -> isize;
    fn DestroyMenu(menu: *mut c_void) -> i32;
    fn DestroyWindow(hwnd: *mut c_void) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn GetCursorPos(point: *mut Point) -> i32;
    fn GetMessageW(msg: *mut Msg, hwnd: *mut c_void, min: u32, max: u32) -> i32;
    fn IsIconic(hwnd: *mut c_void) -> i32;
    fn IsWindowVisible(hwnd: *mut c_void) -> i32;
    fn LoadIconW(instance: *mut c_void, icon_name: *const u16) -> *mut c_void;
    fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    fn PostMessageW(hwnd: *mut c_void, msg: u32, w_param: usize, l_param: isize) -> i32;
    fn PostQuitMessage(exit_code: i32);
    fn RegisterClassW(wnd_class: *const WndClassW) -> u16;
    fn RegisterHotKey(hwnd: *mut c_void, id: i32, fs_modifiers: u32, vk: u32) -> i32;
    fn UnregisterHotKey(hwnd: *mut c_void, id: i32) -> i32;
    fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
    fn ShowWindow(hwnd: *mut c_void, cmd_show: i32) -> i32;
    fn TrackPopupMenu(
        menu: *mut c_void,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        hwnd: *mut c_void,
        rect: *const c_void,
    ) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(
        hwnd: *mut c_void,
        operation: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show_cmd: i32,
    ) -> isize;
    fn Shell_NotifyIconW(message: u32, data: *const NotifyIconDataW) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    fn RegCloseKey(key: isize) -> i32;
    fn RegDeleteValueW(key: isize, value_name: *const u16) -> i32;
    fn RegOpenKeyExW(
        key: isize,
        sub_key: *const u16,
        options: u32,
        desired: u32,
        result: *mut isize,
    ) -> i32;
    fn RegQueryValueExW(
        key: isize,
        value_name: *const u16,
        reserved: *mut u32,
        kind: *mut u32,
        data: *mut u8,
        data_len: *mut u32,
    ) -> i32;
    fn RegSetValueExW(
        key: isize,
        value_name: *const u16,
        reserved: u32,
        kind: u32,
        data: *const u8,
        data_len: u32,
    ) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn fill_tip(buf: &mut [u16; 128], text: &str) {
    for (dst, src) in buf.iter_mut().zip(text.encode_utf16().take(127)) {
        *dst = src;
    }
}

fn load_app_icon(size: i32) -> *mut c_void {
    // SAFETY: ICON_PNG is embedded valid PNG data; CreateIconFromResourceEx accepts PNG frames.
    unsafe {
        let icon = CreateIconFromResourceEx(
            ICON_PNG.as_ptr(),
            ICON_PNG.len() as u32,
            1,
            0x0003_0000,
            size,
            size,
            0,
        );
        if icon.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION as *const u16)
        } else {
            icon
        }
    }
}

fn notify_icon(hwnd: *mut c_void, h_icon: *mut c_void) -> NotifyIconDataW {
    let mut tip = [0u16; 128];
    fill_tip(&mut tip, "ForwardClash");
    NotifyIconDataW {
        cb_size: std::mem::size_of::<NotifyIconDataW>() as u32,
        h_wnd: hwnd,
        u_id: 1,
        u_flags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        u_callback_message: WM_TRAY,
        h_icon,
        sz_tip: tip,
        dw_state: 0,
        dw_state_mask: 0,
        sz_info: [0u16; 256],
        u_timeout_or_version: 0,
        sz_info_title: [0u16; 64],
        dw_info_flags: 0,
        guid_item: Guid {
            d1: 0,
            d2: 0,
            d3: 0,
            d4: [0; 8],
        },
        h_balloon_icon: null_mut(),
    }
}

fn open_shell(target: &str) {
    let op = wide("open");
    let file = wide(target);
    // SAFETY: valid nul-terminated UTF-16 strings passed to ShellExecuteW.
    unsafe {
        ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

struct WebWindowSearch {
    found: *mut c_void,
}

unsafe extern "system" fn find_web_window(hwnd: *mut c_void, l_param: isize) -> i32 {
    let search = &mut *(l_param as *mut WebWindowSearch);
    // SAFETY: EnumWindows passes a live top-level handle and our own search struct.
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    let mut class = [0u16; 64];
    let class_len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
    if class_len <= 0 {
        return 1;
    }
    let class = String::from_utf16_lossy(&class[..class_len as usize]);
    if class != "Chrome_WidgetWin_1" && class != "MozillaWindowClass" {
        return 1;
    }
    let mut title = [0u16; 256];
    let title_len = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
    if title_len <= 0 {
        return 1;
    }
    let title = String::from_utf16_lossy(&title[..title_len as usize]);
    if title.starts_with("ForwardClash") {
        search.found = hwnd;
        return 0;
    }
    1
}

fn web_window() -> *mut c_void {
    let mut search = WebWindowSearch { found: null_mut() };
    // SAFETY: callback only reads the window and writes to the stack-owned search value.
    unsafe {
        EnumWindows(Some(find_web_window), &mut search as *mut _ as isize);
    }
    search.found
}

fn focus_web_ui() -> bool {
    let hwnd = web_window();
    if hwnd.is_null() {
        return false;
    }
    // SAFETY: hwnd came from EnumWindows and is used on the tray thread.
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        } else {
            ShowWindow(hwnd, SW_SHOW);
        }
        SetForegroundWindow(hwnd);
    }
    true
}

fn is_routed_url(url: &str) -> bool {
    let query = url
        .split('#')
        .next()
        .unwrap_or(url)
        .split_once('?')
        .map(|(_, q)| q)
        .unwrap_or("");
    query.split('&').any(|pair| {
        let key = pair.split('=').next().unwrap_or("");
        matches!(key, "tab" | "shelf" | "palette")
    })
}

pub fn open_desktop_app(url: &str) {
    if super::desktop::request_show() {
        return;
    }
    let routed = is_routed_url(url);
    if !routed && focus_web_ui() {
        return;
    }
    {
        let mut last = WEB_UI_LAUNCH.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = *last {
            if at.elapsed() < Duration::from_millis(1200) {
                return;
            }
        }
        *last = Some(Instant::now());
    }
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    for env_var in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
        if let Ok(base) = std::env::var(env_var) {
            let root = std::path::Path::new(&base);
            candidates.push(root.join(r"Microsoft\Edge\Application\msedge.exe"));
            candidates.push(root.join(r"Google\Chrome\Application\chrome.exe"));
        }
    }
    for browser in candidates {
        if browser.exists()
            && std::process::Command::new(&browser)
                .arg(format!("--app={url}"))
                .arg("--window-size=1220,780")
                .spawn()
                .is_ok()
        {
            return;
        }
    }
    open_shell(url);
}

fn fill_wide_slice(buf: &mut [u16], text: &str) {
    buf.fill(0);
    let max = buf.len().saturating_sub(1);
    for (dst, src) in buf.iter_mut().zip(text.encode_utf16().take(max)) {
        *dst = src;
    }
}

pub fn show_toast(title: &str, body: &str) {
    let hwnd = TRAY_HWND.load(Ordering::Relaxed) as *mut c_void;
    if hwnd.is_null() {
        return;
    }
    let Some(state) = STATE.get() else {
        return;
    };
    if !state.app.state.prefs().desktop_notifications {
        return;
    }
    let mut nid = notify_icon(hwnd, null_mut());
    nid.u_flags = NIF_INFO;
    fill_wide_slice(&mut nid.sz_info_title, title);
    fill_wide_slice(&mut nid.sz_info, body);
    // SAFETY: updates tray notification balloon on registered TRAY_HWND.
    unsafe {
        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

pub fn show_info(title: &str, body: &str) {
    let t = wide(title);
    let b = wide(body);
    // SAFETY: valid nul-terminated UTF-16 strings passed to MessageBoxW.
    unsafe {
        MessageBoxW(
            null_mut(),
            b.as_ptr(),
            t.as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

pub fn is_startup_enabled() -> bool {
    let subkey = wide(RUN_SUBKEY);
    let name = wide(RUN_VALUE);
    let mut key: isize = 0;
    // SAFETY: Win32 registry query with valid UTF-16 pointers and closed handle.
    unsafe {
        let open_err = RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key);
        if open_err != ERROR_SUCCESS {
            return false;
        }
        let status = RegQueryValueExW(
            key,
            name.as_ptr(),
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        );
        RegCloseKey(key);
        status == ERROR_SUCCESS
    }
}

pub fn set_startup_enabled(enable: bool) -> std::io::Result<()> {
    let subkey = wide(RUN_SUBKEY);
    let name = wide(RUN_VALUE);
    let legacy = wide(LEGACY_RUN_VALUE);
    let mut key: isize = 0;
    // SAFETY: Win32 registry write/delete under HKCU with valid pointers and closed handle.
    unsafe {
        let open_err = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut key,
        );
        if open_err != ERROR_SUCCESS {
            return Err(std::io::Error::from_raw_os_error(open_err));
        }
        let _ = RegDeleteValueW(key, legacy.as_ptr());
        let res = if enable {
            let exe = std::env::current_exe()?;
            let cmd = wide(&format!("\"{}\" --minimized", exe.display()));
            let byte_len = std::mem::size_of_val(cmd.as_slice()) as u32;
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                cmd.as_ptr().cast::<u8>(),
                byte_len,
            )
        } else {
            RegDeleteValueW(key, name.as_ptr())
        };
        RegCloseKey(key);
        if res == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(std::io::Error::from_raw_os_error(res))
        }
    }
}

pub fn ensure_default_startup(data_dir: &std::path::Path) {
    let marker = data_dir.join("startup_v2");
    if marker.exists() {
        return;
    }
    let _ = std::fs::write(&marker, b"1");
    let first_time = !data_dir.join("startup_init").exists();
    if first_time {
        let _ = std::fs::write(data_dir.join("startup_init"), b"1");
    }
    if first_time || is_startup_enabled() {
        let _ = set_startup_enabled(true);
    }
}

fn local_app_url(state: &TrayState) -> String {
    format!(
        "http://127.0.0.1:{}/?t={}#{}",
        state.app.port, state.app.token, state.app.token
    )
}

fn menu_entries() -> [(&'static str, usize); 2] {
    [("Open ForwardClash", CMD_OPEN_UI), ("Quit", CMD_QUIT)]
}

fn show_menu(hwnd: *mut c_void) {
    // SAFETY: Win32 popup menu APIs on the tray window's own thread.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        for (text, id) in menu_entries() {
            let w = wide(text);
            AppendMenuW(menu, MF_STRING, id, w.as_ptr());
        }
        let mut pt = Point { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(
            menu,
            TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
    }
}

fn handle_command(cmd: usize) {
    let Some(state) = STATE.get() else { return };
    match cmd {
        CMD_OPEN_UI => open_desktop_app(&local_app_url(state)),
        CMD_QUIT => {
            let tray = TRAY_HWND.load(Ordering::Relaxed) as *mut c_void;
            // SAFETY: destroys the tray window on its owning thread to exit cleanly.
            unsafe {
                if !tray.is_null() {
                    DestroyWindow(tray);
                }
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: *mut c_void,
    msg: u32,
    w_param: usize,
    l_param: isize,
) -> isize {
    match msg {
        WM_TRAY => {
            if l_param == WM_LBUTTONUP || l_param == WM_LBUTTONDBLCLK {
                if let Some(state) = STATE.get() {
                    open_desktop_app(&local_app_url(state));
                }
            } else if l_param == WM_RBUTTONUP {
                show_menu(hwnd);
            }
            0
        }
        WM_HOTKEY => {
            if let Some(state) = STATE.get() {
                let target = if w_param == HK_SHELF as usize {
                    format!(
                        "http://127.0.0.1:{}/?shelf=1&t={}#{}",
                        state.app.port, state.app.token, state.app.token
                    )
                } else {
                    format!(
                        "http://127.0.0.1:{}/?palette=1&t={}#{}",
                        state.app.port, state.app.token, state.app.token
                    )
                };
                open_desktop_app(&target);
            }
            0
        }
        WM_COMMAND => {
            handle_command(w_param & 0xffff);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

pub fn spawn(app: Arc<App>) {
    if STATE.set(TrayState { app }).is_err() {
        return;
    }
    std::thread::spawn(move || {
        // SAFETY: runs a dedicated Win32 message loop for the tray icon on one thread.
        unsafe {
            let h_instance = GetModuleHandleW(null());
            let h_icon = load_app_icon(16);

            let class_name = wide("ForwardClashTrayClass");
            let wc = WndClassW {
                style: 0,
                lpfn_wnd_proc: wnd_proc,
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance,
                h_icon,
                h_cursor: null_mut(),
                hbr_background: null_mut(),
                lpsz_menu_name: null(),
                lpsz_class_name: class_name.as_ptr(),
            };
            RegisterClassW(&wc);
            let title = wide("ForwardClash");
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                h_instance,
                null_mut(),
            );
            if hwnd.is_null() {
                return;
            }
            TRAY_HWND.store(hwnd as isize, Ordering::Relaxed);

            let nid = notify_icon(hwnd, h_icon);
            Shell_NotifyIconW(NIM_ADD, &nid);
            // Global shortcuts: Ctrl+Alt+Space (Command Palette), Ctrl+Alt+S (Shelf).
            RegisterHotKey(hwnd, HK_PALETTE, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 0x20);
            RegisterHotKey(hwnd, HK_SHELF, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 0x53);

            let mut msg = Msg {
                hwnd: null_mut(),
                message: 0,
                w_param: 0,
                l_param: 0,
                time: 0,
                pt: Point { x: 0, y: 0 },
            };
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            UnregisterHotKey(hwnd, HK_PALETTE);
            UnregisterHotKey(hwnd, HK_SHELF);
            Shell_NotifyIconW(NIM_DELETE, &nid);
            std::process::exit(0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{is_routed_url, menu_entries, NotifyIconDataW};

    #[test]
    fn tray_routes_are_detected() {
        assert!(!is_routed_url(
            "http://127.0.0.1:8765/?t=0123456789abcdef#0123456789abcdef"
        ));
        assert!(is_routed_url(
            "http://127.0.0.1:8765/?tab=settings&t=0123456789abcdef#0123456789abcdef"
        ));
        assert!(is_routed_url(
            "http://127.0.0.1:8765/?shelf=1&t=0123456789abcdef#0123456789abcdef"
        ));
        assert!(is_routed_url(
            "http://127.0.0.1:8765/?palette=1&t=0123456789abcdef#0123456789abcdef"
        ));
    }

    #[test]
    fn tray_menu_stays_a_launcher() {
        let menu = menu_entries();
        assert_eq!(menu.len(), 2);
        assert_eq!(menu[0].0, "Open ForwardClash");
        assert_eq!(menu[1].0, "Quit");
    }

    #[test]
    fn notify_icon_data_matches_win32_layout() {
        #[cfg(target_pointer_width = "64")]
        assert_eq!(std::mem::size_of::<NotifyIconDataW>(), 976);
    }
}
