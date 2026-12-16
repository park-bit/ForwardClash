//! Pages of the native window.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Layout, RichText, ScrollArea, Sense, TextEdit, Vec2,
};
use serde_json::Value;

use super::api::Slot;
use super::theme::*;
use super::{as_array, as_str, bytes, section, text, Desktop};

pub fn home(app: &mut Desktop, ui: &mut egui::Ui) {
    let pair_url = app.meta.url.clone();
    let web_url = app.meta.url.clone();
    let version = app.meta.version.clone();
    let selection = match as_array(&app.api.data.devices, "devices")
        .iter()
        .find(|d| {
            !as_str(d, "deviceId").is_empty() && as_str(d, "deviceId") == app.active_device.as_str()
        })
        .map(|d| as_str(d, "name").to_string())
    {
        _ if app.active_device.is_empty() => ("No phone selected".to_string(), TEXT_MUTED),
        Some(name) => (format!("Selected {name}"), ACCENT),
        None => ("Selected phone offline".to_string(), WARN),
    };

    // Leave room for the QR code, link actions and device-row controls.
    let column_count = if ui.available_width() >= 860.0 { 2 } else { 1 };
    let second = column_count - 1;
    ui.columns(column_count, |cols| {
        card(&mut cols[0], SURFACE, |ui| {
            section(ui, "Connect a phone");
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(152.0), Sense::hover());
                super::qr(ui.painter(), rect, &pair_url, Color32::from_rgb(12, 16, 20));
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    text(
                        ui,
                        "Scan with the phone camera, or open the link below.",
                        12.0,
                        TEXT_DIM,
                    );
                    ui.add_space(8.0);
                    ui.label(RichText::new(&pair_url).font(mono(11.0)).color(ACCENT));
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        if pill_button(ui, "Copy link", PillKind::Ghost).clicked() {
                            ui.ctx().copy_text(pair_url.clone());
                        }
                        if pill_button(ui, "Open in browser", PillKind::Ghost).clicked() {
                            let _ = crate::platform::open_url(&web_url);
                        }
                    });
                });
            });
        });

        card(&mut cols[second], SURFACE, |ui| {
            section(ui, "This PC");
            key_value(ui, "Version", &version);
            separator(ui);
            let paired: Vec<&Value> = as_array(&app.api.data.devices, "devices")
                .iter()
                .filter(|d| d["paired"] == true)
                .collect();
            key_value(
                ui,
                "Phones",
                &if paired.is_empty() {
                    "none connected".to_string()
                } else {
                    paired
                        .iter()
                        .map(|d| as_str(d, "name").to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                },
            );
            separator(ui);
            key_value(ui, "Address", &host_of(&app.meta.url));
            separator(ui);
            key_value(
                ui,
                "Notifications",
                &as_array(&app.api.data.overview, "notifications")
                    .len()
                    .to_string(),
            );
        });
    });

    ui.add_space(14.0);

    ui.columns(column_count, |cols| {
        card(&mut cols[0], SURFACE, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Devices").font(heading(14.5)).color(TEXT));
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    chip(ui, &selection.0, selection.1, true);
                });
            });
            ui.add_space(8.0);
            let list = as_array(&app.api.data.devices, "devices");
            if list.is_empty() {
                empty_state(
                    ui,
                    "No phone seen yet",
                    "Open the app on the phone while both are on the same Wi-Fi.",
                );
            }
            let mut connect: Option<String> = None;
            let mut ring = false;
            let mut mirror = false;
            let mut use_device: Option<String> = None;
            let mut disconnect: Option<String> = None;
            let mut remove: Option<String> = None;
            for device in list {
                let id = as_str(device, "id").to_string();
                let name = as_str(device, "name");
                let paired = device["paired"] == true;
                let transport = as_str(device, "transport");
                let battery = device["battery"].as_i64();
                let phone = as_str(device, "deviceId");
                let selected = !phone.is_empty() && app.active_device == phone;
                ui.allocate_ui(Vec2::new(ui.available_width(), 56.0), |ui| {
                    egui::Frame::new()
                        .fill(if selected { ACCENT_DIM } else { SURFACE_SOFT })
                        .corner_radius(CornerRadius::same(RADIUS_SMALL))
                        .inner_margin(egui::Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    text(ui, name, 13.0, TEXT);
                                    ui.horizontal(|ui| {
                                        chip(
                                            ui,
                                            if paired { "connected" } else { transport },
                                            if paired { ACCENT } else { TEXT_MUTED },
                                            true,
                                        );
                                        if let Some(bat) = battery {
                                            chip(ui, &format!("{bat}%"), TEXT_DIM, false);
                                        }
                                    });
                                });
                                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                    if pill_button(ui, "Remove", PillKind::Ghost).clicked() {
                                        remove = Some(id.clone());
                                    }
                                    if paired
                                        && pill_button(ui, "Disconnect", PillKind::Ghost).clicked()
                                    {
                                        disconnect = Some(id.clone());
                                    }
                                    if paired {
                                        if pill_button(ui, "Mirror", PillKind::Ghost).clicked() {
                                            mirror = true;
                                            use_device = Some(if phone.is_empty() {
                                                id.clone()
                                            } else {
                                                phone.to_owned()
                                            });
                                        }
                                    } else if pill_button(ui, "Connect", PillKind::Ghost).clicked()
                                    {
                                        connect = Some(id.clone());
                                    }
                                    if !phone.is_empty()
                                        && pill_button(ui, "Ring", PillKind::Ghost).clicked()
                                    {
                                        ring = true;
                                        use_device = Some(phone.to_owned());
                                    }
                                    if !phone.is_empty()
                                        && !selected
                                        && pill_button(ui, "Select", PillKind::Ghost).clicked()
                                    {
                                        use_device = Some(phone.to_owned());
                                    }
                                });
                            });
                        });
                });
                ui.add_space(6.0);
            }
            if let Some(id) = use_device {
                if id != *app.active_device {
                    *app.active_device = id;
                    app.thread_id.clear();
                    app.thread_device.clear();
                    app.message_input.clear();
                    app.api.clear_selection_data();
                    app.photos_loaded = false;
                    app.api
                        .get(Slot::Threads, &thread_path("", app.active_device));
                }
            }
            if let Some(id) = connect {
                app.api.post(
                    Slot::Devices,
                    "/api/devices/connect",
                    serde_json::json!({ "id": id }),
                );
                app.api.notify("Connecting");
            }
            if let Some(id) = disconnect {
                app.api.post(
                    Slot::Devices,
                    "/api/devices/disconnect",
                    serde_json::json!({ "id": id }),
                );
                app.api.notify("Disconnected");
            }
            if let Some(id) = remove {
                app.api.post(
                    Slot::Devices,
                    "/api/devices/remove",
                    serde_json::json!({ "id": id }),
                );
                app.api.notify("Removed");
            }
            if ring {
                app.ring_phone();
            }
            if mirror {
                app.start_mirror();
            }
        });

        card(&mut cols[second], SURFACE, |ui| {
            section(ui, "Activity");
            let overview = &app.api.data.overview;
            let stats = [
                ("Notifications", as_array(overview, "notifications").len()),
                ("Threads", as_array(&app.api.data.threads, "threads").len()),
                ("Calls", as_array(overview, "calls").len()),
                ("Queued", as_array(overview, "queue").len()),
                ("Tasks", as_array(overview, "tasks").len()),
            ];
            ui.add_space(4.0);
            ui.columns(stats.len(), |cols| {
                for (col, (label, value)) in cols.iter_mut().zip(stats) {
                    col.label(
                        RichText::new(value.to_string())
                            .font(heading(20.0))
                            .color(TEXT),
                    );
                    col.label(RichText::new(label).font(body(11.0)).color(TEXT_MUTED));
                }
            });
            ui.add_space(10.0);
            separator(ui);
            ui.add_space(8.0);
            section(ui, "Quick actions");
            ui.horizontal_wrapped(|ui| {
                if pill_button(ui, "Sync clipboard", PillKind::Ghost).clicked() {
                    app.api.get(Slot::Clip, "/api/clip");
                }
                if pill_button(ui, "Doctor", PillKind::Ghost).clicked() {
                    app.api.get(Slot::Doctor, "/api/doctor");
                    app.page = super::Page::Settings;
                }
                if pill_button(ui, "Files", PillKind::Ghost).clicked() {
                    app.page = super::Page::Files;
                }
            });
        });
    });
}

