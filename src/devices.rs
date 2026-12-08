//! Automatic phone discovery (LAN UDP + ADB/mDNS) and one-click pairing.

use std::collections::HashMap;
use std::net::UdpSocket;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tiny_http::Request;

use crate::mirror::{self, AdbDevice, MdnsEntry};
use crate::{fail, lock, ok_json, query, read_json, App, Reply};

pub const DISCOVERY_PORT_OFFSET: u16 = 1;
const PAIR_TTL: Duration = Duration::from_secs(300);
const APPROVED_TTL: Duration = Duration::from_secs(60);
const LAN_PEER_TTL: Duration = Duration::from_secs(120);
const ADB_POLL_INTERVAL: Duration = Duration::from_secs(3);
const MAX_PENDING: usize = 16;
const MAX_LAN_PEERS: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub ip: Option<String>,
    pub usb_serial: Option<String>,
    pub wifi_target: Option<String>,
    pub pending_pair_id: Option<String>,
    pub paired: bool,
    pub adb_ready: bool,
    pub transport: String,
}

impl DeviceView {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "ip": self.ip,
            "paired": self.paired,
            "pending": self.pending_pair_id.is_some() && !self.paired,
            "adb": self.adb_ready,
            "usb": self.usb_serial.is_some(),
            "wifi": self.wifi_target.is_some() || self.ip.is_some(),
            "transport": self.transport,
        })
    }

    pub fn display_label(&self) -> String {
        if self.pending_pair_id.is_some() && !self.paired {
            format!("{} - Tap to connect", self.name)
        } else if self.paired {
            format!("{} - Connected", self.name)
        } else {
            format!("{} - {}", self.name, self.transport)
        }
    }
}

#[derive(Clone)]
struct PendingPair {
    id: String,
    name: String,
    ip: String,
    created_at: Instant,
    approved_at: Option<Instant>,
    consumed: bool,
}

#[derive(Clone)]
struct LanPeer {
    id: String,
    name: String,
    ip: String,
    last_seen: Instant,
}

#[derive(Default)]
struct HubState {
    pending: Vec<PendingPair>,
    lan_peers: Vec<LanPeer>,
    paired_names: HashMap<String, String>,
    adb: Vec<AdbDevice>,
    mdns: Vec<MdnsEntry>,
    last_digest: String,
    on_change: Option<fn()>,
}

#[derive(Default)]
pub struct DeviceHub {
    state: Mutex<HubState>,
}

impl DeviceHub {
    pub fn seed_known_ip(&self, ip: Option<&str>) {
        if let Some(addr) = ip.filter(|s| !s.is_empty()) {
            let mut g = lock(&self.state);
            g.paired_names
                .entry(addr.to_string())
                .or_insert_with(|| addr.to_string());
        }
    }

    pub fn record_paired_name(&self, ip: &str, name: &str) {
        if ip.is_empty() || ip == "127.0.0.1" || ip == "::1" {
            return;
        }
        let clean = sanitize_name(name, ip);
        let changed = {
            let mut g = lock(&self.state);
            let prev = g.paired_names.get(ip).cloned();
            if prev.as_deref() != Some(clean.as_str()) {
                g.paired_names.insert(ip.to_string(), clean);
                true
            } else {
                false
            }
        };
        if changed {
            notify_if_changed(self);
        }
    }

    pub fn set_on_change(&self, cb: fn()) {
        lock(&self.state).on_change = Some(cb);
    }

    pub fn record_request(&self, id: String, name: String, ip: String) -> String {
        let clean_name = sanitize_name(&name, &ip);
        let cb = {
            let mut g = lock(&self.state);
            let now = Instant::now();
            g.pending
                .retain(|p| now.duration_since(p.created_at) <= PAIR_TTL && !p.consumed);

            if let Some(existing) = g.pending.iter_mut().find(|p| p.id == id || p.ip == ip) {
                existing.id = id;
                existing.name = clean_name.clone();
                existing.ip = ip.clone();
                existing.created_at = now;
                existing.approved_at = None;
                existing.consumed = false;
            } else {
                if g.pending.len() >= MAX_PENDING {
                    g.pending.remove(0);
                }
                g.pending.push(PendingPair {
                    id,
                    name: clean_name.clone(),
                    ip: ip.clone(),
                    created_at: now,
                    approved_at: None,
                    consumed: false,
                });
            }
            upsert_lan_peer(&mut g.lan_peers, &clean_name, &ip, now);
            g.on_change
        };
        if let Some(f) = cb {
            f();
        }
        clean_name
    }

