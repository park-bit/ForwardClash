//! Connection Doctor: local network, firewall, tool, ADB, and permission diagnostics.

#[cfg(windows)]
use std::process::Command;

use serde_json::{json, Value};

use crate::{mirror, App};

#[derive(Clone, Debug)]
pub struct CheckItem {
    pub id: String,
    pub title: String,
    pub status: String, // "ok" | "warn" | "fail"
    pub detail: String,
    pub fix: Option<String>,
    pub fix_label: Option<String>,
}

impl CheckItem {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "status": self.status,
            "detail": self.detail,
            "fix": self.fix,
            "fixLabel": self.fix_label,
        })
    }
}

pub fn diagnose(app: &App) -> Value {
    let mut checks = Vec::new();

    // 1. Server and LAN reachability
    let ip_opt = crate::lan_ip();
    let ip_label = ip_opt.as_deref().unwrap_or("unavailable");
    let loopback_ok = std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], app.port)),
        std::time::Duration::from_millis(350),
    )
    .is_ok();
    checks.push(CheckItem {
        id: "server".into(),
        title: "HTTP and UDP bridge".into(),
        status: if loopback_ok { "ok" } else { "warn" }.into(),
        detail: format!(
            "Listening on {ip_label}:{} (UDP beacon {})",
            app.port,
            app.port + 1
        ),
        fix: None,
        fix_label: None,
    });

    // 2. Network profile & firewall (Windows)
    checks.push(check_network_profile());
    checks.push(check_firewall(app.port));

    // 3. Bundled adb and scrcpy tools
    let scrcpy = mirror::find_scrcpy();
    let adb = mirror::resolve_adb();
    let adb_list = mirror::list_adb_devices();
    checks.push(CheckItem {
        id: "tools".into(),
        title: "ADB and scrcpy tools".into(),
        status: if scrcpy.is_some() && !adb.as_os_str().is_empty() {
            "ok"
        } else {
            "warn"
        }
        .into(),
        detail: match scrcpy {
            Some(p) => format!(
                "scrcpy ready ({}), {} ADB target(s) attached",
                p.display(),
                adb_list.len()
            ),
            None => "scrcpy not found on PATH yet (will install on first mirror)".into(),
        },
        fix: if adb_list.is_empty() {
            None
        } else {
            Some("adb_reverse".into())
        },
        fix_label: if adb_list.is_empty() {
            None
        } else {
            Some("Bridge USB ADB (adb reverse)".into())
        },
    });

    // 4. Connected phone health & Android 15+ permission elevation
    let telemetry = app.state.telemetry_map();
    let devices = crate::devices::snapshot(app);
    if devices.is_empty() {
        checks.push(CheckItem {
            id: "phones".into(),
            title: "Phone connection".into(),
            status: "warn".into(),
            detail: "No phone connected yet. Open ForwardClash on phone or plug USB.".into(),
            fix: None,
            fix_label: None,
        });
    } else {
        for dev in &devices {
            let key = dev.device_id.as_deref().unwrap_or(&dev.id);
            let tel = telemetry.get(key);
            let tier = tel
                .and_then(|v| v["powerTier"].as_str())
                .unwrap_or("standard");
            let missing_len = tel
                .and_then(|v| v["missingPerms"].as_array())
                .map_or(0, Vec::len);
            let detail = if !dev.paired {
                format!(
                    "{} is visible ({}) and waiting to pair",
                    dev.name, dev.transport
                )
            } else if missing_len > 0 {
                format!(
                    "{} ({tier}): {missing_len} optional permission(s) not enabled yet",
                    dev.name
                )
            } else {
                format!("{} healthy via {} ({tier} tier)", dev.name, dev.transport)
            };
            let status = if !dev.paired {
                "warn"
            } else if missing_len > 0 {
                "warn"
            } else {
                "ok"
            };
            let can_elevate = dev.usb_serial.is_some() || dev.wifi_target.is_some();
            checks.push(CheckItem {
                id: format!("dev-{}", dev.id),
                title: format!("Device: {}", dev.name),
                status: status.into(),
                detail,
                fix: can_elevate.then(|| "elevate_android".into()),
                fix_label: can_elevate.then(|| "Grant Elevated via ADB".into()),
            });
        }
    }

    json!({
        "ip": ip_opt,
        "port": app.port,
        "checks": checks.iter().map(CheckItem::to_json).collect::<Vec<_>>(),
    })
}

