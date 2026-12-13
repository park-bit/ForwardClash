use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use tiny_http::Request;

use crate::platform;
use crate::state::{extract_entities, StateHub};
use crate::{fail, header_val, lock, ok_json, query, read_json, reply, App, Reply};

const MAX_PNG: u64 = 32 * 1024 * 1024;
const MAX_PIXELS: u64 = 40_000_000;
const CLIP_RETRIES: usize = 4;

fn with_clipboard<T>(
    app: &App,
    mut op: impl FnMut(&mut arboard::Clipboard) -> Result<T, arboard::Error>,
) -> Option<T> {
    for attempt in 0..CLIP_RETRIES {
        let res = {
            let mut guard = lock(&app.clipboard);
            if guard.is_none() {
                *guard = arboard::Clipboard::new().ok();
            }
            let cb = guard.as_mut()?;
            op(cb)
        };
        match res {
            Ok(val) => return Some(val),
            Err(arboard::Error::ClipboardOccupied) if attempt + 1 < CLIP_RETRIES => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => return None,
        }
    }
    None
}

enum ClipSlot {
    Text(String),
    Image {
        width: usize,
        height: usize,
        key: String,
    },
    Empty,
}

/// Cheap fingerprint so the page notices a new picture with the same size.
fn image_key(img: &arboard::ImageData) -> u64 {
    let mut hasher = DefaultHasher::new();
    img.bytes.len().hash(&mut hasher);
    let step = (img.bytes.len() / 128).max(1);
    for byte in img.bytes.iter().step_by(step) {
        byte.hash(&mut hasher);
    }
    hasher.finish()
}

fn cache_png_thumb(hub: &StateHub, key: &str, width: u32, height: u32, rgba: &[u8]) {
    let dir = hub.data_dir().join("clips");
    let path = dir.join(format!("{key}.png"));
    if path.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(bytes) = platform::encode_rgba_png(rgba, width, height, 640) {
        let _ = std::fs::write(path, bytes);
    }
}

pub fn get(app: &App) -> Reply {
    let meta = platform::read_clipboard_meta();
    let prefs = app.state.prefs();
    if (meta.sensitive && !prefs.sync_passwords)
        || prefs.app_exclusion_mode(meta.owner_exe.as_deref()) == Some("excluded")
    {
        return ok_json(json!({ "kind": "empty", "redacted": true }));
    }

    let Some(slot) = with_clipboard(app, |cb| {
        match cb.get_text() {
            Ok(text) if !text.is_empty() => return Ok(ClipSlot::Text(text)),
            Err(arboard::Error::ClipboardOccupied) => {
                return Err(arboard::Error::ClipboardOccupied)
            }
            _ => {}
        }
        match cb.get_image() {
            Ok(img) => Ok(ClipSlot::Image {
                width: img.width,
                height: img.height,
                key: image_key(&img).to_string(),
            }),
            Err(arboard::Error::ClipboardOccupied) => Err(arboard::Error::ClipboardOccupied),
            Err(_) => Ok(ClipSlot::Empty),
        }
    }) else {
        return fail(500, "clipboard unavailable");
    };

    match slot {
        ClipSlot::Text(text) => {
            let entities = extract_entities(&text);
            ok_json(json!({
                "kind": "text",
                "text": text,
                "entities": entities.to_json(),
            }))
        }
        ClipSlot::Image { width, height, key } => ok_json(json!({
            "kind": "image",
            "width": width,
            "height": height,
            "key": key
        })),
        ClipSlot::Empty => ok_json(json!({ "kind": "empty" })),
    }
}

pub fn get_image(app: &App) -> Reply {
    let meta = platform::read_clipboard_meta();
    let prefs = app.state.prefs();
    if (meta.sensitive && !prefs.sync_passwords)
        || prefs.app_exclusion_mode(meta.owner_exe.as_deref()) == Some("excluded")
    {
        return fail(403, "clipboard content protected");
    }
    let Some(img) = with_clipboard(app, |cb| cb.get_image()) else {
        return fail(404, "no image on clipboard");
    };
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.width as u32, img.height as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let written = enc
            .write_header()
            .and_then(|mut w| w.write_image_data(&img.bytes));
        if written.is_err() {
            return fail(500, "could not encode image");
        }
    }
    reply(200, "image/png", out)
}

pub fn get_thumb(app: &App, url: &str) -> Reply {
    let Some(key) = query(url, "key") else {
        return fail(400, "missing key");
    };
    if key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return fail(400, "bad key");
    }
    let path = app.data_dir.join("clips").join(format!("{key}.png"));
    match std::fs::read(path) {
        Ok(bytes) => reply(200, "image/png", bytes),
        Err(_) => fail(404, "thumbnail not found"),
    }
}