    pub fn poll_request(&self, id: &str) -> Option<(bool, bool)> {
        let mut g = lock(&self.state);
        let now = Instant::now();
        g.pending
            .retain(|p| now.duration_since(p.created_at) <= PAIR_TTL);

        let entry = g.pending.iter_mut().find(|p| p.id == id)?;
        if let Some(approved) = entry.approved_at {
            if now.duration_since(approved) <= APPROVED_TTL && !entry.consumed {
                entry.consumed = true;
                return Some((true, true));
            }
        }
        Some((true, false))
    }

    pub fn record_lan_peer(&self, id: &str, name: &str, ip: &str) {
        let clean = sanitize_name(name, ip);
        let changed = {
            let mut g = lock(&self.state);
            let now = Instant::now();
            let before = g
                .lan_peers
                .iter()
                .find(|p| p.ip == ip)
                .map(|p| p.name.clone());
            if let Some(existing) = g.lan_peers.iter_mut().find(|p| p.ip == ip || p.id == id) {
                existing.id = id.to_string();
                existing.name = clean.clone();
                existing.ip = ip.to_string();
                existing.last_seen = now;
            } else {
                if g.lan_peers.len() >= MAX_LAN_PEERS {
                    g.lan_peers.remove(0);
                }
                g.lan_peers.push(LanPeer {
                    id: id.to_string(),
                    name: clean.clone(),
                    ip: ip.to_string(),
                    last_seen: now,
                });
            }
            before.as_deref() != Some(&clean)
        };
        if changed {
            notify_if_changed(self);
        }
    }

    pub(crate) fn update_adb(&self, adb: Vec<AdbDevice>, mdns: Vec<MdnsEntry>) {
        {
            let mut g = lock(&self.state);
            g.adb = adb;
            g.mdns = mdns;
        }
        notify_if_changed(self);
    }
}

fn upsert_lan_peer(peers: &mut Vec<LanPeer>, name: &str, ip: &str, now: Instant) {
    if let Some(existing) = peers.iter_mut().find(|p| p.ip == ip) {
        existing.name = name.to_string();
        existing.last_seen = now;
        return;
    }
    if peers.len() >= MAX_LAN_PEERS {
        peers.remove(0);
    }
    peers.push(LanPeer {
        id: ip.to_string(),
        name: name.to_string(),
        ip: ip.to_string(),
        last_seen: now,
    });
}

fn notify_if_changed(hub: &DeviceHub) {
    let digest_and_cb = {
        let mut g = lock(&hub.state);
        let list = build_views(&g, Instant::now());
        let digest: String = list
            .iter()
            .map(|d| format!("{}|{}|{}|{};", d.id, d.name, d.paired, d.transport))
            .collect();
        if digest != g.last_digest {
            g.last_digest = digest;
            g.on_change
        } else {
            None
        }
    };
    if let Some(cb) = digest_and_cb {
        cb();
    }
}

fn sanitize_name(raw: &str, fallback: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(48)
        .collect::<String>()
        .trim()
        .to_string();
    if clean.is_empty() {
        fallback.to_string()
    } else {
        clean
    }
}

fn clean_mdns_name(instance: &str, fallback: &str) -> String {
    let trimmed = instance.strip_prefix("adb-").unwrap_or(instance);
    if let Some((serial, _)) = trimmed.rsplit_once('-') {
        if !serial.is_empty() {
            return serial.to_string();
        }
    }
    fallback.to_string()
}

fn prefer_name(existing: &str, candidate: &str) -> String {
    if candidate.is_empty() {
        return existing.to_string();
    }
    if existing.is_empty()
        || existing == "Phone"
        || existing.chars().all(|c| c.is_ascii_digit() || c == '.')
        || candidate.len() > existing.len() && candidate.contains(existing)
    {
        candidate.to_string()
    } else {
        existing.to_string()
    }
}

