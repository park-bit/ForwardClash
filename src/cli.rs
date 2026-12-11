//! Command-line mode talking to a running ForwardClash local instance.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::saved_token;

pub enum CliAction {
    RunServer { minimized: bool },
    Handled(i32),
}

#[cfg(windows)]
fn attach_parent_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(dw_process_id: u32) -> i32;
    }
    // SAFETY: best-effort attach to parent shell console when run from CLI.
    unsafe {
        AttachConsole(u32::MAX);
    }
}

#[cfg(not(windows))]
fn attach_parent_console() {}

pub fn handle_args(data_dir: &Path, port: u16) -> CliAction {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return CliAction::RunServer { minimized: false };
    }
    if args.len() == 1 && (args[0] == "--minimized" || args[0] == "--tray") {
        return CliAction::RunServer { minimized: true };
    }
    attach_parent_console();

    match args[0].as_str() {
        "-h" | "--help" | "help" => {
            print_help();
            CliAction::Handled(0)
        }
        "status" => CliAction::Handled(cmd_status(data_dir, port)),
        "doctor" => CliAction::Handled(cmd_doctor(data_dir, port)),
        "ring" => CliAction::Handled(cmd_ring(data_dir, port)),
        "open" => {
            let Some(url) = args.get(1) else {
                eprintln!("Usage: forwardclash open <url>");
                return CliAction::Handled(2);
            };
            CliAction::Handled(cmd_open(data_dir, port, url))
        }
        "clip" => {
            let text = if args.len() > 1 {
                args[1..].join(" ")
            } else {
                let mut buf = String::new();
                let _ = std::io::stdin().read_to_string(&mut buf);
                buf
            };
            if text.is_empty() {
                CliAction::Handled(cmd_get_clip(data_dir, port))
            } else {
                CliAction::Handled(cmd_set_clip(data_dir, port, &text))
            }
        }
        "send" => {
            if args.len() < 2 {
                eprintln!("Usage: forwardclash send <file-or-folder>...");
                return CliAction::Handled(2);
            }
            CliAction::Handled(cmd_send(data_dir, port, &args[1..]))
        }
        "notify-when" => CliAction::Handled(cmd_notify_when(data_dir, port, &args[1..])),
        other => {
            // Double-click or SendTo on Windows may pass raw file paths directly as args.
            if Path::new(other).exists() {
                CliAction::Handled(cmd_send(data_dir, port, &args))
            } else {
                eprintln!("Unknown subcommand: {other}\n");
                print_help();
                CliAction::Handled(2)
            }
        }
    }
}

fn print_help() {
    println!("ForwardClash {} CLI", env!("CARGO_PKG_VERSION"));
    println!("Usage:");
    println!("  forwardclash [--minimized]         Start desktop tray + server");
    println!("  forwardclash status                List connected devices");
    println!("  forwardclash doctor                Run Connection Doctor checks");
    println!("  forwardclash clip [text]           Read or push clipboard text");
    println!("  forwardclash open <url>            Open a URL on connected phone");
    println!("  forwardclash ring                  Ring connected phone to find it");
    println!("  forwardclash send <path...>        Stage files or folders for phone");
    println!("  forwardclash notify-when <pid | -- cmd...>  Alert phone when task ends");
}

fn load_token(data_dir: &Path) -> Result<String, i32> {
    let raw = std::fs::read_to_string(data_dir.join("token")).unwrap_or_default();
    match saved_token(&raw) {
        Some(t) => Ok(t),
        None => {
            eprintln!("ForwardClash token not found. Start ForwardClash once first.");
            Err(1)
        }
    }
}

fn local_api(
    data_dir: &Path,
    port: u16,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, String> {
    let token = load_token(data_dir).map_err(|_| "missing pairing token".to_string())?;
    let mut stream = TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_secs(3),
    )
    .map_err(|_| format!("ForwardClash is not running on 127.0.0.1:{port}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));

    let payload = body.map(|v| v.to_string()).unwrap_or_default();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Token: {token}\r\nConnection: close\r\n"
    );
    if body.is_some() {
        req.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            payload.len()
        ));
    }
    req.push_str("\r\n");
    req.push_str(&payload);

    stream
        .write_all(req.as_bytes())
        .map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw).map_err(|e| e.to_string())?;
    let (head, body_str) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let code = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(500);
    let parsed: Value =
        serde_json::from_str(body_str).unwrap_or_else(|_| json!({ "raw": body_str }));
    if code >= 400 {
        let msg = parsed["error"]
            .as_str()
            .unwrap_or("request failed")
            .to_string();
        return Err(msg);
    }
    Ok(parsed)
}

fn cmd_status(data_dir: &Path, port: u16) -> i32 {
    match local_api(data_dir, port, "GET", "/api/devices", None) {
        Ok(v) => {
            let empty = Vec::new();
            let list = v["devices"].as_array().unwrap_or(&empty);
            if list.is_empty() {
                println!("No devices discovered yet.");
            } else {
                for d in list {
                    let name = d["name"].as_str().unwrap_or("Phone");
                    let paired = if d["paired"].as_bool().unwrap_or(false) {
                        "connected"
                    } else {
                        "visible"
                    };
                    let tr = d["transport"].as_str().unwrap_or("");
                    let bat = d["battery"]
                        .as_i64()
                        .map(|b| format!(" {b}%"))
                        .unwrap_or_default();
                    println!("- {name}{bat} [{paired}, {tr}]");
                }
            }
            0
        }
        Err(e) => {
            eprintln!("Error: {e}");
            1
        }
    }
}

