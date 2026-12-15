//! Screen mirroring: the PC runs adb + scrcpy against the phone.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{json, Value};
use tiny_http::Request;

use crate::{fail, ok_json, query, read_json, App, Reply};

#[cfg(windows)]
fn no_window(cmd: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW)
}

#[cfg(not(windows))]
fn no_window(cmd: &mut Command) -> &mut Command {
    cmd
}

fn port(v: &Value) -> Option<u16> {
    v.as_str()?.trim().parse().ok().filter(|p| *p > 0)
}

fn app_tool_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.join("tools"));
            dirs.push(parent.to_path_buf());
        }
    }
    dirs
}

fn bundled_binary(name: &str) -> Option<PathBuf> {
    app_tool_dirs()
        .into_iter()
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

fn build_path_env(
    extra_dir: Option<&Path>,
    tool_dirs: &[PathBuf],
    base_path: Option<OsString>,
) -> Option<OsString> {
    let mut entries: Vec<PathBuf> = Vec::new();
    if let Some(dir) = extra_dir.filter(|p| !p.as_os_str().is_empty()) {
        entries.push(dir.to_path_buf());
    }
    for dir in tool_dirs {
        if dir.is_dir() && !entries.iter().any(|e| e == dir) {
            entries.push(dir.clone());
        }
    }
    if let Some(existing) = base_path {
        for dir in std::env::split_paths(&existing) {
            if !entries.iter().any(|e| e == &dir) {
                entries.push(dir);
            }
        }
    }
    std::env::join_paths(entries).ok()
}

fn with_tool_env<'a>(cmd: &'a mut Command, bin: &Path) -> &'a mut Command {
    if let Some(joined) = build_path_env(bin.parent(), &app_tool_dirs(), std::env::var_os("PATH")) {
        cmd.env("PATH", joined);
    }
    cmd
}

pub(crate) fn find_scrcpy() -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        "scrcpy.exe"
    } else {
        "scrcpy"
    };
    if let Some(bundled) = bundled_binary(exe_name) {
        return Some(bundled);
    }
    let mut cmd = Command::new("scrcpy");
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if no_window(&mut cmd).status().is_ok() {
        return Some(PathBuf::from("scrcpy"));
    }
    #[cfg(windows)]
    if let Some(local) = dirs::data_local_dir() {
        let link = local.join(r"Microsoft\WinGet\Links\scrcpy.exe");
        if link.is_file() {
            return Some(link);
        }
        let pkgs = local.join(r"Microsoft\WinGet\Packages");
        if let Ok(entries) = std::fs::read_dir(pkgs) {
            for pkg in entries.flatten() {
                let name = pkg.file_name();
                if !name.to_string_lossy().starts_with("Genymobile.scrcpy") {
                    continue;
                }
                if let Some(found) = find_file_named(&pkg.path(), "scrcpy.exe", 2) {
                    return Some(found);
                }
            }
        }
    }
    None
}

#[cfg(windows)]
static AUTO_INSTALL_TRIED: AtomicBool = AtomicBool::new(false);