pub fn apply_fix(app: &App, fix: &str) -> Result<String, String> {
    match fix {
        "adb_reverse" => {
            let bridged = mirror::reverse_port_all(app.port)?;
            Ok(format!("USB ADB reverse active on {bridged} device(s)"))
        }
        "elevate_android" => {
            let count = mirror::elevate_appops_all()?;
            Ok(format!(
                "Granted background clipboard and sensitive notification permissions on {count} device(s)"
            ))
        }
        "open_firewall" => {
            #[cfg(windows)]
            {
                let _ = Command::new("control")
                    .args(["/name", "Microsoft.WindowsFirewall"])
                    .spawn();
                return Ok("Opened Windows Firewall settings".into());
            }
            #[allow(unreachable_code)]
            Err("Windows Firewall settings only on Windows".into())
        }
        "open_network_settings" => {
            #[cfg(windows)]
            {
                let _ = crate::platform::open_target("ms-settings:network-status");
                return Ok("Opened Windows Network settings".into());
            }
            #[allow(unreachable_code)]
            Err("only supported on Windows".into())
        }
        _ => Err("unknown doctor fix".into()),
    }
}

#[cfg(windows)]
fn check_network_profile() -> CheckItem {
    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-NetConnectionProfile | ForEach-Object { \"$($_.Name):$($_.NetworkCategory)\" }",
        ])
        .output();
    match out {
        Ok(o) if o.status.success() => {
            let text = String::from_utf8_lossy(&o.stdout);
            let lines: Vec<&str> = text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            let has_public = lines.iter().any(|l| l.ends_with(":Public"));
            let has_private = lines
                .iter()
                .any(|l| l.ends_with(":Private") || l.ends_with(":DomainAuthenticated"));
            if has_public && !has_private {
                CheckItem {
                    id: "net_profile".into(),
                    title: "Windows Network Profile".into(),
                    status: "warn".into(),
                    detail: format!(
                        "Active network is set to Public ({}). Windows may block phone discovery unless set to Private.",
                        lines.join(", ")
                    ),
                    fix: Some("open_network_settings".into()),
                    fix_label: Some("Open Network Settings".into()),
                }
            } else {
                CheckItem {
                    id: "net_profile".into(),
                    title: "Windows Network Profile".into(),
                    status: "ok".into(),
                    detail: if lines.is_empty() {
                        "Local network active".into()
                    } else {
                        lines.join(", ")
                    },
                    fix: None,
                    fix_label: None,
                }
            }
        }
        _ => CheckItem {
            id: "net_profile".into(),
            title: "Network Profile".into(),
            status: "ok".into(),
            detail: "Network adapter active".into(),
            fix: None,
            fix_label: None,
        },
    }
}

#[cfg(not(windows))]
fn check_network_profile() -> CheckItem {
    CheckItem {
        id: "net_profile".into(),
        title: "Local Network".into(),
        status: "ok".into(),
        detail: "Host local interface ready".into(),
        fix: None,
        fix_label: None,
    }
}

#[cfg(windows)]
fn check_firewall(port: u16) -> CheckItem {
    let out = Command::new("netsh")
        .args(["advfirewall", "firewall", "show", "rule", "name=all"])
        .output();
    let has_rule = out.ok().is_some_and(|o| {
        let txt = String::from_utf8_lossy(&o.stdout).to_ascii_lowercase();
        txt.contains("forwardclash") || txt.contains(&port.to_string())
    });
    if has_rule {
        CheckItem {
            id: "firewall".into(),
            title: "Windows Firewall".into(),
            status: "ok".into(),
            detail: format!("Inbound rule detected for ForwardClash / port {port}"),
            fix: None,
            fix_label: None,
        }
    } else {
        CheckItem {
            id: "firewall".into(),
            title: "Windows Firewall".into(),
            status: "warn".into(),
            detail: format!(
                "No explicit rule matched for ForwardClash on port {port}. If your phone cannot reach the PC on the same Wi-Fi, allow ForwardClash.exe in Windows Firewall."
            ),
            fix: Some("open_firewall".into()),
            fix_label: Some("Open Windows Firewall".into()),
        }
    }
}

#[cfg(not(windows))]
fn check_firewall(port: u16) -> CheckItem {
    CheckItem {
        id: "firewall".into(),
        title: "Firewall".into(),
        status: "ok".into(),
        detail: format!(
            "Allow inbound TCP {port} and UDP {} on LAN if a host firewall is active",
            port + 1
        ),
        fix: None,
        fix_label: None,
    }
}
