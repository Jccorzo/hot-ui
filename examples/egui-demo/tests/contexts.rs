//! The bridge with more than one context, or one context in unusual hands: a clone, two
//! threads in turn, a context run inside another's frame, and a panic in compiled code the
//! view called while the bridge was in the middle of a call.

#![cfg(feature = "vm")]

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};

use egui_demo::EguiBackend;
use hot_ui::{HotEngine, HotVal, RtVal};

const COUNTER: &str = "pub fn count(ui: &mut egui::Ui) -> i64 {\n\
    let n = hot_state(ui, \"n\", 0);\n\
    set_hot_state(ui, \"n\", n + 1);\n\
    ui.label(format!(\"n {n}\"));\n\
    n\n\
}\n\
pub fn boom_inside(ui: &mut egui::Ui) {\n\
    let n = hot_state(ui, \"n\", 0);\n\
    ui.horizontal(|ui| {\n\
        egui::Window::new(\"w\").show(ui.ctx(), |ui| {\n\
            ui.label(format!(\"{n}\"));\n\
            boom(ui);\n\
        });\n\
    });\n\
}\n";

fn engine() -> HotEngine {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine.upsert_module("m", COUNTER).unwrap();
    engine
}

/// One frame of `count` on `ctx`; the count it saw.
fn count(engine: &HotEngine, ctx: &egui::Context, frame: usize) -> i64 {
    let backend = EguiBackend::current();
    let mut n = None;
    let out = ctx.run_ui(common::input(frame, vec![]), |ui| {
        n = Some(match backend.run_view(engine, "m", "count", ui, vec![]) {
            Ok(HotVal::Int(n)) => n,
            Ok(other) => panic!("count gave {other:?}"),
            Err(d) => panic!("{}", d.one_line()),
        });
    });
    common::frame_text_cheap(out);
    n.unwrap()
}

/// A clone of a context is the same context: the same values.
#[test]
fn a_cloned_context_shares_its_values() {
    let engine = engine();
    let a = egui::Context::default();
    assert_eq!(count(&engine, &a, 0), 0);
    let b = a.clone();
    assert_eq!(count(&engine, &b, 1), 1);
    assert_eq!(count(&engine, &a, 2), 2);
}

/// One context run from one thread, then another. Interpreted values (`HotVal`, `Rc`-based)
/// cannot cross threads, so each thread has its own store: the second thread starts from the
/// `init` values (and the bridge says so once on stderr). The pass tracking and the bridge
/// itself work on both.
#[test]
fn a_context_used_from_two_threads_in_turn_has_a_store_on_each() {
    let ctx = egui::Context::default();
    let first = {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let engine = engine();
            (0..3).map(|i| count(&engine, &ctx, i)).collect::<Vec<_>>()
        })
        .join()
        .unwrap()
    };
    assert_eq!(first, [0, 1, 2]);
    let second = {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let engine = engine();
            (3..5).map(|i| count(&engine, &ctx, i)).collect::<Vec<_>>()
        })
        .join()
        .unwrap()
    };
    assert_eq!(second, [0, 1]);
}

/// A context run inside another's frame: each keeps its own values, and both frames end.
#[test]
fn a_context_run_inside_another_frame() {
    let engine = engine();
    let backend = EguiBackend::current();
    let (outer, inner) = (egui::Context::default(), egui::Context::default());
    let mut seen = Vec::new();
    for frame in 0..3 {
        let out = outer.run_ui(common::input(frame, vec![]), |ui| {
            let a = backend.run_view(&engine, "m", "count", ui, vec![]).unwrap();
            let mut b = None;
            for _ in 0..2 {
                let out = inner.run_ui(common::input(frame, vec![]), |ui| {
                    b = Some(backend.run_view(&engine, "m", "count", ui, vec![]).unwrap());
                });
                common::frame_text_cheap(out);
            }
            let c = backend.run_view(&engine, "m", "count", ui, vec![]).unwrap();
            seen.push((a.as_int(), b.and_then(|b| b.as_int()), c.as_int()));
        });
        common::frame_text_cheap(out);
    }
    // The outer view counts twice a frame, the inner one twice a frame, apart.
    assert_eq!(
        seen,
        [
            (Some(0), Some(1), Some(1)),
            (Some(2), Some(3), Some(3)),
            (Some(4), Some(5), Some(5)),
        ]
    );
}

static BOOM: AtomicBool = AtomicBool::new(false);

/// A compiled function the view calls panics while the bridge is inside `ui.horizontal`, a
/// `Window`, after `hot_state`: the frame unwinds. egui itself refuses the context whose pass
/// unwound (its root `Ui` stays borrowed: "Context::root_ui was called while the root Ui was
/// already borrowed"), compiled or not; the bridge holds nothing: another context, its
/// state, windows, and the backend work, on the same thread.
#[test]
fn a_panic_in_compiled_code_leaves_the_bridge_usable() {
    egui_demo::register_host_setup(|table| {
        table.register_fn("boom", |_args, _ctx| {
            if BOOM.load(Ordering::SeqCst) {
                panic!("boom");
            }
            Ok(RtVal::Data(HotVal::Unit))
        });
    });
    let engine = engine();
    let ctx = egui::Context::default();
    assert_eq!(count(&engine, &ctx, 0), 0);
    BOOM.store(true, Ordering::SeqCst);
    let unwound = catch_unwind(AssertUnwindSafe(|| {
        let backend = EguiBackend::current();
        let _ = ctx.run_ui(common::input(1, vec![]), |ui| {
            let _ = backend.run_view(&engine, "m", "boom_inside", ui, vec![]);
        });
    }));
    assert!(unwound.is_err(), "the host function did not panic");
    BOOM.store(false, Ordering::SeqCst);
    let other = egui::Context::default();
    assert_eq!(count(&engine, &other, 0), 0);
    assert_eq!(count(&engine, &other, 1), 1);
    let backend = EguiBackend::current();
    let out = other.run_ui(common::input(2, vec![]), |ui| {
        backend
            .run_view(&engine, "m", "boom_inside", ui, vec![])
            .unwrap_or_else(|d| panic!("{}", d.one_line()));
    });
    common::frame_text_cheap(out);
    assert_eq!(count(&engine, &other, 3), 2);
}
