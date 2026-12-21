//! Closures a host runs at once during a run (`Ctx::call_closure_in_run`, a container's
//! `|ui| ..` body): they fail the run with their own diagnostic, are bounded by the run's call
//! depth and native stack, and draw on the run's fuel.

#![cfg(feature = "vm")]

mod imm;
use imm::*;

use hot_ui::{EvalLimits, HotDiagnostic, HotEngine, HotVal, RtVal};

fn engine(src: &str, limits: EvalLimits) -> HotEngine {
    let mut e = HotEngine::new(limits);
    e.upsert_module("m", src).expect("upserts");
    e
}

fn run(e: &HotEngine, f: &str, args: Vec<RtVal<Imm>>) -> (Result<HotVal, HotDiagnostic>, Ui) {
    let backend = Imm::new();
    let mut ui = Ui::default();
    let mut all = vec![RtVal::Window];
    all.extend(args);
    let out = e
        .call(&backend, "m", f, all, None, Some(&mut ui), &mut ())
        .map(|v| v.into_hot().unwrap_or(HotVal::Unit));
    (out, ui)
}

const VIEWS: &str = r#"
pub fn fails_inside(ui: &mut Ui) {
    ui.label("before");
    ui.scope(|ui| {
        ui.label("in");
        let v = vec![1, 2];
        let n = v.lenn();
        ui.label(&format!("{n}"));
    });
    ui.label("after");
}

pub fn fails_two_deep(ui: &mut Ui) {
    ui.scope(|ui| {
        ui.scope(|ui| {
            let x: i64 = 1;
            let _y = x / 0;
        });
    });
}

pub fn swallowed(ui: &mut Ui) {
    ui.scope_quiet(|ui| {
        let v = vec![1];
        let _ = v[5];
    });
    ui.label("went on");
}

fn deep(ui: &mut Ui, n: i64) -> i64 {
    if n == 0 {
        return 0;
    }
    ui.scope(|ui| deep(ui, n - 1)) + 1
}

pub fn recurse(ui: &mut Ui, n: i64) -> i64 {
    deep(ui, n)
}

pub fn spin(ui: &mut Ui) {
    ui.scope(|ui| {
        let mut i = 0;
        loop { i += 1; }
    });
}

pub fn shares_fuel(ui: &mut Ui, n: i64) -> i64 {
    let mut total = 0;
    for _ in 0..n {
        total += ui.scope(|ui| {
            let mut t = 0;
            for i in 0..100 { t += i; }
            t
        });
    }
    total
}

pub fn ok(ui: &mut Ui) -> i64 {
    let mut seen = 0;
    ui.scope(|ui| {
        ui.label("a");
        seen += 1;
        ui.scope(|ui| { seen += 10; });
    });
    seen
}
"#;

#[test]
fn a_failure_inside_is_the_runs_failure_at_its_own_place() {
    let e = engine(VIEWS, EvalLimits::DEFAULT);
    let (out, ui) = run(&e, "fails_inside", vec![]);
    let d = out.expect_err("fails");
    assert!(d.message.contains("lenn"), "{d}");
    assert_eq!(d.line, 7, "{d}");
    assert!(
        d.hint.as_deref().is_some_and(|h| h.contains("len")),
        "{d:?}"
    );
    assert_eq!(ui.log, vec!["before", "in"]);
    assert!(e.take_callback_errors().is_empty());

    let (out, _) = run(&e, "fails_two_deep", vec![]);
    let d = out.expect_err("fails");
    assert_eq!(d.line, 17, "{d}");
    assert!(d.message.contains("zero"), "{d}");
    assert!(e.take_callback_errors().is_empty());
}

#[test]
fn a_failure_the_host_drops_still_fails_the_run() {
    let e = engine(VIEWS, EvalLimits::DEFAULT);
    let (out, ui) = run(&e, "swallowed", vec![]);
    let d = out.expect_err("fails");
    assert_eq!(d.line, 25, "{d}");
    assert!(d.message.contains("out of bounds"), "{d}");
    // The run stops at its next fuel check (a call or a loop), not before the next statement.
    assert!(ui.log.len() <= 1, "{:?}", ui.log);
    assert!(e.take_callback_errors().is_empty());
}

#[test]
fn nesting_through_the_host_is_bounded_by_the_call_depth() {
    let e = engine(VIEWS, EvalLimits::DEFAULT);
    let (out, _) = run(&e, "recurse", vec![RtVal::Data(HotVal::Int(10))]);
    assert_eq!(out.expect("runs"), HotVal::Int(10));
    let (out, _) = run(&e, "recurse", vec![RtVal::Data(HotVal::Int(1000))]);
    let d = out.expect_err("too deep");
    assert!(d.message.contains("depth"), "{d}");
    assert!(
        d.hint
            .as_deref()
            .is_some_and(|h| h.contains("max_call_depth")),
        "{d:?}"
    );
    // Still bounded with a depth limit far above what the stack holds.
    let e = engine(VIEWS, EvalLimits::DEFAULT.with_max_call_depth(u16::MAX));
    let (out, _) = run(&e, "recurse", vec![RtVal::Data(HotVal::Int(100_000))]);
    assert!(out.is_err());
}

