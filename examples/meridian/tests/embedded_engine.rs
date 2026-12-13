//! The embedded engine on its own (`hot-ui-vm`: no watcher, no registry, no file access): a view
//! given as source text is compiled by a `HotEngine`, rendered through the `GpuiBackend` that
//! `bind_gpui!` generates, clicked, and then replaced by an edited version of its source. A
//! second view runs a window task (`window.spawn`) on GPUI's executor, driven by the test clock.

#![cfg(all(feature = "capture", feature = "hot-ui-vm"))]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Context, Entity, IntoElement, ParentElement as _,
    Point, Render, Styled as _, TestAppContext, Window, WindowBounds, WindowOptions, div, px, size,
};
use hot_ui::{EvalLimits, HotAction, HotCallback, HotEngine, HotVal, RtVal};
use meridian_showcase::hot_bridge::{GpuiBackend, vm_backend};
use meridian_showcase::init;

#[derive(Clone, Debug, PartialEq, HotAction)]
enum PanelAction {
    Pressed(i64),
}

/// The view as it is first written: a labelled button that reports its count.
const PANEL: &str = r#"
use gpui_kit::{div, App, Window};

struct Panel { title: String, count: i64 }

fn panel(props: Panel, on_action: UiCallback<PanelAction>, window: &mut Window, cx: &mut App) -> AnyElement {
    let n = props.count;
    div()
        .id("vm-panel")
        .test_support()
        .aria_label(format!("{} ({})", props.title, n))
        .p_2()
        .child(
            div()
                .id("vm-panel-button")
                .test_support()
                .aria_label("press")
                .child("Press")
                .on_click(move |_, window, cx| on_action.emit(PanelAction::Pressed(n), window, cx)),
        )
        .into_any_element()
}
"#;

struct Harness {
    engine: Rc<RefCell<HotEngine>>,
    backend: GpuiBackend,
    log: Rc<RefCell<Vec<PanelAction>>>,
    errors: Vec<String>,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let log = self.log.clone();
        let on_action =
            HotCallback::new(move |a: PanelAction, _w: &mut Window, _cx| log.borrow_mut().push(a));
        let props = HotVal::new_struct(
            "Panel",
            vec![
                ("title".into(), HotVal::str("Uplink")),
                ("count".into(), HotVal::Int(3)),
            ],
        );
        let args = vec![
            RtVal::Data(props),
            RtVal::Callback(on_action.erase()),
            RtVal::Window,
            RtVal::Cx,
        ];
        let engine = self.engine.borrow();
        let el = engine.render(
            &self.backend,
            "panel",
            "panel",
            args,
            None,
            Some(window),
            cx,
        );
        match el {
            Ok(el) => div().size_full().child(el),
            Err(d) => {
                self.errors.push(d.one_line());
                div().size_full()
            }
        }
    }
}

fn open(
    cx: &mut TestAppContext,
    engine: Rc<RefCell<HotEngine>>,
) -> (AnyWindowHandle, Entity<Harness>) {
    cx.executor().allow_parking();
    cx.update(init);
    cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(600.), px(400.)),
            })),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_, cx| {
            cx.new(|_| Harness {
                engine,
                backend: vm_backend(),
                log: Rc::default(),
                errors: Vec::new(),
            })
        })
        .expect("window opens")
    })
}

#[gpui_kit::test]
fn a_view_from_source_renders_handles_clicks_and_takes_edits(cx: &mut TestAppContext) {
    // With `hot-ui-vm` alone the registry is not compiled in: `#[hot_ui]` views are plain
    // functions. (The test also runs with `hot-ui`, where the engine works the same.)
    #[cfg(not(feature = "hot-ui"))]
    const {
        assert!(!hot_ui::IS_DEV)
    };
    let mut engine = HotEngine::new(EvalLimits::DEFAULT);
    engine
        .upsert_module("panel", PANEL)
        .expect("panel compiles");
    let engine = Rc::new(RefCell::new(engine));
    let (window, harness) = open(cx, engine.clone());

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("vm-panel").label(), Some("Uplink (3)"));
        window.click("vm-panel-button", cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert_eq!(
        *harness.read_with(cx, |h, _| h.log.borrow().clone()),
        vec![PanelAction::Pressed(3)]
    );

    // An edit: a new label and a different payload. A save with a syntax error is refused
    // and the running version stays.
    let broken = PANEL.replace(".p_2()", ".p_2(");
    assert!(engine.borrow_mut().upsert_module("panel", &broken).is_err());
    let edited = PANEL
        .replace(
            r#"format!("{} ({})", props.title, n)"#,
            r#"format!("{} now {}", props.title, n * 10)"#,
        )
        .replace("PanelAction::Pressed(n)", "PanelAction::Pressed(n * 10)");
    engine
        .borrow_mut()
        .upsert_module("panel", &edited)
        .expect("edited panel compiles");
    cx.update_window(window, |_, window, cx| {
        harness.update(cx, |_, cx| cx.notify());
        window.render_frame(cx);
        assert_eq!(window.find("vm-panel").label(), Some("Uplink now 30"));
        window.click("vm-panel-button", cx);
        window.render_frame(cx);
    })
    .unwrap();
    harness.read_with(cx, |h, _| {
        assert_eq!(
            *h.log.borrow(),
            vec![PanelAction::Pressed(3), PanelAction::Pressed(30)]
        );
        assert!(h.errors.is_empty(), "{:?}", h.errors);
    });
    assert!(engine.borrow_mut().take_callback_errors().is_empty());
}

