//! Persistent store and live state hub for clipboard history, smart entities,
//! notifications, messages, calls, contacts, deck tiles, automation rules,
//! offline send queue, timeline, and phone RPC brokerage.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

pub const MAX_TIMELINE: usize = 2000;
pub const MAX_NOTIF_HISTORY: usize = 300;
pub const MAX_QUEUE: usize = 200;

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClipEntities {
    pub otp: Option<String>,
    pub urls: Vec<String>,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    pub tracking: Option<String>,
    pub geo: Option<String>,
}

impl ClipEntities {
    pub fn to_json(&self) -> Value {
        json!({
            "otp": self.otp,
            "urls": self.urls,
            "emails": self.emails,
            "phones": self.phones,
            "tracking": self.tracking,
            "geo": self.geo,
        })
    }
}

/// Extracts actionable tokens locally (OTP codes, URLs, emails, phone numbers, tracking codes).
pub fn extract_entities(text: &str) -> ClipEntities {
    let mut out = ClipEntities::default();
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 8192 {
        return out;
    }

    let lower = trimmed.to_ascii_lowercase();
    let has_otp_hint = [
        "otp",
        "code",
        "verify",
        "verification",
        "passcode",
        "pin",
        "2fa",
        "login",
        "confirm",
        "token",
        "auth",
        "security",
    ]
    .iter()
    .any(|kw| lower.contains(kw));

    for token in trimmed.split_whitespace() {
        let clean = token.trim_matches(|c: char| {
            !c.is_ascii_alphanumeric()
                && c != '-'
                && c != ':'
                && c != '/'
                && c != '.'
                && c != '@'
                && c != '+'
                && c != '?'
                && c != '='
                && c != '&'
                && c != '#'
        });
        if clean.starts_with("https://") || clean.starts_with("http://") {
            let url = clean.trim_end_matches(['.', ',', ')', ']', ';', '!', '?']);
            if url.len() > 10 && !out.urls.contains(&url.to_string()) {
                out.urls.push(url.to_string());
            }
        } else if clean.contains('@')
            && clean.contains('.')
            && !clean.starts_with('@')
            && !clean.ends_with('@')
        {
            let email = clean.trim_matches([',', ';', '<', '>', '(', ')']);
            if !out.emails.contains(&email.to_string()) {
                out.emails.push(email.to_string());
            }
        }

        let digits_only = clean.trim_matches(|c: char| !c.is_ascii_digit());
        if out.otp.is_none()
            && (4..=8).contains(&digits_only.len())
            && digits_only.chars().all(|c| c.is_ascii_digit())
            && (has_otp_hint || (trimmed.len() <= 12 && digits_only.len() >= 4))
            && !looks_like_year_or_date(clean, digits_only)
        {
            out.otp = Some(digits_only.to_string());
        }

        if out.tracking.is_none() {
            let upper = clean
                .trim_matches(|c: char| !c.is_ascii_alphanumeric())
                .to_ascii_uppercase();
            if upper.starts_with("1Z")
                && upper.len() == 18
                && upper.chars().all(|c| c.is_ascii_alphanumeric())
            {
                out.tracking = Some(upper);
            }
        }
    }

    // Phone number extraction (7-15 digits with optional leading + and separators).
    let compact_phone: String = trimmed
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '+')
        .collect();
    if trimmed.len() <= 24
        && compact_phone.chars().filter(|c| c.is_ascii_digit()).count() >= 7
        && compact_phone.chars().filter(|c| c.is_ascii_digit()).count() <= 15
        && !trimmed.contains('/')
        && out.otp.as_deref() != Some(compact_phone.as_str())
    {
        out.phones.push(compact_phone);
    }

    if trimmed.starts_with("geo:") {
        out.geo = Some(trimmed.to_string());
    }

    out
}

fn looks_like_year_or_date(raw: &str, digits: &str) -> bool {
    let core = raw.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    if core.contains(['-', '/', '.']) {
        return true;
    }
    if digits.len() == 4 {
        if let Ok(n) = digits.parse::<u32>() {
            return (1900..=2099).contains(&n);
        }
    }
    false
}

#[derive(Clone, Debug)]
pub struct ExcludedApp {
    pub exe: String,
    pub mode: String, // "excluded" | "history_only"
}

impl ExcludedApp {
    pub fn to_json(&self) -> Value {
        json!({ "exe": self.exe, "mode": self.mode })
    }
}

#[derive(Clone, Debug)]
pub struct WolTarget {
    pub name: String,
    pub mac: String,
}

impl WolTarget {
    pub fn to_json(&self) -> Value {
        json!({ "name": self.name, "mac": self.mac })
    }
}

#[derive(Clone, Debug)]
pub struct AppPrefs {
    pub theme: String,
    pub mode: String,
    pub seed: String,
    pub home_layout: Value,
    pub auto_copy_otp: bool,
    pub clear_copied_otp: bool,
    pub sync_passwords: bool,
    pub clipboard_history_enabled: bool,
    pub clipboard_max_items: usize,
    pub clipboard_retention_days: u64,
    pub incognito_clipboard: bool,
    pub copy_received_files: bool,
    pub media_during_call: String, // "pause" | "nothing"
    pub quiet_calls_ignored: bool,
    pub desktop_notifications: bool,
    pub island_enabled: bool,
    pub allow_pc_files: bool,
    pub localsend_enabled: bool,
    pub photo_backup_dir: String,
    pub excluded_apps: Vec<ExcludedApp>,
    pub wol_targets: Vec<WolTarget>,
}

impl Default for AppPrefs {
    fn default() -> Self {
        Self {
            theme: "hive".into(),
            mode: "dark".into(),
            seed: "honey".into(),
            home_layout: Value::Null,
            auto_copy_otp: false,
            clear_copied_otp: true,
            sync_passwords: false,
            clipboard_history_enabled: true,
            clipboard_max_items: 50,
            clipboard_retention_days: 7,
            incognito_clipboard: false,
            copy_received_files: false,
            media_during_call: "pause".into(),
            quiet_calls_ignored: true,
            desktop_notifications: true,
            island_enabled: true,
            allow_pc_files: false,
            localsend_enabled: false,
            photo_backup_dir: String::new(),
            excluded_apps: Vec::new(),
            wol_targets: Vec::new(),
        }
    }
}