#[test]
fn closures_run_in_the_host_draw_on_the_runs_fuel() {
    let e = engine(VIEWS, EvalLimits::DEFAULT);
    let (out, _) = run(&e, "spin", vec![]);
    let d = out.expect_err("ends");
    assert!(d.message.to_lowercase().contains("render"), "{d}");

    let limits = EvalLimits::DEFAULT.with_max_render_ops(20_000);
    let e = engine(VIEWS, limits);
    let (out, _) = run(&e, "shares_fuel", vec![RtVal::Data(HotVal::Int(3))]);
    assert_eq!(out.expect("fits"), HotVal::Int(3 * 4950));
    // Each closure alone fits the budget; all of them together do not.
    let (out, _) = run(&e, "shares_fuel", vec![RtVal::Data(HotVal::Int(200))]);
    assert!(out.is_err());
}

#[test]
fn closures_run_in_the_host_share_their_captures() {
    let e = engine(VIEWS, EvalLimits::DEFAULT);
    let (out, ui) = run(&e, "ok", vec![]);
    assert_eq!(out.expect("runs"), HotVal::Int(11));
    assert_eq!(ui.log, vec!["a"]);
}

const KEPT: &str = r#"
pub fn spin_deep(ui: &mut Ui) {
    ui.scope(|ui| { ui.scope(|ui| { let mut i = 0; loop { i += 1; } }); });
}

pub fn heavy(ui: &mut Ui) -> i64 {
    let mut total = 0;
    ui.scope(|ui| { for i in 0..20000 { total += i; } });
    total
}

pub fn quiet_then_ok(ui: &mut Ui) -> i64 {
    ui.scope_quiet(|ui| { let v = vec![1]; let _ = v[5]; });
    1
}
"#;

/// After a limit trips inside closures the host runs (two deep), nothing of the failed run is
/// left on the thread: the next run on it, as the fallback a host renders in the same frame,
/// gets its whole budget, runs its own closures, and fails only with its own diagnostic.
#[test]
fn a_limit_inside_a_nested_closure_leaves_the_next_run_clean() {
    let limits = EvalLimits::DEFAULT.with_max_render_ops(100_000);
    let e = engine(KEPT, limits);
    for _ in 0..3 {
        let (out, _) = run(&e, "spin_deep", vec![]);
        let d = out.expect_err("ends");
        assert!(d.message.to_lowercase().contains("render"), "{d}");
        // 20,000 iterations need most of the budget: the failed run's spent fuel is not carried.
        let (out, _) = run(&e, "heavy", vec![]);
        assert_eq!(out.expect("its own budget"), HotVal::Int(199_990_000));
        let (out, _) = run(&e, "quiet_then_ok", vec![]);
        let d = out.expect_err("its own failure");
        assert!(d.message.contains("out of bounds"), "{d}");
        let (out, _) = run(&e, "heavy", vec![]);
        assert!(out.is_ok());
    }
    assert!(e.take_callback_errors().is_empty());
}

/// A closure a run hands out and the host calls after the run ends runs on a callback budget
/// of its own: a limit there fails that call only (recorded as a callback error, the next call
/// starts afresh) and leaves the next run alone, and the closure counts on in its own copy.
#[test]
fn a_closure_called_after_its_run_has_a_budget_of_its_own() {
    let e = engine(
        r#"
pub fn hand_out(ui: &mut Ui, spins: i64) -> impl FnMut(&mut Ui) -> i64 {
    let mut shared = 0;
    let mut n = 0;
    let mut c = move |ui: &mut Ui| { n += 1; ui.label(&format!("n {n}")); let mut i = 0; while i < spins { i += 1; } n };
    let mut d = |ui: &mut Ui| { shared += 1; shared };
    ui.label(&format!("made {}", d(ui)));
    c
}
"#,
        EvalLimits::DEFAULT.with_max_callback_ops(50_000),
    );
    let backend = Imm::new();
    let made = |spins: i64| {
        let mut ui = Ui::default();
        let out = e
            .call(
                &backend,
                "m",
                "hand_out",
                vec![RtVal::Window, RtVal::Data(HotVal::Int(spins))],
                None,
                Some(&mut ui),
                &mut (),
            )
            .expect("runs");
        assert_eq!(ui.log, vec!["made 1"]);
        match out {
            RtVal::Closure(c) => c,
            other => panic!("not a closure: {}", other.kind_name()),
        }
    };
    let call = |c: &hot_ui::HotClosure<Imm>, ui: &mut Ui| {
        let mut cx = ();
        let mut ctx = hot_ui::Ctx {
            window: Some(ui),
            cx: &mut cx,
            backend: &backend,
        };
        ctx.call_closure(c, vec![RtVal::Window])
            .map(|v| v.into_hot().unwrap_or(HotVal::Unit))
    };
    // Within the callback budget: each call counts on from the last.
    let c = made(100);
    let mut ui = Ui::default();
    assert_eq!(call(&c, &mut ui), Ok(HotVal::Int(1)));
    assert_eq!(call(&c, &mut ui), Ok(HotVal::Int(2)));
    assert_eq!(ui.log, vec!["n 1", "n 2"]);
    // Past it: that call fails with the callback limit, recorded; the next one has the whole
    // budget again (and fails the same way), and a run after it is unaffected.
    let c = made(1_000_000);
    let mut ui = Ui::default();
    let err = call(&c, &mut ui).expect_err("over the callback budget");
    assert!(err.contains("callback"), "{err}");
    let errs = e.take_callback_errors();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(call(&c, &mut ui).is_err());
    assert_eq!(e.take_callback_errors().len(), 1);
    let fresh = made(10);
    assert_eq!(call(&fresh, &mut ui), Ok(HotVal::Int(1)));
}