pub fn set_text(app: &App, req: &mut Request) -> Reply {
    let source = header_val(req, "X-Device-Name").unwrap_or_else(|| "Device".into());
    // A phone posts its own clipboard here. Anything without a device id came
    // from the PC UI, which promises to put the text on both clipboards.
    let from_phone = header_val(req, "X-Device-Id").is_some();
    let Some(text) = read_json(req).and_then(|v| v["text"].as_str().map(String::from)) else {
        return fail(400, "expected {\"text\": ...} under 2 MB");
    };
    match with_clipboard(app, |cb| cb.set_text(text.clone())) {
        Some(()) => {
            if !from_phone {
                let _ = app
                    .state
                    .enqueue_command("*", "clip.push", json!({ "text": text }));
            }
            app.state
                .record_clip("text", &text, "", &source, false, None);
            let entities = extract_entities(&text);
            ok_json(json!({ "ok": true, "entities": entities.to_json() }))
        }
        None => fail(500, "could not set clipboard"),
    }
}

/// Body is an 8-bit RGBA PNG (the phone page converts any picture with a canvas).
pub fn set_image(app: &App, req: &mut Request) -> Reply {
    let source = header_val(req, "X-Device-Name").unwrap_or_else(|| "Device".into());
    let mut data = Vec::new();
    if req
        .as_reader()
        .take(MAX_PNG)
        .read_to_end(&mut data)
        .is_err()
    {
        return fail(400, "read failed");
    }
    let mut decoder = png::Decoder::new(data.as_slice());
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let Ok(mut reader) = decoder.read_info() else {
        return fail(400, "not a PNG");
    };
    let (w, h) = (reader.info().width, reader.info().height);
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return fail(413, "image too large for clipboard - send it as a file");
    }
    let mut buf = vec![0; reader.output_buffer_size()];
    let Ok(frame) = reader.next_frame(&mut buf) else {
        return fail(400, "bad PNG");
    };
    if frame.color_type != png::ColorType::Rgba {
        return fail(400, "unsupported PNG colour type");
    }
    buf.truncate(frame.buffer_size());
    let img = arboard::ImageData {
        width: w as usize,
        height: h as usize,
        bytes: buf.clone().into(),
    };
    let key = image_key(&img).to_string();
    match with_clipboard(app, |cb| cb.set_image(img.clone())) {
        Some(()) => {
            cache_png_thumb(&app.state, &key, w, h, &buf);
            app.state
                .record_clip("image", "", &key, &source, false, None);
            ok_json(json!({ "ok": true, "key": key }))
        }
        None => fail(500, "could not set clipboard"),
    }
}

pub fn history(app: &App) -> Reply {
    let prefs = app.state.prefs();
    ok_json(json!({
        "incognito": prefs.incognito_clipboard,
        "enabled": prefs.clipboard_history_enabled,
        "items": app.state.clip_history(),
    }))
}

pub fn pin(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let Some(id) = body["id"].as_u64() else {
        return fail(400, "missing id");
    };
    let pinned = body["pinned"].as_bool().unwrap_or(true);
    ok_json(json!({ "ok": app.state.pin_clip(id, pinned) }))
}

pub fn delete_history(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    if body["clear"].as_bool().unwrap_or(false) {
        let keep_pinned = body["keepPinned"].as_bool().unwrap_or(true);
        app.state.clear_clips(keep_pinned);
        return ok_json(json!({ "ok": true }));
    }
    let Some(id) = body["id"].as_u64() else {
        return fail(400, "missing id");
    };
    ok_json(json!({ "ok": app.state.delete_clip(id) }))
}

