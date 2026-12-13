//! Interpreted async code on the test backend: `cx.spawn(async move |cx| ..).detach()` and
//! `window.spawn(cx, ..)`, `.await` on host futures and on interpreted `async fn`s and blocks,
//! keyed state updated from a task, a task pinned to the module version it started in, fuel per
//! step, cancellation (by hand, or of a window task whose window is gone), and the forms that
//! are diagnostics. The executor is `common::run_tasks`: one thread, no timers; the tests open
//! each host future's gate by hand.

#![cfg(feature = "dev")]

use std::cell::RefCell;
use std::rc::Rc;

use hot_ui::{EvalLimits, HotDiagnostic, HotEngine, HotVal, RtVal};

mod common;
use common::*;

/// The gates of the host futures `fetch(n)` made, in call order, with their argument.
type Gates = Rc<RefCell<Vec<(i64, Gate)>>>;

fn backend() -> (FakeBackend, Gates) {
    let gates: Gates = Rc::default();
    let g = gates.clone();
    let backend = FakeBackend::with_host(move |t| {
        t.register_async_fn("api::fetch", move |args, _ctx| {
            let n = args
                .first()
                .and_then(RtVal::as_hot)
                .and_then(HotVal::as_int);
            let n = n.ok_or("`fetch` expects an integer")?;
            let gate = Gate::default();
            g.borrow_mut().push((n, gate.clone()));
            Ok(gate.wait())
        });
        // A host future that is ready the moment it is made.
        t.register_async_fn("api::ready", |_args, _ctx| {
            Ok(std::future::ready(Ok(HotVal::Int(1))))
        });
    });
    (backend, gates)
}

struct World {
    engine: HotEngine,
    backend: FakeBackend,
    gates: Gates,
    window: FakeWindow,
    /// Whether the window is still open; once it is closed the executor runs without it.
    window_open: bool,
    cx: FakeCx,
}

impl World {
    fn new(src: &str) -> Self {
        Self::with_limits(src, EvalLimits::DEFAULT)
    }

    fn with_limits(src: &str, limits: EvalLimits) -> Self {
        let mut engine = HotEngine::new(limits);
        engine.upsert_module("app", src).expect("compiles");
        let (backend, gates) = backend();
        World {
            engine,
            backend,
            gates,
            window: FakeWindow::default(),
            window_open: true,
            cx: FakeCx::default(),
        }
    }

    /// Calls `f(window, cx)` of the module.
    fn call(&mut self, f: &str) -> Result<HotVal, HotDiagnostic> {
        self.engine
            .call(
                &self.backend,
                "app",
                f,
                vec![RtVal::Window, RtVal::Cx],
                None,
                Some(&mut self.window),
                &mut self.cx,
            )
            .map(|v| v.into_hot().unwrap_or(HotVal::Unit))
    }

    /// Runs the tasks; returns how many still wait.
    fn run(&mut self) -> usize {
        let window = self.window_open.then_some(&mut self.window);
        run_tasks(&self.backend, window, &mut self.cx)
    }

    fn state(&self, key: &str) -> HotVal {
        self.window.states[&format!("hot-ui:{key}")]
            .borrow()
            .clone()
    }

    fn open(&self, ix: usize, out: Result<HotVal, String>) {
        self.gates.borrow()[ix].1.open(out);
    }

    fn errors(&self) -> Vec<String> {
        self.engine
            .take_callback_errors()
            .iter()
            .map(HotDiagnostic::one_line)
            .collect()
    }
}

const COUNTER: &str = r#"
// `fetch` is the host's async function `api::fetch`.

async fn double(x: i64) -> i64 {
    let half = async { x };
    half.await * 2
}

pub fn start(window: &mut Window, cx: &mut App) {
    let count = window.use_keyed_state("count", cx, |_, _| 0);
    cx.spawn(async move |cx| {
        let n = fetch(5).await;
        let m = double(n).await;
        count.update(cx, |c, cx| {
            *c += m;
            cx.notify();
        });
    })
    .detach();
}
"#;

