use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::devices::DeviceView;
use crate::{qr_svg, App};

const ICON_PNG: &[u8] = include_bytes!("icon.png");

const WM_APP: u32 = 0x8000;
const WM_TRAY: u32 = WM_APP + 1;
const WM_DEVICES_UPDATED: u32 = WM_APP + 2;
const WM_COMMAND: u32 = 0x0111;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_SETFONT: u32 = 0x0030;
const WM_SETICON: u32 = 0x0080;
const WM_DRAWITEM: u32 = 0x002B;
const WM_CTLCOLORSTATIC: u32 = 0x0138;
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
const MF_CHECKED: u32 = 0x0000_0008;
const MF_SEPARATOR: u32 = 0x0000_0800;
const TPM_BOTTOMALIGN: u32 = 0x0020;
const TPM_RIGHTBUTTON: u32 = 0x0002;

const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_OVERLAPPED: u32 = 0x0000_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const BS_OWNERDRAW: u32 = 0x0000_000B;
const SS_LEFT: u32 = 0x0000_0000;
const ODS_SELECTED: u32 = 0x0001;
const ODS_FOCUS: u32 = 0x0010;

const DT_LEFT: u32 = 0x0000_0000;
const DT_CENTER: u32 = 0x0000_0001;
const DT_VCENTER: u32 = 0x0000_0004;
const DT_SINGLELINE: u32 = 0x0000_0020;

const SW_HIDE: i32 = 0;
const SW_SHOWNORMAL: i32 = 1;
const SW_SHOW: i32 = 5;
const SW_RESTORE: i32 = 9;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const SPI_GETWORKAREA: u32 = 0x0030;
const TRANSPARENT: i32 = 1;
const PS_SOLID: i32 = 0;
const FW_NORMAL: i32 = 400;
const FW_SEMIBOLD: i32 = 600;
const DEFAULT_CHARSET: u32 = 1;
const CLEARTYPE_QUALITY: u32 = 5;
const MB_OK: u32 = 0x0000_0000;
const MB_ICONINFORMATION: u32 = 0x0000_0040;
const IDI_APPLICATION: usize = 32512;
const ICON_SMALL: usize = 0;
const ICON_BIG: usize = 1;
const IDCANCEL: usize = 2;

const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWCP_ROUNDSMALL: u32 = 3;

const CLR_BG: u32 = 0x0010_0D0B;
const CLR_CARD: u32 = 0x001C_1613;
const CLR_BTN: u32 = 0x0022_1A16;
const CLR_BTN_DOWN: u32 = 0x0030_241F;
const CLR_BORDER: u32 = 0x0036_2B26;
const CLR_ACCENT: u32 = 0x00EB_6325;
const CLR_ACCENT_DOWN: u32 = 0x00D8_4E1D;
const CLR_ACCENT_BORDER: u32 = 0x00F6_823B;
const CLR_PENDING: u32 = 0x0038_2016;
const CLR_PENDING_DOWN: u32 = 0x004A_2B1D;
const CLR_GREEN: u32 = 0x005E_C522;
const CLR_BLUE_DOT: u32 = 0x00FA_A560;
const CLR_QUIT: u32 = 0x0015_131D;
const CLR_QUIT_DOWN: u32 = 0x001A_172D;
const CLR_QUIT_BORDER: u32 = 0x002B_265C;
const CLR_QUIT_TEXT: u32 = 0x0071_71F8;
const CLR_FG: u32 = 0x00F5_F3F1;
const CLR_MUTED: u32 = 0x00A6_958C;
const CLR_WHITE: u32 = 0x00FF_FFFF;

const HKEY_CURRENT_USER: isize = -2_147_483_647;
const KEY_READ: u32 = 0x0002_0019;
const KEY_SET_VALUE: u32 = 0x0000_0002;
const REG_SZ: u32 = 1;
const ERROR_SUCCESS: i32 = 0;

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "ForwardClash";
const LEGACY_RUN_VALUE: &str = "LanLink";

const IDC_TITLE: usize = 999;
const IDC_STATUS: usize = 1000;
const CMD_OPEN_UI: usize = 1001;
const CMD_SHOW_QR: usize = 1002;
const CMD_OPEN_RECEIVED: usize = 1003;
const CMD_OPEN_SEND: usize = 1004;
const CMD_MIRROR: usize = 1005;
const CMD_STARTUP: usize = 1006;
const CMD_HIDE: usize = 1007;
const CMD_QUIT: usize = 1008;
const IDC_DEVICES_TITLE: usize = 1009;
const CMD_DEV_0: usize = 1010;
const CMD_DEV_DISCONNECT: usize = 1013;
const CMD_DEV_REMOVE: usize = 1014;
const CMD_RING: usize = 1015;
const CMD_OPEN_TIMELINE: usize = 1016;
const CMD_OPEN_DOCTOR: usize = 1017;
const MAX_DEVICE_SLOTS: usize = 3;

struct TrayState {
    app: Arc<App>,
    url: String,
}

