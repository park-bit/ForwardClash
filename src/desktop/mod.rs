//! Native desktop window.
//!
//! The window is a client of the local server, so it never blocks on disk or
//! network work and keeps feature parity with the browser companion. Windows
//! only for now; the other targets keep the browser interface.

mod api;
mod panels;
mod theme;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense,
    Stroke, StrokeKind, Vec2,
};
use serde_json::Value;

use crate::App;
use api::{Api, Slot};
use theme::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Clipboard,
    Files,
    Photos,
    Messages,
    Alerts,
    Calls,
    Settings,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Page::Home => "Home",
            Page::Clipboard => "Clipboard",
            Page::Files => "Files",
            Page::Photos => "Photos",
            Page::Messages => "Messages",
            Page::Alerts => "Notifications",
            Page::Calls => "Calls",
            Page::Settings => "Settings",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Page::Home => "Pair, connect and reach your phone",
            Page::Clipboard => "Text on both clipboards",
            Page::Files => "Drop a file to send it to the phone",
            Page::Photos => "Camera roll relayed from the phone",
            Page::Messages => "Threads relayed from the phone",
            Page::Alerts => "Alerts relayed from the phone",
            Page::Calls => "Dial, answer and review call history",
            Page::Settings => "Paths, permissions and diagnostics",
        }
    }
}

pub struct Meta {
    pub url: String,
    pub token: String,
    pub port: u16,
    pub inbox: String,
    pub outbox: String,
    pub data_dir: String,
    pub version: String,
}

static SHOW_REQUEST: AtomicBool = AtomicBool::new(false);
static HWND: AtomicIsize = AtomicIsize::new(0);
static WINDOW_RUNNING: AtomicBool = AtomicBool::new(false);
static CONTEXT: Mutex<Option<egui::Context>> = Mutex::new(None);
static SHOW_TX: Mutex<Option<std::sync::mpsc::Sender<()>>> = Mutex::new(None);

/// Brings the window forward. After close the window is gone, so a tray click
/// wakes the main loop and builds a fresh one. The toolkit spins on an occluded
/// window, so keeping a hidden window alive is not an option.
pub fn request_show() -> bool {
    if let Some(ctx) = CONTEXT.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        SHOW_REQUEST.store(true, Ordering::Relaxed);
        crate::platform::set_window_visible(HWND.load(Ordering::Relaxed), true);
        ctx.request_repaint();
        return true;
    }
    if WINDOW_RUNNING.load(Ordering::Relaxed) {
        return true;
    }
    let tx = SHOW_TX.lock().unwrap_or_else(|e| e.into_inner());
    match tx.as_ref() {
        Some(tx) => {
            let _ = tx.send(());
            true
        }
        None => false,
    }
}

/// Runs the window on the calling thread and rebuilds it whenever the tray asks
/// for it. Never returns while the process lives, unless the first window could
/// not start at all.
pub fn run_main(app: &Arc<App>, url: &str, minimized: bool) -> bool {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    *SHOW_TX.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    let mut first = true;
    let mut active_device = String::new();
    loop {
        if !(first && minimized) {
            let ok = run_window(app, url, &mut active_device);
            if first && !ok {
                return false;
            }
        }
        first = false;
        if rx.recv().is_err() {
            return true;
        }
    }
}

struct Desktop<'a> {
    meta: Meta,
    api: Api,
    hold: api::Hold,
    page: Page,
    last_poll: Instant,
    last_slow_poll: Instant,
    clip_input: String,
    message_input: String,
    file_input: String,
    dial_input: String,
    active_device: &'a mut String,
    photo_tex: HashMap<String, egui::TextureHandle>,
    photo_req: HashSet<String>,
    photo_failed: HashSet<String>,
    photos_loaded: bool,
    thread_id: String,
    thread_device: String,
    drag_depth: usize,
    fixed_scale: bool,
    sized: bool,
}

