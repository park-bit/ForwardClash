use eframe::egui;
use std::time::Instant;

struct Probe {
    start: Instant,
    animate: bool,
}

impl eframe::App for Probe {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let phase = if self.animate {
            ctx.request_repaint();
            0.5 + 0.5 * self.start.elapsed().as_secs_f32().sin()
        } else {
            0.0
        };
        let bounds = egui::Rect::from_min_size(
            egui::pos2(40.0 + 400.0 * phase, 160.0),
            egui::vec2(100.0, 80.0),
        );
        ctx.layer_painter(egui::LayerId::background()).rect_filled(
            bounds,
            0.0,
            egui::Color32::from_rgba_unmultiplied(91, 185, 179, 187),
        );
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([640.0, 400.0])
            .with_transparent(true),
        ..Default::default()
    };
    eframe::run_native(
        "Backdrop comparison",
        options,
        Box::new(|context| {
            window_vibrancy::apply_acrylic(context, Some((16, 24, 32, 150)))?;
            Ok(Box::new(Probe {
                start: Instant::now(),
                animate: std::env::args().any(|a| a == "--animate"),
            }))
        }),
    )
}