impl AppPrefs {
    pub fn to_json(&self) -> Value {
        json!({
            "theme": self.theme,
            "mode": self.mode,
            "seed": self.seed,
            "homeLayout": self.home_layout,
            "autoCopyOtp": self.auto_copy_otp,
            "clearCopiedOtp": self.clear_copied_otp,
            "syncPasswords": self.sync_passwords,
            "clipboardHistoryEnabled": self.clipboard_history_enabled,
            "clipboardMaxItems": self.clipboard_max_items,
            "clipboardRetentionDays": self.clipboard_retention_days,
            "incognitoClipboard": self.incognito_clipboard,
            "copyReceivedFiles": self.copy_received_files,
            "mediaDuringCall": self.media_during_call,
            "quietCallsIgnored": self.quiet_calls_ignored,
            "desktopNotifications": self.desktop_notifications,
            "islandEnabled": self.island_enabled,
            "allowPcFiles": self.allow_pc_files,
            "localsendEnabled": self.localsend_enabled,
            "photoBackupDir": self.photo_backup_dir,
            "excludedApps": self.excluded_apps.iter().map(ExcludedApp::to_json).collect::<Vec<_>>(),
            "wolTargets": self.wol_targets.iter().map(WolTarget::to_json).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(v: &Value) -> Self {
        let mut prefs = Self::default();
        if let Some(s) = v["theme"].as_str() {
            if matches!(
                s,
                "hive"
                    | "bloom"
                    | "graphite"
                    | "obsidian"
                    | "amber"
                    | "honey"
                    | "sage"
                    | "lavender"
            ) {
                prefs.theme = s.into();
            }
        }
        if let Some(s) = v["mode"].as_str() {
            if matches!(s, "dark" | "light") {
                prefs.mode = s.into();
            }
        }
        if let Some(s) = v["seed"].as_str() {
            if matches!(
                s,
                "honey" | "cobalt" | "lavender" | "sage" | "crimson" | "black"
            ) {
                prefs.seed = s.into();
            }
        }
        if !v["homeLayout"].is_null() {
            prefs.home_layout = v["homeLayout"].clone();
        }
        if let Some(b) = v["autoCopyOtp"].as_bool() {
            prefs.auto_copy_otp = b;
        }
        if let Some(b) = v["clearCopiedOtp"].as_bool() {
            prefs.clear_copied_otp = b;
        }
        if let Some(b) = v["syncPasswords"].as_bool() {
            prefs.sync_passwords = b;
        }
        if let Some(b) = v["clipboardHistoryEnabled"].as_bool() {
            prefs.clipboard_history_enabled = b;
        }
        if let Some(n) = v["clipboardMaxItems"].as_u64() {
            prefs.clipboard_max_items = (n as usize).clamp(10, 500);
        }
        if let Some(n) = v["clipboardRetentionDays"].as_u64() {
            prefs.clipboard_retention_days = n.clamp(1, 365);
        }
        if let Some(b) = v["incognitoClipboard"].as_bool() {
            prefs.incognito_clipboard = b;
        }
        if let Some(b) = v["copyReceivedFiles"].as_bool() {
            prefs.copy_received_files = b;
        }
        if let Some(s) = v["mediaDuringCall"].as_str() {
            if matches!(s, "pause" | "nothing") {
                prefs.media_during_call = s.into();
            }
        }
        if let Some(b) = v["quietCallsIgnored"].as_bool() {
            prefs.quiet_calls_ignored = b;
        }
        if let Some(b) = v["desktopNotifications"].as_bool() {
            prefs.desktop_notifications = b;
        }
        if let Some(b) = v["islandEnabled"].as_bool() {
            prefs.island_enabled = b;
        }
        if let Some(b) = v["allowPcFiles"].as_bool() {
            prefs.allow_pc_files = b;
        }
        if let Some(b) = v["localsendEnabled"].as_bool() {
            prefs.localsend_enabled = b;
        }
        if let Some(s) = v["photoBackupDir"].as_str() {
            prefs.photo_backup_dir = s.trim().into();
        }
        if let Some(arr) = v["excludedApps"].as_array() {
            prefs.excluded_apps = arr
                .iter()
                .filter_map(|item| {
                    let exe = item["exe"].as_str()?.trim();
                    if exe.is_empty() {
                        return None;
                    }
                    let mode = match item["mode"].as_str().unwrap_or("excluded") {
                        "history_only" => "history_only",
                        _ => "excluded",
                    };
                    Some(ExcludedApp {
                        exe: exe.into(),
                        mode: mode.into(),
                    })
                })
                .collect();
        }
        if let Some(arr) = v["wolTargets"].as_array() {
            prefs.wol_targets = arr
                .iter()
                .filter_map(|item| {
                    let name = item["name"].as_str()?.trim();
                    let mac = item["mac"].as_str()?.trim();
                    if name.is_empty() || mac.is_empty() {
                        return None;
                    }
                    Some(WolTarget {
                        name: name.into(),
                        mac: mac.into(),
                    })
                })
                .collect();
        }
        prefs
    }

    pub fn app_exclusion_mode(&self, owner_exe: Option<&str>) -> Option<&str> {
        let exe = owner_exe?;
        self.excluded_apps
            .iter()
            .find(|e| e.exe.eq_ignore_ascii_case(exe))
            .map(|e| e.mode.as_str())
    }
}

#[derive(Clone, Debug)]
pub struct DevicePermissions {
    pub clipboard: bool,
    pub files: bool,
    pub photos: bool,
    pub notifications: bool,
    pub messages: bool,
    pub calls: bool,
    pub contacts: bool,
    pub media: bool,
    pub storage: bool,
    pub remote_input: bool,
    pub commands: bool,
    pub camera_mic: bool,
}

impl Default for DevicePermissions {
    fn default() -> Self {
        Self {
            clipboard: true,
            files: true,
            photos: true,
            notifications: true,
            messages: true,
            calls: true,
            contacts: true,
            media: true,
            storage: false,
            remote_input: false,
            commands: false,
            camera_mic: false,
        }
    }
}

impl DevicePermissions {
    pub fn to_json(&self) -> Value {
        json!({
            "clipboard": self.clipboard,
            "files": self.files,
            "photos": self.photos,
            "notifications": self.notifications,
            "messages": self.messages,
            "calls": self.calls,
            "contacts": self.contacts,
            "media": self.media,
            "storage": self.storage,
            "remoteInput": self.remote_input,
            "commands": self.commands,
            "cameraMic": self.camera_mic,
        })
    }

    pub fn apply_json(&mut self, v: &Value) {
        if let Some(b) = v["clipboard"].as_bool() {
            self.clipboard = b;
        }
        if let Some(b) = v["files"].as_bool() {
            self.files = b;
        }
        if let Some(b) = v["photos"].as_bool() {
            self.photos = b;
        }
        if let Some(b) = v["notifications"].as_bool() {
            self.notifications = b;
        }
        if let Some(b) = v["messages"].as_bool() {
            self.messages = b;
        }
        if let Some(b) = v["calls"].as_bool() {
            self.calls = b;
        }
        if let Some(b) = v["contacts"].as_bool() {
            self.contacts = b;
        }
        if let Some(b) = v["media"].as_bool() {
            self.media = b;
        }
        if let Some(b) = v["storage"].as_bool() {
            self.storage = b;
        }
        if let Some(b) = v["remoteInput"].as_bool() {
            self.remote_input = b;
        }
        if let Some(b) = v["commands"].as_bool() {
            self.commands = b;
        }
        if let Some(b) = v["cameraMic"].as_bool() {
            self.camera_mic = b;
        }
    }
}

#[derive(Clone, Debug)]
pub struct ClipEntry {
    pub id: u64,
    pub kind: String,
    pub text: String,
    pub image_key: String,
    pub device: String,
    pub pinned: bool,
    pub created_at: u64,
    pub entities: ClipEntities,
}

impl ClipEntry {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "kind": self.kind,
            "text": self.text,
            "imageKey": self.image_key,
            "device": self.device,
            "pinned": self.pinned,
            "createdAt": self.created_at,
            "entities": self.entities.to_json(),
        })
    }