pub fn restore_history(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let Some(id) = body["id"].as_u64() else {
        return fail(400, "missing id");
    };
    let items = app.state.clip_history();
    let Some(item) = items.into_iter().find(|i| i["id"].as_u64() == Some(id)) else {
        return fail(404, "clip not found");
    };
    let kind = item["kind"].as_str().unwrap_or("text");
    if kind == "text" {
        let text = item["text"].as_str().unwrap_or("").to_string();
        if with_clipboard(app, |cb| cb.set_text(text.clone())).is_some() {
            return ok_json(json!({ "ok": true }));
        }
        return fail(500, "could not set clipboard");
    }
    let key = item["imageKey"].as_str().unwrap_or("");
    let thumb = app.data_dir.join("clips").join(format!("{key}.png"));
    if let Ok(bytes) = std::fs::read(thumb) {
        let mut dec = png::Decoder::new(bytes.as_slice());
        dec.set_transformations(
            png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
        );
        if let Ok(mut reader) = dec.read_info() {
            let (w, h) = (reader.info().width, reader.info().height);
            let mut buf = vec![0; reader.output_buffer_size()];
            if let Ok(frame) = reader.next_frame(&mut buf) {
                buf.truncate(frame.buffer_size());
                let img = arboard::ImageData {
                    width: w as usize,
                    height: h as usize,
                    bytes: buf.into(),
                };
                if with_clipboard(app, |cb| cb.set_image(img.clone())).is_some() {
                    return ok_json(json!({ "ok": true }));
                }
            }
        }
    }
    fail(404, "image expired from cache")
}

pub fn copied_files() -> Reply {
    let paths = platform::read_file_drops();
    let list: Vec<_> = paths
        .into_iter()
        .filter_map(|p| {
            let meta = std::fs::metadata(&p).ok()?;
            Some(json!({
                "path": p.to_string_lossy(),
                "name": p.file_name()?.to_string_lossy(),
                "size": meta.len(),
                "isDir": meta.is_dir(),
            }))
        })
        .collect();
    ok_json(json!({ "files": list }))
}

pub fn stage_copied_files(app: &App) -> Reply {
    let paths: Vec<PathBuf> = platform::read_file_drops();
    let count = crate::files::stage_paths_to_outbox(app, &paths);
    ok_json(json!({ "staged": count }))
}

pub fn spawn_watcher(app: Arc<App>) {
    std::thread::spawn(move || {
        let mut last_text = String::new();
        let mut last_img_key = String::new();
        let mut auto_otp: Option<(String, Instant)> = None;

        loop {
            std::thread::sleep(Duration::from_millis(1200));

            // 1. Auto-copy arriving OTP if enabled.
            if let Some(code) = app.state.take_new_auto_otp() {
                if with_clipboard(&app, |cb| cb.set_text(code.clone())).is_some() {
                    last_text = code.clone();
                    auto_otp = Some((code, Instant::now()));
                }
            }

            // 2. Clear auto-copied OTP after 45 seconds if still unchanged.
            if let Some((ref otp, at)) = auto_otp {
                if app.state.prefs().clear_copied_otp && at.elapsed() >= Duration::from_secs(45) {
                    let current = with_clipboard(&app, |cb| cb.get_text()).unwrap_or_default();
                    if current == *otp {
                        let _ = with_clipboard(&app, |cb| cb.set_text(String::new()));
                        last_text.clear();
                    }
                    auto_otp = None;
                }
            }

            // 3. Record PC clipboard changes locally (respecting sensitive & excluded rules).
            let meta = platform::read_clipboard_meta();
            let prefs = app.state.prefs();
            if meta.sensitive && !prefs.sync_passwords {
                continue;
            }
            if prefs
                .app_exclusion_mode(meta.owner_exe.as_deref())
                .is_some()
            {
                continue;
            }

            if let Some(slot) = with_clipboard(&app, |cb| {
                if let Ok(t) = cb.get_text() {
                    if !t.is_empty() {
                        return Ok(ClipSlot::Text(t));
                    }
                }
                if let Ok(img) = cb.get_image() {
                    let key = image_key(&img).to_string();
                    cache_png_thumb(
                        &app.state,
                        &key,
                        img.width as u32,
                        img.height as u32,
                        &img.bytes,
                    );
                    return Ok(ClipSlot::Image {
                        width: img.width,
                        height: img.height,
                        key,
                    });
                }
                Ok(ClipSlot::Empty)
            }) {
                match slot {
                    ClipSlot::Text(t) if t != last_text => {
                        let skip_otp = auto_otp.as_ref().is_some_and(|(o, _)| o == &t);
                        last_text = t.clone();
                        last_img_key.clear();
                        if !skip_otp {
                            app.state.record_clip(
                                "text",
                                &t,
                                "",
                                "PC",
                                meta.sensitive,
                                meta.owner_exe.as_deref(),
                            );
                        }
                    }
                    ClipSlot::Image { key, .. } if key != last_img_key => {
                        last_img_key = key.clone();
                        last_text.clear();
                        app.state.record_clip(
                            "image",
                            "",
                            &key,
                            "PC",
                            meta.sensitive,
                            meta.owner_exe.as_deref(),
                        );
                    }
                    _ => {}
                }
            }
        }
    });
}