pub fn clipboard(app: &mut Desktop, ui: &mut egui::Ui) {
    let clip = app.api.data.clip.clone();
    let kind = as_str(&clip, "kind").to_string();
    let current = as_str(&clip, "text").to_string();

    card(ui, SURFACE, |ui| {
        section(ui, "From this PC");
        if kind == "text" {
            text(ui, &current, 13.0, TEXT);
        } else if kind == "image" {
            text(ui, "An image is on the clipboard", 13.0, TEXT_DIM);
        } else {
            text(ui, "Clipboard is empty", 13.0, TEXT_MUTED);
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let field = ui.add(
                TextEdit::singleline(&mut app.clip_input)
                    .hint_text("Text to put on both clipboards")
                    .desired_width(ui.available_width() - 120.0),
            );
            let send = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let clicked = pill_button(ui, "Send", PillKind::Primary).clicked();
            if (clicked || send) && !app.clip_input.trim().is_empty() {
                let body = serde_json::json!({ "text": app.clip_input.clone() });
                app.api.post(Slot::Clip, "/api/clip", body);
                app.clip_input.clear();
                app.api.notify("Sent to the phone");
            }
        });
    });

    ui.add_space(14.0);
    card(ui, SURFACE, |ui| {
        section(ui, "History");
        let items = as_array(&app.api.data.clip_history, "items");
        if items.is_empty() {
            empty_state(
                ui,
                "Nothing saved yet",
                "Clipboard text appears here while history is on.",
            );
            return;
        }
        let mut copy: Option<u64> = None;
        let mut pin: Option<(u64, bool)> = None;
        let mut delete: Option<u64> = None;
        ScrollArea::vertical()
            .id_salt("clip-history")
            .max_height(420.0)
            .show(ui, |ui| {
                for item in items.iter().take(60) {
                    let id = item["id"].as_u64().unwrap_or(0);
                    let pinned = item["pinned"] == true;
                    let device = as_str(item, "device");
                    let content = as_str(item, "text");
                    egui::Frame::new()
                        .fill(SURFACE_SOFT)
                        .corner_radius(CornerRadius::same(RADIUS_SMALL))
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    let preview: String = content.chars().take(160).collect();
                                    text(ui, &preview, 12.5, TEXT);
                                    chip(ui, device, TEXT_MUTED, false);
                                });
                                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                    if pill_button(ui, "Delete", PillKind::Ghost).clicked() {
                                        delete = Some(id);
                                    }
                                    if pill_button(ui, "Copy", PillKind::Ghost).clicked() {
                                        copy = Some(id);
                                    }
                                    if pill_button(
                                        ui,
                                        if pinned { "Unpin" } else { "Pin" },
                                        PillKind::Ghost,
                                    )
                                    .clicked()
                                    {
                                        pin = Some((id, !pinned));
                                    }
                                });
                            });
                        });
                    ui.add_space(6.0);
                }
            });
        if let Some(id) = copy {
            app.api.post(
                Slot::ClipHistory,
                "/api/clip/copy-history",
                serde_json::json!({ "id": id }),
            );
            app.api.notify("Copied to both clipboards");
        }
        if let Some((id, pinned)) = pin {
            app.api.post(
                Slot::ClipHistory,
                "/api/clip/pin",
                serde_json::json!({ "id": id, "pinned": pinned }),
            );
        }
        if let Some(id) = delete {
            app.api.post(
                Slot::ClipHistory,
                "/api/clip/delete",
                serde_json::json!({ "id": id }),
            );
        }
    });
}

