//! Clean-room LocalSend v2 LAN discovery and HTTP interop (optional toggle).

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::App;

pub const LOCALSEND_PORT: u16 = 53317;
pub const LOCALSEND_MULTICAST: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 167);
const PEER_TTL: Duration = Duration::from_secs(45);

#[derive(Clone, Debug)]
pub struct LocalSendPeer {
    pub fingerprint: String,
    pub alias: String,
    pub device_model: String,
    pub device_type: String,
    pub ip: String,
    pub port: u16,
    pub protocol: String,
    pub last_seen: Instant,
}

impl LocalSendPeer {
    pub fn to_json(&self) -> Value {
        json!({
            "fingerprint": self.fingerprint,
            "alias": self.alias,
            "model": self.device_model,
            "type": self.device_type,
            "ip": self.ip,
            "port": self.port,
            "protocol": self.protocol,
        })
    }
}

pub struct LocalSendHub {
    fingerprint: String,
    peers: Mutex<HashMap<String, LocalSendPeer>>,
}

impl LocalSendHub {
    pub fn new(token: &str) -> Arc<Self> {
        Arc::new(Self {
            fingerprint: token.chars().take(16).collect(),
            peers: Mutex::new(HashMap::new()),
        })
    }

    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    pub fn info_json(&self, port: u16) -> Value {
        let alias = sysinfo::System::host_name().unwrap_or_else(|| "ForwardClash PC".into());
        json!({
            "alias": alias,
            "version": "2.1",
            "deviceModel": "PC",
            "deviceType": "desktop",
            "fingerprint": self.fingerprint,
            "port": port,
            "protocol": "http",
            "download": false,
        })
    }

    pub fn parse_announcement(&self, raw: &str, from_ip: &str) -> Option<LocalSendPeer> {
        let v: Value = serde_json::from_str(raw).ok()?;
        let fp = v["fingerprint"].as_str()?.trim();
        if fp.is_empty() || fp == self.fingerprint {
            return None;
        }
        let alias = v["alias"]
            .as_str()
            .unwrap_or("LocalSend Device")
            .trim()
            .to_string();
        let model = v["deviceModel"].as_str().unwrap_or("").trim().to_string();
        let kind = v["deviceType"]
            .as_str()
            .unwrap_or("desktop")
            .trim()
            .to_string();
        let port = v["port"].as_u64().unwrap_or(u64::from(LOCALSEND_PORT)) as u16;
        let proto = v["protocol"].as_str().unwrap_or("https").trim().to_string();
        let peer = LocalSendPeer {
            fingerprint: fp.into(),
            alias,
            device_model: model,
            device_type: kind,
            ip: from_ip.into(),
            port,
            protocol: proto,
            last_seen: Instant::now(),
        };
        let mut g = self.peers.lock().unwrap_or_else(|e| e.into_inner());
        g.insert(fp.into(), peer.clone());
        Some(peer)
    }

    pub fn list(&self) -> Vec<Value> {
        let mut g = self.peers.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        g.retain(|_, p| now.duration_since(p.last_seen) <= PEER_TTL);
        g.values().map(LocalSendPeer::to_json).collect()
    }
}

