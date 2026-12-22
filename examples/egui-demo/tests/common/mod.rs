//! Headless egui frames, and running a view compiled or interpreted in them.

#![allow(dead_code)]

use egui::{Context, Event, PointerButton, Pos2, RawInput, Rect, Ui, pos2, vec2};
#[cfg(feature = "vm")]
use egui_demo::EguiBackend;
#[cfg(feature = "vm")]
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
#[cfg(feature = "vm")]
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

/// One step of a scripted interaction, resolved against the frame before it.
#[derive(Clone, Debug)]
pub enum Step {
    /// A frame without input.
    Idle,
    /// Click the middle of the first text painted as this.
    ClickText(&'static str),
    /// Click at a point.
    ClickAt(Pos2),
    /// Drag from `from` to `to` (relative to the left middle of the text), over a few frames.
    DragFromText(&'static str, egui::Vec2, egui::Vec2),
    /// Click at the x of the right edge of the first text plus `dx`, the y of the second's
    /// middle (a button without text, such as a window's close button).
    ClickRightOf(&'static str, &'static str, f32),
    /// Type text (into the focused widget).
    Type(&'static str),
}

/// Every text egui painted in `shapes`, with where its galley sits.
pub fn painted_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Rect)> {
    fn walk(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(t) => out.push((
                t.galley.text().to_string(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for s in shapes {
        walk(&s.shape, &mut out);
    }
    out
}

fn find_text(texts: &[(String, Rect)], text: &str) -> Rect {
    texts
        .iter()
        .find(|(t, _)| t == text)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| {
            panic!(
                "no text {text:?} painted; painted: {:?}",
                texts.iter().map(|(t, _)| t).collect::<Vec<_>>()
            )
        })
}

/// Runs `view` through `steps` in one headless context, each step's events placed by the
/// frame before it; returns every frame's text and the view's value on each.
pub fn drive<T>(steps: &[Step], mut view: impl FnMut(&mut Ui) -> T) -> (Vec<String>, Vec<T>) {
    let ctx = Context::default();
    let mut frames = Vec::new();
    let mut values = Vec::new();
    let mut texts: Vec<(String, Rect)> = Vec::new();
    let mut i = 0;
    let mut frame = |events: Vec<Event>,
                     frames: &mut Vec<String>,
                     values: &mut Vec<T>,
                     texts: &mut Vec<(String, Rect)>| {
        let mut last = None;
        let out = ctx.run_ui(input(i, events), |ui| last = Some(view(ui)));
        i += 1;
        *texts = painted_texts(&out.shapes);
        frames.push(frame_text(out));
        values.push(last.expect("the view ran"));
    };
    frame(vec![], &mut frames, &mut values, &mut texts);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    for step in steps {
        let batches: Vec<Vec<Event>> = match step {
            Step::Idle => vec![vec![]],
            Step::ClickText(t) => {
                let at = find_text(&texts, t).center();
                click_at(at).into_iter().skip(1).collect()
            }
            Step::ClickAt(at) => click_at(*at).into_iter().skip(1).collect(),
            Step::ClickRightOf(x_of, y_of, dx) => {
                let at = Pos2::new(
                    find_text(&texts, x_of).right() + dx,
                    find_text(&texts, y_of).center().y,
                );
                click_at(at).into_iter().skip(1).collect()
            }
            Step::DragFromText(t, from, to) => {
                let r = find_text(&texts, t);
                let base = r.left_center();
                let (a, b) = (base + *from, base + *to);
                let mid = a + (b - a) * 0.5;
                vec![
                    vec![Event::PointerMoved(a)],
                    vec![button(a, true)],
                    vec![Event::PointerMoved(mid)],
                    vec![Event::PointerMoved(b)],
                    vec![button(b, false)],
                    vec![],
                ]
            }
            Step::Type(s) => vec![vec![Event::Text(s.to_string())], vec![]],
        };
        for events in batches {
            frame(events, &mut frames, &mut values, &mut texts);
        }
    }
    (frames, values)
}

/// A view body: a name, its source and itself compiled.
pub type Body = (&'static str, &'static str, fn(&mut Ui));

/// `name => |ui| { .. }` items: the name, the body's source and the body compiled.
macro_rules! bodies {
    ($( $name:literal => |$ui:ident| { $($body:tt)* } ),* $(,)?) => {
        &[ $( ($name, stringify!($($body)*), |$ui: &mut egui::Ui| { $($body)* }) ),* ]
    };
}
#[allow(unused_imports)]
pub(crate) use bodies;

/// Views that trip a `debug_assert!` of egui's and nothing more: with the assertions off, egui
/// draws them.
#[allow(deprecated)]
pub const DEBUG_ONLY: &[Body] = bodies![
    "a negative size" => |ui| { ui.set_min_width(-1.0); ui.label("a"); },
    "a negative maximum" => |ui| { ui.set_max_width(-20.0); ui.label("a"); },
    "a negative allocation" => |ui| { ui.allocate_space(egui::vec2(-1.0, 10.0)); ui.label("a"); },
    "add_space in a grid" => |ui| {
        egui::Grid::new("g").show(ui, |ui| { ui.label("a"); ui.add_space(4.0); ui.label("b"); });
    },
    "a union across layers" => |ui| {
        let a = ui.label("a");
        let r = egui::Area::new(egui::Id::new("area")).show(ui.ctx(), |ui| { ui.label("in"); });
        let _ = a.union(r.response);
    },
    "a hundred decimals" => |ui| {
        let mut v = 0.5;
        ui.add(egui::DragValue::new(&mut v).fixed_decimals(100));
    },
    "a negative factor" => |ui| {
        ui.colored_label(egui::Color32::RED.gamma_multiply(-1.0), "a");
    },
    "two grids right to left" => |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            egui::Grid::new("o").show(ui, |ui| {
                egui::Grid::new("i").show(ui, |ui| { ui.label("c"); });
            });
        });
    },
    "one id on two layers" => |ui| {
        egui::Window::new("w").show(ui.ctx(), |ui| { ui.label("a"); });
        egui::Window::new("w").order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| { ui.label("b"); });
    },
    "no maximum width, centered" => |ui| {
        ui.vertical_centered(|ui| { ui.set_max_width(f32::INFINITY); ui.separator(); ui.label("c"); });
    },
];