pub fn files(app: &mut Desktop, ui: &mut egui::Ui) {
    let files_data = app.api.data.files.clone();
    let inbox_dir = as_str(&files_data, "inboxDir").to_string();
    let outbox_dir = as_str(&files_data, "outboxDir").to_string();

    card(ui, SURFACE, |ui| {
        section(ui, "Send to phone");
        text(
            ui,
            "Drop files anywhere in this window, or paste a path.",
            12.0,
            TEXT_DIM,
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let field = ui.add(
                TextEdit::singleline(&mut app.file_input)
                    .hint_text("C:\\path\\to\\file")
                    .desired_width(ui.available_width() - 110.0),
            );
            let send = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if pill_button(ui, "Stage", PillKind::Primary).clicked() || send {
                let path = app.file_input.trim().to_string();
                if !path.is_empty() {
                    app.api.post(
                        Slot::Files,
                        "/api/outbox/stage",
                        serde_json::json!({ "paths": [path] }),
                    );
                    app.file_input.clear();
                    app.api.notify("Staged in the send folder");
                }
            }
        });
    });

    ui.add_space(14.0);
    ui.columns(2, |cols| {
        card(&mut cols[0], SURFACE, |ui| {
            ui.horizontal(|ui| {
                section(ui, "For the phone");
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if pill_button(ui, "Open folder", PillKind::Ghost).clicked() {
                        let _ = crate::platform::open_target(&outbox_dir);
                    }
                });
            });
            let mut delete: Option<String> = None;
            let outbox = as_array(&files_data, "outbox");
            if outbox.is_empty() {
                empty_state(
                    ui,
                    "Nothing staged",
                    "Files you send appear here until the phone fetches them.",
                );
            }
            ScrollArea::vertical()
                .id_salt("files-outbox")
                .max_height(380.0)
                .show(ui, |ui| {
                    for entry in outbox {
                        let name = as_str(entry, "name");
                        let size = entry["size"].as_u64().unwrap_or(0);
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                text(ui, name, 12.5, TEXT);
                                text(ui, &bytes(size), 11.0, TEXT_MUTED);
                            });
                            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                if pill_button(ui, "Remove", PillKind::Ghost).clicked() {
                                    delete = Some(name.to_string());
                                }
                            });
                        });
                        ui.add_space(4.0);
                    }
                });
            if let Some(name) = delete {
                app.api.post(
                    Slot::Files,
                    "/api/files/delete",
                    serde_json::json!({ "name": name, "box": "outbox" }),
                );
            }
        });

        card(&mut cols[1], SURFACE, |ui| {
            ui.horizontal(|ui| {
                section(ui, "From the phone");
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if pill_button(ui, "Open folder", PillKind::Ghost).clicked() {
                        let _ = crate::platform::open_target(&inbox_dir);
                    }
                });
            });
            let inbox = as_array(&files_data, "inbox");
            if inbox.is_empty() {
                empty_state(
                    ui,
                    "Nothing received",
                    "Files shared from the phone land here.",
                );
            }
            ScrollArea::vertical()
                .id_salt("files-inbox")
                .max_height(380.0)
                .show(ui, |ui| {
                    for entry in inbox {
                        let name = as_str(entry, "name");
                        let size = entry["size"].as_u64().unwrap_or(0);
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                text(ui, name, 12.5, TEXT);
                                text(ui, &bytes(size), 11.0, TEXT_MUTED);
                            });
                        });
                        ui.add_space(4.0);
                    }
                });
        });
    });
}

