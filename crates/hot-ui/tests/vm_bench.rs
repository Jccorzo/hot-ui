//! Compile and render times of the engine on a generated module of about 1,000 lines.
//!
//! Not part of CI. Run it optimized:
//!
//! ```text
//! cargo test -p hot-ui --release --features dev --test vm_bench -- --ignored --nocapture
//! ```
//!
//! In a release build it asserts that re-upserting the module after a one-function edit takes
//! under 3.0 ms; in a debug build it only checks that everything runs.

#![cfg(feature = "dev")]

use std::time::{Duration, Instant};

use hot_ui::{EvalLimits, HotEngine, HotRegistry, HotValue, RtVal};

mod common;
use common::*;

#[derive(Clone, Debug, PartialEq, HotValue)]
struct Props {
    items: Vec<String>,
}

#[hot_ui::hot_ui]
fn view(props: &Props, _window: &mut FakeWindow, _cx: &mut FakeCx) -> FakeElement {
    div()
        .id("compiled")
        .child(props.items.len().to_string())
        .into_any_element()
}

const HELPERS: usize = 95;

/// About 1,000 lines: 95 helpers of ten lines each, and a view that renders a row per item.
/// `edit` changes one constant in one helper (a one-function edit).
fn generated_source(edit: i64) -> String {
    let mut src = String::new();
    for i in 0..HELPERS {
        let k = if i == 42 { edit } else { i as i64 };
        src.push_str(&format!(
            r#"fn helper_{i}(n: i64, label: &str) -> String {{
    let mut acc = 0;
    for k in 0..n {{
        if k % 3 == {m} {{ acc += k * {k}; }} else {{ acc -= 1; }}
    }}
    let tag = match acc % 4 {{ 0 => "zero", 1 => "one", 2 => "two", _ => "many" }};
    let parts: Vec<String> = (0..3).map(|j| format!("{{label}}-{{j}}")).collect();
    format!("{{}}:{{}}:{{}}:{{}}", label, acc, tag, parts.join(","))
}}

"#,
            m = i % 3
        ));
    }
    src.push_str(
        r#"#[hot_ui::hot_ui]
fn view(props: &Props, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
    let rows: Vec<FakeElement> = props
        .items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let n = (i % 7) as i64;
            h_flex()
                .id(format!("row-{i}"))
                .gap_2()
                .child(div().child(helper_1(n, item)))
                .child(div().child(helper_42(n + 1, item)))
                .when(i % 2 == 0, |d| d.p_4())
                .into_any_element()
        })
        .collect();
    v_flex()
        .id("root")
        .child(format!("{} rows", rows.len()))
        .children(rows)
        .into_any_element()
}
"#,
    );
    src
}

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

fn time<T>(n: usize, mut f: impl FnMut() -> T) -> Duration {
    median(
        (0..n)
            .map(|_| {
                let t = Instant::now();
                std::hint::black_box(f());
                t.elapsed()
            })
            .collect(),
    )
}

fn view_args() -> Vec<RtVal<FakeBackend>> {
    let props = Props {
        items: (0..50).map(|i| format!("item {i}")).collect(),
    };
    vec![
        RtVal::Data(hot_ui::HotValue::to_hot(&props)),
        RtVal::Window,
        RtVal::Cx,
    ]
}

#[test]
#[ignore = "a benchmark; run with --release -- --ignored --nocapture"]
fn compile_and_render_times() {
    let src = generated_source(42);
    let edited = generated_source(4200);
    let lines = src.lines().count();
    let backend = FakeBackend::new();
    let n = if cfg!(debug_assertions) { 3 } else { 31 };

    // Cold compile: parse, lower and generate code for every function.
    let parse = time(n, || syn::parse_file(&src).expect("parses"));
    let upsert = time(n, || {
        let mut e = HotEngine::new(EvalLimits::DEFAULT);
        e.upsert_module("gen", &src).expect("compiles");
        e
    });
    let cold = time(n, || {
        let mut e = HotEngine::new(EvalLimits::DEFAULT);
        e.upsert_module("gen", &src).expect("compiles");
        assert_eq!(
            e.compile_all("gen").expect("every function compiles"),
            HELPERS + 1
        );
    });

    // Upsert and first render of the entry view.
    let first_render = time(n, || {
        let mut e = HotEngine::new(EvalLimits::DEFAULT);
        e.upsert_module("gen", &src).expect("compiles");
        let mut window = FakeWindow::default();
        let mut cx = FakeCx::default();
        e.render(
            &backend,
            "gen",
            "view",
            view_args(),
            None,
            Some(&mut window),
            &mut cx,
        )
        .expect("renders")
    });

    // Re-upsert after a one-function edit, alternating between the two versions.
    let mut engine = HotEngine::new(EvalLimits::DEFAULT);
    engine.upsert_module("gen", &src).expect("compiles");
    let mut flip = false;
    let reupsert = time(n, || {
        flip = !flip;
        engine
            .upsert_module("gen", if flip { &edited } else { &src })
            .expect("compiles")
    });

    // Render of the 50-row tree on the test backend, compiled and on the engine.
    let mut window = FakeWindow::default();
    let mut cx = FakeCx::default();
    let el = engine
        .render(
            &backend,
            "gen",
            "view",
            view_args(),
            None,
            Some(&mut window),
            &mut cx,
        )
        .expect("renders");
    assert!(el.summary.contains("row-49"), "{}", el.summary);
    let render = time(n * 4, || {
        engine
            .render(
                &backend,
                "gen",
                "view",
                view_args(),
                None,
                Some(&mut window),
                &mut cx,
            )
            .expect("renders")
    });
    HotRegistry::global().reset_for_test();
    let props = Props {
        items: (0..50).map(|i| format!("item {i}")).collect(),
    };
    let compiled = time(n * 4, || view(&props, &mut window, &mut cx));
    let _ = hot_ui::vm::stats::take();
    engine
        .render(
            &backend,
            "gen",
            "view",
            view_args(),
            None,
            Some(&mut window),
            &mut cx,
        )
        .expect("renders");
    let stats = hot_ui::vm::stats::take();

    eprintln!("generated module: {lines} lines, {} functions", HELPERS + 1);
    eprintln!(
        "value size: RtVal<FakeBackend> {} bytes, HotVal {} bytes",
        std::mem::size_of::<RtVal<FakeBackend>>(),
        std::mem::size_of::<hot_ui::HotVal>()
    );
    eprintln!("syn::parse_file alone:                        {parse:?}");
    eprintln!("upsert (parse + lower):                        {upsert:?}");
    eprintln!("cold compile (upsert + code for every fn):     {cold:?}");
    eprintln!("upsert + first render of the entry view:       {first_render:?}");
    eprintln!("re-upsert after a one-function edit:           {reupsert:?}");
    eprintln!("render 50 rows on the engine:                  {render:?}");
    eprintln!("render 50 rows compiled:                       {compiled:?}");
    eprintln!("per render: {stats:?}");
    if !cfg!(debug_assertions) {
        assert!(
            reupsert < Duration::from_micros(3000),
            "re-upsert after a one-function edit took {reupsert:?} (budget 3.0 ms)"
        );
    }
}