#[test]
fn a_task_waits_for_a_host_future_then_updates_keyed_state() {
    let mut w = World::new(COUNTER);
    w.call("start").expect("start runs");
    assert_eq!(w.cx.tasks.len(), 1, "detach hands the task to the backend");
    assert_eq!(w.run(), 1, "the task waits on `fetch(5)`");
    assert_eq!(w.gates.borrow()[0].0, 5);
    assert_eq!(w.state("count"), HotVal::Int(0));

    // Not ready yet: polling again changes nothing.
    assert_eq!(w.run(), 1);
    w.open(0, Ok(HotVal::Int(5)));
    assert_eq!(w.run(), 0, "the task ran to its end");
    assert_eq!(w.state("count"), HotVal::Int(10));
    assert!(w.errors().is_empty());
}

#[test]
fn async_fns_and_blocks_run_inside_the_task_without_suspending() {
    let mut w = World::new(
        r#"
async fn add(a: i64, b: i64) -> i64 { a + b }
async fn chain(n: i64) -> i64 {
    let mut total = 0;
    for i in 0..n {
        total = add(total, i).await;
    }
    total
}

pub fn start(window: &mut Window, cx: &mut App) {
    let out = window.use_keyed_state("out", cx, |_, _| 0);
    let pending = async { 1 };
    cx.spawn(async move |cx| {
        let first = pending.await;
        let sum = chain(5).await;
        out.update(cx, |o, _| *o = first * 100 + sum);
    })
    .detach();
}
"#,
    );
    w.call("start").expect("start runs");
    assert_eq!(w.run(), 0);
    assert_eq!(w.state("out"), HotVal::Int(110));
    assert!(w.errors().is_empty());
}

#[test]
fn a_suspended_task_resumes_in_the_module_version_it_started_in() {
    let v1 = r#"
// `fetch` is the host's async function `api::fetch`.
pub fn start(window: &mut Window, cx: &mut App) {
    let out = window.use_keyed_state("out", cx, |_, _| 0);
    cx.spawn(async move |cx| {
        let n = fetch(1).await;
        out.update(cx, |o, _| *o = finish(n));
    })
    .detach();
}
fn finish(n: i64) -> i64 { n + 1 }
"#;
    let mut w = World::new(v1);
    w.call("start").expect("start runs");
    assert_eq!(w.run(), 1);

    // A reload while the task waits: its code does not change under it.
    w.engine
        .upsert_module("app", &v1.replace("n + 1", "n + 100"))
        .expect("reloads");
    w.open(0, Ok(HotVal::Int(1)));
    assert_eq!(w.run(), 0);
    assert_eq!(w.state("out"), HotVal::Int(2));

    // A task started after the reload runs the new code.
    w.call("start").expect("start runs");
    assert_eq!(w.run(), 1);
    w.open(1, Ok(HotVal::Int(1)));
    assert_eq!(w.run(), 0);
    assert_eq!(w.state("out"), HotVal::Int(101));
}

#[test]
fn every_step_gets_its_own_fuel_and_a_runaway_step_ends_the_task() {
    let src = r#"
// `fetch` is the host's async function `api::fetch`.
fn spin(n: i64) -> i64 { let mut t = 0; for i in 0..n { t += i; } t }
pub fn start(window: &mut Window, cx: &mut App) {
    let out = window.use_keyed_state("out", cx, |_, _| 0);
    cx.spawn(async move |cx| {
        let a = spin(60);
        let n = fetch(1).await;
        let b = spin(60 * n);
        out.update(cx, |o, _| *o = a + b);
    })
    .detach();
}
"#;
    let mut w = World::new(src);
    let mut limits = EvalLimits::DEFAULT;
    limits.max_callback_ops = 100;
    w.engine.set_limits(limits);

    // Each step stays under 100 operations; the two together would not.
    w.call("start").expect("start runs");
    assert_eq!(w.run(), 1);
    w.open(0, Ok(HotVal::Int(1)));
    assert_eq!(w.run(), 0);
    assert_eq!(w.state("out"), HotVal::Int(2 * 1770));
    assert!(w.errors().is_empty());

    // The second step loops past its fuel: the task ends with a diagnostic at the loop.
    w.call("start").expect("start runs");
    assert_eq!(w.run(), 1);
    w.open(1, Ok(HotVal::Int(10)));
    assert_eq!(w.run(), 0);
    let errors = w.errors();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("app.rs:3:"), "{errors:?}");
    assert!(errors[0].contains("callback fuel"), "{errors:?}");
    assert_eq!(w.state("out"), HotVal::Int(2 * 1770), "unchanged");
}