static STATE: OnceLock<TrayState> = OnceLock::new();
static PANEL_DEVICES: OnceLock<Mutex<Vec<DeviceView>>> = OnceLock::new();
static PANEL_NOTE: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static PANEL_HWND: AtomicIsize = AtomicIsize::new(0);
static PANEL_W: AtomicIsize = AtomicIsize::new(336);
static PANEL_H: AtomicIsize = AtomicIsize::new(500);
static BG_BRUSH: AtomicIsize = AtomicIsize::new(0);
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
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct DrawItemStruct {
    ctl_type: u32,
    ctl_id: u32,
    item_id: u32,
    item_action: u32,
    item_state: u32,
    hwnd_item: *mut c_void,
    hdc: *mut c_void,
    rc_item: Rect,
    item_data: usize,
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

#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(
        hwnd: *mut c_void,
        attribute: u32,
        value: *const c_void,
        size: u32,
    ) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike_out: u32,
        char_set: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face_name: *const u16,
    ) -> *mut c_void;
    fn CreatePen(style: i32, width: i32, color: u32) -> *mut c_void;
    fn CreateSolidBrush(color: u32) -> *mut c_void;
    fn DeleteObject(object: *mut c_void) -> i32;
    fn LineTo(hdc: *mut c_void, x: i32, y: i32) -> i32;
    fn MoveToEx(hdc: *mut c_void, x: i32, y: i32, prev: *mut Point) -> i32;
    fn RoundRect(
        hdc: *mut c_void,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        width: i32,
        height: i32,
    ) -> i32;
    fn SelectObject(hdc: *mut c_void, object: *mut c_void) -> *mut c_void;
    fn Ellipse(hdc: *mut c_void, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
    fn SetTextColor(hdc: *mut c_void, color: u32) -> u32;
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
    fn DrawTextW(
        hdc: *mut c_void,
        text: *const u16,
        count: i32,
        rect: *mut Rect,
        format: u32,
    ) -> i32;
    fn EnableWindow(hwnd: *mut c_void, enable: i32) -> i32;
    fn FillRect(hdc: *mut c_void, rect: *const Rect, brush: *mut c_void) -> i32;
    fn GetCursorPos(point: *mut Point) -> i32;
    fn GetDlgCtrlID(hwnd: *mut c_void) -> i32;
    fn GetDlgItem(dlg: *mut c_void, id: i32) -> *mut c_void;
    fn GetDpiForWindow(hwnd: *mut c_void) -> u32;
    fn GetMessageW(msg: *mut Msg, hwnd: *mut c_void, min: u32, max: u32) -> i32;
    fn InvalidateRect(hwnd: *mut c_void, rect: *const Rect, erase: i32) -> i32;
    fn IsDialogMessageW(dlg: *mut c_void, msg: *const Msg) -> i32;
    fn IsIconic(hwnd: *mut c_void) -> i32;
    fn IsWindowVisible(hwnd: *mut c_void) -> i32;
    fn LoadIconW(instance: *mut c_void, icon_name: *const u16) -> *mut c_void;
    fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    fn PostMessageW(hwnd: *mut c_void, msg: u32, w_param: usize, l_param: isize) -> i32;
    fn PostQuitMessage(exit_code: i32);
    fn RegisterClassW(wnd_class: *const WndClassW) -> u16;
    fn RegisterHotKey(hwnd: *mut c_void, id: i32, fs_modifiers: u32, vk: u32) -> i32;
    fn UnregisterHotKey(hwnd: *mut c_void, id: i32) -> i32;
    fn SendMessageW(hwnd: *mut c_void, msg: u32, w_param: usize, l_param: isize) -> isize;
    fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
    fn SetWindowPos(
        hwnd: *mut c_void,
        insert_after: *mut c_void,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> i32;
    fn SetWindowTextW(hwnd: *mut c_void, text: *const u16) -> i32;
    fn ShowWindow(hwnd: *mut c_void, cmd_show: i32) -> i32;
    fn SystemParametersInfoW(
        ui_action: u32,
        ui_param: u32,
        pv_param: *mut Rect,
        f_win_ini: u32,
    ) -> i32;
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

fn current_url(state: &TrayState) -> String {
    let ip = state
        .app
        .last_phone_ip()
        .as_deref()
        .and_then(crate::lan_ip_for)
        .or_else(crate::lan_ip)
        .unwrap_or_else(|| state.app.lan_ip.clone());
    format!("http://{ip}:{}/#{}", state.app.port, state.app.token)
}

fn open_pair_qr(state: &TrayState) {
    let url = current_url(state);
    let svg = qr_svg(&url);
    let html = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>ForwardClash Pairing</title>\
        <style>body{{font:15px/1.5 system-ui,sans-serif;background:#0b0d10;color:#f1f3f5;\
        margin:0;padding:40px 20px;display:grid;place-items:center}}\
        .box{{max-width:460px;width:100%;background:#13161c;border:1px solid #262b36;\
        border-radius:8px;padding:24px;text-align:center}}\
        h2{{margin:0 0 14px;font-size:18px}}svg{{border-radius:6px}}\
        code{{background:#161a22;border:1px solid #262b36;padding:4px 8px;border-radius:6px;\
        word-break:break-all;display:inline-block;color:#f1f3f5}}a{{color:#60a5fa}}</style>\
        <div class=\"box\"><h2>Scan with your phone</h2>{svg}\
        <p><a href=\"{0}\"><code>{0}</code></a></p><p>Token: <code>{1}</code></p>\
        <p>Received: <code>{2}</code><br>Send: <code>{3}</code></p></div>",
        url,
        state.app.token,
        state.app.inbox.display(),
        state.app.outbox.display(),
    );
    let file = state.app.data_dir.join("pair.html");
    if std::fs::write(&file, html).is_ok() {
        open_shell(&file.to_string_lossy());
    } else {
        open_shell(&url);
    }
}

fn launch_mirror(app: Arc<App>) {
    std::thread::spawn(move || {
        if let Err(msg) = crate::mirror::launch_auto(app.last_phone_ip().as_deref()) {
            show_info("ForwardClash Mirror", &msg);
        }
    });
}

fn devices_cache() -> &'static Mutex<Vec<DeviceView>> {
    PANEL_DEVICES.get_or_init(|| Mutex::new(Vec::new()))
}

fn panel_note() -> &'static Mutex<Option<String>> {
    PANEL_NOTE.get_or_init(|| Mutex::new(None))
}

pub fn notify_devices_changed() {
    let hwnd = PANEL_HWND.load(Ordering::Relaxed) as *mut c_void;
    if !hwnd.is_null() {
        // SAFETY: posting custom message to the tray panel HWND is thread-safe.
        unsafe {
            PostMessageW(hwnd, WM_DEVICES_UPDATED, 0, 0);
        }
    }
}

fn connect_device_slot(slot: usize) {
    let Some(state) = STATE.get() else { return };
    let selected = crate::lock(devices_cache()).get(slot).cloned();
    let Some(dev) = selected else { return };

    *crate::lock(panel_note()) = Some(format!("Connecting {}...", dev.name));
    let panel = PANEL_HWND.load(Ordering::Relaxed) as *mut c_void;
    if !panel.is_null() {
        refresh_panel(panel);
    }

    let app = state.app.clone();
    std::thread::spawn(move || {
        let msg = match crate::devices::connect_by_id(&app, &dev.id) {
            Ok(updated) => format!("Connected: {}", updated.name),
            Err(err) => err,
        };
        *crate::lock(panel_note()) = Some(msg);
        notify_devices_changed();
    });
}

fn manage_primary_device(remove: bool) {
    let Some(state) = STATE.get() else { return };
    let devs = crate::devices::snapshot(&state.app);
    let active_ip = state.app.last_phone_ip();
    let target = devs
        .iter()
        .find(|d| active_ip.is_some() && d.ip == active_ip)
        .or_else(|| devs.first())
        .cloned();
    let Some(dev) = target else { return };

    let verb = if remove { "Removing" } else { "Disconnecting" };
    *crate::lock(panel_note()) = Some(format!("{verb} {}...", dev.name));
    let panel = PANEL_HWND.load(Ordering::Relaxed) as *mut c_void;
    if !panel.is_null() {
        refresh_panel(panel);
    }

    let app = state.app.clone();
    std::thread::spawn(move || {
        let msg = if remove {
            match crate::devices::remove_by_id(&app, &dev.id) {
                Ok(name) => format!("Removed: {name}"),
                Err(err) => err,
            }
        } else {
            match crate::devices::disconnect_by_id(&app, &dev.id) {
                Ok(d) => format!("Disconnected: {}", d.name),
                Err(err) => err,
            }
        };
        *crate::lock(panel_note()) = Some(msg);
        notify_devices_changed();
    });
}

fn show_menu(hwnd: *mut c_void) {
    // SAFETY: Win32 popup menu APIs on the tray window's own thread.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        if let Some(state) = STATE.get() {
            let devs = crate::devices::snapshot(&state.app);
            *crate::lock(devices_cache()) = devs.clone();
            if !devs.is_empty() {
                for (i, dev) in devs.iter().take(MAX_DEVICE_SLOTS).enumerate() {
                    let w = wide(&dev.display_label());
                    AppendMenuW(menu, MF_STRING, CMD_DEV_0 + i, w.as_ptr());
                }
                let primary = &devs[0].name;
                let disc_w = wide(&format!("Disconnect {primary}"));
                let rem_w = wide(&format!("Remove {primary}"));
                AppendMenuW(menu, MF_STRING, CMD_DEV_DISCONNECT, disc_w.as_ptr());
                AppendMenuW(menu, MF_STRING, CMD_DEV_REMOVE, rem_w.as_ptr());
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            }
        }
        let startup_flags = if is_startup_enabled() {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        };

        let items = [
            (MF_STRING, CMD_OPEN_UI, "Open ForwardClash"),
            (MF_STRING, CMD_SHOW_QR, "Show QR code (pair phone)"),
            (MF_STRING, CMD_RING, "Ring phone (Find my phone)"),
            (MF_STRING, CMD_OPEN_TIMELINE, "Timeline and history"),
            (MF_STRING, CMD_OPEN_DOCTOR, "Connection Doctor"),
            (
                MF_STRING,
                CMD_OPEN_RECEIVED,
                "Open received folder (from phone)",
            ),
            (MF_STRING, CMD_OPEN_SEND, "Open send folder (for phone)"),
            (MF_STRING, CMD_MIRROR, "Mirror phone screen (scrcpy)"),
            (MF_SEPARATOR, 0, ""),
            (startup_flags, CMD_STARTUP, "Run on Windows startup"),
            (MF_SEPARATOR, 0, ""),
            (MF_STRING, CMD_QUIT, "Quit"),
        ];
        for (flags, id, text) in items {
            if flags == MF_SEPARATOR {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            } else {
                let w = wide(text);
                AppendMenuW(menu, flags, id, w.as_ptr());
            }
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

fn scale(dpi: i32, px: i32) -> i32 {
    (px * dpi) / 96
}

fn make_font(dpi: i32, px: i32, weight: i32) -> *mut c_void {
    let face = wide("Segoe UI");
    // SAFETY: valid font parameters and static string pointer.
    unsafe {
        CreateFontW(
            -scale(dpi, px),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            0,
            0,
            CLEARTYPE_QUALITY,
            0,
            face.as_ptr(),
        )
    }
}

fn button_label(id: usize) -> &'static str {
    match id {
        CMD_DEV_DISCONNECT => "Disconnect",
        CMD_DEV_REMOVE => "Remove",
        CMD_OPEN_UI => "Open ForwardClash",
        CMD_SHOW_QR => "Show pairing QR code",
        CMD_OPEN_RECEIVED => "Open received folder",
        CMD_OPEN_SEND => "Open send folder",
        CMD_MIRROR => "Mirror phone screen",
        CMD_STARTUP => "Run on Windows startup",
        CMD_HIDE => "Hide",
        CMD_QUIT => "Quit",
        _ => "",
    }
}

struct ControlSpec<'a> {
    class: &'a str,
    text: &'a str,
    style: u32,
    id: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    font: *mut c_void,
}

