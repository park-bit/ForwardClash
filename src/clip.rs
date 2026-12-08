use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Read;

use serde_json::json;
use tiny_http::Request;

use crate::{fail, lock, ok_json, read_json, reply, App, Reply};

const MAX_PNG: u64 = 32 * 1024 * 1024;
const MAX_PIXELS: u64 = 40_000_000;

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
    let mut guard = lock(&app.clipboard);
    let Some(cb) = guard.as_mut() else {
        return fail(500, "clipboard unavailable");
    };
    if let Ok(text) = cb.get_text() {
        if !text.is_empty() {
            return ok_json(json!({ "kind": "text", "text": text }));
        }
    }
    match cb.get_image() {
        Ok(img) => ok_json(json!({
            "kind": "image",
            "width": img.width,
            "height": img.height,
            "key": image_key(&img).to_string()
        })),
        Err(_) => ok_json(json!({ "kind": "empty" })),
    }
}

pub fn get_image(app: &App) -> Reply {
    let img = {
        let mut guard = lock(&app.clipboard);
        match guard.as_mut().map(|c| c.get_image()) {
            Some(Ok(i)) => i,
            _ => return fail(404, "no image on clipboard"),
        }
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
    match lock(&app.clipboard).as_mut().map(|c| c.set_text(text)) {
        Some(Ok(())) => ok_json(json!({ "ok": true })),
        _ => fail(500, "could not set clipboard"),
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
    match lock(&app.clipboard).as_mut().map(|c| c.set_image(img)) {
        Some(Ok(())) => ok_json(json!({ "ok": true, "key": key })),
        _ => fail(500, "could not set clipboard"),
    }
}