impl<'a> Desktop<'a> {
    fn new(meta: Meta, active_device: &'a mut String) -> Self {
        let api = Api::new(meta.port, meta.token.clone());
        Self {
            meta,
            api,
            hold: api::Hold::default(),
            page: Page::Home,
            last_poll: Instant::now() - Duration::from_secs(5),
            last_slow_poll: Instant::now() - Duration::from_secs(30),
            clip_input: String::new(),
            message_input: String::new(),
            file_input: String::new(),
            dial_input: String::new(),
            active_device,
            photo_tex: HashMap::new(),
            photo_req: HashSet::new(),
            photo_failed: HashSet::new(),
            photos_loaded: false,
            thread_id: String::new(),
            thread_device: String::new(),
            drag_depth: 0,
            fixed_scale: false,
            sized: false,
        }
    }

    /// Makes the first paired phone the target when nothing is selected, so
    /// Ring and Mirror have somewhere to go on first run.
    fn ensure_selection(&mut self) {
        if !self.active_device.is_empty() {
            return;
        }
        let Some(id) = as_array(&self.api.data.devices, "devices")
            .iter()
            .find(|device| device["paired"] == true)
            .map(|device| as_str(device, "deviceId").to_string())
            .filter(|id| !id.is_empty())
        else {
            return;
        };
        *self.active_device = id;
        self.api
            .get(Slot::Threads, &panels::thread_path("", self.active_device));
    }

    fn refresh_photos(&mut self) {
        self.photos_loaded = true;
        self.photo_req.clear();
        self.photo_failed.clear();
        let device = self.active_device.clone();
        self.api
            .get(Slot::Photos, &panels::photos_path(&device, 24));
    }

    fn ensure_photo(&mut self, ctx: &egui::Context, id: &str) {
        let key = panels::thumb_path(id, self.active_device);
        let id = key.as_str();
        if self.photo_tex.contains_key(id) || self.photo_failed.contains(id) {
            return;
        }
        let Some(decoded) = self.api.data.thumbs.remove(id) else {
            if !self.photo_req.contains(id) {
                self.photo_req.insert(id.to_string());
                self.api.request_thumbnail(id);
            }
            return;
        };
        match decoded {
            Ok(color) => {
                let texture =
                    ctx.load_texture(format!("photo-{id}"), color, egui::TextureOptions::LINEAR);
                self.photo_tex.insert(id.to_string(), texture);
            }
            Err(_) => {
                // One bad thumbnail should not stall the grid.
                self.photo_failed.insert(id.to_string());
            }
        }
    }

    fn poll(&mut self, ctx: &egui::Context, force: bool) {
        self.ensure_selection();
        let now = Instant::now();
        if force || now.duration_since(self.last_poll) >= Duration::from_secs(2) {
            self.last_poll = now;
            self.api.get(Slot::Overview, "/api/overview");
            self.api.get(Slot::Clip, "/api/clip");
            self.api
                .get(Slot::Threads, &panels::thread_path("", self.active_device));
            if !self.thread_id.is_empty() {
                let path = panels::thread_path(&self.thread_id, &self.thread_device);
                self.api.get(Slot::Thread, &path);
            }
        }
        if force || now.duration_since(self.last_slow_poll) >= Duration::from_secs(12) {
            self.last_slow_poll = now;
            self.api.get(Slot::Devices, "/api/devices");
            self.api.get(Slot::Files, "/api/files/all");
            self.api.get(Slot::ClipHistory, "/api/clip/history");
            self.api.get(Slot::Timeline, "/api/timeline");
        }
        if self.api.data.doctor.is_null() {
            self.api.get(Slot::Doctor, "/api/doctor");
        }
        // A static backdrop means the window only repaints when something
        // changes. Keep one slow tick so polls and toasts still advance.
        ctx.request_repaint_after(Duration::from_millis(3000));
    }

    fn handle_window(&mut self, ctx: &egui::Context) {
        if SHOW_REQUEST.swap(false, Ordering::Relaxed) {
            crate::platform::set_window_visible(HWND.load(Ordering::Relaxed), true);
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.poll(ctx, true);
        }
    }