pub fn photos(app: &mut Desktop, ui: &mut egui::Ui) {
    let items = as_array(&app.api.data.photos, "items").to_vec();
    let mut reload = false;
    ui.horizontal(|ui| {
        section(ui, "Camera roll");
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            if pill_button(ui, "Reload", PillKind::Primary).clicked() {
                reload = true;
            }
            text(ui, &format!("{} items", items.len()), 11.5, TEXT_MUTED);
        });
    });
    ui.add_space(8.0);
    if items.is_empty() {
        empty_state(
            ui,
            "No photos yet",
            "Allow photos on the phone, then reload. Only the thumbnails you see leave the phone.",
        );
    }
    let ctx = ui.ctx().clone();
    let mut need: Vec<String> = Vec::new();
    // Wrap inside the page scroller. A nested scroll area measures its content
    // instead of the viewport, so the row would run off the right edge.
    ui.horizontal_wrapped(|ui| {
        for item in items.iter().take(48) {
            let id = as_str(item, "id").to_string();
            if id.is_empty() {
                continue;
            }
            let name = as_str(item, "name");
            let texture = app
                .photo_tex
                .get(&thumb_path(&id, app.active_device))
                .cloned();
            // Fixed cells keep the grid aligned while thumbnails load.
            ui.allocate_ui_with_layout(
                Vec2::new(128.0, 148.0),
                Layout::top_down(egui::Align::Center),
                |ui| {
                    let (image_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(112.0), Sense::hover());
                    match texture {
                        Some(texture) => {
                            let size = texture.size_vec2();
                            let scale = (112.0 / size.x).min(112.0 / size.y);
                            let fitted =
                                egui::Rect::from_center_size(image_rect.center(), size * scale);
                            ui.painter().add(egui::Shape::image(
                                texture.id(),
                                fitted,
                                egui::Rect::from_min_max(
                                    egui::Pos2::ZERO,
                                    egui::Pos2::new(1.0, 1.0),
                                ),
                                Color32::WHITE,
                            ));
                        }
                        None => {
                            ui.painter().rect_filled(
                                image_rect,
                                CornerRadius::same(RADIUS_SMALL),
                                SURFACE_SOFT,
                            );
                            ui.painter().text(
                                image_rect.center(),
                                Align2::CENTER_CENTER,
                                "loading",
                                body(10.5),
                                TEXT_MUTED,
                            );
                            need.push(id.clone());
                        }
                    }
                    let short: String = name.chars().take(16).collect();
                    text(ui, &short, 10.5, TEXT_MUTED);
                },
            );
            ui.add_space(4.0);
        }
    });
    for id in need {
        app.ensure_photo(&ctx, &id);
    }
    if reload {
        app.refresh_photos();
    }
}

