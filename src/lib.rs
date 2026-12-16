mod cli;
mod client;
mod clip;
#[cfg(windows)]
mod desktop;
mod devices;
mod doctor;
mod files;
mod hub;
mod localsend;
#[cfg(test)]
mod loopback_tests;
mod mirror;
mod platform;
mod state;
#[cfg(windows)]
mod tray;

use std::io::{Cursor, Read, Write};
use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{json, Value};
use tiny_http::{Header, Method, Request, Response, Server};

const PAGE: &str = include_str!("ui/index.html");
const APP_CSS: &str = include_str!("ui/app.css");
const APP_JS: &str = include_str!("ui/app.js");
const ICON: &str = include_str!("icon.svg");
const MANIFEST: &str = include_str!("manifest.webmanifest");
const DEFAULT_PORT: u16 = 8765;
const MAX_JSON: u64 = 2 * 1024 * 1024;
const CSP: &str =
    "default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; \
script-src 'self' 'unsafe-inline'; connect-src 'self'; manifest-src 'self'; base-uri 'none'; \
form-action 'none'; frame-ancestors 'none'";

pub struct App {
    pub token: String,
    pub lan_ip: String,
    pub port: u16,
    pub clipboard: Mutex<Option<arboard::Clipboard>>,
    pub system: Mutex<sysinfo::System>,
    pub inbox: PathBuf,
    pub outbox: PathBuf,
    pub data_dir: PathBuf,
    pub phone_ip: Mutex<Option<String>>,
    pub devices: devices::DeviceHub,
    pub state: Arc<state::StateHub>,
    pub localsend: Arc<localsend::LocalSendHub>,
}

impl App {
    pub fn remember_phone_ip(&self, ip: &str) {
        if is_local_ip(ip) {
            return;
        }
        let mut guard = lock(&self.phone_ip);
        if guard.as_deref() == Some(ip) {
            return;
        }
        *guard = Some(ip.to_string());
        let _ = std::fs::write(self.data_dir.join("phone_ip"), ip);
    }

    pub fn last_phone_ip(&self) -> Option<String> {
        lock(&self.phone_ip).clone()
    }

    pub fn clear_phone_ip_if(&self, ip: Option<&str>) {
        let mut guard = lock(&self.phone_ip);
        let should_clear = match (ip, guard.as_deref()) {
            (None, _) => true,
            (Some(target), Some(cur)) => target == cur,
            (Some(_), None) => false,
        };
        if should_clear {
            *guard = None;
            let _ = std::fs::remove_file(self.data_dir.join("phone_ip"));
        }
    }
}

pub type Reply = Response<Box<dyn Read + Send>>;

/// Locks a mutex even if another request thread panicked while holding it.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn headers(content_type: &str) -> Vec<Header> {
    vec![
        header("Content-Type", content_type),
        header("Cache-Control", "no-store"),
        header("X-Content-Type-Options", "nosniff"),
        header("X-Frame-Options", "DENY"),
        header("Referrer-Policy", "no-referrer"),
        header("Content-Security-Policy", CSP),
        header(
            "Permissions-Policy",
            "camera=(), microphone=(), geolocation=()",
        ),
        header("Cross-Origin-Resource-Policy", "same-origin"),
    ]
}

pub fn reply(status: u16, content_type: &str, body: Vec<u8>) -> Reply {
    let len = body.len();
    Response::new(
        status.into(),
        headers(content_type),
        Box::new(Cursor::new(body)) as Box<dyn Read + Send>,
        Some(len),
        None,
    )
}

pub fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid header")
}

pub fn header_val(req: &Request, name: &str) -> Option<String> {
    req.headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str().to_string())
}

pub fn ok_json(v: Value) -> Reply {
    reply(200, "application/json", v.to_string().into_bytes())
}

pub fn fail(status: u16, msg: &str) -> Reply {
    reply(
        status,
        "application/json",
        json!({ "error": msg }).to_string().into_bytes(),
    )
}

pub fn query(url: &str, key: &str) -> Option<String> {
    let q = url.split_once('?')?.1;
    q.split('&')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| {
            percent_encoding::percent_decode_str(v)
                .decode_utf8_lossy()
                .into_owned()
        })
}

