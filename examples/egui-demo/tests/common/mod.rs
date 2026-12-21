//! Headless egui frames, and running a view compiled or interpreted in them.

#![allow(dead_code)]

use egui::{Context, Event, PointerButton, Pos2, RawInput, Rect, Ui, pos2, vec2};
use egui_demo::EguiBackend;
use hot_ui::{HotEngine, HotVal};

/// The input of frame `i`: a fixed screen and clock, plus `events`.
pub fn input(i: usize, events: Vec<Event>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
        time: Some(i as f64 / 60.0),
        predicted_dt: 1.0 / 60.0,
        events,
        ..Default::default()
    }
}

/// Frames that move the pointer to `at`, press, and release there (a click on frame 2).
pub fn click_at(at: Pos2) -> Vec<Vec<Event>> {
    let press = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    vec![
        vec![],
        vec![Event::PointerMoved(at)],
        vec![press(true)],
        vec![press(false)],
        vec![],
    ]
}

/// What egui produced in one frame, as text: the painted shapes and the platform output.
pub fn frame_text(out: egui::FullOutput) -> String {
    let mut out = out;
    out.textures_delta.clear();
    let p = &out.platform_output;
    format!(
        "{:#?}\ncommands {:?}\ncursor {:?}\nevents {:?}\npasses {}\ndiscards {:?}",
        out.shapes,
        p.commands,
        p.cursor_icon,
        p.events,
        p.num_completed_passes,
        p.request_discard_reasons.len(),
    )
}

/// Runs `view` in fresh headless frames, one per entry of `events`; returns what each frame
/// produced and what the view returned on each.
pub fn run<T>(events: &[Vec<Event>], mut view: impl FnMut(&mut Ui) -> T) -> (Vec<String>, Vec<T>) {
    let ctx = Context::default();
    let mut frames = Vec::new();
    let mut values = Vec::new();
    for (i, ev) in events.iter().enumerate() {
        let mut last = None;
        let out = ctx.run_ui(input(i, ev.clone()), |ui| {
            last = Some(view(ui));
        });
        frames.push(frame_text(out));
        values.push(last.expect("the view ran"));
    }
    (frames, values)
}

/// Runs `module::function` on the engine as an egui view with `args`.
pub fn interpreted<'a>(
    engine: &'a HotEngine,
    backend: &'a EguiBackend,
    module: &'a str,
    function: &'a str,
    args: Vec<HotVal>,
) -> impl FnMut(&mut Ui) -> HotVal + 'a {
    move |ui| match backend.run_view(engine, module, function, ui, args.clone()) {
        Ok(v) => v,
        Err(d) => panic!("{module}::{function} failed: {}", d.one_line()),
    }
}

/// Asserts the frames are equal, showing the first difference.
pub fn assert_same_frames(name: &str, compiled: &[String], interp: &[String]) {
    assert_eq!(compiled.len(), interp.len());
    for (i, (a, b)) in compiled.iter().zip(interp).enumerate() {
        if a != b {
            let line = a
                .lines()
                .zip(b.lines())
                .position(|(x, y)| x != y)
                .unwrap_or(0);
            let show = |s: &str| {
                s.lines()
                    .skip(line.saturating_sub(8))
                    .take(16)
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            panic!(
                "{name}: frame {i} differs at line {line}\n--- compiled ---\n{}\n--- interpreted ---\n{}",
                show(a),
                show(b)
            );
        }
    }
}

/// The center of the screen's top-left area where the first widget sits.
pub fn first_widget_center() -> Pos2 {
    pos2(20.0, 15.0)
}

/// Drops a frame's output without formatting it.
pub fn frame_text_cheap(out: egui::FullOutput) {
    let mut out = out;
    out.textures_delta.clear();
}