fn build_views(g: &HubState, now: Instant) -> Vec<DeviceView> {
    let mut views: Vec<DeviceView> = Vec::new();

    for p in &g.pending {
        if now.duration_since(p.created_at) > PAIR_TTL || p.consumed {
            continue;
        }
        let is_paired = p.approved_at.is_some();
        if let Some(v) = views.iter_mut().find(|v| v.ip.as_deref() == Some(&p.ip)) {
            v.name = prefer_name(&v.name, &p.name);
            v.pending_pair_id = Some(p.id.clone());
            v.paired |= is_paired;
        } else {
            views.push(DeviceView {
                id: format!("ip:{}", p.ip),
                name: p.name.clone(),
                ip: Some(p.ip.clone()),
                usb_serial: None,
                wifi_target: None,
                pending_pair_id: Some(p.id.clone()),
                paired: is_paired,
                adb_ready: false,
                transport: String::new(),
            });
        }
    }

    for peer in &g.lan_peers {
        if now.duration_since(peer.last_seen) > LAN_PEER_TTL {
            continue;
        }
        if let Some(v) = views.iter_mut().find(|v| v.ip.as_deref() == Some(&peer.ip)) {
            v.name = prefer_name(&v.name, &peer.name);
        } else {
            views.push(DeviceView {
                id: format!("ip:{}", peer.ip),
                name: peer.name.clone(),
                ip: Some(peer.ip.clone()),
                usb_serial: None,
                wifi_target: None,
                pending_pair_id: None,
                paired: g.paired_names.contains_key(&peer.ip),
                adb_ready: false,
                transport: String::new(),
            });
        }
    }

    for dev in &g.adb {
        let mdns_ip = if dev.is_usb {
            g.mdns
                .iter()
                .find(|m| m.instance.contains(&dev.serial))
                .and_then(|m| m.ip.clone())
        } else {
            dev.ip.clone()
        };

        let matched_idx = views.iter().position(|v| {
            if let Some(ip) = mdns_ip.as_deref() {
                if v.ip.as_deref() == Some(ip) {
                    return true;
                }
            }
            dev.is_usb
                && !dev.model.is_empty()
                && (v.name.eq_ignore_ascii_case(&dev.model)
                    || v.name
                        .to_ascii_lowercase()
                        .ends_with(&format!(" {}", dev.model.to_ascii_lowercase())))
        });

        if let Some(idx) = matched_idx {
            let v = &mut views[idx];
            v.name = prefer_name(&v.name, &dev.model);
            v.adb_ready = true;
            if v.ip.is_none() {
                v.ip = mdns_ip.clone();
            }
            if dev.is_usb {
                v.usb_serial = Some(dev.serial.clone());
            } else {
                v.wifi_target = Some(dev.serial.clone());
            }
        } else {
            let id = match &mdns_ip {
                Some(ip) => format!("ip:{ip}"),
                None => format!("adb:{}", dev.serial),
            };
            views.push(DeviceView {
                id,
                name: dev.model.clone(),
                ip: mdns_ip,
                usb_serial: dev.is_usb.then(|| dev.serial.clone()),
                wifi_target: (!dev.is_usb).then(|| dev.serial.clone()),
                pending_pair_id: None,
                paired: false,
                adb_ready: true,
                transport: String::new(),
            });
        }
    }

    for entry in &g.mdns {
        let Some(ip) = entry.ip.as_deref() else {
            continue;
        };
        if let Some(v) = views.iter_mut().find(|v| v.ip.as_deref() == Some(ip)) {
            v.adb_ready = true;
            if v.wifi_target.is_none() {
                v.wifi_target = Some(entry.target.clone());
            }
        } else {
            views.push(DeviceView {
                id: format!("ip:{ip}"),
                name: clean_mdns_name(&entry.instance, ip),
                ip: Some(ip.to_string()),
                usb_serial: None,
                wifi_target: Some(entry.target.clone()),
                pending_pair_id: None,
                paired: g.paired_names.contains_key(ip),
                adb_ready: true,
                transport: String::new(),
            });
        }
    }

    for (ip, name) in &g.paired_names {
        if let Some(v) = views.iter_mut().find(|v| v.ip.as_deref() == Some(ip)) {
            v.paired = true;
            v.name = prefer_name(&v.name, name);
        } else {
            views.push(DeviceView {
                id: format!("ip:{ip}"),
                name: name.clone(),
                ip: Some(ip.clone()),
                usb_serial: None,
                wifi_target: None,
                pending_pair_id: None,
                paired: true,
                adb_ready: false,
                transport: String::new(),
            });
        }
    }

    for v in &mut views {
        v.transport = match (
            v.pending_pair_id.is_some() && !v.paired,
            v.usb_serial.is_some(),
            v.wifi_target.is_some() || v.ip.is_some(),
            v.paired,
        ) {
            (true, _, _, _) => "Tap to connect".to_string(),
            (false, true, true, _) => "USB + Wi-Fi".to_string(),
            (false, true, false, _) => "USB".to_string(),
            (false, false, true, true) => "Connected".to_string(),
            (false, false, true, false) => "Wi-Fi".to_string(),
            _ => "Ready".to_string(),
        };
    }

    views.sort_by_key(|v| {
        let rank = if v.pending_pair_id.is_some() && !v.paired {
            0
        } else if v.adb_ready {
            1
        } else if v.paired {
            2
        } else {
            3
        };
        (rank, v.name.to_ascii_lowercase())
    });

    views
}