pub fn read_json(req: &mut Request) -> Option<Value> {
    let mut buf = Vec::new();
    req.as_reader().take(MAX_JSON).read_to_end(&mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
}

fn cookie_value(cookie: &str, name: &str) -> Option<String> {
    cookie
        .split(';')
        .filter_map(|part| part.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

fn token_matches(given: &str, token: &str) -> bool {
    !token.is_empty()
        && given.len() == token.len()
        && given
            .bytes()
            .zip(token.bytes())
            .fold(0u8, |a, (x, y)| a | (x ^ y))
            == 0
}

fn authorised(app: &App, req: &Request) -> bool {
    let from_header = req
        .headers()
        .iter()
        .find(|h| h.field.equiv("X-Token"))
        .map(|h| h.value.as_str().to_string());
    let from_cookie = req
        .headers()
        .iter()
        .find(|h| h.field.equiv("Cookie"))
        .and_then(|h| cookie_value(h.value.as_str(), "ll"));
    from_header
        .or_else(|| query(req.url(), "t"))
        .or(from_cookie)
        .is_some_and(|given| token_matches(&given, &app.token))
}

fn processes(app: &App) -> Reply {
    let mut sys = lock(&app.system);
    if sys.cpus().is_empty() {
        // CPU percentages need two samples. Only the first process-list request waits.
        sys.refresh_cpu_usage();
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    }
    sys.refresh_cpu_usage();
    sys.refresh_memory();
    sys.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::new().with_cpu().with_memory(),
    );
    let cores = sys.cpus().len().max(1) as f32;
    let mut list: Vec<_> = sys
        .processes()
        .values()
        .filter(|p| p.thread_kind().is_none())
        .map(|p| {
            (
                p.memory(),
                p.cpu_usage() / cores,
                p.pid().as_u32(),
                p.name().to_string_lossy().into_owned(),
            )
        })
        .collect();
    list.sort_by_key(|a| std::cmp::Reverse(a.0));
    list.truncate(60);

    let used = sys.used_memory();
    let total = sys.total_memory();
    let cpu = sys.global_cpu_usage();
    let os = [sysinfo::System::name(), sysinfo::System::os_version()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");

    ok_json(json!({
        "used": used,
        "total": total,
        "cpu": cpu,
        "cores": cores as u32,
        "host": sysinfo::System::host_name().unwrap_or_default(),
        "os": os,
        "uptime": sysinfo::System::uptime(),
        "list": list
            .iter()
            .map(|(m, c, id, n)| json!({ "pid": id, "name": n, "mem": m, "cpu": c }))
            .collect::<Vec<_>>()
    }))
}

fn handle(app: &App, mut req: Request) {
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("/");

    let response = match (req.method().clone(), path) {
        (Method::Get, "/") => reply(200, "text/html; charset=utf-8", PAGE.as_bytes().to_vec()),
        (Method::Get, "/app.css") => {
            reply(200, "text/css; charset=utf-8", APP_CSS.as_bytes().to_vec())
        }
        (Method::Get, "/app.js") => reply(
            200,
            "application/javascript; charset=utf-8",
            APP_JS.as_bytes().to_vec(),
        ),
        (Method::Get, "/icon.svg") | (Method::Get, "/favicon.svg") => {
            reply(200, "image/svg+xml", ICON.as_bytes().to_vec())
        }
        (Method::Get, "/manifest.webmanifest") => reply(
            200,
            "application/manifest+json",
            MANIFEST.as_bytes().to_vec(),
        ),
        (Method::Get, "/api/pair/auto") => devices::auto_token(app, &req),
        (Method::Post, "/api/pair/request") => devices::request_pair(app, &mut req),
        (Method::Get, "/api/pair/poll") => devices::poll_pair(app, &url),
        _ if !authorised(app, &req) => fail(401, "not paired - connect from PC or scan QR"),
        _ => {
            let dev_name = header_val(&req, "X-Device-Name");
            let dev_id = header_val(&req, "X-Device-Id");
            if let Some(addr) = req.remote_addr() {
                let ip = addr.ip().to_string();
                if !is_local_ip(&ip) {
                    app.remember_phone_ip(&ip);
                    if dev_name.is_some() || dev_id.is_some() {
                        app.devices
                            .record_paired_name(&ip, dev_id.as_deref(), dev_name.as_deref());
                    } else {
                        app.devices.seed_known_ip(Some(&ip));
                    }
                }
            }
            match (req.method().clone(), path) {
                (Method::Get, "/api/clip") => clip::get(app),
                (Method::Get, "/api/clip/image") => clip::get_image(app),
                (Method::Get, "/api/clip/thumb") => clip::get_thumb(app, &url),
                (Method::Get, "/api/clip/history") => clip::history(app),
                (Method::Get, "/api/clip/files") => clip::copied_files(),
                (Method::Post, "/api/clip") => clip::set_text(app, &mut req),
                (Method::Post, "/api/clip/image") => clip::set_image(app, &mut req),
                (Method::Post, "/api/clip/pin") => clip::pin(app, &mut req),
                (Method::Post, "/api/clip/delete") => clip::delete_history(app, &mut req),
                (Method::Post, "/api/clip/copy-history") => clip::restore_history(app, &mut req),
                (Method::Post, "/api/clip/files/stage") => clip::stage_copied_files(app),
                (Method::Get, "/api/files") => files::list(app),
                (Method::Get, "/api/files/all") => files::list_all(app),
                (Method::Post, "/api/files/open") => hub::open_files_folder(app, &mut req),
                (Method::Get, "/api/pair/info") => hub::pair_info(app),
                (Method::Get, "/api/download") => files::download(app, &url),
                (Method::Post, "/api/upload") => files::upload(app, &mut req, &url),
                (Method::Post, "/api/outbox/stage") => files::stage_outbox(app, &mut req),
                (Method::Post, "/api/files/delete") => files::delete_file(app, &mut req),
                (Method::Post, "/api/camera/upload") => files::upload_camera(app, &mut req, &url),
                (Method::Post, "/api/voice/upload") => files::upload_voice(app, &mut req, &url),
                (Method::Get, "/api/pc/browse") => files::browse_pc(app, &url),
                (Method::Get, "/api/pc/file") => files::download_pc_file(app, &url),
                (Method::Get, "/api/pc/screen.png") => hub::pc_screen(app, &req, &url),
                (Method::Post, "/api/pc/power") => hub::pc_power(app, &mut req),
                (Method::Get, "/api/processes") => processes(app),
                (Method::Get, "/api/devices") => devices::list_json(app),
                (Method::Post, "/api/devices/connect") => devices::connect_http(app, &mut req),
                (Method::Post, "/api/devices/disconnect") => {
                    devices::disconnect_http(app, &mut req)
                }
                (Method::Post, "/api/devices/remove") => devices::remove_http(app, &mut req),
                (Method::Post, "/api/mirror") => mirror::start(app, &mut req),
                (Method::Get, "/api/overview") => hub::overview(app),
                (Method::Get, "/api/prefs") => hub::get_prefs(app),
                (Method::Post, "/api/prefs") => hub::set_prefs(app, &mut req),
                (Method::Get, "/api/startup") => hub::get_startup(app),
                (Method::Post, "/api/startup") => hub::set_startup(app, &mut req),
                (Method::Get, "/api/permissions") => hub::get_permissions(app),
                (Method::Post, "/api/permissions") => hub::set_permissions(app, &mut req),
                (Method::Post, "/api/handoff") => hub::handoff(app, &mut req),
                (Method::Post, "/api/phone/telemetry") => hub::post_telemetry(app, &mut req),
                (Method::Post, "/api/phone/notifications") => {
                    hub::post_notifications(app, &mut req)
                }
                (Method::Post, "/api/phone/notifications/action") => {
                    hub::notification_action(app, &mut req)
                }
                (Method::Post, "/api/phone/messages") => hub::post_messages(app, &mut req),
                (Method::Get, "/api/phone/messages/thread") => hub::get_messages_thread(app, &url),
                (Method::Post, "/api/phone/messages/send") => {
                    hub::send_message_action(app, &mut req)
                }
                (Method::Post, "/api/phone/calls") => hub::post_calls(app, &mut req),
                (Method::Post, "/api/phone/calls/action") => hub::call_action(app, &mut req),
                (Method::Post, "/api/phone/ring") => hub::ring_phone(app, &mut req),
                (Method::Post, "/api/phone/toggle") => hub::phone_toggle(app, &mut req),
                (Method::Post, "/api/phone/type") => hub::phone_type(app, &mut req),
                (Method::Post, "/api/phone/media") => hub::post_phone_media(app, &mut req),
                (Method::Post, "/api/media/cmd") => hub::media_cmd(app, &mut req),
                (Method::Get, "/api/phone/apps") => hub::phone_apps(app, &url),
                (Method::Post, "/api/phone/apps") => hub::post_phone_apps(app, &mut req),
                (Method::Post, "/api/phone/install-apk") => {
                    mirror::install_apk(app, &mut req, &url)
                }
                (Method::Get, "/api/phone/poll") => hub::phone_poll(app, &req, &url),
                (Method::Post, "/api/phone/rpc/reply") => hub::phone_rpc_reply(app, &mut req),
                (Method::Post, "/api/phone/rpc/blob") => hub::phone_rpc_blob(app, &mut req, &url),
                (Method::Get, "/api/phone/photos") => hub::phone_photos(app, &url),
                (Method::Get, "/api/phone/photo/thumb") => hub::phone_photo_thumb(app, &url),
                (Method::Get, "/api/phone/photo/full") => hub::phone_photo_full(app, &url),
                (Method::Post, "/api/phone/photo/action") => hub::phone_photo_action(app, &mut req),
                (Method::Get, "/api/phone/storage") => hub::phone_storage_list(app, &url),
                (Method::Get, "/api/phone/storage/download") => {
                    hub::phone_storage_download(app, &url)
                }
                (Method::Post, "/api/phone/storage/action") => {
                    hub::phone_storage_action(app, &mut req)
                }
                (Method::Post, "/api/remote/input") => hub::remote_input(app, &mut req),
                (Method::Get, "/api/deck") => hub::get_deck(app),
                (Method::Post, "/api/deck") => hub::set_deck(app, &mut req),
                (Method::Post, "/api/deck/press") => hub::press_deck(app, &mut req),
                (Method::Get, "/api/rules") => hub::get_rules(app),
                (Method::Post, "/api/rules") => hub::set_rules(app, &mut req),
                (Method::Get, "/api/timeline") => hub::list_timeline(app, &url),
                (Method::Post, "/api/timeline/clear") => hub::clear_timeline(app),
                (Method::Get, "/api/queue") => hub::get_queue(app),
                (Method::Post, "/api/queue") => hub::add_queue(app, &mut req),
                (Method::Post, "/api/queue/cancel") => hub::cancel_queue(app, &mut req),
                (Method::Get, "/api/doctor") => hub::get_doctor(app),
                (Method::Post, "/api/doctor/fix") => hub::doctor_fix(app, &mut req),
                (Method::Get, "/api/tasks") => hub::list_tasks(app),
                (Method::Post, "/api/tasks/notify") => hub::task_notify(app, &mut req),
                (Method::Post, "/api/camera/request") => hub::camera_request(app, &mut req),
                (Method::Post, "/api/webcam/frame") => hub::post_webcam_frame(app, &mut req),
                (Method::Get, "/api/webcam/frame.jpg") => hub::get_webcam_frame(app),
                (Method::Post, "/api/localsend/send") => hub::localsend_send(app, &mut req),
                _ => fail(404, "not found"),
            }
        }
    };
    let _ = req.respond(response.with_chunked_threshold(usize::MAX));
}

fn saved_token(text: &str) -> Option<String> {
    let token = text.trim();
    if token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(token.to_string())
    } else {
        None
    }
}

fn load_token() -> std::io::Result<(String, PathBuf, PathBuf)> {
    let cfg_root = dirs::config_dir().unwrap_or_else(|| ".".into());
    let dir = cfg_root.join("forwardclash");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("token");
    if !file.exists() {
        let legacy = cfg_root.join("lanlink");
        if let Some(token) = std::fs::read_to_string(legacy.join("token"))
            .ok()
            .and_then(|t| saved_token(&t))
        {
            let _ = std::fs::write(&file, token.as_bytes());
        }
        if let Ok(ip) = std::fs::read_to_string(legacy.join("phone_ip")) {
            let _ = std::fs::write(dir.join("phone_ip"), ip);
        }
    }

    if let Some(token) = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| saved_token(&t))
    {
        return Ok((token, file, dir));
    }

    let mut raw = [0u8; 16];
    getrandom::getrandom(&mut raw).map_err(|e| std::io::Error::other(e.to_string()))?;
    let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut handle = opts.open(&file)?;
    handle.write_all(token.as_bytes())?;
    Ok((token, file, dir))
}

/// LAN address of this machine. A UDP "connect" sends no packets.
pub fn lan_ip() -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.168.255.254:9")
        .or_else(|_| s.connect("10.255.255.254:9"))
        .or_else(|_| s.connect("1.1.1.1:9"))
        .ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback()).then(|| ip.to_string())
}

