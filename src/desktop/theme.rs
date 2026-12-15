//! Palette and painting helpers for the native desktop window.
//!
//! One accent, a deep desaturated base, translucent surfaces, hairline inner
//! strokes, and two slow ambient blobs behind everything.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Mesh as _Mesh, Pos2, Rect, Stroke, StrokeKind, Ui,
    Vec2,
};

/// Translucent scrim so the acrylic backdrop stays visible behind the panels.
pub const SCRIM: Color32 = Color32::from_rgba_premultiplied(7, 9, 11, 168);
pub const SURFACE: Color32 = Color32::from_rgba_premultiplied(16, 18, 23, 214);
pub const SURFACE_SOFT: Color32 = Color32::from_rgba_premultiplied(13, 15, 19, 170);
pub const HAIRLINE: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 20);
pub const HAIRLINE_DIM: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 10);
pub const TEXT: Color32 = Color32::from_rgb(232, 239, 243);
pub const TEXT_DIM: Color32 = Color32::from_rgb(174, 186, 196);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(153, 168, 179);
pub const ACCENT: Color32 = Color32::from_rgb(231, 166, 196);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(243, 201, 220);
pub const ACCENT_INK: Color32 = Color32::from_rgb(43, 17, 25);
pub const ACCENT_STRONG: Color32 = Color32::from_rgb(180, 92, 126);
pub const ACCENT_DIM: Color32 = Color32::from_rgba_premultiplied(28, 20, 24, 31);
pub const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(83, 60, 71, 92);
pub const DANGER: Color32 = Color32::from_rgb(228, 119, 107);
pub const WARN: Color32 = Color32::from_rgb(226, 183, 106);

pub const RADIUS: u8 = 18;
pub const RADIUS_SMALL: u8 = 11;

pub fn heading(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// Fills the whole window with the base colour plus the two ambient blobs.
/// Static on purpose: an animated acrylic backdrop repaints the whole window
/// every frame and costs a core on integrated graphics.
pub fn ambient(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, 0.0, SCRIM);
    let w = rect.width().max(1.0);
    let h = rect.height().max(1.0);
    let a = Pos2::new(rect.left() + w * 0.30, rect.top() + h * 0.18);
    let b = Pos2::new(rect.left() + w * 0.78, rect.top() + h * 0.86);
    radial_blob(painter, a, w * 0.55, ACCENT, 26);
    radial_blob(painter, b, w * 0.45, ACCENT_STRONG, 20);
}

/// Draws the ForwardClash mark inside a square rect. Geometry comes from
/// `assets/brand/logo.svg` at a 512 grid.
pub fn logo(painter: &egui::Painter, rect: Rect) {
    let scale = rect.width() / 512.0;
    let radius = (96.0 * scale).round().clamp(2.0, 255.0) as u8;
    painter.rect_filled(rect, CornerRadius::same(radius), ACCENT);
    let p = |x: f32, y: f32| Pos2::new(rect.left() + x * scale, rect.top() + y * scale);
    let bar = |left: f32, top: f32, right: f32, bottom: f32| {
        Rect::from_min_max(p(left, top), p(right, bottom))
    };
    painter.rect_filled(bar(80.0, 160.0, 320.0, 224.0), 0, ACCENT_INK);
    painter.add(egui::Shape::convex_polygon(
        vec![p(320.0, 112.0), p(456.0, 192.0), p(320.0, 272.0)],
        ACCENT_INK,
        Stroke::NONE,
    ));
    painter.rect_filled(bar(192.0, 288.0, 432.0, 352.0), 0, ACCENT_INK);
    painter.add(egui::Shape::convex_polygon(
        vec![p(192.0, 240.0), p(56.0, 320.0), p(192.0, 400.0)],
        ACCENT_INK,
        Stroke::NONE,
    ));
}