    fn rail(&mut self, ui: &mut egui::Ui) {
        ui.add_space(18.0);
        let (mark, _) = ui.allocate_exact_size(Vec2::new(34.0, 34.0), Sense::hover());
        theme::logo(ui.painter(), mark);
        ui.add_space(2.0);
        ui.label(
            RichText::new("ForwardClash")
                .font(heading(14.5))
                .color(TEXT),
        );
        ui.label(
            RichText::new("phone and PC")
                .font(body(11.0))
                .color(TEXT_MUTED),
        );
        ui.add_space(18.0);
        for (page, icon_kind, label) in [
            (Page::Home, Icon::Home, "Home"),
            (Page::Clipboard, Icon::Clipboard, "Clipboard"),
            (Page::Files, Icon::Files, "Files"),
            (Page::Photos, Icon::Image, "Photos"),
            (Page::Messages, Icon::Message, "Messages"),
            (Page::Alerts, Icon::Bell, "Notifications"),
            (Page::Calls, Icon::Phone, "Calls"),
            (Page::Settings, Icon::Settings, "Settings"),
        ] {
            if icon_button(ui, icon_kind, label, self.page == page).clicked() {
                self.page = page;
            }
            ui.add_space(2.0);
        }
        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            ui.add_space(14.0);
            for err in self.api.errors.iter().rev().take(2) {
                ui.add(egui::Label::new(RichText::new(err).font(body(10.5)).color(DANGER)).wrap());
            }
            ui.add_space(6.0);
            let status = self.status_line();
            chip(ui, &status.0, status.1, true);
        });
    }

    fn status_line(&self) -> (String, Color32) {
        let devices = &self.api.data.devices;
        let list = devices["devices"].as_array();
        let paired = list
            .map(|l| l.iter().filter(|d| d["paired"] == true).count())
            .unwrap_or(0);
        if paired > 0 {
            (format!("{paired} connected"), ACCENT)
        } else if list.is_some_and(|l| !l.is_empty()) {
            ("Phone visible".to_string(), WARN)
        } else {
            ("Waiting for phone".to_string(), TEXT_MUTED)
        }
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(self.page.title())
                        .font(heading(24.0))
                        .color(TEXT),
                );
                ui.label(
                    RichText::new(self.page.subtitle())
                        .font(body(12.0))
                        .color(TEXT_MUTED),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if pill_button(ui, "Refresh", PillKind::Ghost).clicked() {
                    self.poll(ui.ctx(), true);
                }
                ui.add_space(6.0);
                let mirror_kind = if self.page == Page::Home {
                    PillKind::Primary
                } else {
                    PillKind::Ghost
                };
                if pill_button(ui, "Mirror", mirror_kind).clicked() {
                    self.start_mirror();
                }
            });
        });
        ui.add_space(14.0);
        if let Some(text) = self.api.toast_text() {
            let text = text.to_string();
            chip(ui, &text, ACCENT, false);
        }
    }

    fn ring_phone(&mut self) {
        // A ring lasts twelve seconds. A repeat inside one second is a second
        // activation of the same press, not a second request.
        let body = serde_json::json!({ "deviceId": self.active_device });
        let key = format!("/api/phone/ring {body}");
        if !self
            .hold
            .allows(key, Duration::from_secs(1), Instant::now())
        {
            return;
        }
        self.api.post(Slot::Overview, "/api/phone/ring", body);
        self.api.notify("Ring requested");
    }

    fn start_mirror(&mut self) {
        // scrcpy needs a moment to take the screen. A second start inside five
        // seconds would open a second window for the same phone.
        let body = serde_json::json!({ "deviceId": self.active_device });
        let key = format!("/api/mirror {body}");
        if !self
            .hold
            .allows(key, Duration::from_secs(5), Instant::now())
        {
            return;
        }
        self.api.post(Slot::Overview, "/api/mirror", body);
        self.api.notify("Starting mirror");
    }

    fn body(&mut self, ui: &mut egui::Ui) {
        match self.page {
            Page::Home => panels::home(self, ui),
            Page::Clipboard => panels::clipboard(self, ui),
            Page::Files => panels::files(self, ui),
            Page::Photos => panels::photos(self, ui),
            Page::Messages => panels::messages(self, ui),
            Page::Alerts => panels::alerts(self, ui),
            Page::Calls => panels::calls(self, ui),
            Page::Settings => panels::settings(self, ui),
        }
    }
}

