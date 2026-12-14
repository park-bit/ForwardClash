use slint::{winit_030::WinitWindowAccessor, ComponentHandle};

slint::slint! {
    export component Probe inherits Window {
        title: "Backdrop comparison";
        width: 640px;
        height: 400px;
        background: transparent;
        in property <float> phase;
        Rectangle {
            x: 40px + 400px * root.phase;
            y: 160px;
            width: 100px;
            height: 80px;
            background: #5bb9b3bb;
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let probe = Probe::new()?;
    probe.show()?;
    let weak = probe.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(16), move || {
        if let Some(probe) = weak.upgrade() {
            let result = probe.window().with_winit_window(|window| {
                window_vibrancy::apply_acrylic(window, Some((16, 24, 32, 150)))
            });
            if !matches!(result, Some(Ok(()))) {
                eprintln!("Could not apply backdrop: {result:?}");
                let _ = slint::quit_event_loop();
            }
        }
    });
    let timer = slint::Timer::default();
    if std::env::args().any(|a| a == "--animate") {
        let start = std::time::Instant::now();
        let weak = probe.as_weak();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(16),
            move || {
                if let Some(window) = weak.upgrade() {
                    window.set_phase(0.5 + 0.5 * start.elapsed().as_secs_f32().sin());
                }
            },
        );
    }
    slint::run_event_loop()?;
    Ok(())
}
