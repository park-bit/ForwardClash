//! Automatic phone discovery (LAN UDP + ADB/mDNS) and one-click pairing.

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
const DISMISS_TTL: Duration = Duration::from_secs(300);
const ADB_POLL_INTERVAL: Duration = Duration::from_secs(3);
const MAX_PENDING: usize = 16;
const MAX_LAN_PEERS: usize = 16;
const MAX_PAIRED: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceView {
    pub id: String,
    pub device_id: Option<String>,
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
            "deviceId": self.device_id,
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

#[derive(Clone)]
struct PairedEntry {
    id: Option<String>,
    ip: String,
    name: String,
}

#[derive(Clone)]
struct DismissedEntry {
    id: Option<String>,
    ip: Option<String>,
    name: String,
    at: Instant,
}

#[derive(Default)]
struct HubState {
    pending: Vec<PendingPair>,
    lan_peers: Vec<LanPeer>,
    paired: Vec<PairedEntry>,
    dismissed: Vec<DismissedEntry>,
    adb: Vec<AdbDevice>,
    mdns: Vec<MdnsEntry>,
    reversed_serials: Vec<String>,
    last_digest: String,
    on_change: Option<fn()>,
}

#[derive(Default)]
pub struct DeviceHub {
    state: Mutex<HubState>,
}

impl DeviceHub {
    pub fn seed_known_ip(&self, ip: Option<&str>) {
        let Some(addr) = ip.filter(|s| !crate::is_local_ip(s)) else {
            return;
        };
        let mut g = lock(&self.state);
        let has_named = g
            .paired
            .iter()
            .any(|e| e.id.is_some() || !is_generic_name(&e.name));
        if has_named || g.paired.iter().any(|e| e.ip == addr) {
            return;
        }
        if g.paired.len() >= MAX_PAIRED {
            g.paired.remove(0);
        }
        g.paired.push(PairedEntry {
            id: None,
            ip: addr.to_string(),
            name: addr.to_string(),
        });
    }

    pub fn record_paired_name(&self, ip: &str, dev_id: Option<&str>, dev_name: Option<&str>) {
        if crate::is_local_ip(ip) {
            return;
        }
        let clean_id = dev_id.map(str::trim).filter(|s| !s.is_empty());
        let clean_name = dev_name
            .map(|n| sanitize_name(n, ip))
            .unwrap_or_else(|| ip.into());
        let changed = {
            let mut g = lock(&self.state);
            let now = Instant::now();
            unhide(&mut g.dismissed, clean_id, Some(ip), &clean_name, now);
            if clean_id.is_some() || !is_generic_name(&clean_name) {
                g.paired
                    .retain(|e| e.id.is_some() || !is_generic_name(&e.name));
            }
            let existing = find_paired_index(&g.paired, clean_id, Some(ip), Some(&clean_name));
            if let Some(idx) = existing {
                let prev = &g.paired[idx];
                let merged_name = prefer_name(&prev.name, &clean_name);
                let merged_id = clean_id.map(str::to_string).or_else(|| prev.id.clone());
                let same = prev.ip == ip && prev.name == merged_name && prev.id == merged_id;
                g.paired[idx] = PairedEntry {
                    id: merged_id,
                    ip: ip.to_string(),
                    name: merged_name,
                };
                dedup_paired(&mut g.paired, idx);
                !same
            } else {
                if g.paired.len() >= MAX_PAIRED {
                    g.paired.remove(0);
                }
                g.paired.push(PairedEntry {
                    id: clean_id.map(str::to_string),
                    ip: ip.to_string(),
                    name: clean_name,
                });
                true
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
            unhide(&mut g.dismissed, Some(&id), Some(&ip), &clean_name, now);
            g.pending
                .retain(|p| now.duration_since(p.created_at) <= PAIR_TTL && !p.consumed);

            if let Some(idx) = g
                .pending
                .iter()
                .position(|p| p.id == id || p.ip == ip || names_match(&p.name, &clean_name))
            {
                let item = &mut g.pending[idx];
                item.id = id.clone();
                item.name = prefer_name(&item.name, &clean_name);
                item.ip = ip.clone();
                item.created_at = now;
                item.approved_at = None;
                item.consumed = false;
            } else {
                if g.pending.len() >= MAX_PENDING {
                    g.pending.remove(0);
                }
                g.pending.push(PendingPair {
                    id: id.clone(),
                    name: clean_name.clone(),
                    ip: ip.clone(),
                    created_at: now,
                    approved_at: None,
                    consumed: false,
                });
            }
            upsert_lan_peer(&mut g.lan_peers, &id, &clean_name, &ip, now);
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
            if is_dismissed(&g.dismissed, Some(id), Some(ip), &clean, now) {
                return;
            }
            let before = g
                .lan_peers
                .iter()
                .find(|p| p.id == id || p.ip == ip || names_match(&p.name, &clean))
                .map(|p| (p.ip.clone(), p.name.clone()));
            upsert_lan_peer(&mut g.lan_peers, id, &clean, ip, now);
            before
                .as_ref()
                .map(|(bip, bname)| (bip.as_str(), bname.as_str()))
                != Some((ip, clean.as_str()))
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

fn unhide(
    dismissed: &mut Vec<DismissedEntry>,
    id: Option<&str>,
    ip: Option<&str>,
    name: &str,
    now: Instant,
) {
    dismissed.retain(|d| {
        if now.duration_since(d.at) > DISMISS_TTL {
            return false;
        }
        !(matches_identity(
            d.id.as_deref(),
            d.ip.as_deref(),
            &d.name,
            id,
            ip,
            Some(name),
        ))
    });
}

fn is_dismissed(
    dismissed: &[DismissedEntry],
    id: Option<&str>,
    ip: Option<&str>,
    name: &str,
    now: Instant,
) -> bool {
    dismissed.iter().any(|d| {
        now.duration_since(d.at) <= DISMISS_TTL
            && matches_identity(
                d.id.as_deref(),
                d.ip.as_deref(),
                &d.name,
                id,
                ip,
                Some(name),
            )
    })
}

fn upsert_lan_peer(peers: &mut Vec<LanPeer>, id: &str, name: &str, ip: &str, now: Instant) {
    if let Some(idx) = peers
        .iter()
        .position(|p| p.id == id || p.ip == ip || names_match(&p.name, name))
    {
        let merged = prefer_name(&peers[idx].name, name);
        peers[idx] = LanPeer {
            id: id.to_string(),
            name: merged,
            ip: ip.to_string(),
            last_seen: now,
        };
        let keep_ip = peers[idx].ip.clone();
        let keep_name = peers[idx].name.clone();
        let mut kept_one = false;
        peers.retain(|p| {
            let dup = p.id == id || p.ip == keep_ip || names_match(&p.name, &keep_name);
            if dup {
                if !kept_one {
                    kept_one = true;
                    return true;
                }
                return false;
            }
            true
        });
        return;
    }
    if peers.len() >= MAX_LAN_PEERS {
        peers.remove(0);
    }
    peers.push(LanPeer {
        id: id.to_string(),
        name: name.to_string(),
        ip: ip.to_string(),
        last_seen: now,
    });
}

fn find_paired_index(
    list: &[PairedEntry],
    id: Option<&str>,
    ip: Option<&str>,
    name: Option<&str>,
) -> Option<usize> {
    list.iter()
        .position(|e| matches_identity(e.id.as_deref(), Some(&e.ip), &e.name, id, ip, name))
}

fn dedup_paired(list: &mut Vec<PairedEntry>, keep_idx: usize) {
    let keep = list[keep_idx].clone();
    let mut kept = false;
    list.retain(|e| {
        let same = matches_identity(
            e.id.as_deref(),
            Some(&e.ip),
            &e.name,
            keep.id.as_deref(),
            Some(&keep.ip),
            Some(&keep.name),
        );
        if same {
            if !kept {
                kept = true;
                return true;
            }
            return false;
        }
        true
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

fn is_generic_name(name: &str) -> bool {
    let trimmed = name.trim();
    trimmed.is_empty()
        || trimmed
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ':')
        || matches!(
            trimmed.to_ascii_lowercase().as_str(),
            "phone" | "phone browser" | "android phone" | "windows browser" | "mac browser"
        )
}

fn names_match(a: &str, b: &str) -> bool {
    if is_generic_name(a) || is_generic_name(b) {
        return false;
    }
    let al = a.trim().to_ascii_lowercase();
    let bl = b.trim().to_ascii_lowercase();
    if al == bl {
        return true;
    }
    al.ends_with(&format!(" {bl}")) || bl.ends_with(&format!(" {al}"))
}

fn matches_identity(
    a_id: Option<&str>,
    a_ip: Option<&str>,
    a_name: &str,
    b_id: Option<&str>,
    b_ip: Option<&str>,
    b_name: Option<&str>,
) -> bool {
    if let (Some(x), Some(y)) = (
        a_id.filter(|s| !s.is_empty()),
        b_id.filter(|s| !s.is_empty()),
    ) {
        if x == y {
            return true;
        }
    }
    if let (Some(x), Some(y)) = (
        a_ip.filter(|s| !s.is_empty()),
        b_ip.filter(|s| !s.is_empty()),
    ) {
        if x == y {
            return true;
        }
    }
    b_name.is_some_and(|bn| names_match(a_name, bn))
}

fn find_view_match(
    views: &[DeviceView],
    id: Option<&str>,
    ip: Option<&str>,
    name: Option<&str>,
) -> Option<usize> {
    views.iter().position(|v| {
        matches_identity(
            v.device_id.as_deref(),
            v.ip.as_deref(),
            &v.name,
            id,
            ip,
            name,
        )
    })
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
        || is_generic_name(existing)
        || (candidate.len() > existing.len() && names_match(existing, candidate))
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
        if let Some(idx) = find_view_match(&views, Some(&p.id), Some(&p.ip), Some(&p.name)) {
            let v = &mut views[idx];
            v.device_id.get_or_insert_with(|| p.id.clone());
            v.ip = Some(p.ip.clone());
            v.name = prefer_name(&v.name, &p.name);
            v.pending_pair_id = Some(p.id.clone());
            v.paired |= is_paired;
        } else {
            views.push(DeviceView {
                id: format!("dev:{}", p.id),
                device_id: Some(p.id.clone()),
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
        if is_dismissed(
            &g.dismissed,
            Some(&peer.id),
            Some(&peer.ip),
            &peer.name,
            now,
        ) {
            continue;
        }
        if let Some(idx) = find_view_match(&views, Some(&peer.id), Some(&peer.ip), Some(&peer.name))
        {
            let v = &mut views[idx];
            v.device_id.get_or_insert_with(|| peer.id.clone());
            if v.ip.is_none() {
                v.ip = Some(peer.ip.clone());
            }
            v.name = prefer_name(&v.name, &peer.name);
        } else {
            let is_paired =
                find_paired_index(&g.paired, Some(&peer.id), Some(&peer.ip), Some(&peer.name))
                    .is_some();
            views.push(DeviceView {
                id: format!("ip:{}", peer.ip),
                device_id: (!peer.id.is_empty()).then(|| peer.id.clone()),
                name: peer.name.clone(),
                ip: Some(peer.ip.clone()),
                usb_serial: None,
                wifi_target: None,
                pending_pair_id: None,
                paired: is_paired,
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
        if is_dismissed(&g.dismissed, None, mdns_ip.as_deref(), &dev.model, now) {
            continue;
        }

        if let Some(idx) = find_view_match(&views, None, mdns_ip.as_deref(), Some(&dev.model)) {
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
            let is_paired =
                find_paired_index(&g.paired, None, mdns_ip.as_deref(), Some(&dev.model)).is_some();
            views.push(DeviceView {
                id,
                device_id: None,
                name: dev.model.clone(),
                ip: mdns_ip,
                usb_serial: dev.is_usb.then(|| dev.serial.clone()),
                wifi_target: (!dev.is_usb).then(|| dev.serial.clone()),
                pending_pair_id: None,
                paired: is_paired,
                adb_ready: true,
                transport: String::new(),
            });
        }
    }

    for entry in &g.mdns {
        let Some(ip) = entry.ip.as_deref() else {
            continue;
        };
        let mdns_name = clean_mdns_name(&entry.instance, ip);
        if is_dismissed(&g.dismissed, None, Some(ip), &mdns_name, now) {
            continue;
        }
        if let Some(idx) = find_view_match(&views, None, Some(ip), Some(&mdns_name)) {
            let v = &mut views[idx];
            v.adb_ready = true;
            if v.wifi_target.is_none() {
                v.wifi_target = Some(entry.target.clone());
            }
        } else {
            let is_paired =
                find_paired_index(&g.paired, None, Some(ip), Some(&mdns_name)).is_some();
            views.push(DeviceView {
                id: format!("ip:{ip}"),
                device_id: None,
                name: mdns_name,
                ip: Some(ip.to_string()),
                usb_serial: None,
                wifi_target: Some(entry.target.clone()),
                pending_pair_id: None,
                paired: is_paired,
                adb_ready: true,
                transport: String::new(),
            });
        }
    }

    for entry in &g.paired {
        if let Some(idx) = find_view_match(
            &views,
            entry.id.as_deref(),
            Some(&entry.ip),
            Some(&entry.name),
        ) {
            let v = &mut views[idx];
            v.paired = true;
            v.device_id
                .get_or_insert_with(|| entry.id.clone().unwrap_or_default());
            if v.device_id.as_deref() == Some("") {
                v.device_id = None;
            }
            if v.ip.is_none() && !entry.ip.is_empty() {
                v.ip = Some(entry.ip.clone());
            }
            v.name = prefer_name(&v.name, &entry.name);
        } else {
            views.push(DeviceView {
                id: entry
                    .id
                    .as_deref()
                    .map(|id| format!("dev:{id}"))
                    .unwrap_or_else(|| format!("ip:{}", entry.ip)),
                device_id: entry.id.clone(),
                name: entry.name.clone(),
                ip: Some(entry.ip.clone()),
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

fn find_target(list: &[DeviceView], id: &str) -> Option<DeviceView> {
    list.iter()
        .find(|d| {
            d.id == id
                || d.device_id.as_deref() == Some(id)
                || d.pending_pair_id.as_deref() == Some(id)
                || d.ip.as_deref() == Some(id)
                || d.usb_serial.as_deref() == Some(id)
        })
        .cloned()
}

pub fn snapshot(app: &App) -> Vec<DeviceView> {
    let g = lock(&app.devices.state);
    build_views(&g, Instant::now())
}

pub fn refresh_adb(app: &App) {
    let (adb, mdns) = mirror::scan_adb();
    let usb_serials: Vec<String> = adb
        .iter()
        .filter(|d| d.is_usb)
        .map(|d| d.serial.clone())
        .collect();
    let need_reverse = {
        let mut g = lock(&app.devices.state);
        g.reversed_serials.retain(|s| usb_serials.contains(s));
        usb_serials.iter().any(|s| !g.reversed_serials.contains(s))
    };
    if need_reverse && mirror::reverse_port_all(app.port).is_ok() {
        let mut g = lock(&app.devices.state);
        for s in usb_serials {
            if !g.reversed_serials.contains(&s) {
                g.reversed_serials.push(s);
            }
        }
    }
    app.devices.update_adb(adb, mdns);
}

pub fn connect_by_id(app: &App, id: &str) -> Result<DeviceView, String> {
    let list = snapshot(app);
    let target = find_target(&list, id).ok_or_else(|| "device is no longer visible".to_string())?;

    let mut resolved_ip = target.ip.clone();
    if target.usb_serial.is_some() || target.wifi_target.is_some() || resolved_ip.is_some() {
        let host = resolved_ip
            .as_deref()
            .and_then(crate::lan_ip_for)
            .or_else(crate::lan_ip)
            .unwrap_or_else(|| app.lan_ip.clone());
        let pc_url = format!("http://{host}:{}", app.port);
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
        unhide(
            &mut g.dismissed,
            target.device_id.as_deref(),
            resolved_ip.as_deref(),
            &target.name,
            now,
        );
        for p in &mut g.pending {
            let same_id = target.pending_pair_id.as_deref() == Some(p.id.as_str());
            let same_ip = resolved_ip.as_deref() == Some(p.ip.as_str())
                || target.ip.as_deref() == Some(p.ip.as_str());
            if (same_id || same_ip) && !p.consumed {
                p.approved_at = Some(now);
            }
        }
        if let Some(ip) = resolved_ip.as_deref() {
            if target.device_id.is_some() || !is_generic_name(&target.name) {
                g.paired
                    .retain(|e| e.id.is_some() || !is_generic_name(&e.name));
            }
            if let Some(idx) = find_paired_index(
                &g.paired,
                target.device_id.as_deref(),
                Some(ip),
                Some(&target.name),
            ) {
                g.paired[idx].ip = ip.to_string();
                g.paired[idx].name = prefer_name(&g.paired[idx].name, &target.name);
                dedup_paired(&mut g.paired, idx);
            } else {
                g.paired.push(PairedEntry {
                    id: target.device_id.clone(),
                    ip: ip.to_string(),
                    name: target.name.clone(),
                });
            }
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
                || names_match(&d.name, &target.name)
        })
        .unwrap_or(DeviceView {
            paired: true,
            ip: resolved_ip,
            ..target
        });
    Ok(updated)
}

pub fn disconnect_by_id(app: &App, id: &str) -> Result<DeviceView, String> {
    let list = snapshot(app);
    let target = find_target(&list, id).ok_or_else(|| "device not found".to_string())?;

    mirror::disconnect_adb(target.wifi_target.as_deref(), target.ip.as_deref());

    let cb = {
        let mut g = lock(&app.devices.state);
        g.paired.retain(|e| {
            !matches_identity(
                e.id.as_deref(),
                Some(&e.ip),
                &e.name,
                target.device_id.as_deref(),
                target.ip.as_deref(),
                Some(&target.name),
            )
        });
        for p in &mut g.pending {
            if matches_identity(
                Some(&p.id),
                Some(&p.ip),
                &p.name,
                target.device_id.as_deref(),
                target.ip.as_deref(),
                Some(&target.name),
            ) {
                p.approved_at = None;
            }
        }
        g.on_change
    };

    app.clear_phone_ip_if(target.ip.as_deref());
    refresh_adb(app);
    if let Some(f) = cb {
        f();
    }

    Ok(DeviceView {
        paired: false,
        wifi_target: None,
        transport: if target.usb_serial.is_some() {
            "USB".to_string()
        } else {
            "Disconnected".to_string()
        },
        ..target
    })
}

pub fn remove_by_id(app: &App, id: &str) -> Result<String, String> {
    let list = snapshot(app);
    let target = find_target(&list, id).ok_or_else(|| "device not found".to_string())?;

    mirror::disconnect_adb(target.wifi_target.as_deref(), target.ip.as_deref());

    let cb = {
        let mut g = lock(&app.devices.state);
        let now = Instant::now();
        g.paired.retain(|e| {
            !matches_identity(
                e.id.as_deref(),
                Some(&e.ip),
                &e.name,
                target.device_id.as_deref(),
                target.ip.as_deref(),
                Some(&target.name),
            )
        });
        g.lan_peers.retain(|p| {
            !matches_identity(
                Some(&p.id),
                Some(&p.ip),
                &p.name,
                target.device_id.as_deref(),
                target.ip.as_deref(),
                Some(&target.name),
            )
        });
        g.pending.retain(|p| {
            !matches_identity(
                Some(&p.id),
                Some(&p.ip),
                &p.name,
                target.device_id.as_deref(),
                target.ip.as_deref(),
                Some(&target.name),
            )
        });
        g.dismissed.push(DismissedEntry {
            id: target.device_id.clone(),
            ip: target.ip.clone(),
            name: target.name.clone(),
            at: now,
        });
        g.on_change
    };

    app.clear_phone_ip_if(target.ip.as_deref());
    refresh_adb(app);
    if let Some(f) = cb {
        f();
    }

    Ok(target.name)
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
    let telemetry = app.state.telemetry_map();
    let list: Vec<Value> = snapshot(app)
        .into_iter()
        .map(|d| {
            let mut val = d.to_json();
            let key = d.device_id.as_deref().unwrap_or(&d.id);
            if let Some(obj) = val.as_object_mut() {
                if let Some(tel) = telemetry.get(key) {
                    obj.insert("telemetry".into(), tel.clone());
                    if let Some(bat) = tel["battery"].as_i64() {
                        obj.insert("battery".into(), json!(bat));
                    }
                }
                obj.insert(
                    "permissions".into(),
                    app.state.permissions_for(key).to_json(),
                );
            }
            val
        })
        .collect();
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

pub fn disconnect_http(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "bad request");
    };
    let Some(id) = body["id"].as_str() else {
        return fail(400, "missing id");
    };
    match disconnect_by_id(app, id) {
        Ok(device) => ok_json(json!({ "ok": true, "device": device.to_json() })),
        Err(msg) => fail(404, &msg),
    }
}

pub fn remove_http(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "bad request");
    };
    let Some(id) = body["id"].as_str() else {
        return fail(400, "missing id");
    };
    match remove_by_id(app, id) {
        Ok(name) => ok_json(json!({ "ok": true, "name": name })),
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
        let host = crate::lan_ip_for(&ip)
            .or_else(crate::lan_ip)
            .unwrap_or_else(|| app.lan_ip.clone());
        let reply = json!({
            "app": "ForwardClash",
            "pc": pc_name,
            "host": host,
            "port": app.port,
        })
        .to_string();
        let _ = sock.send_to(reply.as_bytes(), peer);
    }
}

#[cfg(test)]
mod tests {
    use super::{build_views, names_match, DeviceHub, HubState};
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
    fn deduplicates_same_device_across_different_network_ips() {
        let hub = DeviceHub::default();
        hub.seed_known_ip(Some("192.168.1.6"));
        hub.record_paired_name("192.168.1.6", Some("and-123"), Some("vivo I2011"));
        hub.record_lan_peer("and-123", "vivo I2011", "10.0.0.14");
        hub.record_paired_name("10.0.0.14", Some("and-123"), Some("vivo I2011"));

        let g = crate::lock(&hub.state);
        let views = build_views(&g, Instant::now());
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].ip.as_deref(), Some("10.0.0.14"));
        assert_eq!(views[0].name, "vivo I2011");
        assert!(names_match("vivo I2011", "I2011"));
        assert!(!names_match("Pixel 8", "Pixel 8 Pro"));
    }

    #[test]
    fn replaces_stale_ip_placeholder_when_named_device_connects_on_new_ip() {
        let hub = DeviceHub::default();
        hub.seed_known_ip(Some("192.168.1.6"));
        hub.record_paired_name("192.168.1.4", Some("and-123"), Some("vivo I2011"));

        let g = crate::lock(&hub.state);
        let views = build_views(&g, Instant::now());
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].ip.as_deref(), Some("192.168.1.4"));
        assert_eq!(views[0].name, "vivo I2011");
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