/// Local interface IP used to reach a given peer IP (router Wi-Fi or phone hotspot).
pub fn lan_ip_for(peer_ip: &str) -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect((peer_ip, 9)).ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback()).then(|| ip.to_string())
}

/// Returns true when an IP belongs to a network interface on this machine.
pub fn is_local_ip(ip: &str) -> bool {
    ip.is_empty()
        || ip == "127.0.0.1"
        || ip == "::1"
        || ip
            .parse::<std::net::IpAddr>()
            .is_ok_and(|addr| UdpSocket::bind((addr, 0)).is_ok())
}

fn print_qr(url: &str) {
    if let Ok(code) = qrcode::QrCode::new(url) {
        let img = code
            .render::<qrcode::render::unicode::Dense1x2>()
            .dark_color(qrcode::render::unicode::Dense1x2::Light)
            .light_color(qrcode::render::unicode::Dense1x2::Dark)
            .build();
        println!("{img}");
    }
}

pub fn qr_svg(url: &str) -> String {
    use std::fmt::Write;
    let Ok(code) = qrcode::QrCode::new(url) else {
        return String::new();
    };
    let w = code.width();
    let total = w + 8;
    let mut rects = String::new();
    for (idx, color) in code.to_colors().into_iter().enumerate() {
        if color == qrcode::Color::Dark {
            let x = idx % w + 4;
            let y = idx / w + 4;
            let _ = write!(
                rects,
                "<rect x=\"{x}\" y=\"{y}\" width=\"1\" height=\"1\"/>"
            );
        }
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {total} {total}\" \
        shape-rendering=\"crispEdges\" width=\"260\" height=\"260\">\
        <rect width=\"{total}\" height=\"{total}\" fill=\"#fff\"/>\
        <g fill=\"#111\">{rects}</g></svg>"
    )
}