    fn from_json(v: &Value) -> Option<Self> {
        let id = v["id"].as_u64()?;
        let kind = v["kind"].as_str().unwrap_or("text").into();
        let text: String = v["text"].as_str().unwrap_or("").into();
        let image_key = v["imageKey"].as_str().unwrap_or("").into();
        let device = v["device"].as_str().unwrap_or("PC").into();
        let pinned = v["pinned"].as_bool().unwrap_or(false);
        let created_at = v["createdAt"].as_u64().unwrap_or_else(now_unix);
        let entities = extract_entities(&text);
        Some(Self {
            id,
            kind,
            text,
            image_key,
            device,
            pinned,
            created_at,
            entities,
        })
    }
}

#[derive(Clone, Debug)]
pub struct TimelineItem {
    pub id: u64,
    pub ts: u64,
    pub kind: String,
    pub device: String,
    pub title: String,
    pub detail: String,
    pub target: String,
}

impl TimelineItem {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "ts": self.ts,
            "kind": self.kind,
            "device": self.device,
            "title": self.title,
            "detail": self.detail,
            "target": self.target,
        })
    }

    fn from_json(v: &Value) -> Option<Self> {
        Some(Self {
            id: v["id"].as_u64()?,
            ts: v["ts"].as_u64().unwrap_or_else(now_unix),
            kind: v["kind"].as_str()?.into(),
            device: v["device"].as_str().unwrap_or("PC").into(),
            title: v["title"].as_str().unwrap_or("").into(),
            detail: v["detail"].as_str().unwrap_or("").into(),
            target: v["target"].as_str().unwrap_or("").into(),
        })
    }
}

#[derive(Clone, Debug)]
pub struct DeckTile {
    pub id: String,
    pub label: String,
    pub category: String,
    pub action: String,
    pub arg: String,
}

impl DeckTile {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "label": self.label,
            "category": self.category,
            "action": self.action,
            "arg": self.arg,
        })
    }

    pub fn from_json(v: &Value) -> Option<Self> {
        Some(Self {
            id: v["id"].as_str()?.trim().into(),
            label: v["label"].as_str()?.trim().into(),
            category: v["category"].as_str().unwrap_or("Control").into(),
            action: v["action"].as_str()?.trim().into(),
            arg: v["arg"].as_str().unwrap_or("").into(),
        })
    }
}

pub fn default_deck_tiles() -> Vec<DeckTile> {
    vec![
        DeckTile {
            id: "play".into(),
            label: "Play / Pause".into(),
            category: "Media".into(),
            action: "media".into(),
            arg: "play_pause".into(),
        },
        DeckTile {
            id: "prev".into(),
            label: "Previous".into(),
            category: "Media".into(),
            action: "media".into(),
            arg: "prev".into(),
        },
        DeckTile {
            id: "next".into(),
            label: "Next".into(),
            category: "Media".into(),
            action: "media".into(),
            arg: "next".into(),
        },
        DeckTile {
            id: "mute".into(),
            label: "Mute PC".into(),
            category: "Audio".into(),
            action: "media".into(),
            arg: "mute".into(),
        },
        DeckTile {
            id: "vup".into(),
            label: "Volume +".into(),
            category: "Audio".into(),
            action: "media".into(),
            arg: "vol_up".into(),
        },
        DeckTile {
            id: "vdn".into(),
            label: "Volume -".into(),
            category: "Audio".into(),
            action: "media".into(),
            arg: "vol_down".into(),
        },
        DeckTile {
            id: "copy".into(),
            label: "Copy (Ctrl+C)".into(),
            category: "Shortcut".into(),
            action: "key".into(),
            arg: "ctrl+C".into(),
        },
        DeckTile {
            id: "paste".into(),
            label: "Paste (Ctrl+V)".into(),
            category: "Shortcut".into(),
            action: "key".into(),
            arg: "ctrl+V".into(),
        },
        DeckTile {
            id: "lock".into(),
            label: "Lock PC".into(),
            category: "Power".into(),
            action: "power".into(),
            arg: "lock".into(),
        },
    ]
}

#[derive(Clone, Debug)]
pub struct TriggerRule {
    pub id: String,
    pub name: String,
    pub trigger: String, // "battery_low" | "call_ringing" | "otp_arrived" | "photo_new"
    pub threshold: i64,
    pub action: String, // "toast" | "pause_media" | "copy_otp" | "backup_photo"
    pub enabled: bool,
}

impl TriggerRule {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "trigger": self.trigger,
            "threshold": self.threshold,
            "action": self.action,
            "enabled": self.enabled,
        })
    }

    pub fn from_json(v: &Value) -> Option<Self> {
        Some(Self {
            id: v["id"].as_str()?.into(),
            name: v["name"].as_str()?.into(),
            trigger: v["trigger"].as_str()?.into(),
            threshold: v["threshold"].as_i64().unwrap_or(20),
            action: v["action"].as_str()?.into(),
            enabled: v["enabled"].as_bool().unwrap_or(true),
        })
    }
}

pub fn default_rules() -> Vec<TriggerRule> {
    vec![
        TriggerRule {
            id: "r-low-bat".into(),
            name: "Low phone battery alert".into(),
            trigger: "battery_low".into(),
            threshold: 18,
            action: "toast".into(),
            enabled: true,
        },
        TriggerRule {
            id: "r-call-pause".into(),
            name: "Pause PC media during phone calls".into(),
            trigger: "call_ringing".into(),
            threshold: 0,
            action: "pause_media".into(),
            enabled: true,
        },
        TriggerRule {
            id: "r-otp".into(),
            name: "Highlight verification codes".into(),
            trigger: "otp_arrived".into(),
            threshold: 0,
            action: "toast".into(),
            enabled: true,
        },
    ]
}

#[derive(Clone, Debug)]
pub struct QueuedItem {
    pub id: u64,
    pub device_id: String,
    pub kind: String, // "clip" | "link" | "notify" | "file" | "command"
    pub title: String,
    pub payload: Value,
    pub created_at: u64,
    pub status: String, // "waiting" | "failed"
    pub detail: String,
}

impl QueuedItem {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "deviceId": self.device_id,
            "kind": self.kind,
            "title": self.title,
            "payload": self.payload,
            "createdAt": self.created_at,
            "status": self.status,
            "detail": self.detail,
        })
    }
}