fn ensure_scrcpy() -> Option<PathBuf> {
    if let Some(found) = find_scrcpy() {
        return Some(found);
    }
    #[cfg(windows)]
    if !AUTO_INSTALL_TRIED.swap(true, Ordering::Relaxed) {
        let mut cmd = Command::new("winget");
        cmd.args([
            "install",
            "--silent",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "-e",
            "--id",
            "Genymobile.scrcpy",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        if no_window(&mut cmd).status().is_ok_and(|s| s.success()) {
            return find_scrcpy();
        }
    }
    None
}

#[cfg(windows)]
fn find_file_named(dir: &Path, target: &str, depth: u8) -> Option<PathBuf> {
    let direct = dir.join(target);
    if direct.is_file() {
        return Some(direct);
    }
    if depth == 0 {
        return None;
    }
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        if entry.path().is_dir() {
            if let Some(found) = find_file_named(&entry.path(), target, depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

pub(crate) fn resolve_adb() -> PathBuf {
    let adb_name = if cfg!(windows) { "adb.exe" } else { "adb" };
    if let Some(bundled) = bundled_binary(adb_name) {
        return bundled;
    }
    if let Some(scrcpy) = find_scrcpy() {
        return adb_program(&scrcpy);
    }
    #[cfg(windows)]
    if let Some(local) = dirs::data_local_dir() {
        let link = local.join(r"Microsoft\WinGet\Links\adb.exe");
        if link.is_file() {
            return link;
        }
    }
    PathBuf::from(adb_name)
}

fn adb_program(scrcpy: &Path) -> PathBuf {
    let adb_name = if cfg!(windows) { "adb.exe" } else { "adb" };
    if let Some(parent) = scrcpy.parent() {
        if !parent.as_os_str().is_empty() {
            let bundled = parent.join(adb_name);
            if bundled.is_file() {
                return bundled;
            }
        }
    }
    if let Some(bundled) = bundled_binary(adb_name) {
        return bundled;
    }
    #[cfg(windows)]
    if let Some(local) = dirs::data_local_dir() {
        let link = local.join(r"Microsoft\WinGet\Links\adb.exe");
        if link.is_file() {
            return link;
        }
    }
    PathBuf::from(if cfg!(windows) { "adb.exe" } else { "adb" })
}

pub(crate) fn run_adb(adb: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(adb);
    cmd.args(args).stdin(Stdio::null());
    with_tool_env(&mut cmd, adb);
    let out = no_window(&mut cmd).output().map_err(|_| {
        "adb not found on PC - use the Windows installer or install scrcpy".to_string()
    })?;
    Ok(format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AdbDevice {
    pub serial: String,
    pub model: String,
    pub is_usb: bool,
    pub ip: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MdnsEntry {
    pub instance: String,
    pub target: String,
    pub ip: Option<String>,
    pub is_tls: bool,
}

fn target_ip(target: &str) -> Option<String> {
    let (host, port) = target.rsplit_once(':')?;
    if host.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(host.to_string())
}

fn mdns_service(serial: &str) -> Option<(&str, bool)> {
    let name = serial.trim_end_matches('.').trim_end_matches(".local");
    name.strip_suffix("._adb-tls-connect._tcp")
        .map(|instance| (instance, true))
        .or_else(|| {
            name.strip_suffix("._adb._tcp")
                .map(|instance| (instance, false))
        })
}

fn parse_adb_devices(output: &str, mdns: &[MdnsEntry]) -> Vec<AdbDevice> {
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let serial = parts.next()?;
            let state = parts.next()?;
            if state != "device" {
                return None;
            }
            let model = parts
                .find_map(|tok| tok.strip_prefix("model:"))
                .map(|m| m.replace('_', " "))
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| serial.to_string());
            let service = mdns_service(serial);
            let is_usb = !serial.contains(':') && service.is_none();
            let ip = match service {
                Some((instance, tls)) => mdns
                    .iter()
                    .find(|entry| entry.instance == instance && entry.is_tls == tls)
                    .and_then(|entry| entry.ip.clone()),
                None => target_ip(serial),
            };
            Some(AdbDevice {
                serial: serial.to_string(),
                model,
                is_usb,
                ip,
            })
        })
        .collect()
}

pub(crate) fn parse_mdns_entries(output: &str) -> Vec<MdnsEntry> {
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let instance = parts.next()?;
            let service = parts.next()?;
            let target = parts.next()?;
            let is_tls = service.contains("_adb-tls-connect._tcp");
            let is_tcp = service.contains("_adb._tcp");
            if (!is_tls && !is_tcp) || !target.contains(':') {
                return None;
            }
            Some(MdnsEntry {
                instance: instance.to_string(),
                target: target.to_string(),
                ip: target_ip(target),
                is_tls,
            })
        })
        .collect()
}

fn parse_mdns_targets(output: &str) -> Vec<String> {
    parse_mdns_entries(output)
        .into_iter()
        .filter(|e| e.is_tls)
        .map(|e| e.target)
        .collect()
}

pub(crate) fn scan_adb() -> (Vec<AdbDevice>, Vec<MdnsEntry>) {
    let adb = resolve_adb();
    let mdns = run_adb(&adb, &["mdns", "services"])
        .map(|out| parse_mdns_entries(&out))
        .unwrap_or_default();
    let devs = run_adb(&adb, &["devices", "-l"])
        .map(|out| parse_adb_devices(&out, &mdns))
        .unwrap_or_default();
    (devs, mdns)
}

pub(crate) fn list_adb_devices() -> Vec<AdbDevice> {
    scan_adb().0
}

/// Types into the focused field over adb. Used when the accessibility bridge
/// is off, since Google Pay and BHIM refuse to run while it is on.
pub(crate) fn adb_input_text(text: &str, enter: bool) -> Result<(), String> {
    if text.is_empty() && !enter {
        return Ok(());
    }
    let dev = list_adb_devices()
        .into_iter()
        .next()
        .ok_or_else(|| "no adb device attached".to_string())?;
    let adb = resolve_adb();
    if !text.is_empty() {
        let escaped = text.replace(' ', "%s").replace('\'', "'\\''");
        let cmd = format!("input text '{escaped}'");
        let out = run_adb(&adb, &["-s", &dev.serial, "shell", &cmd])?;
        let lower = out.to_ascii_lowercase();
        if lower.contains("error") || lower.contains("exception") {
            return Err(out.trim().to_string());
        }
    }
    if enter {
        run_adb(
            &adb,
            &["-s", &dev.serial, "shell", "input", "keyevent", "66"],
        )?;
    }
    Ok(())
}

pub(crate) fn reverse_port_all(port: u16) -> Result<usize, String> {
    let adb = resolve_adb();
    let devs = scan_adb().0;
    let spec = format!("tcp:{port}");
    let mut count = 0;
    for d in &devs {
        if d.is_usb && run_adb(&adb, &["-s", &d.serial, "reverse", &spec, &spec]).is_ok() {
            count += 1;
        }
    }
    Ok(count)
}

pub(crate) fn elevate_appops_all() -> Result<usize, String> {
    let adb = resolve_adb();
    let devs = scan_adb().0;
    if devs.is_empty() {
        return Err("No ADB device connected".into());
    }
    let ops = [
        "RECEIVE_SENSITIVE_NOTIFICATIONS",
        "READ_CLIPBOARD",
        "WRITE_SETTINGS",
        "RUN_ANY_IN_BACKGROUND",
        "ACCESS_NOTIFICATIONS",
    ];
    let mut ok_count = 0;
    for d in &devs {
        let mut any = false;
        for op in ops {
            if run_adb(
                &adb,
                &[
                    "-s",
                    &d.serial,
                    "shell",
                    "appops",
                    "set",
                    "dev.forwardclash.sync",
                    op,
                    "allow",
                ],
            )
            .is_ok()
            {
                any = true;
            }
        }
        if any {
            ok_count += 1;
        }
    }
    Ok(ok_count)
}

pub(crate) fn list_packages(preferred_ip: Option<&str>) -> Result<Vec<String>, String> {
    let adb = resolve_adb();
    let serial = resolve_target(&adb, preferred_ip, None, None, "")?;
    let raw = run_adb(
        &adb,
        &["-s", &serial, "shell", "pm", "list", "packages", "-3"],
    )?;
    let mut pkgs: Vec<String> = raw
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    pkgs.sort();
    pkgs.dedup();
    Ok(pkgs)
}

pub(crate) fn parse_wlan_ip(ip_route_output: &str) -> Option<String> {
    ip_route_output
        .lines()
        .filter(|line| line.contains("wlan"))
        .find_map(|line| {
            line.split_whitespace()
                .skip_while(|t| *t != "src")
                .nth(1)
                .filter(|ip| !ip.is_empty())
                .map(str::to_string)
        })
}

pub(crate) fn connect_adb_and_pair_app(
    usb_serial: Option<&str>,
    wifi_target: Option<&str>,
    preferred_ip: Option<&str>,
    pc_url: &str,
    token: &str,
) -> Option<String> {
    let adb = resolve_adb();
    let mut resolved_ip = preferred_ip
        .map(str::to_string)
        .or_else(|| wifi_target.and_then(target_ip));
    let mut active_serial: Option<String> = None;

    if let Some(usb) = usb_serial {
        if resolved_ip.is_none() {
            if let Ok(out) = run_adb(&adb, &["-s", usb, "shell", "ip", "route"]) {
                resolved_ip = parse_wlan_ip(&out);
            }
        }
        let has_5555 = wifi_target.is_some_and(|w| w.ends_with(":5555"));
        if !has_5555 {
            let _ = run_adb(&adb, &["-s", usb, "tcpip", "5555"]);
            std::thread::sleep(Duration::from_millis(1200));
        }
        if let Some(ip) = resolved_ip.as_deref() {
            let _ = run_adb(&adb, &["connect", &format!("{ip}:5555")]);
        }
        active_serial = Some(usb.to_string());
    }

    if let Some(target) = wifi_target {
        if mdns_service(target).is_some() {
            // Service serials come from the list of already connected transports.
            active_serial.get_or_insert_with(|| target.to_string());
        } else if let Ok(out) = run_adb(&adb, &["connect", target]) {
            if (out.contains("connected to") || out.contains("already connected"))
                && active_serial.is_none()
            {
                active_serial = Some(target.to_string());
            }
        }
    }

    if active_serial.is_none() {
        if let Some(ip) = resolved_ip.as_deref() {
            let target = format!("{ip}:5555");
            if let Ok(out) = run_adb(&adb, &["connect", &target]) {
                if out.contains("connected to") || out.contains("already connected") {
                    active_serial = Some(target);
                }
            }
        }
    }

    if let Some(serial) = active_serial.as_deref() {
        let pm_args = ["-s", serial, "shell", "pm", "path", "dev.forwardclash.sync"];
        if let Ok(pm) = run_adb(&adb, &pm_args) {
            if pm.contains("package:") {
                let _ = run_adb(
                    &adb,
                    &[
                        "-s",
                        serial,
                        "shell",
                        "am",
                        "start",
                        "-n",
                        "dev.forwardclash.sync/.SetupActivity",
                        "--es",
                        "pc",
                        pc_url,
                        "--es",
                        "token",
                        token,
                        "--ez",
                        "background",
                        "true",
                    ],
                );
            }
        }
    }

    resolved_ip
}

pub(crate) fn disconnect_adb(wifi_target: Option<&str>, ip: Option<&str>) {
    let adb = resolve_adb();
    if let Some(target) = wifi_target {
        if target.contains(':') || mdns_service(target).is_some() {
            let _ = run_adb(&adb, &["disconnect", target]);
        }
    }
    if let Some(addr) = ip {
        let endpoint = format!("{addr}:5555");
        if wifi_target != Some(endpoint.as_str()) {
            let _ = run_adb(&adb, &["disconnect", &endpoint]);
        }
    }
}

fn matches_ip(serial: &str, ip: Option<&str>) -> bool {
    ip.is_some_and(|addr| serial.starts_with(addr) && serial[addr.len()..].starts_with(':'))
}

fn online_target<'a>(
    devices: &'a [AdbDevice],
    preferred_ip: Option<&str>,
    wlan_ip: impl Fn(&str) -> Option<String>,
) -> Option<&'a AdbDevice> {
    let Some(ip) = preferred_ip else {
        return devices.iter().find(|d| d.ip.is_none()).or(devices.first());
    };
    let same_phone = |d: &AdbDevice| wlan_ip(&d.serial).as_deref() == Some(ip);
    devices
        .iter()
        .find(|d| d.ip.as_deref() == Some(ip))
        .or_else(|| {
            devices
                .iter()
                .find(|d| !d.is_usb && d.ip.is_none() && same_phone(d))
        })
        .or_else(|| devices.iter().find(|d| d.is_usb && same_phone(d)))
}

fn resolve_target(
    adb: &Path,
    preferred_ip: Option<&str>,
    explicit_port: Option<u16>,
    pair_port: Option<u16>,
    code: &str,
) -> Result<String, String> {
    if let (Some(ip), Some(connect_port)) = (preferred_ip, explicit_port) {
        let serial = format!("{ip}:{connect_port}");
        if !code.is_empty() {
            let Some(pp) = pair_port else {
                return Err("enter the pairing port".into());
            };
            if !code.chars().all(|c| c.is_ascii_digit()) {
                return Err("pairing code must be digits".into());
            }
            let out = run_adb(adb, &["pair", &format!("{ip}:{pp}"), code])?;
            if !out.contains("Successfully paired") {
                return Err(out.trim().to_string());
            }
        }
        let out = run_adb(adb, &["connect", &serial])?;
        if out.contains("connected to") {
            return Ok(serial);
        }
        return Err(out.trim().to_string());
    }

    let devices = parse_adb_devices(&run_adb(adb, &["devices"])?, &[]);
    let wlan_ip = |serial: &str| {
        run_adb(adb, &["-s", serial, "shell", "ip", "route"])
            .ok()
            .and_then(|routes| parse_wlan_ip(&routes))
    };
    if let Some(device) = online_target(&devices, preferred_ip, wlan_ip) {
        if !device.is_usb {
            return Ok(device.serial.clone());
        }
        let usb = &device.serial;
        // Enable tcpip 5555 while USB is attached so wireless mirroring works after unplugging.
        if !devices.iter().any(|d| d.serial.ends_with(":5555")) {
            let _ = run_adb(adb, &["-s", usb, "tcpip", "5555"]);
            std::thread::sleep(Duration::from_millis(1500));
            if let Some(ip) = preferred_ip {
                let endpoint = format!("{ip}:5555");
                if run_adb(adb, &["connect", &endpoint]).is_ok_and(|s| s.contains("connected to")) {
                    return Ok(endpoint);
                }
            }
        }
        return Ok(usb.clone());
    }

    let mut mdns = parse_mdns_targets(&run_adb(adb, &["mdns", "services"])?);
    if preferred_ip.is_some() {
        mdns.retain(|target| matches_ip(target, preferred_ip));
    }
    for target in mdns {
        if let Ok(out) = run_adb(adb, &["connect", &target]) {
            if out.contains("connected to") {
                return Ok(target);
            }
        }
    }

    if let Some(ip) = preferred_ip {
        let serial = format!("{ip}:5555");
        if let Ok(out) = run_adb(adb, &["connect", &serial]) {
            if out.contains("connected to") {
                return Ok(serial);
            }
        }
    }

    Err(
        "No phone ready for mirroring. Plug in USB once (enables Wi-Fi mirroring until reboot), \
        or toggle the Wireless debugging Quick Settings tile on your phone."
            .into(),
    )
}

#[derive(Default)]
pub struct MirrorOptions {
    pub fps: Option<u32>,
    pub max_size: Option<u32>,
    pub bitrate: Option<String>,
    pub turn_screen_off: bool,
    pub stay_awake: bool,
    pub no_audio: bool,
    pub start_app: Option<String>,
    pub record_path: Option<String>,
}

fn spawn_scrcpy(scrcpy: &Path, adb: &Path, serial: &str) -> Result<(), String> {
    spawn_scrcpy_opts(scrcpy, adb, serial, &MirrorOptions::default())
}

fn spawn_scrcpy_opts(
    scrcpy: &Path,
    adb: &Path,
    serial: &str,
    opts: &MirrorOptions,
) -> Result<(), String> {
    let mut cmd = Command::new(scrcpy);
    cmd.args(["-s", serial]);
    if let Some(fps) = opts.fps {
        if (15..=240).contains(&fps) {
            cmd.arg(format!("--max-fps={fps}"));
        }
    }
    if let Some(sz) = opts.max_size {
        if sz >= 480 {
            cmd.arg(format!("--max-size={sz}"));
        }
    }
    if let Some(br) = &opts.bitrate {
        let clean = br.trim();
        if !clean.is_empty() && clean.chars().all(|c| c.is_ascii_alphanumeric()) {
            cmd.args(["-b", clean]);
        }
    }
    if opts.turn_screen_off {
        cmd.arg("--turn-screen-off");
    }
    if opts.stay_awake {
        cmd.arg("--stay-awake");
    }
    if opts.no_audio {
        cmd.arg("--no-audio");
    }
    if let Some(app_pkg) = &opts.start_app {
        let pkg = app_pkg.trim();
        if !pkg.is_empty()
            && pkg
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
        {
            cmd.arg("--new-display");
            cmd.arg(format!("--start-app={pkg}"));
        }
    }
    if let Some(rec) = &opts.record_path {
        if !rec.trim().is_empty() {
            cmd.arg(format!("--record={}", rec.trim()));
        }
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    with_tool_env(&mut cmd, scrcpy);
    if adb.is_file() {
        cmd.env("ADB", adb);
    }
    let mut child = no_window(&mut cmd)
        .spawn()
        .map_err(|_| "scrcpy not found on PC - install it and add it to PATH".to_string())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

pub fn launch_auto(preferred_ip: Option<&str>) -> Result<(), String> {
    let scrcpy = ensure_scrcpy().ok_or_else(|| {
        "scrcpy not found on PC.\n\nRun the Windows installer or install it with:\n  winget install Genymobile.scrcpy"
            .to_string()
    })?;
    let adb = adb_program(&scrcpy);
    let serial = resolve_target(&adb, preferred_ip, None, None, "")?;
    spawn_scrcpy(&scrcpy, &adb, &serial)
}

fn pick_target_ip(app: &App, body: &Value, remote_ip: Option<&str>) -> Option<String> {
    if let Some(explicit) = body["ip"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return Some(explicit.to_string());
    }
    if let Some(ip) = remote_ip.filter(|s| *s != "127.0.0.1" && *s != "::1") {
        return Some(ip.to_string());
    }
    app.last_phone_ip().or_else(|| {
        crate::devices::snapshot(app)
            .into_iter()
            .find(|d| d.paired && d.ip.is_some())
            .and_then(|d| d.ip)
    })
}

pub fn start(app: &App, req: &mut Request) -> Reply {
    let remote = req.remote_addr().map(|a| a.ip().to_string());
    let Some(body) = read_json(req) else {
        return fail(400, "bad request");
    };
    let scrcpy = match ensure_scrcpy() {
        Some(path) => path,
        None => {
            return fail(
                500,
                "scrcpy not found on PC - use the Windows installer or winget install Genymobile.scrcpy",
            );
        }
    };
    let adb = adb_program(&scrcpy);
    let connect_port = port(&body["port"]);
    let pair_port = port(&body["pairPort"]);
    let code = body["code"].as_str().unwrap_or("").trim();
    let requested = body["deviceId"].as_str().unwrap_or("");
    let explicit_ip = body["ip"].as_str().unwrap_or("").trim();
    let (ip, connected_serial) =
        if !requested.is_empty() && requested != "*" && explicit_ip.is_empty() {
            let Some(device) = crate::devices::snapshot(app).into_iter().find(|device| {
                device.id == requested || device.device_id.as_deref() == Some(requested)
            }) else {
                return fail(404, "selected phone is unavailable");
            };
            let serial = device.usb_serial.or(device.wifi_target);
            if device.ip.is_none() && serial.is_none() {
                return fail(409, "selected phone has no mirror connection");
            }
            (device.ip, serial)
        } else {
            (pick_target_ip(app, &body, remote.as_deref()), None)
        };
    let serial = match (ip.as_deref(), connected_serial) {
        (None, Some(serial)) => serial,
        (target, _) => match resolve_target(&adb, target, connect_port, pair_port, code) {
            Ok(serial) => serial,
            Err(msg) => return fail(500, &msg),
        },
    };
    if let Some(ref resolved_ip) = ip {
        app.remember_phone_ip(resolved_ip);
    }

    let record_path = if body["record"].as_bool().unwrap_or(false) {
        let fname = format!("mirror-{}.mp4", crate::state::now_unix());
        Some(app.inbox.join(fname).to_string_lossy().into_owned())
    } else {
        None
    };

    let opts = MirrorOptions {
        fps: body["fps"].as_u64().map(|v| v as u32),
        max_size: body["maxSize"].as_u64().map(|v| v as u32),
        bitrate: body["bitrate"].as_str().map(String::from),
        turn_screen_off: body["screenOff"].as_bool().unwrap_or(false),
        stay_awake: body["stayAwake"].as_bool().unwrap_or(true),
        no_audio: body["noAudio"].as_bool().unwrap_or(false),
        start_app: body["startApp"].as_str().map(String::from),
        record_path,
    };

    let label = opts
        .start_app
        .as_deref()
        .map(|a| format!("App window: {a}"))
        .unwrap_or_else(|| "Phone screen mirror".into());

    match spawn_scrcpy_opts(&scrcpy, &adb, &serial, &opts) {
        Ok(()) => {
            app.state
                .add_timeline("mirror", &serial, &label, "Started via scrcpy", "");
            ok_json(json!({ "ok": true, "serial": serial }))
        }
        Err(msg) => fail(500, &msg),
    }
}

pub fn install_apk(app: &App, req: &mut Request, url: &str) -> Reply {
    let raw_name = query(url, "name").unwrap_or_else(|| "package.apk".into());
    let name = crate::files::safe_name(&raw_name);
    if !name.to_ascii_lowercase().ends_with(".apk") {
        return fail(400, "select a .apk Android package");
    }
    let tmp_dir = std::env::temp_dir().join("forwardclash-apk");
    let _ = std::fs::create_dir_all(&tmp_dir);
    let apk_path = tmp_dir.join(&name);

    let mut bytes = Vec::new();
    if req
        .as_reader()
        .take(256 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.is_empty()
    {
        return fail(400, "empty apk payload");
    }
    if std::fs::write(&apk_path, &bytes).is_err() {
        return fail(500, "cannot stage apk locally");
    }

    let adb = resolve_adb();
    let preferred = query(url, "ip").or_else(|| app.last_phone_ip());
    let serial = match resolve_target(&adb, preferred.as_deref(), None, None, "") {
        Ok(s) => s,
        Err(e) => {
            let _ = std::fs::remove_file(&apk_path);
            return fail(400, &e);
        }
    };
    let path_str = apk_path.to_string_lossy().into_owned();
    let res = run_adb(&adb, &["-s", &serial, "install", "-r", &path_str]);
    let _ = std::fs::remove_file(&apk_path);
    match res {
        Ok(out) => {
            app.state
                .add_timeline("apps", &serial, &format!("Installed {name}"), &out, "");
            ok_json(json!({ "ok": true, "serial": serial, "output": out.trim() }))
        }
        Err(e) => fail(500, &e),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::{
        build_path_env, matches_ip, online_target, parse_adb_devices, parse_mdns_entries,
        parse_mdns_targets, parse_wlan_ip,
    };

    #[test]
    fn parses_online_adb_devices() {
        let raw = "List of devices attached\n3080861152000FC\tdevice\n192.168.1.4:5555\tdevice\nold\toffline\n\n";
        assert_eq!(
            parse_adb_devices(raw, &[])
                .into_iter()
                .map(|d| d.serial)
                .collect::<Vec<_>>(),
            vec!["3080861152000FC", "192.168.1.4:5555"]
        );
    }

    #[test]
    fn parses_adb_devices_with_model_and_transport() {
        let raw = "List of devices attached\n\
            3080861152000FC        device product:2011i model:I2011 device:2011 transport_id:5\n\
            192.168.1.6:5555       device product:2011i model:Pixel_8 device:2011 transport_id:6\n";
        let devs = parse_adb_devices(raw, &[]);
        assert_eq!(devs.len(), 2);
        assert_eq!(devs[0].model, "I2011");
        assert!(devs[0].is_usb);
        assert_eq!(devs[0].ip, None);
        assert_eq!(devs[1].model, "Pixel 8");
        assert!(!devs[1].is_usb);
        assert_eq!(devs[1].ip.as_deref(), Some("192.168.1.6"));
    }

    #[test]
    fn wireless_service_serial_is_not_a_usb_transport() {
        let raw = "adb-phone-abc._adb-tls-connect._tcp device model:Pixel_8\n";
        let services = parse_mdns_entries(
            "adb-phone-abc _adb._tcp 192.168.1.4:5555\n\
             adb-phone-abcd _adb-tls-connect._tcp 192.168.1.5:40000\n\
             adb-phone-abc _adb-tls-connect._tcp 192.168.1.6:40001",
        );
        let devs = parse_adb_devices(raw, &services);
        assert!(!devs[0].is_usb);
        assert_eq!(devs[0].serial, "adb-phone-abc._adb-tls-connect._tcp");
        assert_eq!(devs[0].ip.as_deref(), Some("192.168.1.6"));
        let unadvertised = parse_adb_devices(raw, &[]);
        assert!(!unadvertised[0].is_usb);
        assert_eq!(unadvertised[0].ip, None);
    }

    #[test]
    fn selects_the_requested_phone_across_usb_and_wireless_transports() {
        let raw =
            "phone-a device\n192.168.1.4:5555 device\nadb-phone-b._adb-tls-connect._tcp device";
        let devices = parse_adb_devices(raw, &[]);
        let route = |serial: &str| match serial {
            "phone-a" => Some("192.168.1.4".into()),
            "adb-phone-b._adb-tls-connect._tcp" => Some("192.168.1.5".into()),
            _ => None,
        };
        let selected = online_target(&devices, Some("192.168.1.5"), route).unwrap();
        assert_eq!(selected.serial, "adb-phone-b._adb-tls-connect._tcp");
        assert!(!selected.is_usb);
        assert!(online_target(&devices, Some("192.168.1.6"), route).is_none());
        let direct = online_target(&devices, Some("192.168.1.4"), |_| {
            panic!("unexpected route lookup")
        })
        .unwrap();
        assert_eq!(direct.serial, "192.168.1.4:5555");
    }

    #[test]
    fn parses_mdns_connect_services() {
        let raw = "List of discovered mdns services\n\
            adb-3080861152000FC-abc\t_adb-tls-connect._tcp.\t192.168.1.4:41234\n\
            adb-3080861152000FC-xyz\t_adb._tcp\t192.168.1.4:5555\n\
            adb-pair\t_adb-tls-pairing._tcp.\t192.168.1.4:37890\n";
        assert_eq!(parse_mdns_targets(raw), vec!["192.168.1.4:41234"]);
        let entries = parse_mdns_entries(raw);
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_tls);
        assert!(!entries[1].is_tls);
        assert!(matches_ip("192.168.1.4:41234", Some("192.168.1.4")));
        assert!(!matches_ip("192.168.1.40:41234", Some("192.168.1.4")));
    }

    #[test]
    fn parses_wlan_ip_from_route() {
        let route = "10.205.60.140/30 dev rmnet_data2 proto kernel scope link src 10.205.60.142\n\
            192.168.1.0/24 dev wlan0 proto kernel scope link src 192.168.1.6\n";
        assert_eq!(parse_wlan_ip(route).as_deref(), Some("192.168.1.6"));
    }

    #[test]
    fn prepends_tool_dirs_without_duplicating() {
        let temp = std::env::temp_dir();
        let existing = std::env::join_paths([&temp]).unwrap_or_else(|_| OsString::new());
        let dirs = std::slice::from_ref(&temp);
        let joined = build_path_env(Some(&temp), dirs, Some(existing)).unwrap();
        let items: Vec<PathBuf> = std::env::split_paths(&joined).collect();
        assert_eq!(items.iter().filter(|p| *p == &temp).count(), 1);
    }
}
