//! OS integration primitives for input injection, media controls, power,
//! screen capture, clipboard inspection, and cross-platform helpers.

use std::net::UdpSocket;
use std::process::Command;

#[derive(Clone, Debug, Default)]
pub struct ClipboardMeta {
    pub sensitive: bool,
    pub owner_exe: Option<String>,
}

/// Validates and opens a URL in the host default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    let allowed = trimmed.starts_with("https://")
        || trimmed.starts_with("http://")
        || trimmed.starts_with("mailto:")
        || trimmed.starts_with("geo:")
        || trimmed.starts_with("tel:");
    if !allowed {
        return Err("unsupported URL scheme".into());
    }
    open_target(trimmed)
}

/// Declares per monitor DPI awareness before any window exists. Without it the
/// window toolkit can mix a 1.0 scale factor for window sizes with a 1.25
/// render scale, which draws the layout wider than the window.
pub fn enable_dpi_awareness() {
    #[cfg(windows)]
    imp::enable_dpi_awareness();
}

/// Monitor scale as a factor of 96 DPI, clamped to the range the window uses.
pub fn system_dpi_scale() -> f32 {
    #[cfg(windows)]
    {
        imp::system_dpi_scale().clamp(1.0, 2.0)
    }
    #[cfg(not(windows))]
    {
        1.0
    }
}

/// Hides or shows the native window through the OS so the render loop keeps a
/// valid surface. Hiding through the toolkit makes the event loop spin.
pub fn set_window_visible(hwnd: isize, visible: bool) {
    #[cfg(windows)]
    imp::set_window_visible(hwnd, visible);
    #[cfg(not(windows))]
    {
        let _ = (hwnd, visible);
    }
}

/// Sends a Wake-on-LAN magic packet (UDP broadcast on port 9) to a MAC address.
pub fn send_wol(mac: &str) -> Result<(), String> {
    let bytes = parse_mac(mac)?;
    let mut packet = [0u8; 102];
    packet[..6].fill(0xFF);
    for chunk in packet[6..].as_chunks_mut::<6>().0 {
        chunk.copy_from_slice(&bytes);
    }
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("wol bind: {e}"))?;
    sock.set_broadcast(true)
        .map_err(|e| format!("wol broadcast: {e}"))?;
    sock.send_to(&packet, "255.255.255.255:9")
        .map_err(|e| format!("wol send: {e}"))?;
    Ok(())
}

pub fn parse_mac(mac: &str) -> Result<[u8; 6], String> {
    let hex: String = mac.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 12 {
        return Err("expected 6-byte MAC address (e.g. AA:BB:CC:DD:EE:FF)".into());
    }
    let mut out = [0u8; 6];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)
            .map_err(|_| "invalid MAC hex byte".to_string())?;
    }
    Ok(out)
}

/// Executes a custom command with shell interpretation only when user-configured.
pub fn run_user_command(cmd: &str) -> Result<(), String> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return Err("empty command".into());
    }
    #[cfg(windows)]
    {
        Command::new("cmd")
            .args(["/C", trimmed])
            .spawn()
            .map_err(|e| format!("failed to launch command: {e}"))?;
    }
    #[cfg(not(windows))]
    {
        Command::new("sh")
            .args(["-c", trimmed])
            .spawn()
            .map_err(|e| format!("failed to launch command: {e}"))?;
    }
    Ok(())
}

/// Encodes downsampled RGBA pixels into PNG bytes cleanly.
pub fn encode_rgba_png(
    rgba: &[u8],
    width: u32,
    height: u32,
    max_width: u32,
) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 || rgba.len() < (width as usize) * (height as usize) * 4 {
        return Err("invalid frame buffer".into());
    }
    let (out_w, out_h, pixels): (u32, u32, Vec<u8>) = if max_width > 0 && width > max_width {
        let new_w = max_width;
        let new_h = ((u64::from(height) * u64::from(new_w)) / u64::from(width)).max(1) as u32;
        let mut scaled = Vec::with_capacity((new_w as usize) * (new_h as usize) * 4);
        for y in 0..new_h {
            let src_y = ((u64::from(y) * u64::from(height)) / u64::from(new_h)) as usize;
            for x in 0..new_w {
                let src_x = ((u64::from(x) * u64::from(width)) / u64::from(new_w)) as usize;
                let off = (src_y * (width as usize) + src_x) * 4;
                scaled.extend_from_slice(&rgba[off..off + 4]);
            }
        }
        (new_w, new_h, scaled)
    } else {
        (width, height, rgba.to_vec())
    };

    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, out_w, out_h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    enc.write_header()
        .and_then(|mut w| w.write_image_data(&pixels))
        .map_err(|e| format!("png encode failed: {e}"))?;
    Ok(out)
}