#[derive(Clone, Debug)]
pub struct TaskWatch {
    pub id: String,
    pub label: String,
    pub started_at: u64,
    pub finished_at: Option<u64>,
    pub exit_code: Option<i32>,
    pub status: String, // "running" | "done" | "failed"
}

impl TaskWatch {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "label": self.label,
            "startedAt": self.started_at,
            "finishedAt": self.finished_at,
            "exitCode": self.exit_code,
            "status": self.status,
        })
    }
}

#[derive(Clone, Debug)]
pub struct PhoneCommand {
    pub id: u64,
    pub target_device: String, // "*" or specific deviceId
    pub op: String,
    pub params: Value,
    pub created_at: u64,
}

impl PhoneCommand {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "op": self.op,
            "params": self.params,
            "createdAt": self.created_at,
        })
    }
}

#[derive(Clone, Debug)]
pub enum RpcResult {
    Json(Value),
    Blob {
        content_type: String,
        bytes: Vec<u8>,
    },
    Error(String),
}

struct PendingRpc {
    result: Option<RpcResult>,
}

struct StateInner {
    prefs: AppPrefs,
    perms: HashMap<String, DevicePermissions>,
    clip_history: Vec<ClipEntry>,
    timeline: Vec<TimelineItem>,
    deck: Vec<DeckTile>,
    rules: Vec<TriggerRule>,
    telemetry: HashMap<String, Value>,
    notifications: HashMap<String, Vec<Value>>, // device_id -> active notifications
    notif_history: VecDeque<Value>,
    messages_threads: HashMap<String, Vec<Value>>, // device_id -> threads
    thread_msgs: HashMap<String, Vec<Value>>,      // "dev:thread" -> messages
    call_states: HashMap<String, Value>,           // device_id -> call state
    call_logs: HashMap<String, Vec<Value>>,        // device_id -> recent calls
    contacts: HashMap<String, Vec<Value>>,         // device_id -> contacts
    phone_media: HashMap<String, Value>,           // device_id -> playing media info
    phone_apps: HashMap<String, Vec<Value>>,       // device_id -> installed apps
    latest_otp: Option<Value>,
    media_paused_by_call: bool,
    low_bat_alerted: HashMap<String, u64>,
    last_auto_clip_id: u64,
    last_auto_otp_text: String,
    offline_queue: Vec<QueuedItem>,
    commands: Vec<PhoneCommand>,
    tasks: Vec<TaskWatch>,
    voice_notes: Vec<Value>,
    camera_captures: Vec<Value>,
    webcam_frame: Option<(String, Vec<u8>, u64)>,
}

type RpcWaiter = Arc<(Mutex<PendingRpc>, Condvar)>;

pub struct StateHub {
    data_dir: PathBuf,
    next_id: AtomicU64,
    inner: Mutex<StateInner>,
    poll_signal: Condvar,
    poll_lock: Mutex<u64>,
    rpc_waiters: Mutex<HashMap<String, RpcWaiter>>,
}

impl StateHub {
    pub fn load(data_dir: PathBuf) -> Arc<Self> {
        let prefs = read_json_file(&data_dir.join("fc_prefs.json"))
            .map(|v| AppPrefs::from_json(&v))
            .unwrap_or_default();

        let perms = read_json_file(&data_dir.join("fc_perms.json"))
            .and_then(|v| {
                v.as_object().map(|map| {
                    map.iter()
                        .map(|(k, val)| {
                            let mut dp = DevicePermissions::default();
                            dp.apply_json(val);
                            (k.clone(), dp)
                        })
                        .collect()
                })
            })
            .unwrap_or_default();

        let clip_history: Vec<ClipEntry> = read_json_file(&data_dir.join("fc_clip_history.json"))
            .and_then(|v| v.as_array().cloned())
            .map(|arr| arr.iter().filter_map(ClipEntry::from_json).collect())
            .unwrap_or_default();

        let timeline: Vec<TimelineItem> = read_json_file(&data_dir.join("fc_timeline.json"))
            .and_then(|v| v.as_array().cloned())
            .map(|arr| arr.iter().filter_map(TimelineItem::from_json).collect())
            .unwrap_or_default();

        let deck: Vec<DeckTile> = read_json_file(&data_dir.join("fc_deck.json"))
            .and_then(|v| v.as_array().cloned())
            .map(|arr| arr.iter().filter_map(DeckTile::from_json).collect())
            .filter(|v: &Vec<DeckTile>| !v.is_empty())
            .unwrap_or_else(default_deck_tiles);

        let rules: Vec<TriggerRule> = read_json_file(&data_dir.join("fc_rules.json"))
            .and_then(|v| v.as_array().cloned())
            .map(|arr| arr.iter().filter_map(TriggerRule::from_json).collect())
            .filter(|v: &Vec<TriggerRule>| !v.is_empty())
            .unwrap_or_else(default_rules);

        let max_id = clip_history
            .iter()
            .map(|c| c.id)
            .chain(timeline.iter().map(|t| t.id))
            .max()
            .unwrap_or(100);

        Arc::new(Self {
            data_dir,
            next_id: AtomicU64::new(max_id + 1),
            inner: Mutex::new(StateInner {
                prefs,
                perms,
                clip_history,
                timeline,
                deck,
                rules,
                telemetry: HashMap::new(),
                notifications: HashMap::new(),
                notif_history: VecDeque::new(),
                messages_threads: HashMap::new(),
                thread_msgs: HashMap::new(),
                call_states: HashMap::new(),
                call_logs: HashMap::new(),
                contacts: HashMap::new(),
                phone_media: HashMap::new(),
                phone_apps: HashMap::new(),
                latest_otp: None,
                media_paused_by_call: false,
                low_bat_alerted: HashMap::new(),
                last_auto_clip_id: 0,
                last_auto_otp_text: String::new(),
                offline_queue: Vec::new(),
                commands: Vec::new(),
                tasks: Vec::new(),
                voice_notes: Vec::new(),
                camera_captures: Vec::new(),
                webcam_frame: None,
            }),
            poll_signal: Condvar::new(),
            poll_lock: Mutex::new(0),
            rpc_waiters: Mutex::new(HashMap::new()),
        })
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    fn alloc_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    pub fn wake_pollers(&self) {
        let mut seq = self.poll_lock.lock().unwrap_or_else(|e| e.into_inner());
        *seq = seq.wrapping_add(1);
        self.poll_signal.notify_all();
    }

    pub fn prefs(&self) -> AppPrefs {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .prefs
            .clone()
    }

    pub fn update_prefs(&self, v: &Value) -> AppPrefs {
        let prefs = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let mut merged = g.prefs.to_json();
            if let (Some(dst), Some(src)) = (merged.as_object_mut(), v.as_object()) {
                for (k, val) in src {
                    dst.insert(k.clone(), val.clone());
                }
            }
            g.prefs = AppPrefs::from_json(&merged);
            let snapshot = g.prefs.clone();
            drop(g);
            let _ = write_json_file(&self.data_dir.join("fc_prefs.json"), &snapshot.to_json());
            snapshot
        };
        prefs
    }

