//! Every name the bridge reports (`known_methods`, `known_fns`) is one it answers: each builder
//! method is a method of some node, each value method of some value type, each function is
//! dispatched somewhere.

#![cfg(feature = "vm")]

mod common;

use egui_demo::EguiBackend;
use egui_demo::hot_egui::{
    FnM, NodeM, ValM, hot_call_fn, hot_node_arity, hot_node_call, hot_value_method,
};
use hot_ui::{Args, Ctx, HotPlace, HotVal, NodeCall, RtVal};

/// Runs `f` with a context whose window is a `Ui` of a headless frame.
fn with_ctx(f: impl FnOnce(&mut Ctx<'_, EguiBackend>)) {
    let backend = EguiBackend::current();
    let ctx = egui::Context::default();
    let mut f = Some(f);
    let out = ctx.run_ui(common::input(0, vec![]), |ui| {
        if let Some(f) = f.take() {
            let mut cx = ();
            let mut c = Ctx {
                window: Some(ui),
                cx: &mut cx,
                backend: &backend,
            };
            f(&mut c);
        }
    });
    common::frame_text_cheap(out);
}

/// A sample of each node kind, built through its constructor.
fn nodes(response: &egui::Response) -> Vec<(FnM, Vec<RtVal<EguiBackend>>)> {
    let s = || HotVal::str("x");
    let place = |v: HotVal| RtVal::MutRef(HotPlace::new(v));
    let data = |vals: Vec<HotVal>| vals.into_iter().map(RtVal::Data).collect::<Vec<_>>();
    let mut out: Vec<(FnM, Vec<RtVal<EguiBackend>>)> = vec![
        (
            FnM::CheckboxNew,
            vec![place(HotVal::Bool(true)), RtVal::Data(s())],
        ),
        (
            FnM::SliderNew,
            vec![
                place(HotVal::Int(1)),
                RtVal::Data(HotVal::range(HotVal::Int(0), HotVal::Int(9), true)),
            ],
        ),
        (FnM::DragValueNew, vec![place(HotVal::Float(1.0))]),
        (FnM::TextEditSingleline, vec![place(s())]),
        (FnM::WindowNew, data(vec![s()])),
        (FnM::PanelLeft, data(vec![s()])),
        (FnM::CentralPanelDefault, vec![]),
        (FnM::AreaNew, data(vec![HotVal::opaque(egui::Id::NULL)])),
        (FnM::ModalNew, data(vec![HotVal::opaque(egui::Id::NULL)])),
        (FnM::ComboBoxFromLabel, data(vec![s()])),
        (FnM::MenuBarNew, vec![]),
        (FnM::PopupMenu, data(vec![HotVal::opaque(response.clone())])),
    ];
    let owned: Vec<(FnM, Vec<HotVal>)> = vec![
        (FnM::ButtonNew, vec![s()]),
        (FnM::LabelNew, vec![s()]),
        (FnM::SeparatorDefault, vec![]),
        (FnM::SpinnerNew, vec![]),
        (FnM::ProgressBarNew, vec![HotVal::Float(0.5)]),
        (FnM::HyperlinkNew, vec![s()]),
        (FnM::LinkNew, vec![s()]),
        (FnM::RadioButtonNew, vec![HotVal::Bool(true), s()]),
        (FnM::FrameNew, vec![]),
        (FnM::ScrollAreaVertical, vec![]),
        (FnM::CollapsingHeaderNew, vec![s()]),
        (FnM::GridNew, vec![s()]),
    ];
    out.extend(owned.into_iter().map(|(f, v)| (f, data(v))));
    out
}

#[test]
fn every_builder_method_is_a_method_of_some_node() {
    with_ctx(|ctx| {
        let response = ctx.window.as_deref_mut().expect("a ui").label("x");
        for (name, m) in NodeM::NAMES.iter().zip(NodeM::ALL) {
            if matches!(m, NodeM::Ui | NodeM::Show | NodeM::ShowUnindented) {
                continue; // shown in the parity tests
            }
            let mut answered = false;
            for (ctor, args) in nodes(&response) {
                let Ok(RtVal::Node(mut node)) = hot_call_fn(ctor, &args[..], ctx) else {
                    panic!("{ctor:?} did not build a node");
                };
                // A method whose arity differs by node checks it in the node's own arm.
                let arity = hot_node_arity(*m).unwrap_or(0);
                let mut vals: Vec<RtVal<EguiBackend>> =
                    (0..arity).map(|_| RtVal::Data(HotVal::Int(0))).collect();
                match hot_node_call(&mut node, *m, name, &mut Args::from_vals(&mut vals), ctx) {
                    Err(e) if e.starts_with("unknown method") => {}
                    Ok(NodeCall::Applied) | Err(_) => answered = true,
                    Ok(_) => answered = true,
                }
            }
            assert!(answered, "no node answers `.{name}()`");
        }
    });
}

#[test]
fn every_value_method_is_a_method_of_some_value() {
    let samples = [
        HotVal::opaque(egui::RichText::new("x")),
        HotVal::opaque(egui::WidgetText::from("x")),
        HotVal::opaque(egui::Color32::RED),
        HotVal::opaque(egui::vec2(1.0, 2.0)),
        HotVal::opaque(egui::pos2(1.0, 2.0)),
        HotVal::opaque(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1.0, 1.0),
        )),
        HotVal::opaque(egui::Layout::default()),
        HotVal::opaque(egui::Align::Center),
        HotVal::opaque(egui::Id::NULL),
        HotVal::opaque(egui::IdSalt::new("x")),
        HotVal::opaque(egui::Sense::click()),
        HotVal::opaque(egui::Context::default()),
    ];
    with_ctx(|ctx| {
        for (name, _) in ValM::NAMES.iter().zip(ValM::ALL) {
            let mut answered = false;
            for v in &samples {
                let HotVal::Opaque(o) = v else { unreachable!() };
                for arity in 0..3 {
                    let args: Vec<RtVal<EguiBackend>> =
                        (0..arity).map(|_| RtVal::Data(HotVal::Int(0))).collect();
                    // An `Err` (wrong arguments) still means the type has the method.
                    if !matches!(hot_value_method(o, name, &args[..], ctx), Ok(None)) {
                        answered = true;
                    }
                }
            }
            assert!(answered, "no value type answers `.{name}()`");
        }
    });
}