impl eframe::App for Desktop<'_> {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // The Windows event loop can defer destroying the HWND until the
        // next tray open. Remove it from the desktop before the loop parks.
        crate::platform::set_window_visible(HWND.load(Ordering::Relaxed), false);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frame(ctx);
    }
}

impl Desktop<'_> {
    /// One window frame. Kept apart from the eframe trait so tests can drive the
    /// real headings, panels and dispatch without a native frame.
    fn frame(&mut self, ctx: &egui::Context) {
        self.handle_window(ctx);
        if !self.fixed_scale {
            self.fixed_scale = true;
            let ppp = ctx.pixels_per_point();
            if ppp > 1.01 {
                // The toolkit reports the window size in device pixels while
                // also rendering at the monitor scale, which draws the layout
                // wider than the window. Normalise the scale once; the size is
                // corrected on the next frame when the scale has settled.
                ctx.set_zoom_factor(1.0 / ppp);
            }
        } else if !self.sized {
            self.sized = true;
            if ctx.pixels_per_point() <= 1.01 {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(1180.0, 780.0)));
            }
        }
        if self.api.pump() {
            ctx.request_repaint();
        }
        self.poll(ctx, false);
        if self.page == Page::Photos && !self.photos_loaded {
            self.refresh_photos();
        } else if self.page != Page::Photos && self.photos_loaded {
            self.photos_loaded = false;
        }

        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            let paths: Vec<String> = dropped
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            self.api.post(
                Slot::Files,
                "/api/outbox/stage",
                serde_json::json!({ "paths": paths }),
            );
            self.api
                .notify(format!("Sent {} item(s) to the phone", paths.len()));
            self.page = Page::Files;
        }
        self.drag_depth = ctx.input(|i| i.raw.hovered_files.len());

        let full = ctx.screen_rect();
        ambient(&ctx.layer_painter(egui::LayerId::background()), full);

        egui::SidePanel::left("rail")
            .exact_width(196.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(12, 15, 19, 150))
                    .inner_margin(egui::Margin::symmetric(14, 0))
                    .stroke(Stroke::new(1.0_f32, HAIRLINE_DIM)),
            )
            .show(ctx, |ui| self.rail(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(26, 0)))
            .show(ctx, |ui| {
                self.header(ui);
                egui::ScrollArea::vertical()
                    .id_salt("page-body")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.body(ui);
                        ui.add_space(26.0);
                    });
            });

        if self.drag_depth > 0 {
            let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("drop-veil"));
            let painter = ctx.layer_painter(layer);
            painter.rect_filled(full, 0.0, Color32::from_rgba_unmultiplied(9, 12, 15, 190));
            let card_rect = Rect::from_center_size(full.center(), Vec2::new(360.0, 140.0));
            painter.rect_filled(card_rect, CornerRadius::same(RADIUS), SURFACE);
            painter.rect_stroke(
                card_rect,
                CornerRadius::same(RADIUS),
                Stroke::new(1.5_f32, ACCENT_SOFT),
                StrokeKind::Inside,
            );
            painter.text(
                card_rect.center() - Vec2::new(0.0, 12.0),
                Align2::CENTER_CENTER,
                "Drop to send to your phone",
                heading(17.0),
                TEXT,
            );
            painter.text(
                card_rect.center() + Vec2::new(0.0, 14.0),
                Align2::CENTER_CENTER,
                "Files and folders land in the send folder",
                body(12.0),
                TEXT_MUTED,
            );
        }
    }
}

