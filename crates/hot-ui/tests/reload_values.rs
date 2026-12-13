//! Values that outlive a reload: keyed state whose type changed, props built by compiled code
//! with an older layout, and closures created by the version before the reload.

#![cfg(feature = "dev")]

use hot_ui::{EvalLimits, HotAction, HotCallback, HotEngine, HotRegistry, HotValue, RtVal};

mod common;
use common::*;

static REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

type NumCallback = HotCallback<Act, FakeWindow, FakeCx>;

#[derive(Clone, Debug, PartialEq, HotAction)]
enum Act {
    Go(i64),
}

#[derive(Clone, Debug, PartialEq, HotValue)]
struct Props {
    title: String,
}

#[hot_ui::hot_ui]
fn meter(
    props: &Props,
    on_action: NumCallback,
    _window: &mut FakeWindow,
    _cx: &mut FakeCx,
) -> FakeElement {
    let _ = on_action;
    div().child(props.title.clone()).into_any_element()
}

fn setup() -> std::sync::MutexGuard<'static, ()> {
    let guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::register_backend_runner(FakeBackend::new);
    reset_registry();
    guard
}

fn reload(src: &str) {
    HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), src)
        .unwrap_or_else(|d| panic!("reload failed: {}", d.one_line()));
}

fn render(window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
    let props = Props {
        title: "Meter".into(),
    };
    let on_action = NumCallback::new(|a: Act, _w: &mut FakeWindow, cx: &mut FakeCx| {
        cx.actions.push(a.to_hot_action())
    });
    meter(&props, on_action, window, cx)
}

fn click(el: &FakeElement, window: &mut FakeWindow, cx: &mut FakeCx) {
    for (_, f) in &el.clicks {
        f(window, cx);
    }
}