fn port() -> u16 {
    std::env::var("FORWARDCLASH_PORT")
        .or_else(|_| std::env::var("LANLINK_PORT"))
        .ok()
        .and_then(|p| p.trim().parse().ok())
        .filter(|p| *p > 0)
        .unwrap_or(DEFAULT_PORT)
}

/// Windows consoles default to a legacy code page, which would turn the QR
/// blocks into mojibake. Ask for UTF-8 before printing anything.
#[cfg(windows)]
fn utf8_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn SetConsoleOutputCP(code_page: u32) -> i32;
    }
    // SAFETY: this kernel32 call only changes this process's console output codepage.
    unsafe {
        SetConsoleOutputCP(65001);
    }
}

#[cfg(not(windows))]
fn utf8_console() {}

pub fn start() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    #[cfg(windows)]
    platform::enable_dpi_awareness();
    if let Err(err) = run() {
        #[cfg(windows)]
        tray::show_info("ForwardClash", &err.to_string());
        return Err(err);
    }
    Ok(())
}

fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    utf8_console();
    let port = port();
    let base = dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| ".".into())
        .join("ForwardClash");
    let (token, token_file, data_dir) = load_token()?;
    let local_url = format!("http://127.0.0.1:{port}/?t={token}#{token}");
    let minimized = match cli::handle_args(&data_dir, port) {
        cli::CliAction::RunServer { minimized } => minimized,
        cli::CliAction::Handled(code) => std::process::exit(code),
    };
    let saved_ip = std::fs::read_to_string(data_dir.join("phone_ip"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !is_local_ip(s));
    let ip = lan_ip().unwrap_or_else(|| "127.0.0.1".into());
    let devices = devices::DeviceHub::default();
    devices.seed_known_ip(saved_ip.as_deref());
    let state = state::StateHub::load(data_dir.clone());
    let localsend = localsend::LocalSendHub::new(&token);
    let app = Arc::new(App {
        token,
        lan_ip: ip.clone(),
        port,
        clipboard: Mutex::new(arboard::Clipboard::new().ok()),
        system: Mutex::new(sysinfo::System::new()),
        inbox: base.join("received"),
        outbox: base.join("send"),
        data_dir,
        phone_ip: Mutex::new(saved_ip),
        devices,
        state,
        localsend,
    });
    std::fs::create_dir_all(&app.inbox)?;
    std::fs::create_dir_all(&app.outbox)?;

    let server = match Server::http(("0.0.0.0", port)) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
            let probe = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(400));
            if probe.is_ok() {
                if !minimized {
                    #[cfg(windows)]
                    tray::open_desktop_app(&local_url);
                    #[cfg(not(windows))]
                    let _ = platform::open_url(&local_url);
                }
                return Ok(());
            }
            return Err(Box::new(std::io::Error::other(format!(
                "cannot open port {port}: {e}. Is ForwardClash already running?"
            ))));
        }
    };
    let pairing_token = &app.token;
    let url = format!("http://{ip}:{port}/#{pairing_token}");

    if !minimized {
        println!(
            "\nForwardClash {} - phone <-> PC over Wi-Fi\n",
            env!("CARGO_PKG_VERSION")
        );
        print_qr(&url);
        println!("Scan the QR with your phone, or open:\n  {url}\n");
        println!("If Windows Firewall asks, allow it for Private networks only.");
        println!("Files from phone : {}", app.inbox.display());
        println!("Files for phone  : {}", app.outbox.display());
        println!(
            "Pairing token    : {} (delete this file to un-pair every phone)",
            token_file.display()
        );
        println!();
    }
    clip::spawn_watcher(app.clone());
    localsend::spawn(app.clone());

    #[cfg(windows)]
    {
        tray::ensure_default_startup(&app.data_dir);
        devices::spawn(app.clone(), || {});
        tray::spawn(app.clone());
    }
    #[cfg(not(windows))]
    devices::spawn(app.clone(), || {});

    let workers: Vec<_> = (0..8)
        .map(|_| {
            let (app, server) = (app.clone(), server.clone());
            std::thread::spawn(move || loop {
                match server.recv() {
                    Ok(req) => handle(&app, req),
                    Err(_) => std::thread::sleep(Duration::from_millis(200)),
                }
            })
        })
        .collect();

    #[cfg(windows)]
    {
        // The web companion is the default interface. Clicking the tray icon
        // opens or raises it in its own app window. The native egui window
        // stays available through FORWARDCLASH_NATIVE for comparison.
        let use_native = std::env::var("FORWARDCLASH_NATIVE").is_ok()
            && std::env::var("FORWARDCLASH_WEB").is_err();
        if use_native {
            let started = desktop::run_main(&app, &url, minimized);
            if !started && !minimized {
                let open_url = local_url.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(120));
                    tray::open_desktop_app(&open_url);
                });
            }
        } else if !minimized {
            let open_url = local_url.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(120));
                tray::open_desktop_app(&open_url);
            });
        }
    }
    #[cfg(not(windows))]
    if !minimized {
        let open_url = local_url.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(120));
            let _ = platform::open_url(&open_url);
        });
    }

    for worker in workers {
        let _ = worker.join();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{cookie_value, qr_svg, query, saved_token, token_matches};

    #[test]
    fn qr_svg_contains_modules() {
        let svg = qr_svg("http://192.168.1.11:8765/#0123456789abcdef0123456789abcdef");
        assert!(svg.starts_with("<svg "));
        assert!(svg.contains("<rect x=\""));
    }

    #[test]
    fn query_values_are_decoded() {
        assert_eq!(
            query("/api/download?name=a%20b.png&t=abc", "name").as_deref(),
            Some("a b.png")
        );
        assert_eq!(
            query("/api/download?name=a+b", "name").as_deref(),
            Some("a+b")
        );
        assert_eq!(query("/plain", "name"), None);
        assert_eq!(query("/api?x=1", "missing"), None);
    }

    #[test]
    fn cookies_are_read_by_exact_name() {
        assert_eq!(
            cookie_value("a=1; ll=deadbeef; b=2", "ll").as_deref(),
            Some("deadbeef")
        );
        assert_eq!(cookie_value("llx=1", "ll"), None);
    }

    #[test]
    fn tokens_must_match_exactly() {
        assert!(token_matches("abcd", "abcd"));
        assert!(!token_matches("abcd", "abce"));
        assert!(!token_matches("abc", "abcd"));
        assert!(!token_matches("", ""));
    }

    #[test]
    fn saved_tokens_are_checked() {
        assert_eq!(
            saved_token("  abcdef0123456789abcdef0123456789\n").as_deref(),
            Some("abcdef0123456789abcdef0123456789")
        );
        assert_eq!(saved_token("too-short"), None);
        let non_hex = "z".repeat(32);
        assert_eq!(saved_token(&non_hex), None);
    }
}
