//! HTTP handlers for all extended phone-PC continuity endpoints.

use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{json, Value};
use tiny_http::Request;

use crate::state::{DeckTile, RpcResult, TriggerRule};
use crate::{
    doctor, fail, header_val, localsend, mirror, ok_json, platform, query, read_json, reply, App,
    Reply,
};

fn desktop_notify(title: &str, body: &str) {
    #[cfg(windows)]
    crate::tray::show_toast(title, body);
    #[cfg(not(windows))]
    let _ = (title, body);
}

fn req_device_id(app: &App, req: &Request, body: Option<&Value>) -> String {
    if let Some(id) = header_val(req, "X-Device-Id") {
        if !id.trim().is_empty() {
            return id;
        }
    }
    if let Some(id) = query(req.url(), "deviceId") {
        if !id.trim().is_empty() {
            return id;
        }
    }
    if let Some(id) = body.and_then(|v| v["deviceId"].as_str()) {
        if !id.trim().is_empty() {
            return id.to_string();
        }
    }
    crate::devices::snapshot(app)
        .into_iter()
        .find(|d| d.paired)
        .and_then(|d| d.device_id.or(Some(d.id)))
        .unwrap_or_else(|| "*".into())
}

fn req_device_name(req: &Request, body: Option<&Value>) -> String {
    header_val(req, "X-Device-Name")
        .or_else(|| body.and_then(|v| v["deviceName"].as_str().map(String::from)))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Phone".into())
}

pub fn overview(app: &App) -> Reply {
    ok_json(json!({
        "island": app.state.island_summary(),
        "telemetry": app.state.telemetry_map(),
        "notifications": app.state.notifications_snapshot(),
        "calls": app.state.calls_snapshot(),
        "phoneMedia": app.state.phone_media_snapshot(),
        "queue": app.state.list_offline_queue(),
        "tasks": app.state.list_tasks(),
        "voiceNotes": app.state.list_voice_notes(),
        "cameraCaptures": app.state.list_camera_captures(),
        "prefs": app.state.prefs().to_json(),
        "permissions": app.state.all_permissions(),
        "deck": app.state.deck_tiles(),
        "rules": app.state.rules(),
        "localSend": app.localsend.list(),
    }))
}

pub fn get_prefs(app: &App) -> Reply {
    ok_json(app.state.prefs().to_json())
}

pub fn set_prefs(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let updated = app.state.update_prefs(&body);
    ok_json(updated.to_json())
}

pub fn get_permissions(app: &App) -> Reply {
    ok_json(app.state.all_permissions())
}

