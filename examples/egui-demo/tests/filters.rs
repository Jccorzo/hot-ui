//! An embedder's filters reach every entry point of the egui bridge: each `ui.` method (the
//! view's `ui` and a child `ui` of a closure) through `HotEngine::set_context_filter`, and
//! values' methods, constructors, `hot_state`, builder methods and the `Context` a view gets
//! from `ui.ctx()` through `HotEngine::set_outside_filter`. Each thing guest code can make
//! the host do outside the UI is refusable:
//!
//! | effect | reached by | refused by |
//! |---|---|---|
//! | open a URL (when the user clicks) | `ui.hyperlink`, `ui.hyperlink_to` | context filter (`Window`, the method) |
//! | open a URL (when the user clicks) | `Hyperlink::new`, `Hyperlink::from_label_and_url` | outside filter (`Function`) |
//! | ask for a repaint | `ctx.request_repaint()` | outside filter (`ValueMethod { "Context", .. }`); `ui.ctx` by the context filter |
//! | change the mouse cursor | `response.on_hover_cursor(..)` | outside filter (`ValueMethod { "Response", .. }`) |
//! | move keyboard focus, scroll | `response.request_focus()`, `.surrender_focus()`, `.scroll_to_me(..)` | outside filter (`ValueMethod`) |
//! | keep values in the context's memory | `hot_state`, `set_hot_state` | outside filter (`Function`) |
//! | show windows and areas on the context | `Window::new`, `Area::new`, `Modal::new`, `Panel::*` | outside filter (`Function`) |
//!
//! The bridge binds no clipboard write, no viewport command, no `ctx.memory_mut`/`data_mut`,
//! no `open_url`/`copy_text` call and no style change on the context: guest code reaches the
//! clipboard only as the user does (copying from a selectable label or a text edit).

#![cfg(feature = "vm")]

mod common;

use egui_demo::EguiBackend;
use egui_demo::hot_egui::UiM;
use hot_ui::{ContextKind, HotDiagnostic, HotEngine, OutsideItem};

/// Runs `body` as the body of `fn v(ui: &mut egui::Ui)` with `engine`'s filters; its result.
fn run(engine: &mut HotEngine, body: &str) -> Result<(), HotDiagnostic> {
    let src = format!("use egui::*;\npub fn v(ui: &mut egui::Ui) {{\n{body}\n}}\n");
    engine.upsert_module("m", &src).unwrap();
    let backend = EguiBackend::current();
    let mut result = None;
    let ctx = egui::Context::default();
    let out = ctx.run_ui(common::input(0, vec![]), |ui| {
        result = Some(backend.run_view(engine, "m", "v", ui, vec![]).map(|_| ()));
    });
    common::frame_text(out);
    result.unwrap()
}

fn refused(engine: &mut HotEngine, body: &str) -> HotDiagnostic {
    match run(engine, body) {
        Ok(()) => panic!("`{body}` ran, the filter refuses it"),
        Err(d) => d,
    }
}

/// Every `ui.` method, called on the view's `ui` and on a closure's child `ui`, is asked of
/// the context filter, with the arguments not looked at.
#[test]
fn every_ui_method_goes_through_the_context_filter() {
    let mut missed = Vec::new();
    for name in UiM::NAMES {
        if *name == "horizontal" {
            continue;
        }
        let refused_name = name.to_string();
        let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
        engine
            .set_context_filter(move |kind, m| !(kind == ContextKind::Window && m == refused_name));
        for body in [
            format!("ui.{name}();"),
            format!("ui.horizontal(|ui| {{ ui.{name}(); }});"),
        ] {
            match run(&mut engine, &body) {
                Err(d) if d.message.contains("is not allowed") => {}
                other => missed.push(format!("{body}: {other:?}")),
            }
        }
    }
    assert!(missed.is_empty(), "not refused:\n{}", missed.join("\n"));
}

/// A refused method is not offered as a "did you mean" hint.
#[test]
#[ignore = "engine: the hint for an unknown window method comes from `known_window_methods`, unfiltered"]
fn a_refused_method_is_not_a_hint() {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine.set_context_filter(|kind, m| !(kind == ContextKind::Window && m == "hyperlink"));
    let d = refused(&mut engine, "ui.hyperlnk(\"https://example.com\");");
    let hint = d.hint.unwrap_or_default();
    assert!(!hint.contains("hyperlink"), "hint {hint:?}");
}

