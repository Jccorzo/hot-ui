//! Compile and render times of both engines on a generated module of about 1,000 lines.
//! Reported, not asserted; run it optimized:
//!
//! ```text
//! cargo test -p hot-ui --release --features dev --test measure -- --ignored --nocapture
//! ```

#![cfg(feature = "dev")]

use std::time::{Duration, Instant};

use hot_ui::registry::{set_engine, EngineKind};
use hot_ui::{EvalLimits, HotEngine, HotRegistry, HotValue};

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

#[hot_ui::hot_ui]
fn crunch(props: &Props, _window: &mut FakeWindow, _cx: &mut FakeCx) -> FakeElement {
    div()
        .child(props.items.len().to_string())
        .into_any_element()
}

const HELPERS: usize = 95;

/// About 1,000 lines: 95 helpers of ten lines each, and a view that renders a row per item.
fn generated_source() -> String {
    let mut src = String::new();
    for i in 0..HELPERS {
        src.push_str(&format!(
            r#"fn helper_{i}(n: i64, label: &str) -> String {{
    let mut acc = 0;
    for k in 0..n {{
        if k % 3 == {m} {{ acc += k * {i}; }} else {{ acc -= 1; }}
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
        r#"fn mix(n: i64) -> i64 {
    let (mut a, mut b) = (0, 1);
    for _ in 0..n {
        let t = a + b;
        a = b;
        b = t % 1000;
    }
    a
}

#[hot_ui::hot_ui]
fn crunch(props: &Props, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
    let mut total = 0;
    for i in 0..2000 {
        total += mix(i % 20);
    }
    div().child(total.to_string()).into_any_element()
}

#[hot_ui::hot_ui]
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

#[test]
#[ignore = "a measurement; run with --release -- --ignored --nocapture"]
fn compile_and_render_times() {
    let src = generated_source();
    let lines = src.lines().count();

    // Compile: the VM engine parses, lowers and compiles every function; the tree-walker's
    // reload parses and lowers.
    let mut upserts = Vec::new();
    let mut codegens = Vec::new();
    let mut totals = Vec::new();
    for _ in 0..21 {
        let t = Instant::now();
        let mut e = HotEngine::new(EvalLimits::DEFAULT);
        e.upsert_module("gen", &src).expect("compiles");
        let t1 = t.elapsed();
        let n = e.compile_all("gen").expect("every function compiles");
        let t2 = t.elapsed();
        assert_eq!(n, HELPERS + 3);
        upserts.push(t1);
        codegens.push(t2 - t1);
        totals.push(t2);
    }
    let (vm_upsert, vm_codegen, vm_compile) = (median(upserts), median(codegens), median(totals));

    hot_ui::register_backend_runner(FakeBackend::new);
    let tree_reload = median(
        (0..21)
            .map(|_| {
                HotRegistry::global().reset_for_test();
                let t = Instant::now();
                HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), &src)
                    .expect("reloads");
                t.elapsed()
            })
            .collect(),
    );

    let props = Props {
        items: (0..50).map(|i| format!("item {i}")).collect(),
    };
    let render = |engine: EngineKind| -> (Duration, String) {
        set_engine(engine);
        let mut window = FakeWindow::default();
        let mut cx = FakeCx::default();
        let first = view(&props, &mut window, &mut cx).summary;
        assert!(first.contains("row-49"), "{first}");
        assert!(hot_ui::all_diagnostics().is_empty());
        let times = (0..200)
            .map(|_| {
                let t = Instant::now();
                let el = view(&props, &mut window, &mut cx);
                let d = t.elapsed();
                std::hint::black_box(el);
                d
            })
            .collect();
        (median(times), first)
    };
    HotRegistry::global().set_limits(EvalLimits {
        max_render_ops: u32::MAX,
        ..EvalLimits::DEFAULT
    });
    let crunch_time = |engine: EngineKind| -> (Duration, String) {
        set_engine(engine);
        let mut window = FakeWindow::default();
        let mut cx = FakeCx::default();
        let out = crunch(&props, &mut window, &mut cx).summary;
        assert!(hot_ui::all_diagnostics().is_empty());
        let times = (0..50)
            .map(|_| {
                let t = Instant::now();
                std::hint::black_box(crunch(&props, &mut window, &mut cx));
                t.elapsed()
            })
            .collect();
        (median(times), out)
    };
    let (tree_crunch, tree_crunch_out) = crunch_time(EngineKind::TreeWalker);
    let (vm_crunch, vm_crunch_out) = crunch_time(EngineKind::Vm);
    assert_eq!(tree_crunch_out, vm_crunch_out);

    let (tree_render, tree_out) = render(EngineKind::TreeWalker);
    let (vm_render, vm_out) = render(EngineKind::Vm);
    assert_eq!(tree_out, vm_out);
    set_engine(EngineKind::TreeWalker);

    eprintln!("generated module: {lines} lines, {} functions", HELPERS + 3);
    eprintln!(
        "value size: RtVal<FakeBackend> {} bytes, HotVal {} bytes",
        std::mem::size_of::<hot_ui::RtVal<FakeBackend>>(),
        std::mem::size_of::<hot_ui::HotVal>()
    );
    eprintln!(
        "compile (VM: parse + lower + codegen of every function): {vm_compile:?} \
         (upsert: parse + lower {vm_upsert:?}, codegen {vm_codegen:?})"
    );
    eprintln!("reload  (tree-walker: parse + lower):                    {tree_reload:?}");
    eprintln!("render 50 rows, tree-walker: {tree_render:?}");
    eprintln!("render 50 rows, VM:          {vm_render:?}");
    eprintln!(
        "VM render speed-up: {:.2}x",
        tree_render.as_secs_f64() / vm_render.as_secs_f64()
    );
    eprintln!("arithmetic loops (2,000 calls, ~19,000 iterations), tree-walker: {tree_crunch:?}");
    eprintln!("arithmetic loops (2,000 calls, ~19,000 iterations), VM:          {vm_crunch:?}");
    eprintln!(
        "VM arithmetic speed-up: {:.2}x",
        tree_crunch.as_secs_f64() / vm_crunch.as_secs_f64()
    );
}