pub fn messages(app: &mut Desktop, ui: &mut egui::Ui) {
    let threads = app.api.data.threads.clone();
    let list = as_array(&threads, "threads").to_vec();
    let selected = app.thread_id.clone();

    ui.columns(2, |cols| {
        card(&mut cols[0], SURFACE, |ui| {
            section(ui, "Threads");
            if list.is_empty() {
                empty_state(
                    ui,
                    "No threads yet",
                    "Sync messages from the phone companion.",
                );
            }
            let mut pick: Option<(String, String, String)> = None;
            ScrollArea::vertical()
                .id_salt("message-threads")
                .max_height(430.0)
                .show(ui, |ui| {
                    for thread in &list {
                        let id = as_str(thread, "threadId").to_string();
                        let device = as_str(thread, "deviceId").to_string();
                        let name = {
                            let contact = as_str(thread, "name");
                            let address = as_str(thread, "address");
                            if contact.is_empty() {
                                address.to_string()
                            } else {
                                contact.to_string()
                            }
                        };
                        let snippet = as_str(thread, "snippet");
                        let preview: String = snippet.chars().take(44).collect();
                        if row(
                            ui,
                            &name,
                            &preview,
                            selected == id && app.thread_device == device,
                        )
                        .clicked()
                        {
                            pick = Some((id.clone(), device.clone(), name.clone()));
                        }
                        ui.add_space(4.0);
                    }
                });
            if let Some((id, device, _)) = pick {
                if app.thread_id != id || app.thread_device != device {
                    app.message_input.clear();
                }
                app.thread_id = id.clone();
                app.thread_device = device.clone();
                app.api.get(Slot::Thread, &thread_path(&id, &device));
            }
        });

        card(&mut cols[1], SURFACE, |ui| {
            section(ui, "Conversation");
            let Some(thread) = list.iter().find(|t| {
                !app.thread_device.is_empty()
                    && as_str(t, "threadId") == app.thread_id
                    && as_str(t, "deviceId") == app.thread_device
            }) else {
                empty_state(
                    ui,
                    "Pick a thread",
                    "Messages load from the phone on demand.",
                );
                return;
            };
            let response = &app.api.data.thread;
            let shown = if as_str(response, "threadId") == app.thread_id
                && as_str(response, "deviceId") == app.thread_device
            {
                as_array(response, "messages").to_vec()
            } else {
                Vec::new()
            };
            ScrollArea::vertical()
                .id_salt("message-conversation")
                .max_height(330.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for message in &shown {
                        let outgoing = message["outgoing"] == true;
                        let body = as_str(message, "text");
                        let align = if outgoing {
                            Layout::right_to_left(egui::Align::TOP)
                        } else {
                            Layout::left_to_right(egui::Align::TOP)
                        };
                        ui.with_layout(align, |ui| {
                            egui::Frame::new()
                                .fill(if outgoing { ACCENT_DIM } else { SURFACE_SOFT })
                                .corner_radius(CornerRadius::same(RADIUS_SMALL))
                                .inner_margin(egui::Margin::symmetric(12, 7))
                                .show(ui, |ui| {
                                    ui.set_max_width(320.0);
                                    text(ui, body, 12.5, TEXT);
                                });
                        });
                        ui.add_space(5.0);
                    }
                });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let field = ui.add(
                    TextEdit::singleline(&mut app.message_input)
                        .hint_text("Reply")
                        .desired_width(ui.available_width() - 100.0),
                );
                let send = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let clicked = pill_button(ui, "Send", PillKind::Primary).clicked();
                if (clicked || send) && !app.message_input.trim().is_empty() {
                    let key = as_str(thread, "notifKey");
                    if key.is_empty() && as_str(thread, "address").is_empty() {
                        app.api.notify("No reply address for this conversation");
                        return;
                    }
                    let body = serde_json::json!({
                        "deviceId": app.thread_device,
                        "address": as_str(thread, "address"),
                        "threadId": app.thread_id,
                        "key": key,
                        "text": app.message_input,
                        "op": if key.is_empty() { "send" } else { "reply_chat" },
                    });
                    app.api
                        .post(Slot::Threads, "/api/phone/messages/send", body);
                    app.message_input.clear();
                    app.api.notify("Message queued for the phone");
                }
            });
        });
    });
}