pub fn snapshot(app: &App) -> Vec<DeviceView> {
    let g = lock(&app.devices.state);
    build_views(&g, Instant::now())
}

pub fn refresh_adb(app: &App) {
    let (adb, mdns) = mirror::scan_adb();
    app.devices.update_adb(adb, mdns);
}

pub fn connect_by_id(app: &App, id: &str) -> Result<DeviceView, String> {
    let list = snapshot(app);
    let target = list
        .into_iter()
        .find(|d| {
            d.id == id
                || d.pending_pair_id.as_deref() == Some(id)
                || d.ip.as_deref() == Some(id)
                || d.usb_serial.as_deref() == Some(id)
        })
        .ok_or_else(|| "device is no longer visible".to_string())?;

    let mut resolved_ip = target.ip.clone();
    if target.usb_serial.is_some() || target.wifi_target.is_some() || resolved_ip.is_some() {
        let pc_url = format!("http://{}:{}", app.lan_ip, app.port);
        if let Some(ip) = mirror::connect_adb_and_pair_app(
            target.usb_serial.as_deref(),
            target.wifi_target.as_deref(),
            resolved_ip.as_deref(),
            &pc_url,
            &app.token,
        ) {
            resolved_ip = Some(ip);
        }
    }

    let cb = {
        let mut g = lock(&app.devices.state);
        let now = Instant::now();
        for p in &mut g.pending {
            let same_id = target.pending_pair_id.as_deref() == Some(p.id.as_str());
            let same_ip = resolved_ip.as_deref() == Some(p.ip.as_str())
                || target.ip.as_deref() == Some(p.ip.as_str());
            if (same_id || same_ip) && !p.consumed {
                p.approved_at = Some(now);
            }
        }
        if let Some(ip) = resolved_ip.as_deref() {
            g.paired_names.insert(ip.to_string(), target.name.clone());
        }
        g.on_change
    };

    if let Some(ip) = resolved_ip.as_deref() {
        app.remember_phone_ip(ip);
    }

    refresh_adb(app);
    if let Some(f) = cb {
        f();
    }

    let updated = snapshot(app)
        .into_iter()
        .find(|d| {
            d.id == target.id
                || (resolved_ip.is_some() && d.ip == resolved_ip)
                || d.name == target.name
        })
        .unwrap_or(DeviceView {
            paired: true,
            ip: resolved_ip,
            ..target
        });
    Ok(updated)
}

pub fn auto_token(app: &App, req: &Request) -> Reply {
    let is_loopback = req
        .remote_addr()
        .is_some_and(|addr| addr.ip().is_loopback());
    if !is_loopback {
        return fail(403, "loopback only");
    }
    let fetch_site = req
        .headers()
        .iter()
        .find(|h| h.field.equiv("Sec-Fetch-Site"))
        .map(|h| h.value.as_str());
    if let Some(site) = fetch_site {
        if site != "same-origin" && site != "none" {
            return fail(403, "cross-site request rejected");
        }
    }
    ok_json(json!({ "token": app.token }))
}

pub fn request_pair(app: &App, req: &mut Request) -> Reply {
    let Some(ip) = req.remote_addr().map(|a| a.ip().to_string()) else {
        return fail(400, "no address");
    };
    let Some(body) = read_json(req) else {
        return fail(400, "bad request");
    };
    let Some(raw_id) = body["id"].as_str() else {
        return fail(400, "missing id");
    };
    let clean_id: String = raw_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();
    if clean_id.is_empty() {
        return fail(400, "invalid id");
    }
    let raw_name = body["name"].as_str().unwrap_or("");
    let name = app
        .devices
        .record_request(clean_id.clone(), raw_name.into(), ip);
    ok_json(json!({ "ok": true, "id": clean_id, "name": name }))
}