    pub fn permissions_for(&self, device_id: &str) -> DevicePermissions {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.perms.get(device_id).cloned().unwrap_or_default()
    }

    pub fn all_permissions(&self) -> Value {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut obj = serde_json::Map::new();
        for (k, v) in &g.perms {
            obj.insert(k.clone(), v.to_json());
        }
        Value::Object(obj)
    }

    pub fn update_permissions(&self, device_id: &str, v: &Value) -> DevicePermissions {
        let updated = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let entry = g.perms.entry(device_id.to_string()).or_default();
            entry.apply_json(v);
            let clone = entry.clone();
            let serialized = Value::Object(
                g.perms
                    .iter()
                    .map(|(k, p)| (k.clone(), p.to_json()))
                    .collect(),
            );
            drop(g);
            let _ = write_json_file(&self.data_dir.join("fc_perms.json"), &serialized);
            clone
        };
        updated
    }

    pub fn record_clip(
        &self,
        kind: &str,
        text: &str,
        image_key: &str,
        device: &str,
        sensitive: bool,
        owner_exe: Option<&str>,
    ) -> Option<ClipEntry> {
        let entities = if kind == "text" {
            extract_entities(text)
        } else {
            ClipEntities::default()
        };

        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if sensitive && !g.prefs.sync_passwords {
            return None;
        }
        if let Some(mode) = g.prefs.app_exclusion_mode(owner_exe) {
            if mode == "excluded" {
                return None;
            }
            if mode == "history_only" {
                return None;
            }
        }
        if !g.prefs.clipboard_history_enabled || g.prefs.incognito_clipboard {
            return None;
        }
        // OTPs stay out of permanent clipboard history by default for safety.
        if entities.otp.is_some() && !text.trim().contains('\n') && text.trim().len() <= 80 {
            g.latest_otp = Some(json!({
                "code": entities.otp,
                "device": device,
                "ts": now_unix(),
                "source": "clipboard"
            }));
            return None;
        }

        if let Some(first) = g.clip_history.first() {
            if first.kind == kind && first.text == text && first.image_key == image_key {
                return Some(first.clone());
            }
        }

        let entry = ClipEntry {
            id: self.alloc_id(),
            kind: kind.into(),
            text: text.into(),
            image_key: image_key.into(),
            device: device.into(),
            pinned: false,
            created_at: now_unix(),
            entities,
        };
        g.clip_history.insert(0, entry.clone());
        let max_items = g.prefs.clipboard_max_items;
        let retention_days = g.prefs.clipboard_retention_days;
        prune_clip_history(&mut g.clip_history, max_items, retention_days);
        let serialized = Value::Array(g.clip_history.iter().map(ClipEntry::to_json).collect());
        let tl_title = if kind == "image" {
            "Clipboard image".into()
        } else {
            preview_line(text, 70)
        };
        let mut tl = g.timeline.clone();
        push_timeline_vec(
            &mut tl,
            TimelineItem {
                id: self.alloc_id(),
                ts: entry.created_at,
                kind: "clip".into(),
                device: device.into(),
                title: tl_title,
                detail: if kind == "image" {
                    format!("Image {image_key}")
                } else {
                    format!("{} chars", text.chars().count())
                },
                target: entry.id.to_string(),
            },
        );
        g.timeline = tl;
        let tl_serialized = Value::Array(g.timeline.iter().map(TimelineItem::to_json).collect());
        drop(g);
        let _ = write_json_file(&self.data_dir.join("fc_clip_history.json"), &serialized);
        let _ = write_json_file(&self.data_dir.join("fc_timeline.json"), &tl_serialized);
        Some(entry)
    }

    pub fn clip_history(&self) -> Vec<Value> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let max_items = g.prefs.clipboard_max_items;
        let days = g.prefs.clipboard_retention_days;
        prune_clip_history(&mut g.clip_history, max_items, days);
        let mut items = g.clip_history.clone();
        items.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then(b.created_at.cmp(&a.created_at))
        });
        items.iter().map(ClipEntry::to_json).collect()
    }

    pub fn pin_clip(&self, id: u64, pinned: bool) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut changed = false;
        for c in &mut g.clip_history {
            if c.id == id {
                c.pinned = pinned;
                changed = true;
            }
        }
        if changed {
            let serialized = Value::Array(g.clip_history.iter().map(ClipEntry::to_json).collect());
            drop(g);
            let _ = write_json_file(&self.data_dir.join("fc_clip_history.json"), &serialized);
        }
        changed
    }

    pub fn delete_clip(&self, id: u64) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let before = g.clip_history.len();
        g.clip_history.retain(|c| c.id != id);
        if g.clip_history.len() != before {
            let serialized = Value::Array(g.clip_history.iter().map(ClipEntry::to_json).collect());
            drop(g);
            let _ = write_json_file(&self.data_dir.join("fc_clip_history.json"), &serialized);
            return true;
        }
        false
    }

    pub fn clear_clips(&self, keep_pinned: bool) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if keep_pinned {
            g.clip_history.retain(|c| c.pinned);
        } else {
            g.clip_history.clear();
        }
        let serialized = Value::Array(g.clip_history.iter().map(ClipEntry::to_json).collect());
        drop(g);
        let _ = write_json_file(&self.data_dir.join("fc_clip_history.json"), &serialized);
    }

    pub fn add_timeline(&self, kind: &str, device: &str, title: &str, detail: &str, target: &str) {
        let item = TimelineItem {
            id: self.alloc_id(),
            ts: now_unix(),
            kind: kind.into(),
            device: device.into(),
            title: title.into(),
            detail: detail.into(),
            target: target.into(),
        };
        let serialized = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            push_timeline_vec(&mut g.timeline, item);
            Value::Array(g.timeline.iter().map(TimelineItem::to_json).collect())
        };
        let _ = write_json_file(&self.data_dir.join("fc_timeline.json"), &serialized);
    }

    pub fn list_timeline(&self, kind: Option<&str>, q: Option<&str>, limit: usize) -> Vec<Value> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let needle = q.unwrap_or("").trim().to_ascii_lowercase();
        g.timeline
            .iter()
            .filter(|item| {
                kind.is_none_or(|k| k.is_empty() || k == "all" || item.kind == k)
                    && (needle.is_empty()
                        || item.title.to_ascii_lowercase().contains(&needle)
                        || item.detail.to_ascii_lowercase().contains(&needle)
                        || item.device.to_ascii_lowercase().contains(&needle))
            })
            .take(limit.clamp(1, 500))
            .map(TimelineItem::to_json)
            .collect()
    }

    pub fn clear_timeline(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.timeline.clear();
        drop(g);
        let _ = write_json_file(
            &self.data_dir.join("fc_timeline.json"),
            &Value::Array(Vec::new()),
        );
    }

    pub fn deck_tiles(&self) -> Vec<Value> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .deck
            .iter()
            .map(DeckTile::to_json)
            .collect()
    }

    pub fn set_deck_tiles(&self, tiles: Vec<DeckTile>) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.deck = if tiles.is_empty() {
            default_deck_tiles()
        } else {
            tiles
        };
        let serialized = Value::Array(g.deck.iter().map(DeckTile::to_json).collect());
        drop(g);
        let _ = write_json_file(&self.data_dir.join("fc_deck.json"), &serialized);
    }

    pub fn rules(&self) -> Vec<Value> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .rules
            .iter()
            .map(TriggerRule::to_json)
            .collect()
    }

    pub fn set_rules(&self, rules: Vec<TriggerRule>) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.rules = if rules.is_empty() {
            default_rules()
        } else {
            rules
        };
        let serialized = Value::Array(g.rules.iter().map(TriggerRule::to_json).collect());
        drop(g);
        let _ = write_json_file(&self.data_dir.join("fc_rules.json"), &serialized);
    }

    pub fn update_telemetry(
        &self,
        device_id: &str,
        device_name: &str,
        payload: &Value,
    ) -> Option<(String, String)> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut doc = payload.clone();
        if let Some(obj) = doc.as_object_mut() {
            obj.insert("deviceId".into(), json!(device_id));
            obj.insert("deviceName".into(), json!(device_name));
            obj.insert("updatedAt".into(), json!(now_unix()));
        }
        g.telemetry.insert(device_id.into(), doc);

        let battery = payload["battery"].as_i64().unwrap_or(100);
        let charging = payload["charging"].as_bool().unwrap_or(false);
        let low_rule = g
            .rules
            .iter()
            .find(|r| r.enabled && r.trigger == "battery_low")
            .cloned();
        if let Some(rule) = low_rule {
            if !charging && battery > 0 && battery <= rule.threshold {
                let last = g.low_bat_alerted.get(device_id).copied().unwrap_or(0);
                let now = now_unix();
                if now.saturating_sub(last) > 900 {
                    g.low_bat_alerted.insert(device_id.into(), now);
                    return Some((
                        format!("{device_name} battery low ({battery}%)"),
                        "Plug in your phone charger.".into(),
                    ));
                }
            }
        }
        None
    }

    pub fn telemetry_map(&self) -> HashMap<String, Value> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .telemetry
            .clone()
    }

    pub fn update_notifications(
        &self,
        device_id: &str,
        device_name: &str,
        items: &[Value],
    ) -> Option<(String, String)> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let prev = g.notifications.get(device_id).cloned().unwrap_or_default();
        let prev_keys: Vec<String> = prev
            .iter()
            .filter_map(|v| v["key"].as_str().map(String::from))
            .collect();

        let mut enriched = Vec::with_capacity(items.len());
        let mut detected_otp: Option<String> = None;
        let mut newest_alert: Option<(String, String)> = None;

        for item in items {
            let mut copy = item.clone();
            let title = item["title"].as_str().unwrap_or("");
            let text = item["text"].as_str().unwrap_or("");
            let key = item["key"].as_str().unwrap_or("");
            let app = item["app"].as_str().unwrap_or("App");
            let entities = extract_entities(&format!("{title} {text}"));
            if let Some(obj) = copy.as_object_mut() {
                obj.insert("deviceId".into(), json!(device_id));
                obj.insert("deviceName".into(), json!(device_name));
                if let Some(code) = &entities.otp {
                    obj.insert("otp".into(), json!(code));
                    detected_otp = Some(code.clone());
                }
            }
            if !prev_keys.contains(&key.to_string()) && newest_alert.is_none() {
                newest_alert = Some((format!("{app}: {title}"), text.into()));
            }
            enriched.push(copy);
        }

        // Archive dismissed notifications.
        let curr_keys: Vec<String> = enriched
            .iter()
            .filter_map(|v| v["key"].as_str().map(String::from))
            .collect();
        for old in prev {
            let key = old["key"].as_str().unwrap_or("");
            if !curr_keys.iter().any(|k| k == key) {
                g.notif_history.push_front(old);
                while g.notif_history.len() > MAX_NOTIF_HISTORY {
                    g.notif_history.pop_back();
                }
            }
        }

        if let Some(code) = detected_otp {
            g.latest_otp = Some(json!({
                "code": code,
                "device": device_name,
                "ts": now_unix(),
                "source": "notification",
            }));
        }
        g.notifications.insert(device_id.into(), enriched);
        newest_alert
    }

    pub fn take_new_auto_otp(&self) -> Option<String> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !g.prefs.auto_copy_otp {
            return None;
        }
        let code = g.latest_otp.as_ref()?.get("code")?.as_str()?.to_string();
        if code.is_empty() || code == g.last_auto_otp_text {
            return None;
        }
        g.last_auto_otp_text = code.clone();
        Some(code)
    }

    pub fn notifications_snapshot(&self) -> Value {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let active: Vec<Value> = g.notifications.values().flatten().cloned().collect();
        let history: Vec<Value> = g.notif_history.iter().cloned().collect();
        json!({
            "active": active,
            "history": history,
            "latestOtp": g.latest_otp,
        })
    }

    pub fn update_messages(&self, device_id: &str, threads: Vec<Value>) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.messages_threads.insert(device_id.into(), threads);
    }

    pub fn update_thread_messages(&self, device_id: &str, thread_id: &str, msgs: Vec<Value>) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.thread_msgs
            .insert(format!("{device_id}:{thread_id}"), msgs);
    }

    pub fn messages_snapshot(&self, thread_id: Option<&str>, device_id: Option<&str>) -> Value {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let threads: Vec<Value> = g
            .messages_threads
            .iter()
            .filter(|(k, _)| device_id.is_none_or(|d| d.is_empty() || *k == d))
            .flat_map(|(device, rows)| {
                rows.iter().cloned().map(move |mut row| {
                    if let Some(fields) = row.as_object_mut() {
                        fields.insert("deviceId".into(), json!(device));
                    }
                    row
                })
            })
            .collect();
        let messages = match (device_id, thread_id) {
            (Some(d), Some(t)) => g
                .thread_msgs
                .get(&format!("{d}:{t}"))
                .cloned()
                .unwrap_or_default(),
            (_, Some(t)) => g
                .thread_msgs
                .iter()
                .find(|(k, _)| k.ends_with(&format!(":{t}")))
                .map(|(_, v)| v.clone())
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        json!({ "threads": threads, "messages": messages, "threadId": thread_id, "deviceId": device_id })
    }

    pub fn update_calls(
        &self,
        device_id: &str,
        device_name: &str,
        active: Option<Value>,
        log: Option<Vec<Value>>,
        contacts: Option<Vec<Value>>,
    ) -> Option<String> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut media_action: Option<String> = None;

        if let Some(call) = active {
            let mut copy = call.clone();
            if let Some(obj) = copy.as_object_mut() {
                obj.insert("deviceId".into(), json!(device_id));
                obj.insert("deviceName".into(), json!(device_name));
            }
            let state = call["state"].as_str().unwrap_or("idle");
            let silent_ignored =
                call["quiet"].as_bool().unwrap_or(false) && g.prefs.quiet_calls_ignored;
            let should_pause = g.prefs.media_during_call == "pause" && !silent_ignored;

            if (state == "ringing" || state == "offhook") && should_pause && !g.media_paused_by_call
            {
                g.media_paused_by_call = true;
                media_action = Some("pause".into());
            } else if state == "idle" && g.media_paused_by_call {
                g.media_paused_by_call = false;
                media_action = Some("resume".into());
            }

            if state == "idle" {
                g.call_states.remove(device_id);
            } else {
                g.call_states.insert(device_id.into(), copy);
            }
        }
        if let Some(entries) = log {
            g.call_logs.insert(device_id.into(), entries);
        }
        if let Some(list) = contacts {
            g.contacts.insert(device_id.into(), list);
        }
        media_action
    }

    pub fn calls_snapshot(&self) -> Value {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let active: Vec<Value> = g.call_states.values().cloned().collect();
        let logs: Vec<Value> = g.call_logs.values().flatten().cloned().collect();
        let contacts: Vec<Value> = g.contacts.values().flatten().cloned().collect();
        json!({
            "active": active,
            "logs": logs,
            "contacts": contacts,
        })
    }

    pub fn update_phone_media(&self, device_id: &str, media: Value) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.phone_media.insert(device_id.into(), media);
    }

    pub fn update_phone_apps(&self, device_id: &str, apps: Vec<Value>) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.phone_apps.insert(device_id.into(), apps);
    }

    pub fn phone_media_snapshot(&self) -> Value {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Value::Object(
            g.phone_media
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        )
    }

    pub fn phone_apps_list(&self, device_id: Option<&str>) -> Vec<Value> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.phone_apps
            .iter()
            .filter(|(k, _)| device_id.is_none_or(|d| d.is_empty() || *k == d))
            .flat_map(|(_, v)| v.iter().cloned())
            .collect()
    }

    pub fn enqueue_command(&self, target_device: &str, op: &str, params: Value) -> u64 {
        let id = self.alloc_id();
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.commands.push(PhoneCommand {
                id,
                target_device: if target_device.is_empty() {
                    "*".into()
                } else {
                    target_device.into()
                },
                op: op.into(),
                params,
                created_at: now_unix(),
            });
            if g.commands.len() > 250 {
                let drop_n = g.commands.len() - 250;
                g.commands.drain(..drop_n);
            }
        }
        self.wake_pollers();
        id
    }

    pub fn take_commands_for(&self, device_id: &str, wait_ms: u64) -> Vec<Value> {
        let pull = || {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let mut taken = Vec::new();
            let mut kept = Vec::with_capacity(g.commands.len());
            for cmd in g.commands.drain(..) {
                if cmd.target_device == "*" || cmd.target_device == device_id {
                    taken.push(cmd.to_json());
                } else {
                    kept.push(cmd);
                }
            }
            g.commands = kept;
            taken
        };

        let first = pull();
        if !first.is_empty() || wait_ms == 0 {
            return first;
        }
        let guard = self.poll_lock.lock().unwrap_or_else(|e| e.into_inner());
        let _ = self
            .poll_signal
            .wait_timeout(guard, Duration::from_millis(wait_ms.min(2500)));
        pull()
    }

    pub fn enqueue_offline(&self, device_id: &str, kind: &str, title: &str, payload: Value) -> u64 {
        let id = self.alloc_id();
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.offline_queue.push(QueuedItem {
            id,
            device_id: device_id.into(),
            kind: kind.into(),
            title: title.into(),
            payload,
            created_at: now_unix(),
            status: "waiting".into(),
            detail: "Waiting for device".into(),
        });
        while g.offline_queue.len() > MAX_QUEUE {
            g.offline_queue.remove(0);
        }
        id
    }

    pub fn list_offline_queue(&self) -> Vec<Value> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .offline_queue
            .iter()
            .map(QueuedItem::to_json)
            .collect()
    }

    pub fn cancel_offline_item(&self, id: u64) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let before = g.offline_queue.len();
        g.offline_queue.retain(|i| i.id != id);
        g.offline_queue.len() != before
    }

    /// Moves pending non-file queue items into the live command list when device checks in.
    pub fn flush_queue_for(&self, device_id: &str) -> Vec<QueuedItem> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut drained = Vec::new();
        let mut kept = Vec::new();
        for item in g.offline_queue.drain(..) {
            if item.device_id.is_empty() || item.device_id == "*" || item.device_id == device_id {
                drained.push(item);
            } else {
                kept.push(item);
            }
        }
        g.offline_queue = kept;
        for item in &drained {
            let op = match item.kind.as_str() {
                "clip" => "clip.push",
                "link" => "link.open",
                "notify" => "notify.show",
                _ => continue,
            };
            let id = self.alloc_id();
            g.commands.push(PhoneCommand {
                id,
                target_device: device_id.into(),
                op: op.into(),
                params: item.payload.clone(),
                created_at: now_unix(),
            });
        }
        drained
    }

    pub fn upsert_task(&self, id: &str, label: &str, status: &str, exit_code: Option<i32>) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let now = now_unix();
        if let Some(existing) = g.tasks.iter_mut().find(|t| t.id == id) {
            existing.status = status.into();
            existing.exit_code = exit_code;
            if status != "running" {
                existing.finished_at = Some(now);
            }
        } else {
            g.tasks.insert(
                0,
                TaskWatch {
                    id: id.into(),
                    label: label.into(),
                    started_at: now,
                    finished_at: (status != "running").then_some(now),
                    exit_code,
                    status: status.into(),
                },
            );
            g.tasks.truncate(50);
        }
    }

    pub fn list_tasks(&self) -> Vec<Value> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tasks
            .iter()
            .map(TaskWatch::to_json)
            .collect()
    }

    pub fn record_voice_note(&self, name: &str, device: &str, duration_ms: u64, path: &str) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.voice_notes.insert(
            0,
            json!({
                "id": self.alloc_id(),
                "name": name,
                "device": device,
                "durationMs": duration_ms,
                "path": path,
                "ts": now_unix(),
            }),
        );
        g.voice_notes.truncate(100);
    }

    pub fn list_voice_notes(&self) -> Vec<Value> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .voice_notes
            .clone()
    }

    pub fn record_camera_capture(&self, name: &str, device: &str, mode: &str, path: &str) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.camera_captures.insert(
            0,
            json!({
                "id": self.alloc_id(),
                "name": name,
                "device": device,
                "mode": mode,
                "path": path,
                "ts": now_unix(),
            }),
        );
        g.camera_captures.truncate(60);
    }

    pub fn list_camera_captures(&self) -> Vec<Value> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .camera_captures
            .clone()
    }

    pub fn set_webcam_frame(&self, content_type: &str, bytes: Vec<u8>) {
        if bytes.len() > 4 * 1024 * 1024 {
            return;
        }
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.webcam_frame = Some((content_type.into(), bytes, now_unix()));
    }

    pub fn get_webcam_frame(&self) -> Option<(String, Vec<u8>, u64)> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .webcam_frame
            .clone()
    }

    pub fn note_auto_clip_id(&self, id: u64) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.last_auto_clip_id == id {
            false
        } else {
            g.last_auto_clip_id = id;
            true
        }
    }

    /// Issues an RPC command to a connected phone and waits synchronously for its reply.
    pub fn call_phone_rpc(
        &self,
        device_id: &str,
        op: &str,
        params: Value,
        timeout: Duration,
    ) -> RpcResult {
        let rpc_id = format!("rpc-{}", self.alloc_id());
        let waiter = Arc::new((Mutex::new(PendingRpc { result: None }), Condvar::new()));
        {
            let mut map = self.rpc_waiters.lock().unwrap_or_else(|e| e.into_inner());
            map.insert(rpc_id.clone(), waiter.clone());
        }

        let mut payload = params;
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("rpcId".into(), json!(rpc_id));
        } else {
            payload = json!({ "rpcId": rpc_id, "value": payload });
        }
        self.enqueue_command(device_id, op, payload);

        let (lock, cvar) = &*waiter;
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let res = if guard.result.is_some() {
            guard.result.clone()
        } else {
            let (after, _) = cvar
                .wait_timeout_while(guard, timeout, |p| p.result.is_none())
                .unwrap_or_else(|e| e.into_inner());
            after.result.clone()
        };

        self.rpc_waiters
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&rpc_id);

        res.unwrap_or_else(|| RpcResult::Error("phone did not respond in time".into()))
    }

    pub fn complete_phone_rpc(&self, rpc_id: &str, result: RpcResult) -> bool {
        let waiter = {
            let map = self.rpc_waiters.lock().unwrap_or_else(|e| e.into_inner());
            map.get(rpc_id).cloned()
        };
        let Some(pair) = waiter else {
            return false;
        };
        let (lock, cvar) = &*pair;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.result = Some(result);
        cvar.notify_all();
        true
    }

    pub fn island_summary(&self) -> Value {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let calls: Vec<Value> = g.call_states.values().cloned().collect();
        let active_notifs: usize = g.notifications.values().map(Vec::len).sum();
        let tasks: Vec<Value> = g
            .tasks
            .iter()
            .filter(|t| t.status == "running")
            .map(TaskWatch::to_json)
            .collect();
        json!({
            "enabled": g.prefs.island_enabled,
            "calls": calls,
            "media": g.phone_media,
            "otp": g.latest_otp,
            "activeNotifs": active_notifs,
            "queued": g.offline_queue.len(),
            "tasks": tasks,
        })
    }
}