pub fn calls(app: &mut Desktop, ui: &mut egui::Ui) {
    let snapshot = app.api.data.overview["calls"].clone();
    let active = as_array(&snapshot, "active").to_vec();
    let logs = as_array(&snapshot, "logs").to_vec();
    let contacts = as_array(&snapshot, "contacts").to_vec();
    let mut action: Option<(String, String)> = None;
    let mut dial: Option<String> = None;

    ui.columns(2, |cols| {
        card(&mut cols[0], SURFACE, |ui| {
            section(ui, "Call");
            if active.is_empty() {
                empty_state(
                    ui,
                    "No call in progress",
                    "Calls arrive here while the phone relays them.",
                );
            }
            for call in &active {
                let device = as_str(call, "deviceId").to_string();
                let name = as_str(call, "name");
                let number = as_str(call, "number");
                let state = as_str(call, "state");
                egui::Frame::new()
                    .fill(SURFACE_SOFT)
                    .corner_radius(CornerRadius::same(RADIUS_SMALL))
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            text(ui, if name.is_empty() { number } else { name }, 14.0, TEXT);
                            chip(ui, state, ACCENT, true);
                        });
                        if !number.is_empty() && !name.is_empty() {
                            text(ui, number, 11.5, TEXT_MUTED);
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if state == "ringing" {
                                if pill_button(ui, "Answer", PillKind::Primary).clicked() {
                                    action = Some((device.clone(), "answer".into()));
                                }
                                if pill_button(ui, "Decline", PillKind::Ghost).clicked() {
                                    action = Some((device.clone(), "decline".into()));
                                }
                            } else {
                                if pill_button(ui, "Hang up", PillKind::Primary).clicked() {
                                    action = Some((device.clone(), "hangup".into()));
                                }
                                if pill_button(ui, "Speaker", PillKind::Ghost).clicked() {
                                    action = Some((device.clone(), "speaker".into()));
                                }
                            }
                        });
                    });
                ui.add_space(6.0);
            }
            ui.add_space(8.0);
            section(ui, "Dial");
            ui.horizontal(|ui| {
                let field = ui.add(
                    TextEdit::singleline(&mut app.dial_input)
                        .hint_text("Number")
                        .desired_width(ui.available_width() - 76.0),
                );
                let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let clicked = pill_button(ui, "Call", PillKind::Primary).clicked();
                if (clicked || entered) && !app.dial_input.trim().is_empty() {
                    dial = Some(app.dial_input.trim().to_string());
                }
            });
        });

        card(&mut cols[1], SURFACE, |ui| {
            section(ui, "Recent");
            if logs.is_empty() {
                empty_state(
                    ui,
                    "No call history",
                    "Recent calls mirror the phone log once calls are allowed.",
                );
            }
            ScrollArea::vertical()
                .id_salt("calls-log")
                .max_height(340.0)
                .show(ui, |ui| {
                    for entry in logs.iter().take(40) {
                        let name = as_str(entry, "name");
                        let number = as_str(entry, "number");
                        let kind = as_str(entry, "type");
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                let label = if name.is_empty() { number } else { name };
                                text(ui, label, 12.5, TEXT);
                                let sub = if name.is_empty() {
                                    kind.to_string()
                                } else {
                                    format!("{number}  {kind}")
                                };
                                text(ui, &sub, 11.0, TEXT_MUTED);
                            });
                            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                if pill_button(ui, "Call", PillKind::Ghost).clicked() {
                                    dial = Some(number.to_string());
                                }
                            });
                        });
                        ui.add_space(4.0);
                    }
                });
            if !contacts.is_empty() {
                ui.add_space(8.0);
                separator(ui);
                ui.add_space(8.0);
                section(ui, "Contacts");
                ScrollArea::vertical()
                    .id_salt("calls-contacts")
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for entry in contacts.iter().take(40) {
                            let name = as_str(entry, "name");
                            let number = as_str(entry, "number");
                            ui.horizontal(|ui| {
                                text(ui, name, 12.0, TEXT_DIM);
                                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                    if pill_button(ui, "Call", PillKind::Ghost).clicked() {
                                        dial = Some(number.to_string());
                                    }
                                });
                            });
                        }
                    });
            }
        });
    });

    if let Some((device, op)) = action {
        app.api.post(
            Slot::Overview,
            "/api/phone/calls/action",
            serde_json::json!({ "deviceId": device, "op": op }),
        );
        app.api.notify("Call action sent");
    }
    if let Some(number) = dial {
        let device = if app.active_device.is_empty() {
            "*".to_string()
        } else {
            app.active_device.clone()
        };
        app.api.post(
            Slot::Overview,
            "/api/phone/calls/action",
            serde_json::json!({ "deviceId": device, "op": "dial", "number": number }),
        );
        app.dial_input.clear();
        app.api.notify("Dialing on the phone");
    }
}