pub fn radial_blob(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32, alpha: u8) {
    let mut mesh = _Mesh::default();
    let center_color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha);
    let edge = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);
    mesh.colored_vertex(center, center_color);
    let steps = 40;
    for i in 0..=steps {
        let angle = std::f32::consts::TAU * i as f32 / steps as f32;
        mesh.colored_vertex(center + Vec2::new(angle.cos(), angle.sin()) * radius, edge);
        if i > 0 {
            mesh.add_triangle(0, i as u32, i as u32 + 1);
        }
    }
    painter.add(mesh);
}

pub fn card<R>(
    ui: &mut Ui,
    fill: Color32,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(RADIUS))
        .stroke(Stroke::new(1.0_f32, HAIRLINE))
        .inner_margin(egui::Margin::same(16))
        .show(ui, add)
}

pub fn chip(ui: &mut Ui, text: &str, color: Color32, dot: bool) {
    let font = body(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), color);
    let pad = Vec2::new(10.0, 5.0);
    let width = galley.size().x + pad.x * 2.0 + if dot { 12.0 } else { 0.0 };
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(width, galley.size().y + pad.y * 2.0),
        egui::Sense::hover(),
    );
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(9),
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26),
    );
    let mut x = rect.left() + pad.x;
    if dot {
        ui.painter()
            .circle_filled(Pos2::new(x + 3.0, rect.center().y), 3.0, color);
        x += 12.0;
    }
    ui.painter().text(
        Pos2::new(x, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        font,
        color,
    );
}

pub fn separator(ui: &mut Ui) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, HAIRLINE_DIM);
}

pub fn key_value(ui: &mut Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(key).font(body(12.0)).color(TEXT_MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(egui::RichText::new(value).font(body(12.0)).color(TEXT_DIM));
        });
    });
}

/// All icons share one 24 unit grid and a 1.6 unit stroke.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Home,
    Message,
    Clipboard,
    Files,
    Phone,
    Bell,
    Image,
    Settings,
}

pub fn icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) / 24.0;
    let stroke = Stroke::new(1.6_f32 * s.max(0.5), color);
    let line = |a: Pos2, b: Pos2| painter.line_segment([a, b], stroke);
    let p = |x: f32, y: f32| Pos2::new(c.x + x * s, c.y + y * s);
    match icon {
        Icon::Home => {
            line(p(-8.0, -1.0), p(0.0, -8.0));
            line(p(0.0, -8.0), p(8.0, -1.0));
            line(p(-6.0, -1.5), p(-6.0, 8.0));
            line(p(6.0, -1.5), p(6.0, 8.0));
            line(p(-6.0, 8.0), p(6.0, 8.0));
        }
        Icon::Message => {
            painter.rect_stroke(
                Rect::from_center_size(c, Vec2::new(17.0 * s, 13.0 * s)),
                CornerRadius::same((4.0 * s) as u8),
                stroke,
                StrokeKind::Middle,
            );
            line(p(-5.0, 6.0), p(-6.0, 9.0));
        }
        Icon::Clipboard => {
            painter.rect_stroke(
                Rect::from_center_size(c + Vec2::new(0.0, 1.0 * s), Vec2::new(14.0 * s, 17.0 * s)),
                CornerRadius::same((3.0 * s) as u8),
                stroke,
                StrokeKind::Middle,
            );
            painter.rect_filled(
                Rect::from_center_size(c + Vec2::new(0.0, -8.0 * s), Vec2::new(8.0 * s, 4.0 * s)),
                CornerRadius::same(2),
                color,
            );
        }
        Icon::Files => {
            line(p(-8.0, -6.0), p(-2.0, -6.0));
            line(p(-2.0, -6.0), p(1.0, -3.0));
            line(p(1.0, -3.0), p(8.0, -3.0));
            line(p(-8.0, -6.0), p(-8.0, 7.0));
            line(p(-8.0, 7.0), p(8.0, 7.0));
            line(p(8.0, 7.0), p(8.0, -3.0));
        }
        Icon::Phone => {
            painter.rect_stroke(
                Rect::from_center_size(c, Vec2::new(10.0 * s, 18.0 * s)),
                CornerRadius::same((3.0 * s) as u8),
                stroke,
                StrokeKind::Middle,
            );
            line(p(-2.0, 6.0), p(2.0, 6.0));
        }
        Icon::Bell => {
            line(p(-7.0, 5.0), p(-5.0, 2.0));
            line(p(-5.0, 2.0), p(-5.0, -3.0));
            line(p(-5.0, -3.0), p(-3.0, -6.0));
            line(p(-3.0, -6.0), p(0.0, -7.0));
            line(p(0.0, -7.0), p(3.0, -6.0));
            line(p(3.0, -6.0), p(5.0, -3.0));
            line(p(5.0, -3.0), p(5.0, 2.0));
            line(p(5.0, 2.0), p(7.0, 5.0));
            line(p(-7.0, 5.0), p(7.0, 5.0));
            line(p(-2.0, 7.5), p(2.0, 7.5));
        }
        Icon::Image => {
            painter.rect_stroke(
                Rect::from_center_size(c, Vec2::new(18.0 * s, 15.0 * s)),
                CornerRadius::same((2.0 * s) as u8),
                stroke,
                StrokeKind::Middle,
            );
            painter.circle_stroke(c + Vec2::new(-4.0 * s, -3.0 * s), 1.8 * s, stroke);
            line(p(-8.0, 6.0), p(-2.0, 0.0));
            line(p(-2.0, 0.0), p(3.0, 5.0));
            line(p(3.0, 5.0), p(6.0, 2.0));
            line(p(6.0, 2.0), p(8.0, 4.0));
        }
        Icon::Settings => {
            painter.circle_stroke(c, 4.0 * s, stroke);
            painter.circle_stroke(c, 8.0 * s, stroke);
        }
    }
}