#[cfg(windows)]
mod imp {
    use std::ffi::{c_void, OsStr};
    use std::mem::{size_of, zeroed};
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::ptr::{copy_nonoverlapping, null, null_mut};

    use super::{encode_rgba_png, ClipboardMeta};

    /// `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`.
    const PER_MONITOR_AWARE_V2: isize = -4;

    pub fn enable_dpi_awareness() {
        // SAFETY: must run before the first window is created. A failure means
        // the process already declared awareness, which is also fine.
        unsafe {
            SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2);
        }
    }

    pub fn system_dpi_scale() -> f32 {
        // SAFETY: plain query, no pointers.
        let dpi = unsafe { GetDpiForSystem() };
        if dpi == 0 {
            1.0
        } else {
            dpi as f32 / 96.0
        }
    }

    pub fn set_window_visible(hwnd: isize, visible: bool) {
        if hwnd == 0 {
            return;
        }
        let h = hwnd as *mut c_void;
        // SAFETY: the handle comes from eframe and stays valid for the window's
        // lifetime. SW_HIDE = 0, SW_SHOW = 5.
        unsafe {
            ShowWindow(h, if visible { 5 } else { 0 });
            if visible {
                SetForegroundWindow(h);
            }
        }
    }

    const INPUT_MOUSE: u32 = 0;
    const INPUT_KEYBOARD: u32 = 1;

    const MOUSEEVENTF_MOVE: u32 = 0x0001;
    const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
    const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
    const MOUSEEVENTF_RIGHTDOWN: u32 = 0x0008;
    const MOUSEEVENTF_RIGHTUP: u32 = 0x0010;
    const MOUSEEVENTF_MIDDLEDOWN: u32 = 0x0020;
    const MOUSEEVENTF_MIDDLEUP: u32 = 0x0040;
    const MOUSEEVENTF_WHEEL: u32 = 0x0800;
    const MOUSEEVENTF_HWHEEL: u32 = 0x1000;
    const MOUSEEVENTF_ABSOLUTE: u32 = 0x8000;

    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const KEYEVENTF_UNICODE: u32 = 0x0004;

    const CF_HDROP: u32 = 15;
    const GMEM_MOVEABLE: u32 = 0x0002;
    const GMEM_ZEROINIT: u32 = 0x0040;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const SM_CXSCREEN: i32 = 0;
    const SM_CYSCREEN: i32 = 1;
    const SRCCOPY: u32 = 0x00CC_0020;
    const DIB_RGB_COLORS: u32 = 0;
    const BI_RGB: u32 = 0;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct MouseInput {
        dx: i32,
        dy: i32,
        mouse_data: u32,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct KeybdInput {
        w_vk: u16,
        w_scan: u16,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub union InputUnion {
        mi: MouseInput,
        ki: KeybdInput,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Input {
        kind: u32,
        u: InputUnion,
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    pub struct DropFiles {
        p_files: u32,
        pt: Point,
        f_nc: i32,
        f_wide: i32,
    }

    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[repr(C)]
    struct BitmapInfo {
        bmi_header: BitmapInfoHeader,
        bmi_colors: [u32; 3],
    }

    #[link(name = "user32")]
    extern "system" {
        fn SetProcessDpiAwarenessContext(value: isize) -> i32;
        fn GetDpiForSystem() -> u32;
        fn ShowWindow(h_wnd: *mut c_void, cmd: i32) -> i32;
        fn SetForegroundWindow(h_wnd: *mut c_void) -> i32;
        fn SendInput(c_inputs: u32, p_inputs: *const Input, cb_size: i32) -> u32;
        fn LockWorkStation() -> i32;
        fn OpenClipboard(h_wnd_new_owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn IsClipboardFormatAvailable(format: u32) -> i32;
        fn GetClipboardData(u_format: u32) -> *mut c_void;
        fn SetClipboardData(u_format: u32, h_mem: *mut c_void) -> *mut c_void;
        fn RegisterClipboardFormatW(lpsz_format: *const u16) -> u32;
        fn GetClipboardOwner() -> *mut c_void;
        fn GetWindowThreadProcessId(h_wnd: *mut c_void, lpdw_process_id: *mut u32) -> u32;
        fn GetSystemMetrics(n_index: i32) -> i32;
        fn GetDC(h_wnd: *mut c_void) -> *mut c_void;
        fn ReleaseDC(h_wnd: *mut c_void, h_dc: *mut c_void) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> *mut c_void;
        fn GlobalFree(h_mem: *mut c_void) -> *mut c_void;
        fn GlobalLock(h_mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(h_mem: *mut c_void) -> i32;
        fn OpenProcess(
            dw_desired_access: u32,
            b_inherit_handle: i32,
            dw_process_id: u32,
        ) -> *mut c_void;
        fn CloseHandle(h_object: *mut c_void) -> i32;
        fn QueryFullProcessImageNameW(
            h_process: *mut c_void,
            dw_flags: u32,
            lp_exe_name: *mut u16,
            lpdw_size: *mut u32,
        ) -> i32;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
        fn DragQueryFileW(h_drop: *mut c_void, i_file: u32, lpsz_file: *mut u16, cch: u32) -> u32;
    }

    #[link(name = "powrprof")]
    extern "system" {
        fn SetSuspendState(hibernate: u8, force_critical: u8, disable_wake_event: u8) -> u8;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
        fn DeleteDC(hdc: *mut c_void) -> i32;
        fn CreateCompatibleBitmap(hdc: *mut c_void, cx: i32, cy: i32) -> *mut c_void;
        fn SelectObject(hdc: *mut c_void, h: *mut c_void) -> *mut c_void;
        fn DeleteObject(ho: *mut c_void) -> i32;
        fn BitBlt(
            hdc: *mut c_void,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            hdc_src: *mut c_void,
            x1: i32,
            y1: i32,
            rop: u32,
        ) -> i32;
        fn GetDIBits(
            hdc: *mut c_void,
            hbm: *mut c_void,
            start: u32,
            c_lines: u32,
            lpv_bits: *mut c_void,
            lpbmi: *mut BitmapInfo,
            usage: u32,
        ) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    fn send_inputs(inputs: &[Input]) {
        if inputs.is_empty() {
            return;
        }
        // SAFETY: inputs is a valid contiguous slice of Win32 INPUT structs.
        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<Input>() as i32,
            );
        }
    }

    fn mouse_input(dx: i32, dy: i32, data: u32, flags: u32) -> Input {
        Input {
            kind: INPUT_MOUSE,
            u: InputUnion {
                mi: MouseInput {
                    dx,
                    dy,
                    mouse_data: data,
                    dw_flags: flags,
                    time: 0,
                    dw_extra_info: 0,
                },
            },
        }
    }

    fn key_input(vk: u16, scan: u16, flags: u32) -> Input {
        Input {
            kind: INPUT_KEYBOARD,
            u: InputUnion {
                ki: KeybdInput {
                    w_vk: vk,
                    w_scan: scan,
                    dw_flags: flags,
                    time: 0,
                    dw_extra_info: 0,
                },
            },
        }
    }

    pub fn open_target(target: &str) -> Result<(), String> {
        let w_op = wide("open");
        let w_target = wide(target);
        // SAFETY: wide strings are null-terminated; SW_SHOWNORMAL = 1.
        let rc = unsafe {
            ShellExecuteW(
                null_mut(),
                w_op.as_ptr(),
                w_target.as_ptr(),
                null(),
                null(),
                1,
            )
        };
        if rc <= 32 {
            return Err(format!("could not open target (code {rc})"));
        }
        Ok(())
    }

    pub fn move_mouse_rel(dx: i32, dy: i32) {
        if dx == 0 && dy == 0 {
            return;
        }
        send_inputs(&[mouse_input(dx, dy, 0, MOUSEEVENTF_MOVE)]);
    }

    pub fn move_mouse_abs_norm(nx: f32, ny: f32) {
        let ax = (nx.clamp(0.0, 1.0) * 65535.0).round() as i32;
        let ay = (ny.clamp(0.0, 1.0) * 65535.0).round() as i32;
        send_inputs(&[mouse_input(
            ax,
            ay,
            0,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE,
        )]);
    }

    pub fn mouse_button(button: &str, action: &str) {
        let (down_flag, up_flag) = match button {
            "right" => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            "middle" => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
            _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        };
        match action {
            "down" => send_inputs(&[mouse_input(0, 0, 0, down_flag)]),
            "up" => send_inputs(&[mouse_input(0, 0, 0, up_flag)]),
            "double" => send_inputs(&[
                mouse_input(0, 0, 0, down_flag),
                mouse_input(0, 0, 0, up_flag),
                mouse_input(0, 0, 0, down_flag),
                mouse_input(0, 0, 0, up_flag),
            ]),
            _ => send_inputs(&[
                mouse_input(0, 0, 0, down_flag),
                mouse_input(0, 0, 0, up_flag),
            ]),
        }
    }

    pub fn scroll_wheel(dx: i32, dy: i32) {
        let mut seq = Vec::new();
        if dy != 0 {
            seq.push(mouse_input(0, 0, dy as u32, MOUSEEVENTF_WHEEL));
        }
        if dx != 0 {
            seq.push(mouse_input(0, 0, dx as u32, MOUSEEVENTF_HWHEEL));
        }
        send_inputs(&seq);
    }

    pub fn vk_from_name(name: &str) -> Option<u16> {
        let upper = name.trim().to_ascii_uppercase();
        if upper.len() == 1 {
            let b = upper.as_bytes()[0];
            if b.is_ascii_alphanumeric() {
                return Some(u16::from(b));
            }
        }
        match upper.as_str() {
            "BACKSPACE" | "BACK" => Some(0x08),
            "TAB" => Some(0x09),
            "ENTER" | "RETURN" => Some(0x0D),
            "SHIFT" => Some(0x10),
            "CTRL" | "CONTROL" => Some(0x11),
            "ALT" | "MENU" => Some(0x12),
            "PAUSE" => Some(0x13),
            "CAPSLOCK" => Some(0x14),
            "ESC" | "ESCAPE" => Some(0x1B),
            "SPACE" => Some(0x20),
            "PGUP" | "PAGEUP" | "PRIOR" => Some(0x21),
            "PGDN" | "PAGEDOWN" | "NEXT" => Some(0x22),
            "END" => Some(0x23),
            "HOME" => Some(0x24),
            "LEFT" | "ARROWLEFT" => Some(0x25),
            "UP" | "ARROWUP" => Some(0x26),
            "RIGHT" | "ARROWRIGHT" => Some(0x27),
            "DOWN" | "ARROWDOWN" => Some(0x28),
            "PRINTSCREEN" => Some(0x2C),
            "INS" | "INSERT" => Some(0x2D),
            "DEL" | "DELETE" => Some(0x2E),
            "WIN" | "META" | "LWIN" | "SUPER" => Some(0x5B),
            "F1" => Some(0x70),
            "F2" => Some(0x71),
            "F3" => Some(0x72),
            "F4" => Some(0x73),
            "F5" => Some(0x74),
            "F6" => Some(0x75),
            "F7" => Some(0x76),
            "F8" => Some(0x77),
            "F9" => Some(0x78),
            "F10" => Some(0x79),
            "F11" => Some(0x7A),
            "F12" => Some(0x7B),
            "VOLUME_MUTE" | "MUTE" => Some(0xAD),
            "VOLUME_DOWN" => Some(0xAE),
            "VOLUME_UP" => Some(0xAF),
            "MEDIA_NEXT" | "NEXT_TRACK" => Some(0xB0),
            "MEDIA_PREV" | "PREV_TRACK" => Some(0xB1),
            "MEDIA_STOP" => Some(0xB2),
            "MEDIA_PLAY_PAUSE" | "PLAY_PAUSE" => Some(0xB3),
            _ => None,
        }
    }

    pub fn send_key_combo(key: &str, mods: &[String]) {
        let Some(vk) = vk_from_name(key) else {
            return;
        };
        let mod_vks: Vec<u16> = mods.iter().filter_map(|m| vk_from_name(m)).collect();
        let mut seq = Vec::with_capacity(mod_vks.len() * 2 + 2);
        for &m in &mod_vks {
            seq.push(key_input(m, 0, 0));
        }
        seq.push(key_input(vk, 0, 0));
        seq.push(key_input(vk, 0, KEYEVENTF_KEYUP));
        for &m in mod_vks.iter().rev() {
            seq.push(key_input(m, 0, KEYEVENTF_KEYUP));
        }
        send_inputs(&seq);
    }

    pub fn type_unicode_text(text: &str) {
        let mut seq = Vec::new();
        for unit in text.encode_utf16() {
            if unit == b'\n' as u16 {
                seq.push(key_input(0x0D, 0, 0));
                seq.push(key_input(0x0D, 0, KEYEVENTF_KEYUP));
            } else {
                seq.push(key_input(0, unit, KEYEVENTF_UNICODE));
                seq.push(key_input(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
            }
        }
        for chunk in seq.chunks(64) {
            send_inputs(chunk);
        }
    }

    pub fn media_action(action: &str) {
        let vk = match action {
            "play_pause" | "toggle" => 0xB3,
            "next" => 0xB0,
            "prev" | "previous" => 0xB1,
            "stop" => 0xB2,
            "vol_up" => 0xAF,
            "vol_down" => 0xAE,
            "mute" => 0xAD,
            _ => return,
        };
        send_inputs(&[key_input(vk, 0, 0), key_input(vk, 0, KEYEVENTF_KEYUP)]);
    }

    pub fn lock_pc() -> Result<(), String> {
        // SAFETY: LockWorkStation takes no pointers and locks the interactive session.
        let ok = unsafe { LockWorkStation() };
        if ok == 0 {
            return Err("LockWorkStation failed".into());
        }
        Ok(())
    }

    pub fn sleep_pc() -> Result<(), String> {
        // SAFETY: standard S3/Modern Standby suspend request with wake events enabled.
        let ok = unsafe { SetSuspendState(0, 0, 0) };
        if ok == 0 {
            return Err("SetSuspendState failed".into());
        }
        Ok(())
    }

    struct ClipGuard;
    impl ClipGuard {
        fn open() -> Option<Self> {
            for _ in 0..4 {
                // SAFETY: passing null uses current task clipboard lock.
                if unsafe { OpenClipboard(null_mut()) } != 0 {
                    return Some(Self);
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            None
        }
    }
    impl Drop for ClipGuard {
        fn drop(&mut self) {
            // SAFETY: balanced with OpenClipboard above.
            unsafe {
                CloseClipboard();
            }
        }
    }

    pub fn read_clipboard_meta() -> ClipboardMeta {
        let mut meta = ClipboardMeta::default();
        let Some(_guard) = ClipGuard::open() else {
            return meta;
        };
        let w_excl = wide("ExcludeClipboardContentFromMonitorProcessing");
        // SAFETY: wide string is null-terminated; checking clipboard format availability only.
        unsafe {
            let excl_fmt = RegisterClipboardFormatW(w_excl.as_ptr());
            if excl_fmt != 0 && IsClipboardFormatAvailable(excl_fmt) != 0 {
                meta.sensitive = true;
            }
            let owner = GetClipboardOwner();
            if !owner.is_null() {
                let mut pid = 0u32;
                GetWindowThreadProcessId(owner, &mut pid);
                if pid != 0 {
                    let proc_h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                    if !proc_h.is_null() {
                        let mut buf = [0u16; 512];
                        let mut len = buf.len() as u32;
                        if QueryFullProcessImageNameW(proc_h, 0, buf.as_mut_ptr(), &mut len) != 0
                            && len > 0
                        {
                            let full = String::from_utf16_lossy(&buf[..len as usize]);
                            if let Some(exe) = Path::new(&full).file_name().and_then(|n| n.to_str())
                            {
                                meta.owner_exe = Some(exe.to_string());
                            }
                        }
                        CloseHandle(proc_h);
                    }
                }
            }
        }
        meta
    }

    pub fn read_file_drops() -> Vec<PathBuf> {
        let Some(_guard) = ClipGuard::open() else {
            return Vec::new();
        };
        // SAFETY: read-only CF_HDROP inspection under open clipboard lock.
        unsafe {
            if IsClipboardFormatAvailable(CF_HDROP) == 0 {
                return Vec::new();
            }
            let h = GetClipboardData(CF_HDROP);
            if h.is_null() {
                return Vec::new();
            }
            let count = DragQueryFileW(h, u32::MAX, null_mut(), 0);
            let mut out = Vec::new();
            for i in 0..count.min(32) {
                let needed = DragQueryFileW(h, i, null_mut(), 0);
                if needed == 0 {
                    continue;
                }
                let mut buf = vec![0u16; (needed as usize) + 1];
                let copied = DragQueryFileW(h, i, buf.as_mut_ptr(), needed + 1);
                if copied > 0 {
                    let s = String::from_utf16_lossy(&buf[..copied as usize]);
                    out.push(PathBuf::from(s));
                }
            }
            out
        }
    }

    pub fn write_file_drops(paths: &[PathBuf]) -> Result<(), String> {
        if paths.is_empty() {
            return Err("no files".into());
        }
        let mut wide_list: Vec<u16> = Vec::new();
        for p in paths {
            if let Some(s) = p.to_str() {
                wide_list.extend(OsStr::new(s).encode_wide());
                wide_list.push(0);
            }
        }
        if wide_list.is_empty() {
            return Err("no valid paths".into());
        }
        wide_list.push(0);

        let header_size = size_of::<DropFiles>();
        let total_bytes = header_size + wide_list.len() * 2;
        // SAFETY: allocates moveable global block per CF_HDROP contract.
        unsafe {
            let h_mem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total_bytes);
            if h_mem.is_null() {
                return Err("GlobalAlloc failed".into());
            }
            let ptr = GlobalLock(h_mem);
            if ptr.is_null() {
                GlobalFree(h_mem);
                return Err("GlobalLock failed".into());
            }
            let header = DropFiles {
                p_files: header_size as u32,
                pt: Point { x: 0, y: 0 },
                f_nc: 0,
                f_wide: 1,
            };
            copy_nonoverlapping(
                &header as *const DropFiles as *const u8,
                ptr as *mut u8,
                header_size,
            );
            copy_nonoverlapping(
                wide_list.as_ptr() as *const u8,
                (ptr as *mut u8).add(header_size),
                wide_list.len() * 2,
            );
            GlobalUnlock(h_mem);

            let Some(_guard) = ClipGuard::open() else {
                GlobalFree(h_mem);
                return Err("clipboard busy".into());
            };
            EmptyClipboard();
            if SetClipboardData(CF_HDROP, h_mem).is_null() {
                GlobalFree(h_mem);
                return Err("SetClipboardData failed".into());
            }
        }
        Ok(())
    }

    pub fn capture_screen_png(max_width: u32) -> Result<Vec<u8>, String> {
        // SAFETY: acquires desktop DC, blits primary monitor into compatible DIB, frees all handles.
        unsafe {
            let w = GetSystemMetrics(SM_CXSCREEN);
            let h = GetSystemMetrics(SM_CYSCREEN);
            if w <= 0 || h <= 0 {
                return Err("invalid screen size".into());
            }
            let screen_dc = GetDC(null_mut());
            if screen_dc.is_null() {
                return Err("GetDC failed".into());
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                ReleaseDC(null_mut(), screen_dc);
                return Err("CreateCompatibleDC failed".into());
            }
            let bmp = CreateCompatibleBitmap(screen_dc, w, h);
            if bmp.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(null_mut(), screen_dc);
                return Err("CreateCompatibleBitmap failed".into());
            }
            let old = SelectObject(mem_dc, bmp);
            let blt_ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, 0, 0, SRCCOPY);
            SelectObject(mem_dc, old);

            let mut bi: BitmapInfo = zeroed();
            bi.bmi_header.bi_size = size_of::<BitmapInfoHeader>() as u32;
            bi.bmi_header.bi_width = w;
            bi.bmi_header.bi_height = -h;
            bi.bmi_header.bi_planes = 1;
            bi.bmi_header.bi_bit_count = 32;
            bi.bmi_header.bi_compression = BI_RGB;

            let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
            let lines = if blt_ok != 0 {
                GetDIBits(
                    mem_dc,
                    bmp,
                    0,
                    h as u32,
                    buf.as_mut_ptr() as *mut c_void,
                    &mut bi,
                    DIB_RGB_COLORS,
                )
            } else {
                0
            };

            DeleteObject(bmp);
            DeleteDC(mem_dc);
            ReleaseDC(null_mut(), screen_dc);

            if lines == 0 {
                return Err("screen capture failed".into());
            }
            for px in buf.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
                px[3] = 255;
            }
            encode_rgba_png(&buf, w as u32, h as u32, max_width)
        }
    }

    #[cfg(test)]
    pub fn input_struct_sizes() -> (usize, usize) {
        (size_of::<Input>(), size_of::<DropFiles>())
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::PathBuf;
    use std::process::Command;

    use super::ClipboardMeta;

    pub fn open_target(target: &str) -> Result<(), String> {
        let prog = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        Command::new(prog)
            .arg(target)
            .spawn()
            .map_err(|e| format!("{prog}: {e}"))?;
        Ok(())
    }

    pub fn move_mouse_rel(dx: i32, dy: i32) {
        #[cfg(target_os = "linux")]
        {
            let _ = Command::new("xdotool")
                .args(["mousemove_relative", "--", &dx.to_string(), &dy.to_string()])
                .status();
        }
        let _ = (dx, dy);
    }

    pub fn move_mouse_abs_norm(_nx: f32, _ny: f32) {}

    pub fn mouse_button(button: &str, action: &str) {
        #[cfg(target_os = "linux")]
        {
            let code = match button {
                "right" => "3",
                "middle" => "2",
                _ => "1",
            };
            let op = match action {
                "down" => "mousedown",
                "up" => "mouseup",
                _ => "click",
            };
            let _ = Command::new("xdotool").args([op, code]).status();
        }
        let _ = (button, action);
    }

    pub fn scroll_wheel(_dx: i32, dy: i32) {
        #[cfg(target_os = "linux")]
        if dy != 0 {
            let btn = if dy > 0 { "4" } else { "5" };
            let _ = Command::new("xdotool").args(["click", btn]).status();
        }
        let _ = dy;
    }

    pub fn send_key_combo(key: &str, mods: &[String]) {
        #[cfg(target_os = "linux")]
        {
            let mut combo = mods.join("+");
            if !combo.is_empty() {
                combo.push('+');
            }
            combo.push_str(key);
            let _ = Command::new("xdotool").args(["key", &combo]).status();
        }
        let _ = (key, mods);
    }

    pub fn type_unicode_text(text: &str) {
        #[cfg(target_os = "linux")]
        {
            let _ = Command::new("xdotool")
                .args(["type", "--clearmodifiers", "--", text])
                .status();
        }
        #[cfg(target_os = "macos")]
        {
            let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
            let script = format!("tell application \"System Events\" to keystroke \"{escaped}\"");
            let _ = Command::new("osascript").args(["-e", &script]).status();
        }
    }

    pub fn media_action(action: &str) {
        #[cfg(target_os = "macos")]
        {
            let cmd = match action {
                "vol_up" => {
                    "set volume output volume ((output volume of (get volume settings)) + 6)"
                }
                "vol_down" => {
                    "set volume output volume ((output volume of (get volume settings)) - 6)"
                }
                "mute" => "set volume output muted not (output muted of (get volume settings))",
                "next" => "tell application \"Music\" to next track",
                "prev" | "previous" => "tell application \"Music\" to previous track",
                "play_pause" | "toggle" => "tell application \"Music\" to playpause",
                _ => return,
            };
            let _ = Command::new("osascript").args(["-e", cmd]).status();
        }
        #[cfg(target_os = "linux")]
        {
            match action {
                "play_pause" | "toggle" => {
                    let _ = Command::new("playerctl").arg("play-pause").status();
                }
                "next" => {
                    let _ = Command::new("playerctl").arg("next").status();
                }
                "prev" | "previous" => {
                    let _ = Command::new("playerctl").arg("previous").status();
                }
                "stop" => {
                    let _ = Command::new("playerctl").arg("stop").status();
                }
                "vol_up" => {
                    let _ = Command::new("pactl")
                        .args(["set-sink-volume", "@DEFAULT_SINK@", "+5%"])
                        .status();
                }
                "vol_down" => {
                    let _ = Command::new("pactl")
                        .args(["set-sink-volume", "@DEFAULT_SINK@", "-5%"])
                        .status();
                }
                "mute" => {
                    let _ = Command::new("pactl")
                        .args(["set-sink-mute", "@DEFAULT_SINK@", "toggle"])
                        .status();
                }
                _ => {}
            }
        }
    }

    pub fn lock_pc() -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            Command::new("pmset")
                .arg("displaysleepnow")
                .status()
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        #[cfg(target_os = "linux")]
        {
            Command::new("loginctl")
                .arg("lock-session")
                .status()
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        #[allow(unreachable_code)]
        Err("unsupported platform".into())
    }

    pub fn sleep_pc() -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            Command::new("pmset")
                .arg("sleepnow")
                .status()
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        #[cfg(target_os = "linux")]
        {
            Command::new("systemctl")
                .arg("suspend")
                .status()
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        #[allow(unreachable_code)]
        Err("unsupported platform".into())
    }

    pub fn read_clipboard_meta() -> ClipboardMeta {
        ClipboardMeta::default()
    }

    pub fn read_file_drops() -> Vec<PathBuf> {
        Vec::new()
    }

    pub fn write_file_drops(_paths: &[PathBuf]) -> Result<(), String> {
        Err("file drop clipboard only supported on Windows".into())
    }

    pub fn capture_screen_png(_max_width: u32) -> Result<Vec<u8>, String> {
        let tmp = std::env::temp_dir().join("fc-screen.png");
        #[cfg(target_os = "macos")]
        {
            let status = Command::new("screencapture")
                .args(["-x", "-t", "png"])
                .arg(&tmp)
                .status()
                .map_err(|e| e.to_string())?;
            if status.success() {
                if let Ok(bytes) = std::fs::read(&tmp) {
                    let _ = std::fs::remove_file(&tmp);
                    return Ok(bytes);
                }
            }
        }
        Err("screen capture unavailable".into())
    }
}

pub use imp::{
    capture_screen_png, lock_pc, media_action, mouse_button, move_mouse_abs_norm, move_mouse_rel,
    open_target, read_clipboard_meta, read_file_drops, scroll_wheel, send_key_combo, sleep_pc,
    type_unicode_text, write_file_drops,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mac_addresses_cleanly() {
        assert_eq!(
            parse_mac("aa:bb:cc:11:22:33").unwrap(),
            [0xaa, 0xbb, 0xcc, 0x11, 0x22, 0x33]
        );
        assert_eq!(
            parse_mac("AA-BB-CC-11-22-33").unwrap(),
            [0xaa, 0xbb, 0xcc, 0x11, 0x22, 0x33]
        );
        assert!(parse_mac("bad-mac").is_err());
    }

    #[test]
    fn open_url_blocks_unsafe_schemes() {
        assert!(open_url("file:///C:/Windows/System32/calc.exe").is_err());
        assert!(open_url("javascript:alert(1)").is_err());
    }

    #[test]
    fn encode_rgba_png_downscales_cleanly() {
        let rgba = vec![200u8; 4 * 4 * 4];
        let png = encode_rgba_png(&rgba, 4, 4, 2).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
    }

    #[cfg(windows)]
    #[test]
    fn win32_input_sizes_match_abi() {
        let (input_sz, drop_sz) = imp::input_struct_sizes();
        if cfg!(target_pointer_width = "64") {
            assert_eq!(input_sz, 40);
        } else {
            assert_eq!(input_sz, 28);
        }
        assert_eq!(drop_sz, 20);
    }
}