fn push_timeline_vec(list: &mut Vec<TimelineItem>, item: TimelineItem) {
    list.insert(0, item);
    if list.len() > MAX_TIMELINE {
        list.truncate(MAX_TIMELINE);
    }
}

fn prune_clip_history(list: &mut Vec<ClipEntry>, max_unpinned: usize, retention_days: u64) {
    let cutoff = now_unix().saturating_sub(retention_days.saturating_mul(86400));
    list.retain(|item| item.pinned || item.created_at >= cutoff);
    let mut unpinned_seen = 0usize;
    list.retain(|item| {
        if item.pinned {
            return true;
        }
        unpinned_seen += 1;
        unpinned_seen <= max_unpinned
    });
}

fn preview_line(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (idx, ch) in collapsed.chars().enumerate() {
        if idx >= max_chars {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
    out
}

fn read_json_file(path: &Path) -> Option<Value> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_json_file(path: &Path, val: &Value) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, val.to_string())?;
    let _ = fs::rename(&tmp, path).or_else(|_| fs::write(path, val.to_string()));
    let _ = fs::remove_file(&tmp);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_otps_urls_and_tracking() {
        let e1 = extract_entities("Your sign-in verification code is 482910. Valid for 5m.");
        assert_eq!(e1.otp.as_deref(), Some("482910"));

        let e2 = extract_entities(
            "Order shipped: https://example.com/track and UPS 1Z999AA10123456784.",
        );
        assert_eq!(e2.urls, vec!["https://example.com/track"]);
        assert_eq!(e2.tracking.as_deref(), Some("1Z999AA10123456784"));

        let e3 = extract_entities("Copyright 2026 release notes");
        assert_eq!(e3.otp, None);
    }

    #[test]
    fn extracts_phone_and_email() {
        let phone = extract_entities("+1 (415) 555-0199");
        assert_eq!(phone.phones, vec!["+14155550199"]);

        let email = extract_entities("Reach me at alex@example.org anytime");
        assert_eq!(email.emails, vec!["alex@example.org"]);
    }

    #[test]
    fn conversations_keep_their_owner_when_thread_numbers_overlap() {
        let dir = std::env::temp_dir().join(format!("fc-thread-test-{}", std::process::id()));
        let hub = StateHub::load(dir.clone());
        for device in ["first", "second"] {
            hub.update_messages(device, vec![json!({"threadId":"7"})]);
            hub.update_thread_messages(device, "7", vec![json!({"text":device})]);
        }
        let all = hub.messages_snapshot(None, None);
        let owners: std::collections::HashSet<_> = all["threads"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["deviceId"].as_str().unwrap())
            .collect();
        assert_eq!(owners, ["first", "second"].into_iter().collect());
        let selected = hub.messages_snapshot(Some("7"), Some("second"));
        assert_eq!(selected["threads"].as_array().unwrap().len(), 1);
        assert_eq!(selected["deviceId"], "second");
        assert_eq!(selected["messages"][0]["text"], "second");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn clip_history_respects_pins_and_otps() {
        let dir = std::env::temp_dir().join(format!("fc-state-test-{}", now_unix()));
        let hub = StateHub::load(dir.clone());
        let first = hub
            .record_clip("text", "hello world", "", "Pixel", false, None)
            .unwrap();
        assert!(hub.pin_clip(first.id, true));
        // Verification code stays out of persistent history.
        assert!(hub
            .record_clip("text", "Use OTP 739104 to login", "", "Pixel", false, None)
            .is_none());
        // Password manager sensitive flag is skipped when syncPasswords = false.
        assert!(hub
            .record_clip("text", "secret-pass", "", "PC", true, None)
            .is_none());

        hub.clear_clips(true);
        assert_eq!(hub.clip_history().len(), 1);
        hub.clear_clips(false);
        assert_eq!(hub.clip_history().len(), 0);
        let _ = fs::remove_dir_all(dir);
    }
}