fn cmd_doctor(data_dir: &Path, port: u16) -> i32 {
    match local_api(data_dir, port, "GET", "/api/doctor", None) {
        Ok(v) => {
            println!(
                "ForwardClash Doctor ({}:{})",
                v["ip"].as_str().unwrap_or("-"),
                port
            );
            if let Some(checks) = v["checks"].as_array() {
                for c in checks {
                    let status = c["status"].as_str().unwrap_or("?");
                    let title = c["title"].as_str().unwrap_or("");
                    let detail = c["detail"].as_str().unwrap_or("");
                    println!("[{:^4}] {title}: {detail}", status.to_ascii_uppercase());
                }
            }
            0
        }
        Err(e) => {
            eprintln!("Error: {e}");
            1
        }
    }
}

fn cmd_ring(data_dir: &Path, port: u16) -> i32 {
    match local_api(data_dir, port, "POST", "/api/phone/ring", Some(&json!({}))) {
        Ok(_) => {
            println!("Ringing phone.");
            0
        }
        Err(e) => {
            eprintln!("Error: {e}");
            1
        }
    }
}

fn cmd_open(data_dir: &Path, port: u16, url: &str) -> i32 {
    match local_api(
        data_dir,
        port,
        "POST",
        "/api/handoff",
        Some(&json!({ "url": url })),
    ) {
        Ok(_) => {
            println!("Sent link to phone.");
            0
        }
        Err(e) => {
            eprintln!("Error: {e}");
            1
        }
    }
}

fn cmd_get_clip(data_dir: &Path, port: u16) -> i32 {
    match local_api(data_dir, port, "GET", "/api/clip", None) {
        Ok(v) => {
            if let Some(t) = v["text"].as_str() {
                println!("{t}");
            }
            0
        }
        Err(e) => {
            eprintln!("Error: {e}");
            1
        }
    }
}

fn cmd_set_clip(data_dir: &Path, port: u16, text: &str) -> i32 {
    match local_api(
        data_dir,
        port,
        "POST",
        "/api/clip",
        Some(&json!({ "text": text })),
    ) {
        Ok(_) => {
            println!("Copied to PC and phone clipboard.");
            0
        }
        Err(e) => {
            eprintln!("Error: {e}");
            1
        }
    }
}

fn cmd_send(data_dir: &Path, port: u16, paths: &[String]) -> i32 {
    let resolved: Vec<String> = paths
        .iter()
        .filter_map(|p| std::fs::canonicalize(PathBuf::from(p)).ok())
        .filter_map(|p| p.to_str().map(String::from))
        .collect();
    if resolved.is_empty() {
        eprintln!("No existing files found to send.");
        return 1;
    }
    match local_api(
        data_dir,
        port,
        "POST",
        "/api/outbox/stage",
        Some(&json!({ "paths": resolved })),
    ) {
        Ok(v) => {
            let staged = v["staged"].as_u64().unwrap_or(0);
            println!("Queued {staged} item(s) for phone.");
            0
        }
        Err(e) => {
            eprintln!("Error: {e}");
            1
        }
    }
}

fn cmd_notify_when(data_dir: &Path, port: u16, args: &[String]) -> i32 {
    if args.is_empty() {
        eprintln!("Usage: forwardclash notify-when <pid | -- command...>");
        return 2;
    }
    let task_id = format!(
        "task-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );

    if args[0] == "--" && args.len() > 1 {
        let label = args[1..].join(" ");
        let _ = local_api(
            data_dir,
            port,
            "POST",
            "/api/tasks/notify",
            Some(&json!({ "id": task_id, "label": label, "status": "running" })),
        );
        let status = Command::new(&args[1]).args(&args[2..]).status();
        let code = status.map(|s| s.code().unwrap_or(1)).unwrap_or(1);
        let state = if code == 0 { "done" } else { "failed" };
        let _ = local_api(
            data_dir,
            port,
            "POST",
            "/api/tasks/notify",
            Some(&json!({ "id": task_id, "label": label, "status": state, "exitCode": code })),
        );
        return code;
    }

    if let Ok(pid) = args[0].parse::<u32>() {
        let label = format!("Process {pid}");
        let _ = local_api(
            data_dir,
            port,
            "POST",
            "/api/tasks/notify",
            Some(&json!({ "id": task_id, "label": label, "status": "running" })),
        );
        let target = sysinfo::Pid::from_u32(pid);
        let mut sys = sysinfo::System::new();
        loop {
            sys.refresh_processes_specifics(
                sysinfo::ProcessesToUpdate::Some(&[target]),
                true,
                sysinfo::ProcessRefreshKind::new(),
            );
            if sys.process(target).is_none() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        let _ = local_api(
            data_dir,
            port,
            "POST",
            "/api/tasks/notify",
            Some(&json!({ "id": task_id, "label": label, "status": "done", "exitCode": 0 })),
        );
        println!("Process {pid} finished; phone notified.");
        return 0;
    }

    eprintln!("Usage: forwardclash notify-when <pid | -- command...>");
    2
}
