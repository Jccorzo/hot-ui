//! Evaluation limits on the test backend, written as "source in, element tree and diagnostics
//! out": a reload that loops forever, recurses without end or builds a huge collection or string
//! keeps showing the last frame that rendered and reports which limit it hit and where.

#![cfg(feature = "dev")]

use hot_ui::{EvalLimits, HotDiagnostic, HotRegistry, HotValue, WatchConfig};

mod common;
use common::*;

static REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Debug, PartialEq, HotValue)]
struct Props {
    title: String,
}

#[hot_ui::hot_ui]
fn view(props: &Props, _window: &mut FakeWindow, _cx: &mut FakeCx) -> FakeElement {
    div()
        .id("compiled")
        .child(props.title.clone())
        .into_any_element()
}

/// Holds the registry for one test and starts it from a clean state (default limits).
fn fresh() -> std::sync::MutexGuard<'static, ()> {
    let guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::register_backend_runner(FakeBackend::new);
    HotRegistry::global().reset_for_test();
    guard
}

fn reload(source: &str) -> Result<u64, HotDiagnostic> {
    HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), source)
}

fn render_in(window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
    let props = Props {
        title: "Ledger".into(),
    };
    view(&props, window, cx)
}

fn render() -> String {
    render_in(&mut FakeWindow::default(), &mut FakeCx::default()).summary
}