pub fn spawn(app: Arc<App>) {
    std::thread::spawn(move || {
        let mut rx_sock: Option<UdpSocket> = None;
        let tx_sock = UdpSocket::bind("0.0.0.0:0").ok();
        let mut last_announce = Instant::now() - Duration::from_secs(60);

        loop {
            if !app.state.prefs().localsend_enabled {
                rx_sock = None;
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }

            if rx_sock.is_none() {
                if let Ok(s) = UdpSocket::bind(("0.0.0.0", LOCALSEND_PORT)) {
                    let _ = s.join_multicast_v4(&LOCALSEND_MULTICAST, &Ipv4Addr::UNSPECIFIED);
                    let _ = s.set_read_timeout(Some(Duration::from_millis(700)));
                    rx_sock = Some(s);
                }
            }

            if last_announce.elapsed() >= Duration::from_secs(8) {
                last_announce = Instant::now();
                let mut payload = app.localsend.info_json(app.port);
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("announce".into(), json!(true));
                }
                let bytes = payload.to_string().into_bytes();
                let dest = SocketAddr::from((LOCALSEND_MULTICAST, LOCALSEND_PORT));
                if let Some(s) = rx_sock.as_ref().or(tx_sock.as_ref()) {
                    let _ = s.send_to(&bytes, dest);
                }
            }

            if let Some(s) = rx_sock.as_ref() {
                let mut buf = [0u8; 4096];
                if let Ok((n, from)) = s.recv_from(&mut buf) {
                    if let Ok(text) = std::str::from_utf8(&buf[..n]) {
                        let ip = from.ip().to_string();
                        app.localsend.parse_announcement(text, &ip);
                    }
                }
            } else {
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    });
}

/// Sends a file to an HTTP-enabled LocalSend peer on the LAN.
pub fn send_file_http(app: &App, peer_fp: &str, path: &Path) -> Result<String, String> {
    let peer = {
        let g = app
            .localsend
            .peers
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        g.get(peer_fp)
            .cloned()
            .ok_or_else(|| "LocalSend peer not found or expired".to_string())?
    };
    if !peer.protocol.eq_ignore_ascii_case("http") {
        return Err(format!(
            "{} uses encrypted HTTPS on LocalSend; turn off Encryption in that LocalSend app or share via ForwardClash",
            peer.alias
        ));
    }
    let meta = std::fs::metadata(path).map_err(|e| format!("cannot read file: {e}"))?;
    if !meta.is_file() {
        return Err("only regular files can be sent to LocalSend".into());
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file.bin")
        .to_string();
    let size = meta.len();
    let file_id = "f1";
    let mut files = serde_json::Map::new();
    files.insert(
        file_id.into(),
        json!({
            "id": file_id,
            "fileName": name,
            "size": size,
            "fileType": "application/octet-stream",
        }),
    );
    let prep = json!({
        "info": app.localsend.info_json(app.port),
        "files": Value::Object(files),
    })
    .to_string();

    let (status, resp_body) = http_request(
        &peer.ip,
        peer.port,
        "POST",
        "/api/localsend/v2/prepare-upload",
        "application/json",
        prep.as_bytes(),
    )?;
    if status != 200 {
        return Err(format!("peer declined transfer (HTTP {status})"));
    }
    let parsed: Value = serde_json::from_str(&resp_body)
        .map_err(|_| "invalid prepare-upload response".to_string())?;
    let session_id = parsed["sessionId"]
        .as_str()
        .ok_or_else(|| "missing sessionId".to_string())?;
    let file_tok = parsed["files"][file_id]
        .as_str()
        .ok_or_else(|| "missing file token".to_string())?;

    let bytes = std::fs::read(path).map_err(|e| format!("read file: {e}"))?;
    let upload_path = format!(
        "/api/localsend/v2/upload?sessionId={}&fileId={file_id}&token={}",
        percent_encoding::utf8_percent_encode(session_id, percent_encoding::NON_ALPHANUMERIC),
        percent_encoding::utf8_percent_encode(file_tok, percent_encoding::NON_ALPHANUMERIC),
    );
    let (up_status, _) = http_request(
        &peer.ip,
        peer.port,
        "POST",
        &upload_path,
        "application/octet-stream",
        &bytes,
    )?;
    if up_status != 200 {
        return Err(format!("upload failed (HTTP {up_status})"));
    }
    Ok(format!("Sent {name} to {}", peer.alias))
}

fn http_request(
    ip: &str,
    port: u16,
    method: &str,
    path: &str,
    content_type: &str,
    body: &[u8],
) -> Result<(u16, String), String> {
    let addr = format!("{ip}:{port}");
    let sock_addr: SocketAddr = addr
        .parse()
        .map_err(|_| format!("invalid address {addr}"))?;
    let mut stream = TcpStream::connect_timeout(&sock_addr, Duration::from_secs(5))
        .map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(20)));

    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .map_err(|e| e.to_string())?;
    stream.write_all(body).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let resp = String::from_utf8_lossy(&raw);
    let (hdr, b) = resp.split_once("\r\n\r\n").unwrap_or((&resp, ""));
    let code = hdr
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(500);
    Ok((code, b.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_peer_announcement_and_ignores_self() {
        let hub = LocalSendHub::new("abcdef0123456789abcdef0123456789");
        let self_msg = hub.info_json(8765).to_string();
        assert!(hub.parse_announcement(&self_msg, "192.168.1.10").is_none());

        let other = json!({
            "alias": "MacBook",
            "version": "2.1",
            "deviceModel": "MacBookPro",
            "deviceType": "desktop",
            "fingerprint": "peer-fp-1",
            "port": 53317,
            "protocol": "http"
        })
        .to_string();
        let peer = hub.parse_announcement(&other, "192.168.1.42").unwrap();
        assert_eq!(peer.alias, "MacBook");
        assert_eq!(peer.ip, "192.168.1.42");
        assert_eq!(hub.list().len(), 1);
    }
}