fn add_control(parent: *mut c_void, h_instance: *mut c_void, spec: ControlSpec<'_>) {
    let cls = wide(spec.class);
    let txt = wide(spec.text);
    // SAFETY: creates a child control on the parent window and assigns a valid font handle.
    unsafe {
        let ctrl = CreateWindowExW(
            0,
            cls.as_ptr(),
            txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | spec.style,
            spec.x,
            spec.y,
            spec.w,
            spec.h,
            parent,
            spec.id as *mut c_void,
            h_instance,
            null_mut(),
        );
        if !ctrl.is_null() && !spec.font.is_null() {
            SendMessageW(ctrl, WM_SETFONT, spec.font as usize, 1);
        }
    }
}

fn build_panel(
    h_instance: *mut c_void,
    h_icon_big: *mut c_void,
    h_icon_small: *mut c_void,
) -> *mut c_void {
    let class_name = wide("ForwardClashPanelClass");
    // SAFETY: registers dark panel window class and creates owner-drawn rounded-square controls.
    unsafe {
        let bg = CreateSolidBrush(CLR_BG);
        BG_BRUSH.store(bg as isize, Ordering::Relaxed);
        let wc = WndClassW {
            style: 0,
            lpfn_wnd_proc: panel_proc,
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance,
            h_icon: h_icon_big,
            h_cursor: null_mut(),
            hbr_background: bg,
            lpsz_menu_name: null(),
            lpsz_class_name: class_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let title = wide("ForwardClash");
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            0,
            0,
            340,
            416,
            null_mut(),
            null_mut(),
            h_instance,
            null_mut(),
        );
        if hwnd.is_null() {
            return null_mut();
        }
        let dark: i32 = 1;
        let corner: u32 = DWMWCP_ROUNDSMALL;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast::<c_void>(),
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
        );
        SendMessageW(hwnd, WM_SETICON, ICON_BIG, h_icon_big as isize);
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL, h_icon_small as isize);

        let dpi = GetDpiForWindow(hwnd).max(96) as i32;
        let title_font = make_font(dpi, 18, FW_SEMIBOLD);
        let body_font = make_font(dpi, 14, FW_NORMAL);

        let pad = scale(dpi, 16);
        let cw = scale(dpi, 288);
        let mut y = scale(dpi, 14);

        add_control(
            hwnd,
            h_instance,
            ControlSpec {
                class: "STATIC",
                text: "ForwardClash",
                style: SS_LEFT,
                id: IDC_TITLE,
                x: pad,
                y,
                w: cw,
                h: scale(dpi, 24),
                font: title_font,
            },
        );
        y += scale(dpi, 28);

        add_control(
            hwnd,
            h_instance,
            ControlSpec {
                class: "STATIC",
                text: "Ready",
                style: SS_LEFT,
                id: IDC_STATUS,
                x: pad,
                y,
                w: cw,
                h: scale(dpi, 36),
                font: body_font,
            },
        );
        y += scale(dpi, 42);

        add_control(
            hwnd,
            h_instance,
            ControlSpec {
                class: "STATIC",
                text: "Devices (click to connect)",
                style: SS_LEFT,
                id: IDC_DEVICES_TITLE,
                x: pad,
                y,
                w: cw,
                h: scale(dpi, 18),
                font: body_font,
            },
        );

        for slot in 0..MAX_DEVICE_SLOTS {
            add_control(
                hwnd,
                h_instance,
                ControlSpec {
                    class: "BUTTON",
                    text: "",
                    style: BS_OWNERDRAW | WS_TABSTOP,
                    id: CMD_DEV_0 + slot,
                    x: pad,
                    y,
                    w: cw,
                    h: scale(dpi, 34),
                    font: body_font,
                },
            );
        }

        let btn_h = scale(dpi, 34);
        let gap = scale(dpi, 8);
        let half = (cw - gap) / 2;
        add_control(
            hwnd,
            h_instance,
            ControlSpec {
                class: "BUTTON",
                text: button_label(CMD_DEV_DISCONNECT),
                style: BS_OWNERDRAW | WS_TABSTOP,
                id: CMD_DEV_DISCONNECT,
                x: pad,
                y,
                w: half,
                h: scale(dpi, 30),
                font: body_font,
            },
        );
        add_control(
            hwnd,
            h_instance,
            ControlSpec {
                class: "BUTTON",
                text: button_label(CMD_DEV_REMOVE),
                style: BS_OWNERDRAW | WS_TABSTOP,
                id: CMD_DEV_REMOVE,
                x: pad + half + gap,
                y,
                w: half,
                h: scale(dpi, 30),
                font: body_font,
            },
        );
        let buttons = [
            CMD_OPEN_UI,
            CMD_SHOW_QR,
            CMD_OPEN_RECEIVED,
            CMD_OPEN_SEND,
            CMD_MIRROR,
        ];
        for id in buttons {
            add_control(
                hwnd,
                h_instance,
                ControlSpec {
                    class: "BUTTON",
                    text: button_label(id),
                    style: BS_OWNERDRAW | WS_TABSTOP,
                    id,
                    x: pad,
                    y,
                    w: cw,
                    h: btn_h,
                    font: body_font,
                },
            );
        }

        add_control(
            hwnd,
            h_instance,
            ControlSpec {
                class: "BUTTON",
                text: button_label(CMD_STARTUP),
                style: BS_OWNERDRAW | WS_TABSTOP,
                id: CMD_STARTUP,
                x: pad,
                y,
                w: cw,
                h: scale(dpi, 28),
                font: body_font,
            },
        );

        let half = (cw - gap) / 2;
        add_control(
            hwnd,
            h_instance,
            ControlSpec {
                class: "BUTTON",
                text: button_label(CMD_HIDE),
                style: BS_OWNERDRAW | WS_TABSTOP,
                id: CMD_HIDE,
                x: pad,
                y,
                w: half,
                h: btn_h,
                font: body_font,
            },
        );
        add_control(
            hwnd,
            h_instance,
            ControlSpec {
                class: "BUTTON",
                text: button_label(CMD_QUIT),
                style: BS_OWNERDRAW | WS_TABSTOP,
                id: CMD_QUIT,
                x: pad + half + gap,
                y,
                w: half,
                h: btn_h,
                font: body_font,
            },
        );

        layout_panel(hwnd, 0);
        hwnd
    }
}