#[test]
fn a_failed_host_future_fails_the_task_at_its_await() {
    let mut w = World::new(COUNTER);
    w.call("start").expect("start runs");
    assert_eq!(w.run(), 1);
    w.open(0, Err("connection reset".into()));
    assert_eq!(w.run(), 0);
    assert_eq!(
        w.errors(),
        vec!["app.rs:12:17: connection reset".to_string()]
    );
    assert_eq!(w.state("count"), HotVal::Int(0));
}

#[test]
fn a_cancelled_task_never_runs_again() {
    let mut w = World::new(COUNTER);
    w.call("start").expect("start runs");
    assert_eq!(w.run(), 1);
    let mut t = w.cx.tasks.pop().expect("one waits");
    t.task.cancel();
    assert!(t.task.is_done());
    w.open(0, Ok(HotVal::Int(5)));
    let out = t
        .task
        .resume(&w.backend, None, &mut w.cx, Some(Ok(HotVal::Int(5))));
    assert!(matches!(out, hot_ui::TaskStep::Cancelled));
    assert_eq!(w.state("count"), HotVal::Int(0));
}

#[test]
fn a_window_task_updates_through_the_async_window_context() {
    let mut w = World::new(
        r#"
// `fetch` is the host's async function `api::fetch`.
pub fn start(window: &mut Window, cx: &mut App) {
    let out = window.use_keyed_state("out", cx, |_, _| 0);
    window
        .spawn(cx, async move |cx| {
            let n = fetch(7).await;
            let done = cx.update(|window, cx| {
                out.update(cx, |o, cx| {
                    *o = n;
                    cx.notify();
                });
                n * 2
            });
            let doubled = done.unwrap_or(0);
            cx.update(|cx| out.update(cx, |o, _| *o += doubled));
        })
        .detach();
}
"#,
    );
    w.call("start").expect("start runs");
    assert!(w.cx.tasks[0].task.needs_window());
    assert_eq!(w.run(), 1);
    let notifies = w.window.notifies;
    w.open(0, Ok(HotVal::Int(7)));
    assert_eq!(w.run(), 0);
    assert_eq!(w.state("out"), HotVal::Int(21));
    assert_eq!(
        w.window.notifies,
        notifies + 1,
        "the update repainted the window"
    );
    assert!(w.errors().is_empty());
}

/// A window task with two steps after its start, each inside `cx.update(|window, cx| ..)`.
const TWO_WINDOW_STEPS: &str = r#"
// `fetch` is the host's async function `api::fetch`.
pub fn start(window: &mut Window, cx: &mut App) {
    let out = window.use_keyed_state("out", cx, |_, _| 0);
    window
        .spawn(cx, async move |cx| {
            let n = fetch(1).await;
            let _ = cx.update(|window, cx| out.update(cx, |o, _| *o = n));
            let m = fetch(2).await;
            let _ = cx.update(|window, cx| out.update(cx, |o, _| *o += m));
        })
        .detach();
}
"#;

#[test]
fn a_window_task_whose_window_is_gone_before_its_first_step_is_cancelled() {
    let mut w = World::new(TWO_WINDOW_STEPS);
    w.call("start").expect("start runs");
    assert_eq!(w.cx.tasks.len(), 1);

    // The window closes before the executor first runs the task.
    w.window_open = false;
    assert_eq!(w.run(), 0, "the task ended");
    assert_eq!(w.cx.ended, vec!["cancelled"]);
    assert!(w.gates.borrow().is_empty(), "its body never ran");
    assert_eq!(w.state("out"), HotVal::Int(0));
    assert!(
        w.errors().is_empty(),
        "a closed window is not an error in the file"
    );
}

