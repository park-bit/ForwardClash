//! Screen mirroring: the PC runs adb + scrcpy against the phone.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{json, Value};
use tiny_http::Request;

use crate::{fail, ok_json, read_json, App, Reply};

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

fn find_scrcpy() -> Option<PathBuf> {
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

fn adb_program(scrcpy: &Path) -> PathBuf {
    if let Some(parent) = scrcpy.parent() {
        if !parent.as_os_str().is_empty() {
            let bundled = parent.join(if cfg!(windows) { "adb.exe" } else { "adb" });
            if bundled.is_file() {
                return bundled;
            }
        }
    }
    PathBuf::from("adb")
}

fn run_adb(adb: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(adb);
    cmd.args(args).stdin(Stdio::null());
    let out = no_window(&mut cmd).output().map_err(|_| {
        "adb not found on PC - install scrcpy (which includes adb) and add it to PATH".to_string()
    })?;
    Ok(format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    ))
}

fn parse_adb_devices(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let serial = parts.next()?;
            let state = parts.next()?;
            (state == "device").then(|| serial.to_string())
        })
        .collect()
}

fn parse_mdns_targets(output: &str) -> Vec<String> {
    output
        .lines()
        .filter(|line| line.contains("_adb-tls-connect._tcp"))
        .filter_map(|line| {
            let target = line.split_whitespace().last()?;
            target.contains(':').then(|| target.to_string())
        })
        .collect()
}

fn matches_ip(serial: &str, ip: Option<&str>) -> bool {
    ip.is_some_and(|addr| serial.starts_with(addr) && serial[addr.len()..].starts_with(':'))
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

    let devices = parse_adb_devices(&run_adb(adb, &["devices"])?);
    if let Some(usb) = devices.iter().find(|s| !s.contains(':')).cloned() {
        // Enable tcpip 5555 while USB is attached so wireless mirroring works after unplugging.
        if !devices.iter().any(|s| s.ends_with(":5555")) {
            let _ = run_adb(adb, &["-s", &usb, "tcpip", "5555"]);
            std::thread::sleep(Duration::from_millis(1500));
            if let Some(ip) = preferred_ip {
                let _ = run_adb(adb, &["connect", &format!("{ip}:5555")]);
            }
        }
        return Ok(usb);
    }
    if let Some(net) = devices
        .iter()
        .find(|s| matches_ip(s, preferred_ip))
        .cloned()
    {
        return Ok(net);
    }
    if let Some(any) = devices.into_iter().next() {
        return Ok(any);
    }

    let mut mdns = parse_mdns_targets(&run_adb(adb, &["mdns", "services"])?);
    mdns.sort_by_key(|t| usize::from(!matches_ip(t, preferred_ip)));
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

fn spawn_scrcpy(scrcpy: &Path, serial: &str) -> Result<(), String> {
    let mut cmd = Command::new(scrcpy);
    cmd.args(["-s", serial])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = no_window(&mut cmd)
        .spawn()
        .map_err(|_| "scrcpy not found on PC - install it and add it to PATH".to_string())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

pub fn launch_auto(preferred_ip: Option<&str>) -> Result<(), String> {
    let scrcpy = find_scrcpy().ok_or_else(|| {
        "scrcpy not found on PC.\n\nInstall it with:\n  winget install Genymobile.scrcpy"
            .to_string()
    })?;
    let adb = adb_program(&scrcpy);
    let serial = resolve_target(&adb, preferred_ip, None, None, "")?;
    spawn_scrcpy(&scrcpy, &serial)
}

pub fn start(app: &App, req: &mut Request) -> Reply {
    let Some(ip) = req.remote_addr().map(|a| a.ip().to_string()) else {
        return fail(400, "no address");
    };
    let Some(body) = read_json(req) else {
        return fail(400, "bad request");
    };
    let scrcpy = match find_scrcpy() {
        Some(path) => path,
        None => {
            return fail(
                500,
                "scrcpy not found on PC - install it (winget install Genymobile.scrcpy)",
            );
        }
    };
    let adb = adb_program(&scrcpy);
    let connect_port = port(&body["port"]);
    let pair_port = port(&body["pairPort"]);
    let code = body["code"].as_str().unwrap_or("").trim();

    let serial = match resolve_target(&adb, Some(&ip), connect_port, pair_port, code) {
        Ok(s) => s,
        Err(msg) => return fail(500, &msg),
    };
    app.remember_phone_ip(&ip);

    match spawn_scrcpy(&scrcpy, &serial) {
        Ok(()) => ok_json(json!({ "ok": true, "serial": serial })),
        Err(msg) => fail(500, &msg),
    }
}

#[cfg(test)]
mod tests {
    use super::{matches_ip, parse_adb_devices, parse_mdns_targets};

    #[test]
    fn parses_online_adb_devices() {
        let raw = "List of devices attached\n3080861152000FC\tdevice\n192.168.1.4:5555\tdevice\nold\toffline\n\n";
        assert_eq!(
            parse_adb_devices(raw),
            vec!["3080861152000FC", "192.168.1.4:5555"]
        );
    }

    #[test]
    fn parses_mdns_connect_services() {
        let raw = "List of discovered mdns services\nadb-3080861152000FC-abc\t_adb-tls-connect._tcp.\t192.168.1.4:41234\nadb-pair\t_adb-tls-pairing._tcp.\t192.168.1.4:37890\n";
        assert_eq!(parse_mdns_targets(raw), vec!["192.168.1.4:41234"]);
        assert!(matches_ip("192.168.1.4:41234", Some("192.168.1.4")));
        assert!(!matches_ip("192.168.1.40:41234", Some("192.168.1.4")));
    }
}