pub fn poll_pair(app: &App, url: &str) -> Reply {
    let Some(id) = query(url, "id") else {
        return fail(400, "missing id");
    };
    match app.devices.poll_request(&id) {
        Some((true, true)) => ok_json(json!({ "status": "approved", "token": app.token })),
        Some((true, false)) => ok_json(json!({ "status": "pending" })),
        _ => ok_json(json!({ "status": "unknown" })),
    }
}

pub fn list_json(app: &App) -> Reply {
    refresh_adb(app);
    let list: Vec<Value> = snapshot(app).into_iter().map(|d| d.to_json()).collect();
    ok_json(json!({
        "devices": list,
        "activeIp": app.last_phone_ip(),
    }))
}

pub fn connect_http(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "bad request");
    };
    let Some(id) = body["id"].as_str() else {
        return fail(400, "missing id");
    };
    match connect_by_id(app, id) {
        Ok(device) => ok_json(json!({ "ok": true, "device": device.to_json() })),
        Err(msg) => fail(404, &msg),
    }
}

pub fn spawn(app: Arc<App>, on_change: fn()) {
    app.devices.set_on_change(on_change);

    let udp_app = app.clone();
    std::thread::spawn(move || run_udp_discovery(&udp_app));

    std::thread::spawn(move || loop {
        refresh_adb(&app);
        std::thread::sleep(ADB_POLL_INTERVAL);
    });
}

fn run_udp_discovery(app: &App) {
    let listen_port = app.port.saturating_add(DISCOVERY_PORT_OFFSET);
    let Ok(sock) = UdpSocket::bind(("0.0.0.0", listen_port)) else {
        return;
    };
    let pc_name = sysinfo::System::host_name().unwrap_or_else(|| "PC".to_string());
    let reply = json!({
        "app": "ForwardClash",
        "pc": pc_name,
        "host": app.lan_ip,
        "port": app.port,
    })
    .to_string();

    let mut buf = [0u8; 2048];
    loop {
        let Ok((len, peer)) = sock.recv_from(&mut buf) else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        let Ok(pkt) = serde_json::from_slice::<Value>(&buf[..len]) else {
            continue;
        };
        if pkt["app"].as_str() != Some("ForwardClash") {
            continue;
        }
        let ip = peer.ip().to_string();
        let peer_id = pkt["id"].as_str().unwrap_or(&ip);
        let peer_name = pkt["name"].as_str().unwrap_or("Phone");
        app.devices.record_lan_peer(peer_id, peer_name, &ip);
        let _ = sock.send_to(reply.as_bytes(), peer);
    }
}

#[cfg(test)]
mod tests {
    use super::{build_views, DeviceHub, HubState};
    use crate::mirror::{AdbDevice, MdnsEntry};
    use std::time::Instant;

    #[test]
    fn merges_usb_mdns_and_pending_request_into_one_phone() {
        let now = Instant::now();
        let mut state = HubState::default();
        state.pending.push(super::PendingPair {
            id: "dev1".into(),
            name: "vivo I2011".into(),
            ip: "192.168.1.6".into(),
            created_at: now,
            approved_at: None,
            consumed: false,
        });
        state.adb.push(AdbDevice {
            serial: "3080861152000FC".into(),
            model: "I2011".into(),
            is_usb: true,
            ip: None,
        });
        state.mdns.push(MdnsEntry {
            instance: "adb-3080861152000FC-abc".into(),
            target: "192.168.1.6:5555".into(),
            ip: Some("192.168.1.6".into()),
            is_tls: false,
        });

        let views = build_views(&state, now);
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].name, "vivo I2011");
        assert_eq!(views[0].ip.as_deref(), Some("192.168.1.6"));
        assert_eq!(views[0].usb_serial.as_deref(), Some("3080861152000FC"));
        assert_eq!(views[0].wifi_target.as_deref(), Some("192.168.1.6:5555"));
        assert_eq!(views[0].transport, "Tap to connect");
    }

    #[test]
    fn pending_pair_is_delivered_once_after_approval() {
        let hub = DeviceHub::default();
        hub.record_request("browser-1".into(), "Pixel 8".into(), "192.168.1.20".into());
        assert_eq!(hub.poll_request("browser-1"), Some((true, false)));

        {
            let mut g = crate::lock(&hub.state);
            g.pending[0].approved_at = Some(Instant::now());
        }
        assert_eq!(hub.poll_request("browser-1"), Some((true, true)));
        assert_eq!(hub.poll_request("browser-1"), Some((true, false)));
    }
}
