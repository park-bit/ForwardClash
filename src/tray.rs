use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::sync::{Arc, OnceLock};

use crate::{qr_svg, App};

const WM_APP: u32 = 0x8000;
const WM_TRAY: u32 = WM_APP + 1;
const WM_COMMAND: u32 = 0x0111;
const WM_DESTROY: u32 = 0x0002;
const WM_NULL: u32 = 0x0000;
const WM_LBUTTONUP: isize = 0x0202;
const WM_LBUTTONDBLCLK: isize = 0x0203;
const WM_RBUTTONUP: isize = 0x0205;

const NIM_ADD: u32 = 0x0000_0000;
const NIM_DELETE: u32 = 0x0000_0002;
const NIF_MESSAGE: u32 = 0x0000_0001;
const NIF_ICON: u32 = 0x0000_0002;
const NIF_TIP: u32 = 0x0000_0004;

const MF_STRING: u32 = 0x0000_0000;
const MF_CHECKED: u32 = 0x0000_0008;
const MF_SEPARATOR: u32 = 0x0000_0800;
const TPM_BOTTOMALIGN: u32 = 0x0020;
const TPM_RIGHTBUTTON: u32 = 0x0002;

const SW_SHOWNORMAL: i32 = 1;
const MB_OK: u32 = 0x0000_0000;
const MB_ICONINFORMATION: u32 = 0x0000_0040;
const IDI_APPLICATION: usize = 32512;

const HKEY_CURRENT_USER: isize = -2_147_483_647;
const KEY_READ: u32 = 0x0002_0019;
const KEY_SET_VALUE: u32 = 0x0000_0002;
const REG_SZ: u32 = 1;
const ERROR_SUCCESS: i32 = 0;

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "LanLink";

const CMD_OPEN_UI: usize = 1001;
const CMD_SHOW_QR: usize = 1002;
const CMD_OPEN_RECEIVED: usize = 1003;
const CMD_OPEN_SEND: usize = 1004;
const CMD_MIRROR: usize = 1005;
const CMD_STARTUP: usize = 1006;
const CMD_QUIT: usize = 1007;

struct TrayState {
    app: Arc<App>,
    url: String,
}

static STATE: OnceLock<TrayState> = OnceLock::new();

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

#[link(name = "user32")]
extern "system" {
    fn AppendMenuW(menu: *mut c_void, flags: u32, new_item_id: usize, new_item: *const u16) -> i32;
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
    fn LoadIconW(instance: *mut c_void, icon_name: *const u16) -> *mut c_void;
    fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    fn PostMessageW(hwnd: *mut c_void, msg: u32, w_param: usize, l_param: isize) -> i32;
    fn PostQuitMessage(exit_code: i32);
    fn RegisterClassW(wnd_class: *const WndClassW) -> u16;
    fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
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
    ) -> *mut c_void;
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

fn notify_icon(hwnd: *mut c_void, h_icon: *mut c_void) -> NotifyIconDataW {
    let mut tip = [0u16; 128];
    fill_tip(&mut tip, "LanLink");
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
        let res = if enable {
            let exe = std::env::current_exe()?;
            let cmd = wide(&format!("\"{}\"", exe.display()));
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

fn open_pair_qr(state: &TrayState) {
    let svg = qr_svg(&state.url);
    let html = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>LanLink Pairing</title>\
        <style>body{{font:15px/1.5 system-ui,sans-serif;max-width:480px;margin:48px auto;\
        padding:0 20px;text-align:center;color:#111}}code{{background:#f2f2f7;\
        padding:4px 8px;border-radius:6px;word-break:break-all;display:inline-block}}</style>\
        <h2>Scan with your phone</h2>{svg}<p><a href=\"{0}\"><code>{0}</code></a></p>\
        <p>Token: <code>{1}</code></p><p>Received: <code>{2}</code><br>Send: <code>{3}</code></p>",
        state.url,
        state.app.token,
        state.app.inbox.display(),
        state.app.outbox.display(),
    );
    let file = state.app.data_dir.join("pair.html");
    if std::fs::write(&file, html).is_ok() {
        open_shell(&file.to_string_lossy());
    } else {
        open_shell(&state.url);
    }
}

fn launch_mirror(app: Arc<App>) {
    std::thread::spawn(move || {
        if let Err(msg) = crate::mirror::launch_auto(app.last_phone_ip().as_deref()) {
            show_info("LanLink Mirror", &msg);
        }
    });
}

fn show_menu(hwnd: *mut c_void) {
    // SAFETY: Win32 popup menu APIs on the tray window's own thread.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let startup_flags = if is_startup_enabled() {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        };

        let items = [
            (MF_STRING, CMD_OPEN_UI, "Open LanLink in browser"),
            (MF_STRING, CMD_SHOW_QR, "Show QR code (pair phone)"),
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

fn handle_command(hwnd: *mut c_void, cmd: usize) {
    let Some(state) = STATE.get() else { return };
    match cmd {
        CMD_OPEN_UI => open_shell(&state.url),
        CMD_SHOW_QR => open_pair_qr(state),
        CMD_OPEN_RECEIVED => open_shell(&state.app.inbox.to_string_lossy()),
        CMD_OPEN_SEND => open_shell(&state.app.outbox.to_string_lossy()),
        CMD_MIRROR => launch_mirror(state.app.clone()),
        CMD_STARTUP => {
            if let Err(e) = set_startup_enabled(!is_startup_enabled()) {
                let msg = format!("Could not update startup setting: {e}");
                show_info("LanLink Startup", &msg);
            }
        }
        CMD_QUIT => {
            // SAFETY: destroys the tray window on its owning thread to exit the loop.
            unsafe {
                DestroyWindow(hwnd);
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
            if l_param == WM_RBUTTONUP || l_param == WM_LBUTTONUP {
                show_menu(hwnd);
            } else if l_param == WM_LBUTTONDBLCLK {
                if let Some(state) = STATE.get() {
                    open_shell(&state.url);
                }
            }
            0
        }
        WM_COMMAND => {
            handle_command(hwnd, w_param & 0xffff);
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
        // SAFETY: runs a dedicated Win32 message loop for the tray icon on one thread.
        unsafe {
            let h_instance = GetModuleHandleW(null());
            let class_name = wide("LanLinkTrayClass");
            let h_icon = LoadIconW(null_mut(), IDI_APPLICATION as *const u16);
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
            let title = wide("LanLink");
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
            let nid = notify_icon(hwnd, h_icon);
            Shell_NotifyIconW(NIM_ADD, &nid);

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
            Shell_NotifyIconW(NIM_DELETE, &nid);
            std::process::exit(0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::NotifyIconDataW;

    #[test]
    fn notify_icon_data_matches_win32_layout() {
        #[cfg(target_pointer_width = "64")]
        assert_eq!(std::mem::size_of::<NotifyIconDataW>(), 976);
    }
}
