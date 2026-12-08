use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, OnceLock};

use crate::{qr_svg, App};

const ICON_PNG: &[u8] = include_bytes!("icon.png");

const WM_APP: u32 = 0x8000;
const WM_TRAY: u32 = WM_APP + 1;
const WM_COMMAND: u32 = 0x0111;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_SETFONT: u32 = 0x0030;
const WM_SETICON: u32 = 0x0080;
const WM_CTLCOLORSTATIC: u32 = 0x0138;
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

const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_OVERLAPPED: u32 = 0x0000_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const BS_PUSHBUTTON: u32 = 0x0000_0000;
const BS_AUTOCHECKBOX: u32 = 0x0000_0003;
const SS_LEFT: u32 = 0x0000_0000;

const BM_SETCHECK: u32 = 0x00F1;
const BST_UNCHECKED: usize = 0;
const BST_CHECKED: usize = 1;

const SW_HIDE: i32 = 0;
const SW_SHOWNORMAL: i32 = 1;
const SWP_NOZORDER: u32 = 0x0004;
const SPI_GETWORKAREA: u32 = 0x0030;
const COLOR_WINDOW: i32 = 5;
const TRANSPARENT: i32 = 1;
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

const HKEY_CURRENT_USER: isize = -2_147_483_647;
const KEY_READ: u32 = 0x0002_0019;
const KEY_SET_VALUE: u32 = 0x0000_0002;
const REG_SZ: u32 = 1;
const ERROR_SUCCESS: i32 = 0;

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "ForwardClash";
const LEGACY_RUN_VALUE: &str = "LanLink";

const IDC_STATUS: usize = 1000;
const CMD_OPEN_UI: usize = 1001;
const CMD_SHOW_QR: usize = 1002;
const CMD_OPEN_RECEIVED: usize = 1003;
const CMD_OPEN_SEND: usize = 1004;
const CMD_MIRROR: usize = 1005;
const CMD_STARTUP: usize = 1006;
const CMD_HIDE: usize = 1007;
const CMD_QUIT: usize = 1008;

struct TrayState {
    app: Arc<App>,
    url: String,
}