pub fn alerts(app: &mut Desktop, ui: &mut egui::Ui) {
    let snapshot = app.api.data.overview["notifications"].clone();
    let active = as_array(&snapshot, "active").to_vec();
    let history = as_array(&snapshot, "history").to_vec();
    let timeline = as_array(&app.api.data.timeline, "items").to_vec();
    let otp = as_str(&snapshot["latestOtp"], "code").to_string();
    let mut dismiss: Option<(String, String)> = None;
    let mut act: Option<(String, String, i64)> = None;
    let mut clear_all = false;

    ui.columns(2, |cols| {
        card(&mut cols[0], SURFACE, |ui| {
            ui.horizontal(|ui| {
                section(ui, "On the phone now");
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if pill_button(ui, "Clear all", PillKind::Ghost).clicked() {
                        clear_all = true;
                    }
                });
            });
            if active.is_empty() {
                empty_state(
                    ui,
                    "No active notifications",
                    "Allow notification access on the phone to relay alerts here.",
                );
            }
            ScrollArea::vertical()
                .id_salt("alerts-active")
                .max_height(520.0)
                .show(ui, |ui| {
                    for item in &active {
                        let device = as_str(item, "deviceId").to_string();
                        let key = as_str(item, "key").to_string();
                        let name = as_str(item, "app");
                        let title = as_str(item, "title");
                        let body = as_str(item, "text");
                        egui::Frame::new()
                            .fill(SURFACE_SOFT)
                            .corner_radius(CornerRadius::same(RADIUS_SMALL))
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    chip(ui, name, ACCENT, true);
                                    let shown = if title.is_empty() { body } else { title };
                                    text(ui, shown, 12.5, TEXT);
                                    ui.with_layout(
                                        Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if pill_button(ui, "Dismiss", PillKind::Ghost).clicked()
                                            {
                                                dismiss = Some((device.clone(), key.clone()));
                                            }
                                        },
                                    );
                                });
                                if !body.is_empty() && body != title {
                                    let preview: String = body.chars().take(160).collect();
                                    text(ui, &preview, 11.5, TEXT_DIM);
                                }
                                let actions = as_array(item, "actions");
                                if !actions.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        for (index, action) in actions.iter().enumerate() {
                                            let label = as_str(action, "title");
                                            if label.is_empty() {
                                                continue;
                                            }
                                            if pill_button(ui, label, PillKind::Ghost).clicked() {
                                                act = Some((
                                                    device.clone(),
                                                    key.clone(),
                                                    index as i64,
                                                ));
                                            }
                                        }
                                    });
                                }
                            });
                        ui.add_space(6.0);
                    }
                });
        });

        card(&mut cols[1], SURFACE, |ui| {
            section(ui, "Codes and history");
            if !otp.is_empty() {
                ui.horizontal(|ui| {
                    text(ui, "Latest code", 12.5, TEXT_DIM);
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if pill_button(ui, "Copy", PillKind::Primary).clicked() {
                            ui.ctx().copy_text(otp.clone());
                        }
                        ui.label(RichText::new(&otp).font(mono(15.0)).color(ACCENT));
                    });
                });
                ui.add_space(8.0);
                separator(ui);
                ui.add_space(8.0);
            }
            if history.is_empty() {
                empty_state(
                    ui,
                    "History is empty",
                    "Dismissed notifications collect here.",
                );
            }
            ScrollArea::vertical()
                .id_salt("alerts-history")
                .max_height(260.0)
                .show(ui, |ui| {
                    for item in history.iter().take(40) {
                        let name = as_str(item, "app");
                        let title = as_str(item, "title");
                        text(ui, &format!("{name}  {title}"), 11.5, TEXT_MUTED);
                        ui.add_space(3.0);
                    }
                });
            ui.add_space(8.0);
            separator(ui);
            ui.add_space(8.0);
            section(ui, "Timeline");
            if timeline.is_empty() {
                empty_state(
                    ui,
                    "No activity yet",
                    "Clipboard, files, calls and mirror events collect here.",
                );
            }
            ScrollArea::vertical()
                .id_salt("alerts-timeline")
                .max_height(220.0)
                .show(ui, |ui| {
                    for item in timeline.iter().take(30) {
                        let title = as_str(item, "title");
                        let detail = as_str(item, "detail");
                        let line = if detail.is_empty() {
                            title.to_string()
                        } else {
                            format!("{title}  {detail}")
                        };
                        text(ui, &line, 11.5, TEXT_MUTED);
                        ui.add_space(3.0);
                    }
                });
        });
    });

    if let Some((device, key)) = dismiss {
        app.api.post(
            Slot::Overview,
            "/api/phone/notifications/action",
            serde_json::json!({ "deviceId": device, "op": "dismiss", "key": key }),
        );
        app.api.notify("Dismissed on the phone");
    }
    if let Some((device, key, index)) = act {
        app.api.post(
            Slot::Overview,
            "/api/phone/notifications/action",
            serde_json::json!({
                "deviceId": device,
                "op": "action",
                "key": key,
                "actionIndex": index
            }),
        );
        app.api.notify("Action sent");
    }
    if clear_all {
        app.api.post(
            Slot::Overview,
            "/api/phone/notifications/action",
            serde_json::json!({ "deviceId": "*", "op": "clear_all" }),
        );
        app.api.notify("Asked the phone to clear");
    }
}