/// A view whose body is `body` (statements, then the element expression).
fn view_source(body: &str) -> String {
    format!(
        r#"
        #[hot_ui::hot_ui]
        fn view(props: &Props, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {{
{body}
        }}
        "#
    )
}

fn line_of(source: &str, needle: &str) -> u32 {
    source
        .lines()
        .position(|l| l.contains(needle))
        .map(|i| i as u32 + 1)
        .unwrap_or_else(|| panic!("`{needle}` not in source"))
}

/// The diagnostic the last render or callback recorded.
fn last_diag() -> HotDiagnostic {
    hot_ui::latest_diagnostic().expect("a diagnostic was recorded")
}

/// Reloads `body` as the view, renders once, and returns what was shown and the diagnostic.
fn trip(body: &str) -> (String, HotDiagnostic, String) {
    let src = view_source(body);
    reload(&src).expect("the source parses and lowers");
    let shown = render();
    (shown, last_diag(), src)
}

fn assert_diag(diag: &HotDiagnostic, src: &str, needle: &str, message: &str) {
    assert!(
        diag.file.ends_with("fuel_limits.rs"),
        "diagnostic names this file: {diag:?}"
    );
    assert_eq!(diag.line, line_of(src, needle), "{diag:?}");
    assert!(diag.col > 0, "{diag:?}");
    assert!(
        diag.message.contains(message),
        "expected `{message}` in: {}",
        diag.message
    );
    let one_line = diag.one_line();
    assert!(
        one_line.contains(&format!("fuel_limits.rs:{}:", diag.line)),
        "{one_line}"
    );
}

fn assert_clean() {
    let diags = hot_ui::all_diagnostics();
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
}

#[test]
fn defaults_match_the_documented_values() {
    let _g = fresh();
    let d = EvalLimits::default();
    assert_eq!(d.max_render_ops, 100_000);
    assert_eq!(d.max_callback_ops, 250_000);
    assert_eq!(d.max_call_depth, 64);
    assert_eq!(d.max_collection_len, 16_384);
    assert_eq!(d.max_string_bytes, 262_144);
    assert_eq!(d, EvalLimits::DEFAULT);
    assert_eq!(HotRegistry::global().limits(), d);
}

#[test]
fn an_endless_loop_keeps_the_last_good_frame_and_fixing_it_recovers() {
    let _g = fresh();
    reload(&view_source(r#"div().child("good").into_any_element()"#)).unwrap();
    assert_eq!(render(), "div(good)");

    let (shown, diag, src) = trip(
        r#"
            let mut n = 0;
            loop { n += 1; }
            div().child("never").into_any_element()
        "#,
    );
    assert_eq!(shown, "div(good)", "the last good version is shown");
    assert_diag(&diag, &src, "loop { n += 1; }", "render fuel");
    assert!(diag.message.contains("100000"), "{}", diag.message);

    // Rendering again stays on the good frame without piling up diagnostics.
    assert_eq!(render(), "div(good)");
    assert_eq!(hot_ui::all_diagnostics().len(), 1);

    reload(&view_source(r#"div().child("fixed").into_any_element()"#)).unwrap();
    assert_eq!(render(), "div(fixed)");
    assert_clean();
}

#[test]
fn an_endless_while_with_nothing_good_yet_shows_the_compiled_view() {
    let _g = fresh();
    let (shown, diag, src) = trip(
        r#"
            let mut i = 0;
            while i >= 0 { i += 1; }
            div().into_any_element()
        "#,
    );
    assert_eq!(shown, "div#compiled(Ledger)");
    assert_diag(&diag, &src, "while i >= 0", "render fuel");
}

#[test]
fn counting_through_a_huge_range_runs_out_of_fuel_without_building_it() {
    let _g = fresh();
    let (shown, diag, src) = trip(
        r#"
            let mut total = 0;
            for i in 0..1_000_000_000 { total += i; }
            div().child(format!("{total}")).into_any_element()
        "#,
    );
    assert_eq!(shown, "div#compiled(Ledger)");
    assert_diag(&diag, &src, "for i in 0..1_000_000_000", "render fuel");
}

#[test]
fn runaway_recursion_is_a_call_depth_diagnostic() {
    let _g = fresh();
    let src = r#"
        fn down(n: i64) -> i64 {
            down(n + 1)
        }

        #[hot_ui::hot_ui]
        fn view(props: &Props, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
            div().child(format!("{}", down(0))).into_any_element()
        }
    "#;
    reload(src).unwrap();
    assert_eq!(render(), "div#compiled(Ledger)");
    let diag = last_diag();
    assert_diag(&diag, src, "down(n + 1)", "call depth");
}

#[test]
fn a_billion_item_range_fails_before_allocating() {
    let _g = fresh();
    let (shown, diag, src) = trip(
        r#"
            let all: Vec<i64> = (0..1_000_000_000).collect();
            div().child(format!("{}", all.len())).into_any_element()
        "#,
    );
    assert_eq!(shown, "div#compiled(Ledger)");
    assert_diag(&diag, &src, "(0..1_000_000_000)", "collection length");
    assert!(
        diag.message
            .contains("1000000000 items requested, at most 16384"),
        "{}",
        diag.message
    );
}

#[test]
fn the_widest_integer_range_does_not_overflow_its_length() {
    let _g = fresh();
    let (_, diag, src) = trip(
        r#"
            let all: Vec<i64> = (-9_223_372_036_854_775_807 - 1..=9_223_372_036_854_775_807).collect();
            div().child(format!("{}", all.len())).into_any_element()
        "#,
    );
    assert_diag(
        &diag,
        &src,
        "(-9_223_372_036_854_775_807",
        "collection length",
    );
    assert!(
        diag.message
            .contains("18446744073709551616 items requested"),
        "{}",
        diag.message
    );
}

#[test]
fn vec_repeat_is_checked_before_it_is_built() {
    let _g = fresh();
    let (_, diag, src) = trip(
        r#"
            let zeros = vec![0; 1_000_000];
            div().child(format!("{}", zeros.len())).into_any_element()
        "#,
    );
    assert_diag(&diag, &src, "vec![0; 1_000_000]", "collection length");
}

#[test]
fn growing_a_collection_past_the_limit_is_refused() {
    let _g = fresh();
    HotRegistry::global().set_limits(EvalLimits {
        max_collection_len: 100,
        ..EvalLimits::DEFAULT
    });
    let src = view_source(
        r#"
            let pairs: Vec<i64> = (0..50).flat_map(|i| vec![i, i]).collect();
            let mut pushed = Vec::new();
            for i in 0..40 { pushed.push(i); }
            let more: Vec<i64> = (0..51).flat_map(|i| vec![i, i]).collect();
            div().child(format!("{} {} {}", pairs.len(), pushed.len(), more.len())).into_any_element()
        "#,
    );
    reload(&src).unwrap();
    assert_eq!(render(), "div#compiled(Ledger)");
    assert_diag(
        &last_diag(),
        &src,
        "(0..51)",
        "102 items requested, at most 100",
    );

    let src = view_source(
        r#"
            let mut pushed = Vec::new();
            for i in 0..101 { pushed.push(i); }
            div().child(format!("{}", pushed.len())).into_any_element()
        "#,
    );
    reload(&src).unwrap();
    render();
    assert_diag(
        &last_diag(),
        &src,
        "pushed.push(i)",
        "101 items requested, at most 100",
    );
}

#[test]
fn oversized_strings_are_refused() {
    let _g = fresh();
    let (_, diag, src) = trip(
        r#"
            let line = "x".repeat(1_000_000);
            div().child(line).into_any_element()
        "#,
    );
    assert_diag(&diag, &src, "repeat(1_000_000)", "string length");
    assert!(
        diag.message
            .contains("1000000 bytes requested, at most 262144"),
        "{}",
        diag.message
    );

    let (_, diag, src) = trip(
        r#"
            let padded = format!("{:>1000000}", 1);
            div().child(padded).into_any_element()
        "#,
    );
    assert_diag(&diag, &src, "format!(\"{:>1000000}\"", "string length");
}

#[test]
fn building_a_string_in_a_loop_stops_at_the_limit() {
    let _g = fresh();
    HotRegistry::global().set_limits(EvalLimits {
        max_string_bytes: 500,
        ..EvalLimits::DEFAULT
    });
    let src = view_source(
        r#"
            let mut text = String::new();
            for _ in 0..40 { text.push_str("0123456789"); }
            let mut more = text.clone();
            for _ in 0..20 { more += "0123456789"; }
            div().child(more).into_any_element()
        "#,
    );
    reload(&src).unwrap();
    assert_eq!(render(), "div#compiled(Ledger)");
    assert_diag(
        &last_diag(),
        &src,
        "more += ",
        "510 bytes requested, at most 500",
    );

    let src = view_source(
        r#"
            let mut text = String::new();
            for _ in 0..60 { text.push_str("0123456789"); }
            div().child(text).into_any_element()
        "#,
    );
    reload(&src).unwrap();
    render();
    assert_diag(
        &last_diag(),
        &src,
        "text.push_str",
        "510 bytes requested, at most 500",
    );
}

#[test]
fn custom_limits_from_the_watch_config_are_honoured() {
    let _g = fresh();
    let loop_view = view_source(
        r#"
            let mut total = 0;
            for i in 0..100 { total += i; }
            div().child(format!("{total}")).into_any_element()
        "#,
    );
    reload(&loop_view).unwrap();
    assert_eq!(render(), "div(4950)");

    let _config = WatchConfig::default().limits(EvalLimits {
        max_render_ops: 50,
        ..EvalLimits::DEFAULT
    });
    assert_eq!(HotRegistry::global().limits().max_render_ops, 50);
    // The version that fails is the only one that ever rendered, so the compiled view shows.
    assert_eq!(render(), "div#compiled(Ledger)");
    let diag = last_diag();
    assert!(
        diag.message.contains("render fuel (50 operations)"),
        "{diag:?}"
    );

    HotRegistry::global().set_limits(EvalLimits::DEFAULT);
    assert_eq!(render(), "div(4950)");
    assert_clean();

    let deep = r#"
        fn depth(n: i64) -> i64 {
            if n == 0 { 0 } else { 1 + depth(n - 1) }
        }

        #[hot_ui::hot_ui]
        fn view(props: &Props, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
            div().child(format!("{}", depth(6))).into_any_element()
        }
    "#;
    reload(deep).unwrap();
    assert_eq!(render(), "div(6)");
    HotRegistry::global().set_limits(EvalLimits {
        max_call_depth: 4,
        ..EvalLimits::DEFAULT
    });
    // The previous version of the view still renders within these limits, so it is shown.
    assert_eq!(render(), "div(4950)");
    let diag = last_diag();
    assert_diag(&diag, deep, "1 + depth(n - 1)", "more than 4 nested calls");
}

#[test]
fn a_callback_over_budget_records_a_diagnostic_and_does_nothing_else() {
    let _g = fresh();
    let src = view_source(
        r#"
            let count = window.use_keyed_state("count", cx, |_, _| 0_i64);
            let shown = *count.read(cx);
            let step = count.clone();
            let spin = count.clone();
            div()
                .child(format!("count {shown}"))
                .child(div().id("step").on_click(move |_, cx| {
                    step.update(cx, |n, _| *n += 1);
                }))
                .child(div().id("spin").on_click(move |_, cx| {
                    spin.update(cx, |n, _| {
                        *n += 100;
                        loop {}
                    });
                }))
                .into_any_element()
        "#,
    );
    reload(&src).unwrap();
    let mut window = FakeWindow::default();
    let mut cx = FakeCx::default();
    let el = render_in(&mut window, &mut cx);
    assert!(el.summary.starts_with("div(count 0;"), "{}", el.summary);
    let click = |id: &str, window: &mut FakeWindow, cx: &mut FakeCx| {
        let el = render_in(window, cx);
        let (_, cb) = el.clicks.iter().find(|(i, _)| i == id).expect("button");
        cb(window, cx);
    };

    click("step", &mut window, &mut cx);
    click("spin", &mut window, &mut cx);
    let diag = last_diag();
    assert_diag(&diag, &src, "loop {}", "callback fuel");
    assert!(diag.message.contains("250000"), "{}", diag.message);

    // The update that tripped never wrote its value: the count is the one `step` left.
    let el = render_in(&mut window, &mut cx);
    assert!(el.summary.starts_with("div(count 1;"), "{}", el.summary);
}

#[test]
fn a_callback_keeps_what_it_finished_before_it_tripped() {
    let _g = fresh();
    let src = view_source(
        r#"
            let count = window.use_keyed_state("count", cx, |_, _| 0_i64);
            let shown = *count.read(cx);
            let half = count.clone();
            div()
                .child(format!("count {shown}"))
                .child(div().id("half").on_click(move |_, cx| {
                    half.update(cx, |n, _| *n += 1);
                    let mut i = 0;
                    while i >= 0 { i += 1; }
                }))
                .into_any_element()
        "#,
    );
    reload(&src).unwrap();
    let mut window = FakeWindow::default();
    let mut cx = FakeCx::default();
    let el = render_in(&mut window, &mut cx);
    let (_, cb) = el.clicks.iter().find(|(i, _)| i == "half").unwrap();
    cb(&mut window, &mut cx);
    assert_diag(&last_diag(), &src, "while i >= 0", "callback fuel");
    let el = render_in(&mut window, &mut cx);
    assert!(el.summary.starts_with("div(count 1;"), "{}", el.summary);
}