fn run_window(app: &Arc<App>, url: &str, active_device: &mut String) -> bool {
    WINDOW_RUNNING.store(true, Ordering::SeqCst);
    let meta = Meta {
        url: url.to_string(),
        token: app.token.clone(),
        port: app.port,
        inbox: app.inbox.to_string_lossy().into_owned(),
        outbox: app.outbox.to_string_lossy().into_owned(),
        data_dir: app.data_dir.to_string_lossy().into_owned(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([940.0, 640.0])
            .with_title("ForwardClash")
            .with_transparent(true)
            .with_visible(true),
        run_and_return: true,
        ..Default::default()
    };
    let started = std::sync::Arc::new(AtomicBool::new(false));
    let started_inside = started.clone();
    let result = eframe::run_native(
        "ForwardClash",
        options,
        Box::new(move |cc| {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(handle) = cc.window_handle() {
                if let RawWindowHandle::Win32(win) = handle.as_raw() {
                    HWND.store(win.hwnd.get(), Ordering::Relaxed);
                }
            }
            let _ = window_vibrancy::apply_acrylic(cc, Some((9, 12, 15, 168)));
            style(&cc.egui_ctx);
            *CONTEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(cc.egui_ctx.clone());
            started_inside.store(true, Ordering::Relaxed);
            Ok(Box::new(Desktop::new(meta, active_device)))
        }),
    );
    *CONTEXT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    HWND.store(0, Ordering::Relaxed);
    WINDOW_RUNNING.store(false, Ordering::SeqCst);
    result.is_ok() && started.load(Ordering::Relaxed)
}

fn style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(TEXT);
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.window_fill = Color32::TRANSPARENT;
    visuals.extreme_bg_color = Color32::from_rgba_unmultiplied(8, 10, 13, 200);
    visuals.faint_bg_color = Color32::from_rgba_unmultiplied(255, 255, 255, 8);
    visuals.widgets.noninteractive.bg_fill = Color32::TRANSPARENT;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, HAIRLINE);
    visuals.widgets.inactive.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 10);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, HAIRLINE);
    visuals.widgets.hovered.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 18);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_SOFT);
    visuals.widgets.active.bg_fill = ACCENT_DIM;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.selection.bg_fill = ACCENT_DIM;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.window_corner_radius = CornerRadius::same(RADIUS);
    visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 18],
        blur: 42,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };
    ctx.set_visuals(visuals);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(13.0));
        s.text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(12.5));
        s.text_styles
            .insert(egui::TextStyle::Small, FontId::proportional(11.0));
    });
}

// Shared helpers used by the panels.

pub fn text(ui: &mut egui::Ui, value: &str, size: f32, color: Color32) {
    ui.label(RichText::new(value).font(body(size)).color(color));
}

pub fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(title).font(heading(14.5)).color(TEXT));
    ui.add_space(6.0);
}

pub fn qr(painter: &egui::Painter, rect: Rect, payload: &str, tint: Color32) {
    let Ok(code) = qrcode::QrCode::new(payload.as_bytes()) else {
        return;
    };
    let width = code.width();
    painter.rect_filled(
        rect,
        CornerRadius::same(10),
        Color32::from_rgb(238, 244, 246),
    );
    let padding = 10.0;
    let inner = rect.shrink(padding);
    let cell = (inner.width() / width as f32).min(inner.height() / width as f32);
    let origin = Pos2::new(
        inner.left() + (inner.width() - cell * width as f32) / 2.0,
        inner.top() + (inner.height() - cell * width as f32) / 2.0,
    );
    for (index, color) in code.to_colors().into_iter().enumerate() {
        if color == qrcode::Color::Dark {
            let x = index % width;
            let y = index / width;
            let cell_rect = Rect::from_min_size(
                Pos2::new(origin.x + x as f32 * cell, origin.y + y as f32 * cell),
                Vec2::splat(cell + 0.4),
            );
            painter.rect_filled(cell_rect, 0.0, tint);
        }
    }
}