static STATE: OnceLock<TrayState> = OnceLock::new();
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static PANEL_HWND: AtomicIsize = AtomicIsize::new(0);
static PANEL_W: AtomicIsize = AtomicIsize::new(336);
static PANEL_H: AtomicIsize = AtomicIsize::new(410);
static TITLE_FONT: AtomicIsize = AtomicIsize::new(0);
static BODY_FONT: AtomicIsize = AtomicIsize::new(0);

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
    fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn AppendMenuW(menu: *mut c_void, flags: u32, new_item_id: usize, new_item: *const u16) -> i32;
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
    fn GetDlgItem(dlg: *mut c_void, id: i32) -> *mut c_void;
    fn GetDpiForWindow(hwnd: *mut c_void) -> u32;
    fn GetMessageW(msg: *mut Msg, hwnd: *mut c_void, min: u32, max: u32) -> i32;
    fn GetSysColorBrush(index: i32) -> *mut c_void;
    fn IsDialogMessageW(dlg: *mut c_void, msg: *const Msg) -> i32;
    fn IsWindowVisible(hwnd: *mut c_void) -> i32;
    fn LoadIconW(instance: *mut c_void, icon_name: *const u16) -> *mut c_void;
    fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    fn PostMessageW(hwnd: *mut c_void, msg: u32, w_param: usize, l_param: isize) -> i32;
    fn PostQuitMessage(exit_code: i32);
    fn RegisterClassW(wnd_class: *const WndClassW) -> u16;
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
        "<!doctype html><meta charset=\"utf-8\"><title>ForwardClash Pairing</title>\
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
            show_info("ForwardClash Mirror", &msg);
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
            (MF_STRING, CMD_OPEN_UI, "Open ForwardClash in browser"),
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
    // SAFETY: registers panel window class and creates its controls on the tray thread.
    unsafe {
        let wc = WndClassW {
            style: 0,
            lpfn_wnd_proc: panel_proc,
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance,
            h_icon: h_icon_big,
            h_cursor: null_mut(),
            hbr_background: (COLOR_WINDOW + 1) as *mut c_void,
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
            390,
            null_mut(),
            null_mut(),
            h_instance,
            null_mut(),
        );
        if hwnd.is_null() {
            return null_mut();
        }
        SendMessageW(hwnd, WM_SETICON, ICON_BIG, h_icon_big as isize);
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL, h_icon_small as isize);

        let dpi = GetDpiForWindow(hwnd).max(96) as i32;
        let title_font = make_font(dpi, 18, FW_SEMIBOLD);
        let body_font = make_font(dpi, 14, FW_NORMAL);
        TITLE_FONT.store(title_font as isize, Ordering::Relaxed);
        BODY_FONT.store(body_font as isize, Ordering::Relaxed);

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
                id: 999,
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

        let btn_h = scale(dpi, 32);
        let gap = scale(dpi, 8);
        let buttons = [
            (CMD_OPEN_UI, "Open in browser"),
            (CMD_SHOW_QR, "Show pairing QR code"),
            (CMD_OPEN_RECEIVED, "Open received folder"),
            (CMD_OPEN_SEND, "Open send folder"),
            (CMD_MIRROR, "Mirror phone screen"),
        ];
        for (id, label) in buttons {
            add_control(
                hwnd,
                h_instance,
                ControlSpec {
                    class: "BUTTON",
                    text: label,
                    style: BS_PUSHBUTTON | WS_TABSTOP,
                    id,
                    x: pad,
                    y,
                    w: cw,
                    h: btn_h,
                    font: body_font,
                },
            );
            y += btn_h + gap;
        }

        y += scale(dpi, 4);
        add_control(
            hwnd,
            h_instance,
            ControlSpec {
                class: "BUTTON",
                text: "Run on Windows startup",
                style: BS_AUTOCHECKBOX | WS_TABSTOP,
                id: CMD_STARTUP,
                x: pad,
                y,
                w: cw,
                h: scale(dpi, 24),
                font: body_font,
            },
        );
        y += scale(dpi, 32);

        let half = (cw - gap) / 2;
        add_control(
            hwnd,
            h_instance,
            ControlSpec {
                class: "BUTTON",
                text: "Hide",
                style: BS_PUSHBUTTON | WS_TABSTOP,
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
                text: "Quit",
                style: BS_PUSHBUTTON | WS_TABSTOP,
                id: CMD_QUIT,
                x: pad + half + gap,
                y,
                w: half,
                h: btn_h,
                font: body_font,
            },
        );
        y += btn_h + pad;

        // Account for caption and border so client controls fit cleanly.
        let win_w = scale(dpi, 336);
        let win_h = y + scale(dpi, 42);
        PANEL_W.store(win_w as isize, Ordering::Relaxed);
        PANEL_H.store(win_h as isize, Ordering::Relaxed);
        SetWindowPos(hwnd, null_mut(), 0, 0, win_w, win_h, SWP_NOZORDER);
        hwnd
    }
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
    let base_url = state.url.split('#').next().unwrap_or(&state.url);
    let phone = state
        .app
        .last_phone_ip()
        .unwrap_or_else(|| "waiting for phone".into());
    let status = format!("Server: {base_url}\nPhone: {phone}");
    let status_w = wide(&status);
    let checked = if is_startup_enabled() {
        BST_CHECKED
    } else {
        BST_UNCHECKED
    };
    // SAFETY: valid child control IDs on panel HWND on the tray thread.
    unsafe {
        let label = GetDlgItem(hwnd, IDC_STATUS as i32);
        if !label.is_null() {
            SetWindowTextW(label, status_w.as_ptr());
        }
        let chk = GetDlgItem(hwnd, CMD_STARTUP as i32);
        if !chk.is_null() {
            SendMessageW(chk, BM_SETCHECK, checked, 0);
        }
    }
}

fn toggle_panel() {
    let hwnd = PANEL_HWND.load(Ordering::Relaxed) as *mut c_void;
    if hwnd.is_null() {
        return;
    }
    // SAFETY: Win32 window visibility and work-area positioning on the tray thread.
    unsafe {
        if IsWindowVisible(hwnd) != 0 {
            ShowWindow(hwnd, SW_HIDE);
            return;
        }
        refresh_panel(hwnd);
        let dpi = GetDpiForWindow(hwnd).max(96) as i32;
        let win_w = PANEL_W.load(Ordering::Relaxed) as i32;
        let win_h = PANEL_H.load(Ordering::Relaxed) as i32;
        let mut area = Rect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut area, 0);
        let margin = scale(dpi, 12);
        let x = (area.right - win_w - margin).max(area.left);
        let y = (area.bottom - win_h - margin).max(area.top);
        SetWindowPos(hwnd, null_mut(), x, y, win_w, win_h, SWP_NOZORDER);
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
    }
}

fn handle_command(cmd: usize, from_panel: bool) {
    let Some(state) = STATE.get() else { return };
    match cmd {
        CMD_OPEN_UI => {
            if from_panel {
                hide_panel();
            }
            open_shell(&state.url);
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
        _ => {}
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
        WM_CTLCOLORSTATIC => {
            SetBkMode(w_param as *mut c_void, TRANSPARENT);
            GetSysColorBrush(COLOR_WINDOW) as isize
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
            if l_param == WM_LBUTTONUP {
                toggle_panel();
            } else if l_param == WM_RBUTTONUP {
                show_menu(hwnd);
            } else if l_param == WM_LBUTTONDBLCLK {
                if let Some(state) = STATE.get() {
                    hide_panel();
                    open_shell(&state.url);
                }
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