pub fn settings(app: &mut Desktop, ui: &mut egui::Ui) {
    ui.columns(2, |cols| {
        card(&mut cols[0], SURFACE, |ui| {
            section(ui, "Folders");
            key_value(ui, "From phone", &app.meta.inbox);
            ui.add_space(4.0);
            key_value(ui, "To phone", &app.meta.outbox);
            ui.add_space(4.0);
            key_value(ui, "Data", &app.meta.data_dir);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if pill_button(ui, "Open received", PillKind::Ghost).clicked() {
                    let path = app.meta.inbox.clone();
                    let _ = crate::platform::open_target(&path);
                }
                if pill_button(ui, "Open send", PillKind::Ghost).clicked() {
                    let path = app.meta.outbox.clone();
                    let _ = crate::platform::open_target(&path);
                }
            });
            ui.add_space(12.0);
            separator(ui);
            ui.add_space(10.0);
            section(ui, "Preferences");
            let prefs = app.api.data.overview["prefs"].clone();
            let labels = [
                ("clipboardHistoryEnabled", "Clipboard history"),
                ("syncPasswords", "Sync passwords"),
                ("incognitoClipboard", "Incognito clipboard"),
                ("allowPcFiles", "Allow phone file access"),
            ];
            for (key, label) in labels {
                if prefs.get(key).is_none() {
                    continue;
                }
                let on = prefs[key] == true;
                ui.horizontal(|ui| {
                    text(ui, label, 12.0, TEXT_DIM);
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if pill_button(
                            ui,
                            if on { "On" } else { "Off" },
                            if on {
                                PillKind::Primary
                            } else {
                                PillKind::Ghost
                            },
                        )
                        .clicked()
                        {
                            app.api.post(
                                Slot::Overview,
                                "/api/prefs",
                                serde_json::json!({ key: !on }),
                            );
                            app.api.notify("Preference saved");
                        }
                    });
                });
                ui.add_space(3.0);
            }
            ui.add_space(12.0);
            separator(ui);
            ui.add_space(10.0);
            section(ui, "Windows startup");
            let startup_on = crate::tray::is_startup_enabled();
            ui.horizontal(|ui| {
                text(ui, "Run on Windows startup", 12.0, TEXT_DIM);
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if pill_button(
                        ui,
                        if startup_on { "On" } else { "Off" },
                        if startup_on {
                            PillKind::Primary
                        } else {
                            PillKind::Ghost
                        },
                    )
                    .clicked()
                    {
                        match crate::tray::set_startup_enabled(!startup_on) {
                            Ok(()) => app.api.notify(if startup_on {
                                "Startup disabled"
                            } else {
                                "Startup enabled"
                            }),
                            Err(err) => app.api.notify(format!("Startup: {err}")),
                        }
                    }
                });
            });
        });

        card(&mut cols[1], SURFACE, |ui| {
            ui.horizontal(|ui| {
                section(ui, "Doctor");
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if pill_button(ui, "Run checks", PillKind::Primary).clicked() {
                        app.api.get(Slot::Doctor, "/api/doctor");
                    }
                });
            });
            let checks = as_array(&app.api.data.doctor, "checks");
            if checks.is_empty() {
                empty_state(
                    ui,
                    "Not run yet",
                    "Checks cover the bridge, firewall, tools and phone link.",
                );
            }
            ScrollArea::vertical()
                .id_salt("settings-checks")
                .max_height(400.0)
                .show(ui, |ui| {
                    for check in checks {
                        let status = as_str(check, "status");
                        let color = match status {
                            "ok" => ACCENT,
                            "warn" => WARN,
                            _ => DANGER,
                        };
                        let title = as_str(check, "title");
                        let detail = as_str(check, "detail");
                        egui::Frame::new()
                            .fill(SURFACE_SOFT)
                            .corner_radius(CornerRadius::same(RADIUS_SMALL))
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.painter().circle_filled(
                                        ui.cursor().min + Vec2::new(5.0, 9.0),
                                        4.0,
                                        color,
                                    );
                                    ui.add_space(16.0);
                                    ui.vertical(|ui| {
                                        text(ui, title, 12.5, TEXT);
                                        if !detail.is_empty() {
                                            text(ui, detail, 11.0, TEXT_MUTED);
                                        }
                                    });
                                });
                            });
                        ui.add_space(5.0);
                    }
                });
        });
    });
}

// Small wrappers keep the panels readable.

/// `http://192.168.1.18:8765/#token` becomes `192.168.1.18:8765`.
fn host_of(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    rest.split(['/', '#']).next().unwrap_or(rest).to_string()
}

pub fn photos_path(device: &str, limit: u32) -> String {
    let device = if device.is_empty() { "*" } else { device };
    format!(
        "/api/phone/photos?deviceId={}&limit={limit}",
        encode(device)
    )
}

pub fn thumb_path(id: &str, device: &str) -> String {
    format!(
        "/api/phone/photo/thumb?id={}&deviceId={}",
        encode(id),
        encode(if device.is_empty() { "*" } else { device })
    )
}

fn encode(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

pub fn thread_path(id: &str, device: &str) -> String {
    format!(
        "/api/phone/messages/thread?id={}&deviceId={}",
        encode(id),
        encode(device)
    )
}