/// A view whose click starts a window task: after a timer it counts the pass in keyed state and
/// reports it, inside `cx.update(|window, cx| ..)`.
const WINDOW_TASK_PANEL: &str = r#"
use gpui_kit::{div, App, Window};
use std::time::Duration;

struct Panel { title: String, count: i64 }

fn panel(props: Panel, on_action: UiCallback<PanelAction>, window: &mut Window, cx: &mut App) -> AnyElement {
    let passes = window.use_keyed_state("vm-passes", cx, |_, _| 0);
    let now = *passes.read(cx);
    div()
        .id("vm-panel-button")
        .test_support()
        .aria_label(format!("{} passes", now))
        .child("Start")
        .on_click(move |_, window, cx| {
            let passes = passes.clone();
            let report = on_action.clone();
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor().timer(Duration::from_millis(400)).await;
                    let _ = cx.update(|window, cx| {
                        let pass = passes.update(cx, |n, cx| {
                            *n += 1;
                            cx.notify();
                            *n
                        });
                        report.emit(PanelAction::Pressed(pass), window, cx);
                    });
                })
                .detach();
        })
        .into_any_element()
}
"#;

fn start_window_task(cx: &mut TestAppContext, window: AnyWindowHandle) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click("vm-panel-button", cx);
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_window_task_from_source_runs_after_its_timer_and_not_after_its_window_closed(
    cx: &mut TestAppContext,
) {
    let mut engine = HotEngine::new(EvalLimits::DEFAULT);
    engine
        .upsert_module("panel", WINDOW_TASK_PANEL)
        .expect("panel compiles");
    let engine = Rc::new(RefCell::new(engine));
    let (window, harness) = open(cx, engine.clone());
    let label = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.find("vm-panel-button").label().map(str::to_string)
        })
        .unwrap()
    };
    let reported = |cx: &mut TestAppContext| harness.read_with(cx, |h, _| h.log.borrow().clone());

    // Runs to its end once the timer fires.
    start_window_task(cx, window);
    assert_eq!(
        label(cx).as_deref(),
        Some("0 passes"),
        "the timer has not fired"
    );
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(label(cx).as_deref(), Some("1 passes"));
    assert_eq!(reported(cx), vec![PanelAction::Pressed(1)]);

    // The window closes while the next task waits: the task is cancelled and its step never
    // runs, and nothing is reported against the source.
    start_window_task(cx, window);
    cx.update_window(window, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(reported(cx), vec![PanelAction::Pressed(1)]);
    harness.read_with(cx, |h, _| assert!(h.errors.is_empty(), "{:?}", h.errors));
    assert!(engine.borrow_mut().take_callback_errors().is_empty());
}

/// Guest code asking GPUI's background executor for a timer.
const TIMER: &str = "
use std::time::Duration;
pub fn arm(cx: &mut App) -> i64 {
    let _timer = cx.background_executor().timer(Duration::from_millis(1));
    1
}";

fn arm(cx: &mut TestAppContext, engine: &HotEngine) -> Result<Option<String>, String> {
    cx.update(|cx| {
        engine
            .call(
                &vm_backend(),
                "timer",
                "arm",
                vec![RtVal::Cx],
                None,
                None,
                cx,
            )
            .map(|v| v.as_hot().map(|h| h.display()))
            .map_err(|d| d.one_line())
    })
}

