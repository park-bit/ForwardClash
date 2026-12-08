use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::time::Duration;

use serde_json::json;
use tiny_http::Request;

use crate::{fail, lock, ok_json, read_json, reply, App, Reply};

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
            match guard.as_mut() {
                Some(cb) => op(cb),
                None => return None,
            }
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

pub fn get(app: &App) -> Reply {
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
        ClipSlot::Text(text) => ok_json(json!({ "kind": "text", "text": text })),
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

pub fn set_text(app: &App, req: &mut Request) -> Reply {
    let Some(text) = read_json(req).and_then(|v| v["text"].as_str().map(String::from)) else {
        return fail(400, "expected {\"text\": ...} under 2 MB");
    };
    match with_clipboard(app, |cb| cb.set_text(text.clone())) {
        Some(()) => ok_json(json!({ "ok": true })),
        None => fail(500, "could not set clipboard"),
    }
}

/// Body is an 8-bit RGBA PNG (the phone page converts any picture with a canvas).
pub fn set_image(app: &App, req: &mut Request) -> Reply {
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
        bytes: buf.into(),
    };
    let key = image_key(&img).to_string();
    match with_clipboard(app, |cb| cb.set_image(img.clone())) {
        Some(()) => ok_json(json!({ "ok": true, "key": key })),
        None => fail(500, "could not set clipboard"),
    }
}