/// A view keeping a `Count` struct in keyed state; `$decl` is the struct, `$init` its
/// initializer and `$show` what the view prints.
fn counter_source(decl: &str, init: &str, show: &str) -> String {
    format!(
        r#"
{decl}

#[hot_ui::hot_ui]
fn meter(props: &Props, on_action: NumCallback, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {{
    let count = window.use_keyed_state("count", cx, |_, _| {init});
    let c = count.read(cx);
    let shown = {show};
    div()
        .id("bump")
        .child(shown)
        .on_click(move |_, _w, cx| {{
            count.update(cx, |c, cx| {{
                c.n += 1;
                cx.notify();
            }});
        }})
        .into_any_element()
}}
"#
    )
}

#[test]
fn keyed_state_survives_a_reload_that_adds_a_field() {
    let _g = setup();
    let mut window = FakeWindow::default();
    let mut cx = FakeCx::default();
    reload(&counter_source(
        "#[derive(Clone, Default)]\nstruct Count { n: i64 }",
        "Count { n: 0 }",
        "format!(\"n={}\", c.n)",
    ));
    let el = render(&mut window, &mut cx);
    click(&el, &mut window, &mut cx);
    click(&el, &mut window, &mut cx);
    assert_eq!(render(&mut window, &mut cx).summary, "div#bump(n=2)");

    // The struct gains a field; the stored value keeps `n` and takes the new field's default.
    reload(&counter_source(
        "#[derive(Clone, Default)]\nstruct Count { n: i64, label: String, seen: Vec<i64> }",
        "Count { n: 0, label: \"fresh\".to_string(), seen: vec![9] }",
        "format!(\"n={} label={:?} seen={:?}\", c.n, c.label, c.seen)",
    ));
    let el = render(&mut window, &mut cx);
    assert_eq!(el.summary, "div#bump(n=2 label=\"\" seen=[])");
    assert!(
        hot_ui::all_diagnostics().is_empty(),
        "{:?}",
        hot_ui::all_diagnostics()
    );
    // Migrated once and stored back: the next update starts from the migrated value.
    click(&el, &mut window, &mut cx);
    assert_eq!(
        render(&mut window, &mut cx).summary,
        "div#bump(n=3 label=\"\" seen=[])"
    );

    // A field is removed: it is dropped, the others stay.
    reload(&counter_source(
        "#[derive(Clone, Default)]\nstruct Count { seen: Vec<i64>, n: i64 }",
        "Count { n: 0, seen: Vec::new() }",
        "format!(\"n={} seen={:?}\", c.n, c.seen)",
    ));
    assert_eq!(
        render(&mut window, &mut cx).summary,
        "div#bump(n=3 seen=[])"
    );
}

#[test]
fn keyed_state_that_cannot_follow_its_type_is_reset_with_a_diagnostic() {
    let _g = setup();
    let mut window = FakeWindow::default();
    let mut cx = FakeCx::default();
    reload(&counter_source(
        "#[derive(Clone, Default)]\nstruct Count { n: i64, label: String }",
        "Count { n: 0, label: String::new() }",
        "format!(\"n={}\", c.n)",
    ));
    let el = render(&mut window, &mut cx);
    click(&el, &mut window, &mut cx);
    assert_eq!(render(&mut window, &mut cx).summary, "div#bump(n=1)");

    // `label` becomes a number: the stored string cannot be kept, so the state starts over
    // from the initializer, and the reason is a diagnostic at the `use_keyed_state` call.
    reload(&counter_source(
        "#[derive(Clone, Default)]\nstruct Count { n: i64, label: i64 }",
        "Count { n: 40, label: 2 }",
        "format!(\"n={} label={}\", c.n, c.label)",
    ));
    assert_eq!(
        render(&mut window, &mut cx).summary,
        "div#bump(n=40 label=2)"
    );
    let diags = hot_ui::all_diagnostics();
    assert_eq!(diags.len(), 1, "{diags:?}");
    let d = &diags[0];
    assert!(
        d.message.contains("keyed state `count` was reset")
            && d.message.contains("field `label` of `Count` is now `i64`"),
        "{d:?}"
    );
    assert!(d.file.ends_with("reload_values.rs") && d.line == 7, "{d:?}");
    // Reset once: the next frame reads the reset value without another diagnostic.
    let el = render(&mut window, &mut cx);
    click(&el, &mut window, &mut cx);
    assert_eq!(
        render(&mut window, &mut cx).summary,
        "div#bump(n=41 label=2)"
    );
}

#[test]
fn a_field_missing_from_compiled_props_asks_for_a_recompile() {
    let _g = setup();
    let mut window = FakeWindow::default();
    let mut cx = FakeCx::default();
    // The source reads a field the compiled `Props` does not have (as after adding it to the
    // struct in source without rebuilding): the fields it does have are matched by name, the
    // missing one is a diagnostic that says to recompile, and the compiled view stays up.
    reload(
        r#"
#[hot_ui::hot_ui]
fn meter(props: &Props, on_action: NumCallback, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
    div().child(format!("{} {}", props.title, props.unit)).into_any_element()
}
"#,
    );
    assert_eq!(render(&mut window, &mut cx).summary, "div(Meter)");
    let d = hot_ui::latest_diagnostic().expect("diagnostic");
    assert!(
        d.message.contains("no field `.unit`")
            && d.hint.as_deref().unwrap_or("").contains("recompile"),
        "{d:?}"
    );
    assert_eq!((d.line, d.col), (4, 47), "{d:?}");
}

#[test]
fn a_closure_created_before_a_reload_runs_the_version_it_came_from() {
    let _g = setup();
    let mut window = FakeWindow::default();
    let mut cx = FakeCx::default();
    let source = |k: i64| {
        format!(
            r#"
fn scale(n: i64) -> i64 {{ n * {k} }}

#[hot_ui::hot_ui]
fn meter(props: &Props, on_action: NumCallback, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {{
    div()
        .id("go")
        .child("go")
        .on_click(move |_, w, cx| on_action.emit(Act::Go(scale(1)), w, cx))
        .into_any_element()
}}
"#
        )
    };
    reload(&source(10));
    let old = render(&mut window, &mut cx);
    reload(&source(1000));
    let new = render(&mut window, &mut cx);
    // The handler from before the reload calls the helper of its own version.
    click(&old, &mut window, &mut cx);
    click(&new, &mut window, &mut cx);
    assert_eq!(
        cx.actions,
        vec![Act::Go(10).to_hot_action(), Act::Go(1000).to_hot_action()]
    );
}

/// The same on an embedded engine: keyed state outlives an upsert that changes its type.
#[test]
fn engine_state_migrates_across_upserts() {
    let _g = setup();
    let backend = FakeBackend::new();
    let mut engine = HotEngine::new(EvalLimits::DEFAULT);
    let module = |decl: &str, show: &str| {
        format!(
            r#"
{decl}
fn view(window: &mut FakeWindow, cx: &mut FakeCx) -> String {{
    let s = window.use_keyed_state("deck", cx, |_, _| Deck {{ open: true, ..Default::default() }});
    let d = s.read(cx);
    {show}
}}
"#
        )
    };
    let mut window = FakeWindow::default();
    let mut cx = FakeCx::default();
    let mut run = |engine: &HotEngine| {
        engine
            .call(
                &backend,
                "deck",
                "view",
                vec![RtVal::Window, RtVal::Cx],
                None,
                Some(&mut window),
                &mut cx,
            )
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .unwrap_or_else(|d| d.one_line())
    };
    engine
        .upsert_module(
            "deck",
            &module(
                "#[derive(Default)]\nstruct Deck { open: bool }",
                "format!(\"{}\", d.open)",
            ),
        )
        .unwrap();
    assert_eq!(run(&engine), "true");
    engine
        .upsert_module(
            "deck",
            &module(
                "#[derive(Default)]\nstruct Deck { open: bool, tab: usize }",
                "format!(\"{} {}\", d.open, d.tab)",
            ),
        )
        .unwrap();
    assert_eq!(run(&engine), "true 0");
    assert!(engine.take_callback_errors().is_empty());
}