#[test]
fn a_window_task_whose_window_goes_away_between_steps_is_cancelled() {
    let mut w = World::new(TWO_WINDOW_STEPS);
    w.call("start").expect("start runs");
    assert_eq!(w.run(), 1);
    w.open(0, Ok(HotVal::Int(5)));
    assert_eq!(w.run(), 1, "the second step waits on `fetch(2)`");
    assert_eq!(w.state("out"), HotVal::Int(5));

    // The window closes while the task waits; its future then ends.
    w.window_open = false;
    w.open(1, Ok(HotVal::Int(7)));
    assert_eq!(w.run(), 0, "the task ended");
    assert_eq!(w.cx.ended, vec!["cancelled"]);
    assert_eq!(w.state("out"), HotVal::Int(5), "the last step never ran");
    assert!(
        w.errors().is_empty(),
        "a closed window is not an error in the file"
    );
}

#[test]
fn unsupported_async_forms_are_diagnostics_with_their_place() {
    let mut w = World::new(
        r#"
// `fetch` is the host's async function `api::fetch`.
pub fn this_handle(window: &mut Window, cx: &mut App) {
    cx.spawn(async move |this, cx| { 1 }).detach();
}
pub fn a_future_not_a_closure(window: &mut Window, cx: &mut App) {
    cx.spawn(async move { 1 }).detach();
}
pub fn call_a_future(window: &mut Window, cx: &mut App) -> i64 {
    let f = async { 1 };
    f()
}
pub fn await_a_task(window: &mut Window, cx: &mut App) {
    cx.spawn(async move |cx| {
        let inner = cx.spawn(async move |cx| 1);
        inner.await;
    })
    .detach();
}
pub fn await_twice(window: &mut Window, cx: &mut App) {
    cx.spawn(async move |cx| {
        let f = async { 1 };
        let g = f;
        let a = g.await;
        let b = f.await;
    })
    .detach();
}
pub fn await_outside_async(window: &mut Window, cx: &mut App) -> i64 {
    fetch(1).await
}
pub fn sync_closure(window: &mut Window, cx: &mut App) {
    cx.spawn(|cx| 5).detach();
}
pub fn detach_twice(window: &mut Window, cx: &mut App) {
    let t = cx.spawn(async move |cx| 1);
    let u = t.clone();
    t.detach();
    u.detach();
}
pub fn an_async_block_is_only_a_value(window: &mut Window, cx: &mut App) -> i64 {
    let never = async { panic!("not run") };
    3
}
"#,
    );
    let fails = |w: &mut World, f: &str| match w.call(f) {
        Ok(v) => panic!("{f} returned {v:?}"),
        Err(d) => d.one_line(),
    };
    let msg = fails(&mut w, "this_handle");
    assert!(
        msg.starts_with("app.rs:4:5:") && msg.contains("view's handle"),
        "{msg}"
    );
    let msg = fails(&mut w, "a_future_not_a_closure");
    assert!(
        msg.starts_with("app.rs:7:5:") && msg.contains("not a future"),
        "{msg}"
    );
    let msg = fails(&mut w, "call_a_future");
    assert!(
        msg.starts_with("app.rs:11:5:") && msg.contains("cannot be called"),
        "{msg}"
    );
    let msg = fails(&mut w, "await_outside_async");
    assert!(
        msg.starts_with("app.rs:30:5:") && msg.contains("only allowed inside `async`"),
        "{msg}"
    );
    let msg = fails(&mut w, "detach_twice");
    assert!(
        msg.starts_with("app.rs:39:5:") && msg.contains("already detached"),
        "{msg}"
    );
    assert_eq!(w.call("an_async_block_is_only_a_value"), Ok(HotVal::Int(3)));
    w.cx.tasks.clear();
    let _ = w.errors();

    for f in ["await_a_task", "await_twice", "sync_closure"] {
        w.call(f).expect("spawning succeeds");
    }
    assert_eq!(w.run(), 0, "every task failed");
    let errors = w.errors();
    assert_eq!(errors.len(), 3, "{errors:?}");
    assert!(
        errors[0].starts_with("app.rs:16:9:") && errors[0].contains("`.detach()` it"),
        "{errors:?}"
    );
    assert!(
        errors[1].starts_with("app.rs:25:17:") && errors[1].contains("already awaited"),
        "{errors:?}"
    );
    assert!(
        errors[2].starts_with("app.rs:33:5:") && errors[2].contains("not a future"),
        "{errors:?}"
    );
}