fn paint_focus(ui: &Ui, response: &egui::Response, radius: u8) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect,
            CornerRadius::same(radius),
            Stroke::new(2.0_f32, ACCENT),
            StrokeKind::Inside,
        );
    }
}

pub fn icon_button(ui: &mut Ui, icon_kind: Icon, label: &str, active: bool) -> egui::Response {
    let size = Vec2::new(ui.available_width(), 44.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let hovered = response.hovered();
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SMALL), ACCENT_DIM);
    } else if hovered {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(RADIUS_SMALL),
            Color32::from_rgba_unmultiplied(255, 255, 255, 12),
        );
    }
    let color = if active {
        ACCENT
    } else if hovered {
        TEXT
    } else {
        TEXT_DIM
    };
    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 22.0, rect.center().y),
        Vec2::splat(20.0),
    );
    icon(ui.painter(), icon_rect, icon_kind, color);
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, label));
    if !label.is_empty() {
        ui.painter().text(
            Pos2::new(rect.left() + 44.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            body(13.5),
            color,
        );
    }
    if active {
        let bar = Rect::from_min_size(
            Pos2::new(rect.left() - 12.0, rect.center().y - 9.0),
            Vec2::new(2.5, 18.0),
        );
        ui.painter().rect_filled(bar, CornerRadius::same(2), ACCENT);
    }
    paint_focus(ui, &response, RADIUS_SMALL);
    response
}