#[test]
fn every_function_is_dispatched() {
    with_ctx(|ctx| {
        for (name, f) in FnM::NAMES.iter().zip(FnM::ALL) {
            let args: Vec<RtVal<EguiBackend>> = Vec::new();
            if let Err(e) = hot_call_fn(*f, &args[..], ctx) {
                assert!(
                    !e.contains("is not a value function"),
                    "`{name}` is not dispatched: {e}"
                );
            }
        }
    });
}

#[test]
fn reported_names_are_the_tables() {
    let backend = EguiBackend::current();
    let methods = hot_ui::UiBackend::known_methods(&backend);
    for name in [
        "label",
        "horizontal",
        "fill",
        "show",
        "clicked",
        "on_hover_text",
        "strong",
    ] {
        assert!(methods.contains(&name), "{name}");
    }
    let fns = hot_ui::UiBackend::known_fns(&backend);
    for name in ["Button::new", "vec2", "Color32::from_rgb", "Grid::new"] {
        assert!(fns.contains(&name), "{name}");
    }
    // Paths as the tables name them: the engine matches `egui::Button::new` by its end.
    assert!(!fns.contains(&"egui::Button::new"));
    let window = hot_ui::UiBackend::known_window_methods(&backend).expect("the `Ui` methods");
    assert!(window.contains(&"label") && !window.contains(&"clicked"));
    assert_eq!(hot_ui::UiBackend::window_type_name(&backend), "Ui");
}