pub fn as_array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

pub fn as_str<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

pub fn bytes(size: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = size as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", size, UNITS[0])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    type Log = Arc<Mutex<Vec<(String, String, String)>>>;

    /// Loopback server that records every request it serves so a test can count
    /// what the window actually sent.
    fn counting_server() -> (u16, Log, mpsc::Sender<()>) {
        let server = tiny_http::Server::http(("127.0.0.1", 0)).unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let seen = log.clone();
        let (stop, stopped) = mpsc::channel::<()>();
        std::thread::spawn(move || loop {
            if stopped.try_recv().is_ok() {
                break;
            }
            let Ok(Some(mut request)) = server.recv_timeout(Duration::from_millis(50)) else {
                continue;
            };
            let mut body = String::new();
            let _ = request.as_reader().read_to_string(&mut body);
            seen.lock().unwrap_or_else(|e| e.into_inner()).push((
                request.method().as_str().to_string(),
                request.url().to_string(),
                body,
            ));
            let header =
                tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..])
                    .unwrap();
            let _ = request
                .respond(tiny_http::Response::from_string("{\"ok\":true}").with_header(header));
        });
        (port, log, stop)
    }

    fn posted(log: &Log, path: &str) -> Vec<String> {
        log.lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(method, url, _)| method == "POST" && url.contains(path))
            .map(|(_, _, body)| body.clone())
            .collect()
    }

    fn wait_for_posts(log: &Log, path: &str) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let posts = posted(log, path);
            if !posts.is_empty() || Instant::now() > deadline {
                return posts;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn raw() -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1180.0, 780.0))),
            ..Default::default()
        }
    }

    fn frame(app: &mut Desktop, ctx: &egui::Context, input: egui::RawInput) {
        let _ = ctx.run(input, |ctx| app.frame(ctx));
    }

    /// Presses a key and runs one settling frame, as a real keypress does.
    fn press(app: &mut Desktop, ctx: &egui::Context, key: egui::Key) {
        let mut input = raw();
        for pressed in [true, false] {
            input.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
        frame(app, ctx, input);
        frame(app, ctx, raw());
    }

    #[test]
    fn one_press_sends_one_mirror_and_a_repeat_is_held() {
        let (port, log, stop) = counting_server();
        let mut selected = "phone-b".to_string();
        let meta = Meta {
            url: format!("http://127.0.0.1:{port}"),
            token: "test-token".into(),
            port,
            inbox: String::new(),
            outbox: String::new(),
            data_dir: String::new(),
            version: "test".into(),
        };
        let mut app = Desktop::new(meta, &mut selected);
        let ctx = egui::Context::default();
        frame(&mut app, &ctx, raw());
        frame(&mut app, &ctx, raw());

        // Eight rail buttons come before Refresh and Mirror.
        for _ in 0..10 {
            press(&mut app, &ctx, egui::Key::Tab);
        }
        press(&mut app, &ctx, egui::Key::Enter);
        let mirrors = wait_for_posts(&log, "/api/mirror");
        assert_eq!(mirrors.len(), 1, "one press started {mirrors:?}");
        assert!(
            mirrors[0].contains("phone-b"),
            "mirror dropped the selected phone: {}",
            mirrors[0]
        );

        // The same activation delivered twice (held key, repeated screen reader
        // click) must not queue a second command.
        press(&mut app, &ctx, egui::Key::Enter);
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(
            posted(&log, "/api/mirror").len(),
            1,
            "a repeated activation started a second mirror"
        );

        // Ring shares the same hold, exercised without a simulated device row.
        app.ring_phone();
        app.ring_phone();
        let rings = wait_for_posts(&log, "/api/phone/ring");
        assert_eq!(
            rings.len(),
            1,
            "a repeated ring reached the server: {rings:?}"
        );
        assert!(
            rings[0].contains("phone-b"),
            "ring dropped the selected phone: {}",
            rings[0]
        );

        let _ = stop.send(());
    }
}