/// One selectable list row. The text is painted rather than laid out as labels
/// so the whole row is a single clickable widget.
pub fn row(ui: &mut Ui, title: &str, subtitle: &str, active: bool) -> egui::Response {
    let height = if subtitle.is_empty() { 38.0 } else { 48.0 };
    let size = Vec2::new(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let hovered = response.hovered();
    let fill = if active {
        ACCENT_DIM
    } else if hovered {
        Color32::from_rgba_unmultiplied(255, 255, 255, 16)
    } else {
        SURFACE_SOFT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(RADIUS_SMALL), fill);
    if active || hovered {
        painter.rect_stroke(
            rect,
            CornerRadius::same(RADIUS_SMALL),
            Stroke::new(1.0_f32, ACCENT_SOFT),
            StrokeKind::Inside,
        );
    }
    let left = rect.left() + 12.0;
    if subtitle.is_empty() {
        painter.text(
            Pos2::new(left, rect.center().y),
            Align2::LEFT_CENTER,
            title,
            body(12.5),
            if active { TEXT } else { TEXT_DIM },
        );
    } else {
        painter.text(
            Pos2::new(left, rect.top() + 7.0),
            Align2::LEFT_TOP,
            title,
            body(12.5),
            TEXT,
        );
        painter.text(
            Pos2::new(left, rect.top() + 24.0),
            Align2::LEFT_TOP,
            subtitle,
            body(11.0),
            TEXT_MUTED,
        );
    }
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, title));
    paint_focus(ui, &response, RADIUS_SMALL);
    response
}

pub fn pill_button(ui: &mut Ui, text: &str, kind: PillKind) -> egui::Response {
    let font = body(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), TEXT);
    let size = Vec2::new(galley.size().x + 30.0, 34.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let (fill, stroke_color, text_color) = match kind {
        PillKind::Primary => (ACCENT, ACCENT, ACCENT_INK),
        PillKind::Ghost => (Color32::TRANSPARENT, HAIRLINE, TEXT_DIM),
    };
    let hovered = response.hovered();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text));
    let hover_fill = match kind {
        PillKind::Primary => ACCENT_HOVER,
        PillKind::Ghost => Color32::from_rgba_unmultiplied(255, 255, 255, 18),
    };
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(9),
        if hovered { hover_fill } else { fill },
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(
            1.0_f32,
            if hovered && kind == PillKind::Ghost {
                ACCENT_SOFT
            } else {
                stroke_color
            },
        ),
        StrokeKind::Inside,
    );
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, text, font, text_color);
    paint_focus(ui, &response, 9);
    response
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PillKind {
    Primary,
    Ghost,
}

pub fn empty_state(ui: &mut Ui, title: &str, hint: &str) {
    ui.add_space(20.0);
    ui.vertical_centered(|ui| {
        ui.label(egui::RichText::new(title).font(body(14.0)).color(TEXT_DIM));
        ui.add_space(4.0);
        ui.label(egui::RichText::new(hint).font(body(12.0)).color(TEXT_MUTED));
    });
    ui.add_space(20.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, RawInput};

    #[test]
    fn keyboard_focus_is_visible_on_each_control_and_enter_activates_it() {
        let ctx = egui::Context::default();
        let frame = |key: Option<Key>, modifiers: Modifiers| {
            let mut input = RawInput {
                modifiers,
                ..Default::default()
            };
            if let Some(key) = key {
                for pressed in [true, false] {
                    input.events.push(Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers,
                    });
                }
            }
            let mut controls = Vec::new();
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    controls = vec![
                        icon_button(ui, Icon::Home, "Home", true),
                        row(ui, "Phone", "Connected", true),
                        pill_button(ui, "Mirror", PillKind::Primary),
                    ];
                });
            });
            let focused = controls.iter().position(|control| {
                output.shapes.iter().any(|shape| {
                    matches!(&shape.shape, egui::Shape::Rect(rect)
                        if rect.rect == control.rect && rect.stroke == Stroke::new(2.0_f32, ACCENT))
                })
            });
            (
                focused,
                controls.iter().position(|control| control.clicked()),
            )
        };
        frame(None, Modifiers::NONE);
        for expected in 0..3 {
            frame(Some(Key::Tab), Modifiers::NONE);
            assert_eq!(frame(None, Modifiers::NONE).0, Some(expected));
            assert_eq!(frame(Some(Key::Enter), Modifiers::NONE).1, Some(expected));
        }
        frame(Some(Key::Tab), Modifiers::SHIFT);
        assert_eq!(frame(None, Modifiers::NONE).0, Some(1));
    }
}