pub fn set_permissions(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let device_id = body["deviceId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("*");
    let updated = app.state.update_permissions(device_id, &body);
    ok_json(updated.to_json())
}

pub fn handoff(app: &App, req: &mut Request) -> Reply {
    let source = req_device_name(req, None);
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let Some(url) = body["url"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return fail(400, "missing url");
    };
    let direction = body["target"].as_str().unwrap_or("phone");
    if direction == "pc" {
        match platform::open_url(url) {
            Ok(()) => {
                app.state
                    .add_timeline("link", &source, url, "Opened on PC", url);
                desktop_notify("Link opened on PC", url);
                ok_json(json!({ "ok": true }))
            }
            Err(e) => fail(400, &e),
        }
    } else {
        let dev = body["deviceId"].as_str().unwrap_or("*");
        let has_paired = crate::devices::snapshot(app).iter().any(|d| d.paired);
        if has_paired {
            app.state
                .enqueue_command(dev, "link.open", json!({ "url": url }));
        } else {
            app.state
                .enqueue_offline(dev, "link", url, json!({ "url": url }));
        }
        app.state
            .add_timeline("link", "PC", url, "Sent link to phone", url);
        ok_json(json!({ "ok": true, "queued": !has_paired }))
    }
}

pub fn post_telemetry(app: &App, req: &mut Request) -> Reply {
    let dev_id = req_device_id(app, req, None);
    let dev_name = req_device_name(req, None);
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    if let Some((title, msg)) = app.state.update_telemetry(&dev_id, &dev_name, &body) {
        desktop_notify(&title, &msg);
    }
    ok_json(json!({ "ok": true }))
}

pub fn post_notifications(app: &App, req: &mut Request) -> Reply {
    let dev_id = req_device_id(app, req, None);
    let dev_name = req_device_name(req, None);
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    if !app.state.permissions_for(&dev_id).notifications {
        return ok_json(json!({ "ok": true, "ignored": true }));
    }
    let items = body["notifications"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if let Some((title, msg)) = app.state.update_notifications(&dev_id, &dev_name, &items) {
        desktop_notify(&title, &msg);
    }
    ok_json(json!({ "ok": true }))
}

pub fn notification_action(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let dev = body["deviceId"].as_str().unwrap_or("*");
    let op = body["op"].as_str().unwrap_or("dismiss");
    let key = body["key"].as_str().unwrap_or("");
    let cmd_op = match op {
        "reply" => "notify.reply",
        "action" => "notify.action",
        "clear_all" => "notify.clear_all",
        _ => "notify.dismiss",
    };
    let id = app.state.enqueue_command(
        dev,
        cmd_op,
        json!({
            "key": key,
            "text": body["text"].as_str().unwrap_or(""),
            "actionIndex": body["actionIndex"].as_i64().unwrap_or(0),
            "actionTitle": body["actionTitle"].as_str().unwrap_or(""),
        }),
    );
    ok_json(json!({ "ok": true, "id": id }))
}

pub fn post_messages(app: &App, req: &mut Request) -> Reply {
    let dev_id = req_device_id(app, req, None);
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    if !app.state.permissions_for(&dev_id).messages {
        return ok_json(json!({ "ok": true, "ignored": true }));
    }
    if let Some(threads) = body["threads"].as_array() {
        app.state.update_messages(&dev_id, threads.clone());
    }
    if let (Some(tid), Some(msgs)) = (body["threadId"].as_str(), body["messages"].as_array()) {
        app.state.update_thread_messages(&dev_id, tid, msgs.clone());
    }
    ok_json(json!({ "ok": true }))
}

pub fn get_messages_thread(app: &App, url: &str) -> Reply {
    let thread_id = query(url, "id").unwrap_or_default();
    let device_id = query(url, "deviceId").unwrap_or_default();
    let snap = app.state.messages_snapshot(
        (!thread_id.is_empty()).then_some(thread_id.as_str()),
        (!device_id.is_empty()).then_some(device_id.as_str()),
    );
    if !thread_id.is_empty() && snap["messages"].as_array().is_none_or(Vec::is_empty) {
        let target_dev = if device_id.is_empty() {
            "*"
        } else {
            &device_id
        };
        if let RpcResult::Json(v) = app.state.call_phone_rpc(
            target_dev,
            "sms.thread",
            json!({ "threadId": thread_id }),
            Duration::from_secs(5),
        ) {
            if let Some(arr) = v["messages"].as_array() {
                app.state
                    .update_thread_messages(target_dev, &thread_id, arr.clone());
            }
            return ok_json(json!({
                "messages": v["messages"], "threadId": thread_id, "deviceId": device_id,
            }));
        }
    }
    ok_json(snap)
}

pub fn send_message_action(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let dev = body["deviceId"].as_str().unwrap_or("*");
    let op = body["op"].as_str().unwrap_or("send");
    let cmd_op = match op {
        "reply_chat" => "chat.reply",
        "mark_read" => "sms.mark_read",
        "sync" => "sms.sync",
        _ => "sms.send",
    };
    let id = app.state.enqueue_command(dev, cmd_op, body.clone());
    if op == "send" || op == "reply_chat" {
        let to = body["address"]
            .as_str()
            .or_else(|| body["name"].as_str())
            .unwrap_or("Contact");
        let text = body["text"].as_str().unwrap_or("");
        app.state
            .add_timeline("sms", "PC", &format!("To {to}"), text, "");
    }
    ok_json(json!({ "ok": true, "id": id }))
}

pub fn post_calls(app: &App, req: &mut Request) -> Reply {
    let dev_id = req_device_id(app, req, None);
    let dev_name = req_device_name(req, None);
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let perms = app.state.permissions_for(&dev_id);
    if !perms.calls && !perms.contacts {
        return ok_json(json!({ "ok": true, "ignored": true }));
    }
    let active = body.get("active").filter(|v| !v.is_null()).cloned();
    let logs = body["logs"].as_array().cloned();
    let contacts = body["contacts"].as_array().cloned();

    if let Some(ref call) = active {
        if call["state"].as_str() == Some("ringing") {
            let caller = call["name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .or_else(|| call["number"].as_str())
                .unwrap_or("Incoming call");
            desktop_notify("Incoming call", caller);
        }
    }

    if let Some(media_act) = app
        .state
        .update_calls(&dev_id, &dev_name, active, logs, contacts)
    {
        if media_act == "pause" || media_act == "resume" {
            platform::media_action("play_pause");
        }
    }
    ok_json(json!({ "ok": true }))
}

pub fn call_action(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let dev = body["deviceId"].as_str().unwrap_or("*").to_string();
    let op = body["op"].as_str().unwrap_or("dial");
    let cmd_op = match op {
        "answer" => "call.answer",
        "decline" => "call.decline",
        "hangup" => "call.hangup",
        "ring" => "call.ring",
        "stop_ring" => "call.stop_ring",
        "sync" => "call.sync",
        "speaker" => "call.speaker",
        "mute" => "call.mute",
        "dtmf" => "call.dtmf",
        _ => "call.dial",
    };
    if cmd_op == "call.dial" {
        if let Some(num) = body["number"].as_str() {
            app.state
                .add_timeline("call", "PC", &format!("Dialed {num}"), "", num);
        }
    }
    let id = app.state.enqueue_command(&dev, cmd_op, body);
    ok_json(json!({ "ok": true, "id": id }))
}

pub fn ring_phone(app: &App, req: &mut Request) -> Reply {
    let body = read_json(req).unwrap_or_else(|| json!({}));
    let dev = body["deviceId"].as_str().unwrap_or("*");
    let stop = body["stop"].as_bool().unwrap_or(false);
    let op = if stop { "call.stop_ring" } else { "call.ring" };
    let id = app
        .state
        .enqueue_command(dev, op, json!({ "durationMs": 12000 }));
    ok_json(json!({ "ok": true, "id": id }))
}

pub fn phone_toggle(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let dev = body["deviceId"].as_str().unwrap_or("*").to_string();
    let id = app.state.enqueue_command(&dev, "toggle.set", body);
    ok_json(json!({ "ok": true, "id": id }))
}

pub fn phone_type(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let dev = body["deviceId"].as_str().unwrap_or("*").to_string();
    let text = body["text"].as_str().unwrap_or("").to_string();
    let enter = body["enter"].as_bool().unwrap_or(false);
    let bridge_on = app
        .state
        .telemetry_map()
        .values()
        .any(|v| v["powerTier"].as_str() == Some("assist"));
    if bridge_on {
        let id = app.state.enqueue_command(&dev, "type.text", body);
        return ok_json(json!({ "ok": true, "id": id, "via": "accessibility" }));
    }
    // The accessibility bridge is off (UPI apps need it off), so type through
    // adb instead. This needs the phone attached to this PC over adb.
    match crate::mirror::adb_input_text(&text, enter) {
        Ok(()) => ok_json(json!({ "ok": true, "via": "adb" })),
        Err(e) => fail(409, &format!("Accessibility bridge is off and adb typing failed: {e}. Turn on 'Keep accessibility bridge alive' in the phone app if you need this.")),
    }
}

pub fn post_phone_media(app: &App, req: &mut Request) -> Reply {
    let dev_id = req_device_id(app, req, None);
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    app.state.update_phone_media(&dev_id, body);
    ok_json(json!({ "ok": true }))
}

pub fn media_cmd(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let target = body["target"].as_str().unwrap_or("pc");
    let action = body["action"].as_str().unwrap_or("play_pause");
    if target == "phone" {
        let dev = body["deviceId"].as_str().unwrap_or("*");
        app.state
            .enqueue_command(dev, "media.cmd", json!({ "action": action }));
    } else {
        platform::media_action(action);
    }
    ok_json(json!({ "ok": true }))
}

pub fn phone_apps(app: &App, url: &str) -> Reply {
    let dev = query(url, "deviceId").unwrap_or_default();
    let cached = app
        .state
        .phone_apps_list((!dev.is_empty()).then_some(dev.as_str()));
    if !cached.is_empty() && query(url, "refresh").as_deref() != Some("1") {
        return ok_json(json!({ "apps": cached }));
    }
    let adb_pkgs = mirror::list_packages(app.last_phone_ip().as_deref()).unwrap_or_default();
    let mapped: Vec<Value> = adb_pkgs
        .into_iter()
        .map(|pkg| {
            let short = pkg.rsplit('.').next().unwrap_or(&pkg).to_string();
            json!({ "package": pkg, "label": short })
        })
        .collect();
    if !mapped.is_empty() {
        app.state
            .update_phone_apps(if dev.is_empty() { "adb" } else { &dev }, mapped.clone());
    }
    ok_json(json!({ "apps": mapped }))
}

pub fn post_phone_apps(app: &App, req: &mut Request) -> Reply {
    let dev_id = req_device_id(app, req, None);
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    if let Some(apps) = body["apps"].as_array() {
        app.state.update_phone_apps(&dev_id, apps.clone());
    }
    ok_json(json!({ "ok": true }))
}

pub fn phone_poll(app: &App, req: &Request, url: &str) -> Reply {
    let dev_id = req_device_id(app, req, None);
    let wait_ms = query(url, "wait")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    app.state.flush_queue_for(&dev_id);
    let cmds = app.state.take_commands_for(&dev_id, wait_ms);
    ok_json(json!({ "commands": cmds }))
}

pub fn phone_rpc_reply(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let Some(rpc_id) = body["rpcId"].as_str() else {
        return fail(400, "missing rpcId");
    };
    let ok = if let Some(err) = body["error"].as_str() {
        app.state
            .complete_phone_rpc(rpc_id, RpcResult::Error(err.into()))
    } else {
        app.state
            .complete_phone_rpc(rpc_id, RpcResult::Json(body["result"].clone()))
    };
    ok_json(json!({ "ok": ok }))
}

pub fn phone_rpc_blob(app: &App, req: &mut Request, url: &str) -> Reply {
    let Some(rpc_id) = query(url, "id") else {
        return fail(400, "missing id");
    };
    let content_type =
        header_val(req, "Content-Type").unwrap_or_else(|| "application/octet-stream".into());
    let mut bytes = Vec::new();
    if req
        .as_reader()
        .take(64 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return fail(400, "read failed");
    }
    let ok = app.state.complete_phone_rpc(
        &rpc_id,
        RpcResult::Blob {
            content_type,
            bytes,
        },
    );
    ok_json(json!({ "ok": ok }))
}

fn rpc_json_or_err(app: &App, dev: &str, op: &str, params: Value) -> Reply {
    match app
        .state
        .call_phone_rpc(dev, op, params, Duration::from_secs(9))
    {
        RpcResult::Json(v) => ok_json(v),
        RpcResult::Blob {
            content_type,
            bytes,
        } => reply(200, &content_type, bytes),
        RpcResult::Error(e) => fail(502, &e),
    }
}

pub fn phone_photos(app: &App, url: &str) -> Reply {
    let dev = query(url, "deviceId").unwrap_or_else(|| "*".into());
    let album = query(url, "album").unwrap_or_else(|| "all".into());
    let limit = query(url, "limit")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(60);
    rpc_json_or_err(
        app,
        &dev,
        "photos.list",
        json!({ "album": album, "limit": limit }),
    )
}

pub fn phone_photo_thumb(app: &App, url: &str) -> Reply {
    let Some(id) = query(url, "id") else {
        return fail(400, "missing id");
    };
    let dev = query(url, "deviceId").unwrap_or_else(|| "*".into());
    rpc_json_or_err(app, &dev, "photos.thumb", json!({ "id": id }))
}

pub fn phone_photo_full(app: &App, url: &str) -> Reply {
    let Some(id) = query(url, "id") else {
        return fail(400, "missing id");
    };
    let dev = query(url, "deviceId").unwrap_or_else(|| "*".into());
    rpc_json_or_err(app, &dev, "photos.full", json!({ "id": id }))
}

pub fn phone_photo_action(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let dev = body["deviceId"].as_str().unwrap_or("*");
    let op = body["op"].as_str().unwrap_or("trash");
    let id = body["id"].as_str().unwrap_or("");
    rpc_json_or_err(app, dev, "photos.action", json!({ "op": op, "id": id }))
}

pub fn phone_storage_list(app: &App, url: &str) -> Reply {
    let dev = query(url, "deviceId").unwrap_or_else(|| "*".into());
    let path = query(url, "path").unwrap_or_default();
    rpc_json_or_err(app, &dev, "storage.list", json!({ "path": path }))
}

pub fn phone_storage_download(app: &App, url: &str) -> Reply {
    let Some(path) = query(url, "path") else {
        return fail(400, "missing path");
    };
    let dev = query(url, "deviceId").unwrap_or_else(|| "*".into());
    rpc_json_or_err(app, &dev, "storage.read", json!({ "path": path }))
}

pub fn phone_storage_action(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let dev = body["deviceId"].as_str().unwrap_or("*").to_string();
    rpc_json_or_err(app, &dev, "storage.action", body)
}

pub fn remote_input(app: &App, req: &mut Request) -> Reply {
    let dev_id = req_device_id(app, req, None);
    if !app.state.permissions_for(&dev_id).remote_input {
        return fail(
            403,
            "Remote control is disabled for this device. Allow 'Remote mouse, keyboard & Deck' in Settings.",
        );
    }
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    match body["kind"].as_str().unwrap_or("") {
        "move" => {
            let dx = body["dx"].as_i64().unwrap_or(0) as i32;
            let dy = body["dy"].as_i64().unwrap_or(0) as i32;
            platform::move_mouse_rel(dx, dy);
        }
        "abs" => {
            let x = body["x"].as_f64().unwrap_or(0.5) as f32;
            let y = body["y"].as_f64().unwrap_or(0.5) as f32;
            platform::move_mouse_abs_norm(x, y);
        }
        "click" => {
            let button = body["button"].as_str().unwrap_or("left");
            let action = body["action"].as_str().unwrap_or("click");
            platform::mouse_button(button, action);
        }
        "scroll" => {
            let dx = body["dx"].as_i64().unwrap_or(0) as i32;
            let dy = body["dy"].as_i64().unwrap_or(0) as i32;
            platform::scroll_wheel(dx, dy);
        }
        "key" => {
            let key = body["key"].as_str().unwrap_or("");
            let mods: Vec<String> = body["mods"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            platform::send_key_combo(key, &mods);
        }
        "text" => {
            if let Some(txt) = body["text"].as_str() {
                platform::type_unicode_text(txt);
            }
        }
        _ => return fail(400, "unknown remote input kind"),
    }
    ok_json(json!({ "ok": true }))
}

pub fn pc_screen(app: &App, req: &Request, url: &str) -> Reply {
    let dev_id = req_device_id(app, req, None);
    let is_local = req.remote_addr().is_some_and(|a| a.ip().is_loopback());
    if !is_local && !app.state.permissions_for(&dev_id).remote_input {
        return fail(
            403,
            "Allow 'Remote mouse, keyboard & Deck' for this phone in Settings to view/control the PC screen.",
        );
    }
    let width = query(url, "w")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(960)
        .clamp(320, 1920);
    match platform::capture_screen_png(width) {
        Ok(png) => reply(200, "image/png", png),
        Err(e) => fail(500, &e),
    }
}

pub fn get_deck(app: &App) -> Reply {
    ok_json(json!({ "tiles": app.state.deck_tiles() }))
}

pub fn set_deck(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let tiles: Vec<DeckTile> = body["tiles"]
        .as_array()
        .map(|arr| arr.iter().filter_map(DeckTile::from_json).collect())
        .unwrap_or_default();
    app.state.set_deck_tiles(tiles);
    ok_json(json!({ "ok": true, "tiles": app.state.deck_tiles() }))
}

pub fn press_deck(app: &App, req: &mut Request) -> Reply {
    let dev_id = req_device_id(app, req, None);
    let is_local = req.remote_addr().is_some_and(|a| a.ip().is_loopback());
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let Some(id) = body["id"].as_str() else {
        return fail(400, "missing id");
    };
    let tiles = app.state.deck_tiles();
    let Some(tile) = tiles.into_iter().find(|t| t["id"].as_str() == Some(id)) else {
        return fail(404, "tile not found");
    };
    let action = tile["action"].as_str().unwrap_or("");
    let arg = tile["arg"].as_str().unwrap_or("");

    if !is_local && !app.state.permissions_for(&dev_id).remote_input {
        return fail(403, "Remote control disabled for this phone");
    }

    match action {
        "media" => platform::media_action(arg),
        "power" => {
            if arg == "lock" {
                let _ = platform::lock_pc();
            } else if arg == "sleep" {
                let _ = platform::sleep_pc();
            }
        }
        "key" => {
            let parts: Vec<String> = arg.split('+').map(str::trim).map(String::from).collect();
            if let Some((key, mods)) = parts.split_last() {
                platform::send_key_combo(key, mods);
            }
        }
        "url" => {
            if let Err(e) = platform::open_url(arg) {
                return fail(400, &e);
            }
        }
        "command" => {
            if !is_local && !app.state.permissions_for(&dev_id).commands {
                return fail(
                    403,
                    "Custom shell commands are disabled for this phone in Settings.",
                );
            }
            if let Err(e) = platform::run_user_command(arg) {
                return fail(500, &e);
            }
        }
        _ => return fail(400, "unsupported tile action"),
    }
    ok_json(json!({ "ok": true }))
}

pub fn get_rules(app: &App) -> Reply {
    ok_json(json!({ "rules": app.state.rules() }))
}

pub fn set_rules(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let rules: Vec<TriggerRule> = body["rules"]
        .as_array()
        .map(|arr| arr.iter().filter_map(TriggerRule::from_json).collect())
        .unwrap_or_default();
    app.state.set_rules(rules);
    ok_json(json!({ "ok": true, "rules": app.state.rules() }))
}

pub fn list_timeline(app: &App, url: &str) -> Reply {
    let kind = query(url, "kind");
    let q = query(url, "q");
    let limit = query(url, "limit")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(200);
    ok_json(json!({
        "items": app.state.list_timeline(kind.as_deref(), q.as_deref(), limit)
    }))
}

pub fn clear_timeline(app: &App) -> Reply {
    app.state.clear_timeline();
    ok_json(json!({ "ok": true }))
}

pub fn get_queue(app: &App) -> Reply {
    ok_json(json!({ "items": app.state.list_offline_queue() }))
}

pub fn add_queue(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let dev = body["deviceId"].as_str().unwrap_or("*");
    let kind = body["kind"].as_str().unwrap_or("clip");
    let title = body["title"].as_str().unwrap_or("Queued item");
    let id = app
        .state
        .enqueue_offline(dev, kind, title, body["payload"].clone());
    ok_json(json!({ "ok": true, "id": id }))
}

pub fn cancel_queue(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let Some(id) = body["id"].as_u64() else {
        return fail(400, "missing id");
    };
    ok_json(json!({ "ok": app.state.cancel_offline_item(id) }))
}

pub fn get_doctor(app: &App) -> Reply {
    ok_json(doctor::diagnose(app))
}

pub fn doctor_fix(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let Some(fix) = body["fix"].as_str() else {
        return fail(400, "missing fix");
    };
    match doctor::apply_fix(app, fix) {
        Ok(msg) => ok_json(json!({ "ok": true, "message": msg })),
        Err(msg) => fail(400, &msg),
    }
}

pub fn list_tasks(app: &App) -> Reply {
    ok_json(json!({ "tasks": app.state.list_tasks() }))
}

pub fn task_notify(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let id = body["id"].as_str().unwrap_or("task");
    let label = body["label"].as_str().unwrap_or("Task");
    let status = body["status"].as_str().unwrap_or("done");
    let code = body["exitCode"].as_i64().map(|n| n as i32);
    app.state.upsert_task(id, label, status, code);
    if status != "running" {
        let title = if status == "done" {
            format!("Finished: {label}")
        } else {
            format!("Failed: {label}")
        };
        app.state.add_timeline("task", "PC", &title, status, "");
        desktop_notify(&title, "Connected devices notified");
        app.state.enqueue_command(
            "*",
            "notify.show",
            json!({ "title": title, "text": format!("Task ended with exit {}", code.unwrap_or(0)) }),
        );
    }
    ok_json(json!({ "ok": true }))
}

pub fn pc_power(app: &App, req: &mut Request) -> Reply {
    let dev_id = req_device_id(app, req, None);
    let is_local = req.remote_addr().is_some_and(|a| a.ip().is_loopback());
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    if !is_local && !app.state.permissions_for(&dev_id).remote_input {
        return fail(403, "Remote control disabled for this phone");
    }
    match body["action"].as_str().unwrap_or("") {
        "lock" => match platform::lock_pc() {
            Ok(()) => ok_json(json!({ "ok": true })),
            Err(e) => fail(500, &e),
        },
        "sleep" => match platform::sleep_pc() {
            Ok(()) => ok_json(json!({ "ok": true })),
            Err(e) => fail(500, &e),
        },
        "wol" => {
            let Some(mac) = body["mac"].as_str() else {
                return fail(400, "missing mac address");
            };
            match platform::send_wol(mac) {
                Ok(()) => ok_json(json!({ "ok": true })),
                Err(e) => fail(400, &e),
            }
        }
        _ => fail(400, "unknown power action"),
    }
}

pub fn camera_request(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let dev = body["deviceId"].as_str().unwrap_or("*").to_string();
    let op = match body["mode"].as_str().unwrap_or("photo") {
        "scan" => "camera.scan",
        "voice" => "voice.record",
        "webcam_start" => "webcam.start",
        "webcam_stop" => "webcam.stop",
        _ => "camera.photo",
    };
    let id = app.state.enqueue_command(&dev, op, body);
    ok_json(json!({ "ok": true, "id": id }))
}

pub fn post_webcam_frame(app: &App, req: &mut Request) -> Reply {
    let ct = header_val(req, "Content-Type").unwrap_or_else(|| "image/jpeg".into());
    let mut buf = Vec::new();
    if req
        .as_reader()
        .take(4 * 1024 * 1024)
        .read_to_end(&mut buf)
        .is_err()
        || buf.is_empty()
    {
        return fail(400, "empty frame");
    }
    app.state.set_webcam_frame(&ct, buf);
    ok_json(json!({ "ok": true }))
}

pub fn get_webcam_frame(app: &App) -> Reply {
    match app.state.get_webcam_frame() {
        Some((ct, bytes, _ts)) => reply(200, &ct, bytes),
        None => fail(404, "no active webcam frame"),
    }
}

pub fn pair_info(app: &App) -> Reply {
    let ip = app
        .last_phone_ip()
        .as_deref()
        .and_then(crate::lan_ip_for)
        .or_else(crate::lan_ip)
        .unwrap_or_else(|| app.lan_ip.clone());
    let url = format!("http://{ip}:{}/#{}", app.port, app.token);
    ok_json(json!({
        "url": url,
        "qrSvg": crate::qr_svg(&url),
        "inbox": app.inbox.to_string_lossy(),
        "outbox": app.outbox.to_string_lossy(),
    }))
}

pub fn open_files_folder(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let dir = match body["box"].as_str().unwrap_or("") {
        "inbox" => &app.inbox,
        "outbox" => &app.outbox,
        _ => return fail(400, "unknown folder"),
    };
    let _ = std::fs::create_dir_all(dir);
    match platform::open_target(&dir.to_string_lossy()) {
        Ok(()) => ok_json(json!({ "ok": true, "path": dir.to_string_lossy() })),
        Err(e) => fail(500, &e),
    }
}

pub fn get_startup(_app: &App) -> Reply {
    #[cfg(windows)]
    let (supported, enabled) = (true, crate::tray::is_startup_enabled());
    #[cfg(not(windows))]
    let (supported, enabled) = (false, false);
    ok_json(json!({ "supported": supported, "enabled": enabled }))
}

pub fn set_startup(_app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let Some(enabled) = body["enabled"].as_bool() else {
        return fail(400, "missing enabled");
    };
    #[cfg(windows)]
    {
        match crate::tray::set_startup_enabled(enabled) {
            Ok(()) => ok_json(json!({
                "supported": true,
                "enabled": crate::tray::is_startup_enabled(),
            })),
            Err(e) => fail(500, &format!("Could not update startup setting: {e}")),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        fail(400, "Windows startup is only available on Windows")
    }
}

pub fn localsend_send(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let Some(fp) = body["fingerprint"].as_str() else {
        return fail(400, "missing fingerprint");
    };
    let Some(name) = body["name"].as_str() else {
        return fail(400, "missing file name");
    };
    let path = if PathBuf::from(name).is_file() {
        PathBuf::from(name)
    } else {
        app.outbox.join(crate::files::safe_rel_path(name))
    };
    match localsend::send_file_http(app, fp, &path) {
        Ok(msg) => ok_json(json!({ "ok": true, "message": msg })),
        Err(e) => fail(400, &e),
    }
}
