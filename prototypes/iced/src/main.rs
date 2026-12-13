use iced::{
    widget::{column, container, row, Space},
    window, Color, Element, Subscription, Task,
};
use std::time::{Duration, Instant};

struct Probe {
    start: Instant,
    phase: f32,
    animate: bool,
}

#[derive(Debug, Clone)]
enum Event {
    Frame,
    Backdrop(Result<(), String>),
}

fn main() -> iced::Result {
    iced::application("Backdrop comparison", update, view)
        .window(window::Settings {
            size: iced::Size::new(640.0, 400.0),
            transparent: true,
            ..Default::default()
        })
        .style(|_, _| iced::application::Appearance {
            background_color: Color::TRANSPARENT,
            text_color: Color::WHITE,
        })
        .subscription(|p: &Probe| {
            if p.animate {
                iced::time::every(Duration::from_millis(16)).map(|_| Event::Frame)
            } else {
                Subscription::none()
            }
        })
        .run_with(|| {
            (
                Probe {
                    start: Instant::now(),
                    phase: 0.0,
                    animate: std::env::args().any(|a| a == "--animate"),
                },
                window::get_latest().then(|id| match id {
                    Some(id) => window::run_with_handle(id, |handle| {
                        Event::Backdrop(
                            window_vibrancy::apply_acrylic(handle, Some((16, 24, 32, 150)))
                                .map_err(|e| e.to_string()),
                        )
                    }),
                    None => Task::done(Event::Backdrop(Err("missing window".into()))),
                }),
            )
        })
}

fn update(p: &mut Probe, event: Event) {
    match event {
        Event::Frame => p.phase = 0.5 + 0.5 * p.start.elapsed().as_secs_f32().sin(),
        Event::Backdrop(Err(error)) => panic!("Backdrop failed: {error}"),
        Event::Backdrop(Ok(())) => (),
    }
}

fn view(p: &Probe) -> Element<'_, Event> {
    let card = container(Space::new(100, 80)).style(|_| {
        container::Style::default().background(Color::from_rgba8(91, 185, 179, 187.0 / 255.0))
    });
    column![
        Space::with_height(160),
        row![Space::with_width(40.0 + 400.0 * p.phase), card]
    ]
    .into()
}