#[gpui_kit::test]
fn the_embedder_decides_whether_guest_code_reaches_the_executor(cx: &mut TestAppContext) {
    cx.update(init);
    // Without a filter (as in 0.2.0) the context methods the bridge answers are reached.
    let mut open = HotEngine::with_config(EvalLimits::DEFAULT, hot_ui::CompileConfig::sandboxed());
    open.upsert_module("timer", TIMER).expect("compiles");
    assert_eq!(arm(cx, &open), Ok(Some("1".to_owned())));

    // With one, a refused method is a diagnostic at the call.
    let mut closed =
        HotEngine::with_config(EvalLimits::DEFAULT, hot_ui::CompileConfig::sandboxed());
    closed.set_context_filter(|_, method| method != "background_executor");
    closed.upsert_module("timer", TIMER).expect("compiles");
    let err = arm(cx, &closed).expect_err("refused");
    assert!(
        err.starts_with("timer.rs:4:18:")
            && err.contains("`cx.background_executor()` is not allowed"),
        "{err}"
    );
}

/// A task that spawns its successor, forever, and tasks that stay alive on a timer.
const TASKS: &str = "
use std::time::Duration;
fn next(cx: &mut App, n: i64) {
    cx.spawn(async move |cx| {
        let _ = cx.update(|cx| next(cx, n + 1));
    })
    .detach();
}
pub fn respawn(cx: &mut App) -> i64 { next(cx, 0); 0 }
fn paced(cx: &mut App, n: i64) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(1)).await;
        if n < 40 {
            let _ = cx.update(|cx| paced(cx, n + 1));
        }
    })
    .detach();
}
pub fn start_paced(cx: &mut App) -> i64 { paced(cx, 0); 0 }
// Two tasks that end on their first step: refused while two others are alive.
pub fn pair(cx: &mut App) -> i64 {
    for _ in 0..2 {
        cx.spawn(async move |cx| {}).detach();
    }
    2
}
pub fn sleepers(cx: &mut App) -> i64 {
    for _ in 0..3 {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(100)).await;
        })
        .detach();
    }
    3
}";

fn call_tasks(cx: &mut TestAppContext, engine: &HotEngine, f: &str) -> Result<i64, String> {
    cx.update(|cx| {
        engine
            .call(&vm_backend(), "tasks", f, vec![RtVal::Cx], None, None, cx)
            .map(|v| v.as_hot().and_then(HotVal::as_int).unwrap_or(-1))
            .map_err(|d| d.one_line())
    })
}

#[gpui_kit::test]
fn task_limits_hold_on_gpuis_executor(cx: &mut TestAppContext) {
    cx.update(init);
    let limits = EvalLimits::DEFAULT
        .with_max_task_chain(20)
        .with_max_live_tasks(2);
    let mut engine = HotEngine::new(limits);
    engine.upsert_module("tasks", TASKS).expect("compiles");

    // The chain of successors ends at its limit, with one diagnostic at the spawn.
    assert_eq!(call_tasks(cx, &engine, "respawn"), Ok(0));
    cx.run_until_parked();
    let errors: Vec<String> = engine
        .take_callback_errors()
        .iter()
        .map(|d| d.one_line())
        .collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("tasks.rs:4:5:") && errors[0].contains("task chain"),
        "{errors:?}"
    );

    // Two tasks wait on their timers; the third spawn is refused while they live.
    let err = call_tasks(cx, &engine, "sleepers").expect_err("the third is refused");
    assert!(err.contains("live tasks"), "{err}");
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    let err = call_tasks(cx, &engine, "sleepers").expect_err("two at most again");
    assert!(err.contains("live tasks"), "{err}");
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();

    // A loop paced by GPUI's timer is never counted as a chain: it runs past the limit of 20.
    assert_eq!(call_tasks(cx, &engine, "start_paced"), Ok(0));
    for _ in 0..25 {
        cx.executor().advance_clock(Duration::from_millis(1));
        cx.run_until_parked();
    }
    let err = call_tasks(cx, &engine, "pair").expect_err("the loop is still alive");
    assert!(err.contains("live tasks"), "{err}");
    cx.run_until_parked();
    for _ in 0..20 {
        cx.executor().advance_clock(Duration::from_millis(1));
        cx.run_until_parked();
    }
    let errors: Vec<String> = engine
        .take_callback_errors()
        .iter()
        .map(|d| d.one_line())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        call_tasks(cx, &engine, "pair"),
        Ok(2),
        "the loop ended by itself"
    );
}