unsafe fn layout_panel(hwnd: *mut c_void, device_count: usize) {
    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
    let pad = scale(dpi, 16);
    let cw = scale(dpi, 288);
    let btn_h = scale(dpi, 34);
    let gap = scale(dpi, 8);
    let mut y = scale(dpi, 14) + scale(dpi, 28) + scale(dpi, 42);

    let dev_title = GetDlgItem(hwnd, IDC_DEVICES_TITLE as i32);
    if !dev_title.is_null() {
        SetWindowPos(
            dev_title,
            null_mut(),
            pad,
            y,
            cw,
            scale(dpi, 18),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    y += scale(dpi, 22);

    let visible_slots = device_count.clamp(1, MAX_DEVICE_SLOTS);
    for slot in 0..MAX_DEVICE_SLOTS {
        let ctrl = GetDlgItem(hwnd, (CMD_DEV_0 + slot) as i32);
        if ctrl.is_null() {
            continue;
        }
        if slot < visible_slots {
            SetWindowPos(
                ctrl,
                null_mut(),
                pad,
                y,
                cw,
                btn_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            ShowWindow(ctrl, SW_SHOW);
            EnableWindow(ctrl, if device_count == 0 && slot == 0 { 0 } else { 1 });
            InvalidateRect(ctrl, null(), 1);
            y += btn_h + gap;
        } else {
            ShowWindow(ctrl, SW_HIDE);
        }
    }

    let half = (cw - gap) / 2;
    let disc_btn = GetDlgItem(hwnd, CMD_DEV_DISCONNECT as i32);
    let rem_btn = GetDlgItem(hwnd, CMD_DEV_REMOVE as i32);
    if device_count > 0 {
        let act_h = scale(dpi, 30);
        if !disc_btn.is_null() {
            SetWindowPos(
                disc_btn,
                null_mut(),
                pad,
                y,
                half,
                act_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            ShowWindow(disc_btn, SW_SHOW);
            InvalidateRect(disc_btn, null(), 1);
        }
        if !rem_btn.is_null() {
            SetWindowPos(
                rem_btn,
                null_mut(),
                pad + half + gap,
                y,
                half,
                act_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            ShowWindow(rem_btn, SW_SHOW);
            InvalidateRect(rem_btn, null(), 1);
        }
        y += act_h + gap;
    } else {
        if !disc_btn.is_null() {
            ShowWindow(disc_btn, SW_HIDE);
        }
        if !rem_btn.is_null() {
            ShowWindow(rem_btn, SW_HIDE);
        }
    }

    y += scale(dpi, 4);
    let buttons = [
        CMD_OPEN_UI,
        CMD_SHOW_QR,
        CMD_OPEN_RECEIVED,
        CMD_OPEN_SEND,
        CMD_MIRROR,
    ];
    for id in buttons {
        let ctrl = GetDlgItem(hwnd, id as i32);
        if !ctrl.is_null() {
            SetWindowPos(
                ctrl,
                null_mut(),
                pad,
                y,
                cw,
                btn_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        y += btn_h + gap;
    }

    y += scale(dpi, 2);
    let chk = GetDlgItem(hwnd, CMD_STARTUP as i32);
    if !chk.is_null() {
        SetWindowPos(
            chk,
            null_mut(),
            pad,
            y,
            cw,
            scale(dpi, 28),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        InvalidateRect(chk, null(), 1);
    }
    y += scale(dpi, 34);

    let hide_btn = GetDlgItem(hwnd, CMD_HIDE as i32);
    if !hide_btn.is_null() {
        SetWindowPos(
            hide_btn,
            null_mut(),
            pad,
            y,
            half,
            btn_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    let quit_btn = GetDlgItem(hwnd, CMD_QUIT as i32);
    if !quit_btn.is_null() {
        SetWindowPos(
            quit_btn,
            null_mut(),
            pad + half + gap,
            y,
            half,
            btn_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    y += btn_h + pad;

    let win_w = scale(dpi, 336);
    let win_h = y + scale(dpi, 42);
    PANEL_W.store(win_w as isize, Ordering::Relaxed);
    PANEL_H.store(win_h as isize, Ordering::Relaxed);
    if IsWindowVisible(hwnd) != 0 {
        let mut area = Rect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut area, 0);
        let margin = scale(dpi, 12);
        let x = (area.right - win_w - margin).max(area.left);
        let top_y = (area.bottom - win_h - margin).max(area.top);
        SetWindowPos(
            hwnd,
            null_mut(),
            x,
            top_y,
            win_w,
            win_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    } else {
        SetWindowPos(
            hwnd,
            null_mut(),
            0,
            0,
            win_w,
            win_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

unsafe fn draw_item(dis: &DrawItemStruct) {
    let id = dis.ctl_id as usize;
    let hdc = dis.hdc;
    let mut rc = Rect {
        left: dis.rc_item.left,
        top: dis.rc_item.top,
        right: dis.rc_item.right,
        bottom: dis.rc_item.bottom,
    };
    let bg = BG_BRUSH.load(Ordering::Relaxed) as *mut c_void;
    FillRect(hdc, &rc, bg);
    SetBkMode(hdc, TRANSPARENT);

    let dpi = GetDpiForWindow(dis.hwnd_item).max(96) as i32;
    let pressed = (dis.item_state & ODS_SELECTED) != 0;
    let focused = (dis.item_state & ODS_FOCUS) != 0;

    if id == CMD_STARTUP {
        let box_sz = scale(dpi, 16);
        let box_x = rc.left + scale(dpi, 2);
        let box_y = rc.top + (rc.bottom - rc.top - box_sz) / 2;
        let checked = is_startup_enabled();
        let box_fill = CreateSolidBrush(if checked { CLR_ACCENT } else { CLR_BTN });
        let box_border = CreatePen(
            PS_SOLID,
            1,
            if checked {
                CLR_ACCENT_BORDER
            } else if focused {
                CLR_FG
            } else {
                CLR_BORDER
            },
        );
        let old_b = SelectObject(hdc, box_fill);
        let old_p = SelectObject(hdc, box_border);
        let r = scale(dpi, 4);
        RoundRect(hdc, box_x, box_y, box_x + box_sz, box_y + box_sz, r, r);
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        DeleteObject(box_fill);
        DeleteObject(box_border);

        if checked {
            let tick = CreatePen(PS_SOLID, scale(dpi, 2).max(2), CLR_WHITE);
            let prev = SelectObject(hdc, tick);
            MoveToEx(
                hdc,
                box_x + scale(dpi, 4),
                box_y + scale(dpi, 8),
                null_mut(),
            );
            LineTo(hdc, box_x + scale(dpi, 7), box_y + scale(dpi, 11));
            LineTo(hdc, box_x + scale(dpi, 12), box_y + scale(dpi, 5));
            SelectObject(hdc, prev);
            DeleteObject(tick);
        }

        let mut txt_rc = Rect {
            left: box_x + box_sz + scale(dpi, 10),
            top: rc.top,
            right: rc.right,
            bottom: rc.bottom,
        };
        SetTextColor(hdc, CLR_FG);
        let w = wide(button_label(id));
        DrawTextW(
            hdc,
            w.as_ptr(),
            -1,
            &mut txt_rc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        return;
    }

    if (CMD_DEV_0..CMD_DEV_0 + MAX_DEVICE_SLOTS).contains(&id) {
        let slot = id - CMD_DEV_0;
        let maybe_dev = crate::lock(devices_cache()).get(slot).cloned();
        let (fill_c, border_c, dot_c, text_c, label) = match maybe_dev {
            Some(dev) => {
                let pending = dev.pending_pair_id.is_some() && !dev.paired;
                let fill = if pending {
                    if pressed {
                        CLR_PENDING_DOWN
                    } else {
                        CLR_PENDING
                    }
                } else if pressed {
                    CLR_BTN_DOWN
                } else {
                    CLR_BTN
                };
                let border = if pending || focused {
                    CLR_ACCENT_BORDER
                } else {
                    CLR_BORDER
                };
                let dot = if pending {
                    CLR_ACCENT
                } else if dev.paired {
                    CLR_GREEN
                } else {
                    CLR_BLUE_DOT
                };
                (fill, border, Some(dot), CLR_FG, dev.display_label())
            }
            None => (
                CLR_CARD,
                CLR_BORDER,
                None,
                CLR_MUTED,
                "Searching for phones on Wi-Fi...".to_string(),
            ),
        };

        let fill = CreateSolidBrush(fill_c);
        let border = CreatePen(PS_SOLID, 1, border_c);
        let old_b = SelectObject(hdc, fill);
        let old_p = SelectObject(hdc, border);
        let r = scale(dpi, 8);
        RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, r, r);
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        DeleteObject(fill);
        DeleteObject(border);

        let mut txt_left = rc.left + scale(dpi, 12);
        if let Some(dot) = dot_c {
            let d = scale(dpi, 8);
            let dx = rc.left + scale(dpi, 12);
            let dy = rc.top + (rc.bottom - rc.top - d) / 2;
            let dot_brush = CreateSolidBrush(dot);
            let dot_pen = CreatePen(PS_SOLID, 1, dot);
            let prev_b = SelectObject(hdc, dot_brush);
            let prev_p = SelectObject(hdc, dot_pen);
            Ellipse(hdc, dx, dy, dx + d, dy + d);
            SelectObject(hdc, prev_b);
            SelectObject(hdc, prev_p);
            DeleteObject(dot_brush);
            DeleteObject(dot_pen);
            txt_left = dx + d + scale(dpi, 10);
        }

        let mut txt_rc = Rect {
            left: txt_left,
            top: rc.top,
            right: rc.right - scale(dpi, 10),
            bottom: rc.bottom,
        };
        SetTextColor(hdc, text_c);
        let w = wide(&label);
        DrawTextW(
            hdc,
            w.as_ptr(),
            -1,
            &mut txt_rc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        return;
    }

    let (fill_c, border_c, text_c) = match id {
        CMD_OPEN_UI => (
            if pressed { CLR_ACCENT_DOWN } else { CLR_ACCENT },
            CLR_ACCENT_BORDER,
            CLR_WHITE,
        ),
        CMD_QUIT => (
            if pressed { CLR_QUIT_DOWN } else { CLR_QUIT },
            CLR_QUIT_BORDER,
            CLR_QUIT_TEXT,
        ),
        _ => (
            if pressed { CLR_BTN_DOWN } else { CLR_BTN },
            if focused {
                CLR_ACCENT_BORDER
            } else {
                CLR_BORDER
            },
            CLR_FG,
        ),
    };

    let fill = CreateSolidBrush(fill_c);
    let border = CreatePen(PS_SOLID, 1, border_c);
    let old_b = SelectObject(hdc, fill);
    let old_p = SelectObject(hdc, border);
    let r = scale(dpi, 8);
    RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, r, r);
    SelectObject(hdc, old_b);
    SelectObject(hdc, old_p);
    DeleteObject(fill);
    DeleteObject(border);

    SetTextColor(hdc, text_c);
    let w = wide(button_label(id));
    DrawTextW(
        hdc,
        w.as_ptr(),
        -1,
        &mut rc,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
}

fn hide_panel() {
    let hwnd = PANEL_HWND.load(Ordering::Relaxed) as *mut c_void;
    if !hwnd.is_null() {
        // SAFETY: valid panel HWND on the tray thread.
        unsafe {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
}

fn refresh_panel(hwnd: *mut c_void) {
    let Some(state) = STATE.get() else { return };
    let devs = crate::devices::snapshot(&state.app);
    let count = devs.len();
    *crate::lock(devices_cache()) = devs;

    let url = current_url(state);
    let base_url = url.split('#').next().unwrap_or(&state.url);
    let note = crate::lock(panel_note()).clone();
    let phone = note.unwrap_or_else(|| {
        state
            .app
            .last_phone_ip()
            .unwrap_or_else(|| "waiting for phone".into())
    });
    let status = format!("Server: {base_url}\nPhone: {phone}");
    let status_w = wide(&status);
    // SAFETY: valid child control IDs on panel HWND on the tray thread.
    unsafe {
        let label = GetDlgItem(hwnd, IDC_STATUS as i32);
        if !label.is_null() {
            SetWindowTextW(label, status_w.as_ptr());
        }
        layout_panel(hwnd, count);
    }
}

fn handle_command(cmd: usize, from_panel: bool) {
    let Some(state) = STATE.get() else { return };
    match cmd {
        CMD_OPEN_UI => {
            if from_panel {
                hide_panel();
            }
            open_desktop_app(&local_app_url(state));
        }
        CMD_SHOW_QR => {
            if from_panel {
                hide_panel();
            }
            open_pair_qr(state);
        }
        CMD_OPEN_RECEIVED => {
            if from_panel {
                hide_panel();
            }
            open_shell(&state.app.inbox.to_string_lossy());
        }
        CMD_OPEN_SEND => {
            if from_panel {
                hide_panel();
            }
            open_shell(&state.app.outbox.to_string_lossy());
        }
        CMD_MIRROR => {
            if from_panel {
                hide_panel();
            }
            launch_mirror(state.app.clone());
        }
        CMD_STARTUP => {
            if let Err(e) = set_startup_enabled(!is_startup_enabled()) {
                let msg = format!("Could not update startup setting: {e}");
                show_info("ForwardClash Startup", &msg);
            }
            let panel = PANEL_HWND.load(Ordering::Relaxed) as *mut c_void;
            if !panel.is_null() {
                refresh_panel(panel);
            }
        }
        CMD_DEV_DISCONNECT => manage_primary_device(false),
        CMD_DEV_REMOVE => manage_primary_device(true),
        CMD_RING => {
            state.app.state.enqueue_command(
                "*",
                "call.ring",
                serde_json::json!({ "durationMs": 12000 }),
            );
        }
        CMD_OPEN_TIMELINE => {
            if from_panel {
                hide_panel();
            }
            let base = format!(
                "http://127.0.0.1:{}/?tab=timeline&t={}#{}",
                state.app.port, state.app.token, state.app.token
            );
            open_desktop_app(&base);
        }
        CMD_OPEN_DOCTOR => {
            if from_panel {
                hide_panel();
            }
            let base = format!(
                "http://127.0.0.1:{}/?tab=settings&t={}#{}",
                state.app.port, state.app.token, state.app.token
            );
            open_desktop_app(&base);
        }
        CMD_HIDE | IDCANCEL => hide_panel(),
        CMD_QUIT => {
            let panel = PANEL_HWND.load(Ordering::Relaxed) as *mut c_void;
            let tray = TRAY_HWND.load(Ordering::Relaxed) as *mut c_void;
            // SAFETY: destroys tray and panel windows on their owning thread to exit cleanly.
            unsafe {
                if !panel.is_null() {
                    DestroyWindow(panel);
                }
                if !tray.is_null() {
                    DestroyWindow(tray);
                }
            }
        }
        _ => {
            if (CMD_DEV_0..CMD_DEV_0 + MAX_DEVICE_SLOTS).contains(&cmd) {
                connect_device_slot(cmd - CMD_DEV_0);
            }
        }
    }
}

unsafe extern "system" fn panel_proc(
    hwnd: *mut c_void,
    msg: u32,
    w_param: usize,
    l_param: isize,
) -> isize {
    match msg {
        WM_CLOSE => {
            ShowWindow(hwnd, SW_HIDE);
            0
        }
        WM_DEVICES_UPDATED => {
            refresh_panel(hwnd);
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = w_param as *mut c_void;
            let ctrl = l_param as *mut c_void;
            let id = GetDlgCtrlID(ctrl) as usize;
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, if id == IDC_TITLE { CLR_FG } else { CLR_MUTED });
            BG_BRUSH.load(Ordering::Relaxed)
        }
        WM_DRAWITEM => {
            if l_param != 0 {
                draw_item(&*(l_param as *const DrawItemStruct));
            }
            1
        }
        WM_COMMAND => {
            handle_command(w_param & 0xffff, true);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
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
                    hide_panel();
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
            handle_command(w_param & 0xffff, false);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

pub fn spawn(app: Arc<App>, url: String) {
    if STATE.set(TrayState { app, url }).is_err() {
        return;
    }
    std::thread::spawn(move || {
        // SAFETY: runs a dedicated Win32 message loop for the tray icon and panel on one thread.
        unsafe {
            let h_instance = GetModuleHandleW(null());
            let h_icon_small = load_app_icon(16);
            let h_icon_big = load_app_icon(32);

            let class_name = wide("ForwardClashTrayClass");
            let wc = WndClassW {
                style: 0,
                lpfn_wnd_proc: wnd_proc,
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance,
                h_icon: h_icon_small,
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
            let panel = build_panel(h_instance, h_icon_big, h_icon_small);
            PANEL_HWND.store(panel as isize, Ordering::Relaxed);

            let nid = notify_icon(hwnd, h_icon_small);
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
                if !panel.is_null() && IsDialogMessageW(panel, &msg) != 0 {
                    continue;
                }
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
    use super::{is_routed_url, DrawItemStruct, NotifyIconDataW};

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
    fn notify_icon_data_matches_win32_layout() {
        #[cfg(target_pointer_width = "64")]
        assert_eq!(std::mem::size_of::<NotifyIconDataW>(), 976);
        #[cfg(target_pointer_width = "64")]
        assert_eq!(std::mem::size_of::<DrawItemStruct>(), 64);
    }
}