#[test]
fn a_backend_without_a_spawn_hook_reports_it_at_the_detach() {
    // The engine's own data backend has no executor.
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module(
        "app",
        "pub fn start(cx: &mut App) {\n    cx.spawn(async move |cx| 1).detach();\n}\n",
    )
    .expect("compiles");
    let res = e
        .call(
            &NoAsync(Rc::new(hot_ui::HostTable::new())),
            "app",
            "start",
            vec![RtVal::Cx],
            None,
            None,
            &mut (),
        )
        .map(|_| ());
    let Err(d) = res else {
        panic!("no executor, yet the detach succeeded")
    };
    assert_eq!((d.line, d.col), (2, 5));
    assert!(d.message.contains("does not support async"), "{d}");
}

/// A backend with values only and no `spawn` hook.
#[derive(Clone)]
struct NoAsync(Rc<hot_ui::HostTable<NoAsync>>);

impl hot_ui::UiBackend for NoAsync {
    type Window = ();
    type Cx = ();
    type Node = ();
    type Element = String;
    type State = ();

    fn host(&self) -> &hot_ui::HostTable<Self> {
        &self.0
    }
    fn call_fn(
        &self,
        _: &[String],
        _: Vec<RtVal<Self>>,
        _: &mut hot_ui::Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        Ok(None)
    }
    fn node_method(
        &self,
        _: (),
        m: &str,
        _: Vec<RtVal<Self>>,
        _: &mut hot_ui::Ctx<'_, Self>,
    ) -> Result<RtVal<Self>, String> {
        Err(format!("unknown method `.{m}()`"))
    }
    fn value_method(
        &self,
        _: &HotVal,
        _: &str,
        _: Vec<RtVal<Self>>,
        _: &mut hot_ui::Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        Ok(None)
    }
    fn known_methods(&self) -> Vec<&'static str> {
        Vec::new()
    }
    fn into_element(
        &self,
        v: RtVal<Self>,
        _: &mut hot_ui::Ctx<'_, Self>,
    ) -> Result<String, String> {
        Ok(format!("{:?}", v.as_hot()))
    }
    fn empty_element(&self, _: &mut hot_ui::Ctx<'_, Self>) -> String {
        String::new()
    }
    fn use_keyed_state(
        &self,
        _: &hot_ui::LocalStateHandle,
        _: HotVal,
        _: &mut hot_ui::Ctx<'_, Self>,
    ) {
    }
    fn read_state(&self, _: &(), _: &mut hot_ui::Ctx<'_, Self>) -> HotVal {
        HotVal::Unit
    }
    fn write_state(&self, _: &(), _: HotVal, _: bool, _: &mut hot_ui::Ctx<'_, Self>) {}
    fn error_element(&self, d: &HotDiagnostic, _: &mut hot_ui::Ctx<'_, Self>) -> String {
        d.one_line()
    }
}

const MANY: &str = r#"
pub fn start(window: &mut Window, cx: &mut App) {
    for i in 0..5 {
        cx.spawn(async move |cx| { let _ = fetch(i).await; }).detach();
    }
}
pub fn one(window: &mut Window, cx: &mut App) {
    cx.spawn(async move |cx| { let _ = fetch(9).await; }).detach();
}
"#;

#[test]
fn spawning_more_live_tasks_than_the_limit_is_a_diagnostic_at_the_spawn() {
    let mut w = World::with_limits(MANY, EvalLimits::DEFAULT.with_max_live_tasks(3));
    let d = w.call("start").expect_err("the fourth spawn is refused");
    assert_eq!(
        (d.line, d.col),
        place_of(MANY, "cx.spawn(async move |cx| { let _ = fetch(i)")
    );
    assert!(d.message.contains("live tasks") && d.hint.unwrap().contains("max_live_tasks"));
    assert_eq!(
        w.run(),
        3,
        "the three tasks made before it wait on their futures"
    );
    assert!(w.call("one").is_err(), "still three live tasks");
    for i in 0..3 {
        w.open(i, Ok(HotVal::Unit));
    }
    assert_eq!(w.run(), 0, "they end");
    w.call("one")
        .expect("a task can be spawned again once others ended");
    assert_eq!(w.run(), 1);
}