/// The refusal names the receiver as written (`ui`), not the engine's word for it.
#[test]
#[ignore = "engine: the refusal says `window.label()` for `ui.label()`"]
fn a_refusal_names_the_ui() {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine.set_context_filter(|kind, m| !(kind == ContextKind::Window && m == "label"));
    let d = refused(&mut engine, "ui.label(\"x\");");
    assert!(d.message.contains("`ui.label()`"), "{}", d.message);
}

/// What the outside filter is asked for each entry point, and that refusing it makes the call
/// a diagnostic.
#[test]
fn every_outside_effect_is_refusable() {
    for (body, what) in [
        (
            "Hyperlink::new(\"https://example.com\");",
            "Function Hyperlink::new",
        ),
        (
            "ui.add(Hyperlink::from_label_and_url(\"x\", \"https://example.com\"));",
            "Function Hyperlink::from_label_and_url",
        ),
        (
            "ui.ctx().request_repaint();",
            "ValueMethod Context.request_repaint",
        ),
        (
            "ui.label(\"x\").on_hover_cursor(CursorIcon::Grab);",
            "ValueMethod Response.on_hover_cursor",
        ),
        (
            "ui.label(\"x\").request_focus();",
            "ValueMethod Response.request_focus",
        ),
        (
            "ui.label(\"x\").scroll_to_me(None);",
            "ValueMethod Response.scroll_to_me",
        ),
        ("let n = hot_state(ui, \"n\", 0);", "Function hot_state"),
        ("set_hot_state(ui, \"n\", 1);", "Function set_hot_state"),
        (
            "Window::new(\"w\").show(ui.ctx(), |ui| { ui.label(\"x\"); });",
            "Function Window::new",
        ),
        (
            "Area::new(Id::new(\"a\")).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
            "Function Area::new",
        ),
        ("ui.add(Button::new(\"x\").small());", "ElementMethod small"),
        (
            "let c = Color32::RED.gamma_multiply(0.5);",
            "ValueMethod Color32.gamma_multiply",
        ),
    ] {
        let target = what.to_string();
        let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
        run(&mut engine, body)
            .unwrap_or_else(|d| panic!("`{body}` fails unfiltered: {}", d.one_line()));
        let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
        engine.set_outside_filter(move |item| describe(item) != target);
        let d = refused(&mut engine, body);
        assert!(
            d.message.contains("unknown"),
            "`{body}` refused as {what}: {}",
            d.message
        );
    }
}

/// `ui.ctx()` itself is a window method: refused, the view has no `Context` to reach.
#[test]
fn the_context_of_a_ui_is_refusable() {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine.set_context_filter(|kind, m| !(kind == ContextKind::Window && m == "ctx"));
    let d = refused(&mut engine, "ui.ctx().request_repaint();");
    assert!(d.message.contains("is not allowed"), "{}", d.message);
}

/// The item as `Kind path` (`Function Hyperlink::new`), or `Kind Type.method`.
fn describe(item: OutsideItem<'_>) -> String {
    let path = |p: &[String]| {
        let p: Vec<&str> = p
            .iter()
            .map(String::as_str)
            .filter(|s| *s != "egui")
            .collect();
        p.join("::")
    };
    match item {
        OutsideItem::Function { path: p, .. } => format!("Function {}", path(p)),
        OutsideItem::Value { path: p, .. } => format!("Value {}", path(p)),
        OutsideItem::ElementMethod(m) => format!("ElementMethod {m}"),
        OutsideItem::HostMethod { type_name, method } => format!("HostMethod {type_name}.{method}"),
        OutsideItem::ValueMethod { type_name, method } => {
            format!("ValueMethod {type_name}.{method}")
        }
        OutsideItem::Field { type_name, field } => format!("Field {type_name}.{field}"),
        OutsideItem::BinOp { op, lhs, rhs } => format!("BinOp {lhs} {op:?} {rhs}"),
        _ => format!("{item:?}"),
    }
}
