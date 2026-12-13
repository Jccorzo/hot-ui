//! The embedded engine on its own (`hot-ui-vm`: no watcher, no registry, no file access): a view
//! given as source text is compiled by a `HotEngine`, rendered through the `GpuiBackend` that
//! `bind_gpui!` generates, clicked, and then replaced by an edited version of its source.

#![cfg(all(feature = "capture", feature = "hot-ui-vm"))]

use std::cell::RefCell;
use std::rc::Rc;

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