const RESPAWN: &str = r#"
fn next(cx: &mut App, n: i64) {
    cx.spawn(async move |cx| { next(cx, n + 1); }).detach();
}
pub fn start(window: &mut Window, cx: &mut App) { next(cx, 0); }

// Paced by the host: each task waits on a pending host future before spawning the next.
fn paced(cx: &mut App, n: i64) {
    cx.spawn(async move |cx| {
        let _ = fetch(n).await;
        if n < 40 { paced(cx, n + 1); }
    })
    .detach();
}
pub fn start_paced(window: &mut Window, cx: &mut App) { paced(cx, 0); }

// Awaits only futures that are ready at once, an interpreted one and a host one: still busy.
async fn one() -> i64 { 1 }
fn ready_loop(cx: &mut App, n: i64) {
    cx.spawn(async move |cx| {
        let a = one().await;
        let b = ready().await;
        ready_loop(cx, n + a + b);
    })
    .detach();
}
pub fn start_ready(window: &mut Window, cx: &mut App) { ready_loop(cx, 0); }
"#;

fn chain_limit_error(w: &World) {
    let errors = w.errors();
    assert_eq!(errors.len(), 1, "{errors:?}");
    let (line, col) = place_of(RESPAWN, "cx.spawn(async move |cx| { next");
    assert!(
        errors[0].starts_with(&format!("app.rs:{line}:{col}:")) && errors[0].contains("task chain"),
        "{errors:?}"
    );
}

fn count(w: &World, how: &str) -> usize {
    w.cx.ended.iter().filter(|e| **e == how).count()
}

#[test]
fn a_busy_respawn_loop_stops_at_the_chain_limit_and_tasks_can_be_spawned_again() {
    let mut w = World::with_limits(RESPAWN, EvalLimits::DEFAULT.with_max_task_chain(50));
    w.call("start").expect("starts");
    assert_eq!(w.run(), 0, "the chain ended");
    assert_eq!((count(&w, "done"), count(&w, "failed")), (49, 1));
    chain_limit_error(&w);

    // A new chain starts from the beginning.
    w.call("start").expect("starts again");
    assert_eq!(w.run(), 0);
    assert_eq!((count(&w, "done"), count(&w, "failed")), (98, 2));
    chain_limit_error(&w);
}

#[test]
fn a_respawn_loop_paced_by_host_futures_runs_past_the_chain_limit() {
    let mut w = World::with_limits(RESPAWN, EvalLimits::DEFAULT.with_max_task_chain(5));
    w.call("start_paced").expect("starts");
    for i in 0..=40 {
        assert_eq!(w.run(), 1, "task {i} waits on its future");
        w.open(i, Ok(HotVal::Unit));
    }
    assert_eq!(w.run(), 0, "the loop ended by itself");
    assert_eq!((count(&w, "done"), count(&w, "failed")), (41, 0));
    assert!(w.errors().is_empty(), "{:?}", w.errors());
}

#[test]
fn a_respawn_loop_that_awaits_only_ready_futures_counts_as_busy() {
    let mut w = World::with_limits(RESPAWN, EvalLimits::DEFAULT.with_max_task_chain(30));
    w.call("start_ready").expect("starts");
    assert_eq!(w.run(), 0, "the chain ended");
    assert_eq!((count(&w, "done"), count(&w, "failed")), (29, 1));
    let errors = w.errors();
    assert_eq!(errors.len(), 1, "{errors:?}");
    let (line, col) = place_of(RESPAWN, "cx.spawn(async move |cx| {\n        let a");
    assert!(
        errors[0].starts_with(&format!("app.rs:{line}:{col}:")) && errors[0].contains("task chain"),
        "{errors:?}"
    );
}
