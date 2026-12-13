//! The embedder decides which items outside the engine guest code reaches
//! (`HotEngine::set_outside_filter`): the functions, values, element methods, value methods,
//! fields and operators the backend and its host table answer. A refused item is absent: guest
//! code gets the diagnostic it gets when the item does not exist, hints offer only allowed
//! items, and the backend is never asked for it. Names the engine declares are never asked
//! about, and without a filter nothing changes.

#![cfg(feature = "vm")]

mod common;
use common::place_of;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use hot_ui::{
    Args, BinOp, Ctx, EvalLimits, HostTable, HotClosure, HotDiagnostic, HotEngine, HotTask, HotVal,
    LocalStateHandle, NodeCall, OutsideItem, RtVal, StyleBatch, TaskStep, UiBackend,
};

/// A host length, with host methods and fields.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Px(f32);

/// A backend length, with backend value methods.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rem(f32);

/// What the backend took part in, in order: what a refused item must never reach.
type Log = Rc<RefCell<Vec<String>>>;

#[derive(Default)]
struct App {
    tasks: Vec<HotTask<Probe>>,
}

#[derive(Clone)]
struct Node {
    tag: String,
    applied: Vec<String>,
}

/// Builder methods the probe applies where the element stands, by id; style ops among them.
const FAST: &[&str] = &["p_4", "gap_2", "m_1"];
/// Builder methods the probe takes by value.
const BY_VALUE: &[&str] = &["border", "on_click", "into_any_element"];

/// A backend that logs every call it answers. `lacks` names items it does not have, to compare
/// a refused item with a missing one: `fn:<path>`, `value:<path>`, `method:<name>`,
/// `vmethod:<name>`, `field:<name>`, `binop`, and the host items `host:<path>`.
#[derive(Clone)]
struct Probe {
    host: Rc<HostTable<Probe>>,
    lacks: Rc<HashSet<String>>,
    log: Log,
    handlers: Rc<RefCell<Vec<Rc<HotClosure<Probe>>>>>,
}

impl Probe {
    fn new() -> Self {
        Self::lacking(&[])
    }

    fn lacking(lacks: &[&str]) -> Self {
        Self::with_host(lacks, |_| {})
    }

    fn with_host(lacks: &[&str], more: impl FnOnce(&mut HostTable<Probe>)) -> Self {
        let lacks: Rc<HashSet<String>> = Rc::new(lacks.iter().map(|s| s.to_string()).collect());
        let log = Log::default();
        let mut t = HostTable::new();
        let has = |k: &str| !lacks.contains(&format!("host:{k}"));
        if has("theme::accent") {
            let log = log.clone();
            t.register_fn("theme::accent", move |_, _| {
                log.borrow_mut().push("host_fn theme::accent".into());
                Ok(RtVal::Data(HotVal::str("blue")))
            });
        }
        if has("brand::accent") {
            t.register_fn("brand::accent", |_, _| Ok(RtVal::Data(HotVal::str("red"))));
        }
        if has("brand::NAME") {
            t.register_const("brand::NAME", HotVal::str("probe"));
        }
        if has("api::fetch") {
            t.register_async_fn("api::fetch", |_, _| Ok(async { Ok(HotVal::Int(7)) }));
        }
        if has("Px.double") {
            let log = log.clone();
            t.register_methods("Px", &["double"], move |recv, method, _, _| {
                log.borrow_mut().push(format!("host_method {method}"));
                match (recv.downcast_opaque::<Px>(), method) {
                    (Some(p), "double") => Ok(Some(RtVal::Data(HotVal::opaque(Px(p.0 * 2.0))))),
                    _ => Ok(None),
                }
            });
        }
        if has("Px.raw") {
            let log = log.clone();
            t.register_fields::<Px>(move |p, field| {
                log.borrow_mut().push(format!("field {field}"));
                (field == "raw").then(|| HotVal::Float(f64::from(p.0)))
            });
        }
        more(&mut t);
        Probe {
            host: Rc::new(t),
            lacks,
            log,
            handlers: Rc::default(),
        }
    }

    fn has(&self, key: &str) -> bool {
        !self.lacks.contains(key)
    }

    fn note(&self, entry: String) {
        self.log.borrow_mut().push(entry);
    }

    fn logged(&self) -> Vec<String> {
        self.log.borrow().clone()
    }
}

impl UiBackend for Probe {
    type Window = ();
    type Cx = App;
    type Node = Node;
    type Element = String;
    type State = ();

    fn host(&self) -> &HostTable<Self> {
        &self.host
    }

    fn call_fn(
        &self,
        path: &[String],
        args: Vec<RtVal<Self>>,
        _: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        let joined = path.join("::");
        self.note(format!("call_fn {joined}"));
        if !self.has(&format!("fn:{joined}")) {
            return Ok(None);
        }
        Ok(match joined.as_str() {
            "div" => Some(RtVal::Node(Node {
                tag: "div".into(),
                applied: Vec::new(),
            })),
            "px" => {
                let n = args.first().and_then(RtVal::as_f64).unwrap_or(0.0);
                Some(RtVal::Data(HotVal::opaque(Px(n as f32))))
            }
            "rems" => {
                let n = args.first().and_then(RtVal::as_f64).unwrap_or(0.0);
                Some(RtVal::Data(HotVal::opaque(Rem(n as f32))))
            }
            "Duration::from_secs" => Some(RtVal::Data(HotVal::Int(2000))),
            _ => None,
        })
    }

    fn fn_id(&self, path: &[String]) -> Option<u32> {
        (path.len() == 1 && path[0] == "div").then_some(0)
    }

    fn fn_call(
        &self,
        path: &[String],
        id: Option<u32>,
        args: &mut Args<'_, Self>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        let joined = path.join("::");
        if id.is_some() {
            self.note(format!("fn_call {joined}"));
            if !self.has(&format!("fn:{joined}")) {
                return Ok(None);
            }
            return Ok(Some(RtVal::Node(Node {
                tag: joined,
                applied: Vec::new(),
            })));
        }
        self.call_fn(path, args.take_vec(), ctx)
    }

    fn path_value(&self, path: &[String]) -> Option<RtVal<Self>> {
        let joined = path.join("::");
        self.note(format!("path_value {joined}"));
        if !self.has(&format!("value:{joined}")) {
            return None;
        }
        match joined.as_str() {
            "limits::max" => Some(RtVal::Data(HotVal::Int(9))),
            "Role::Button" => Some(RtVal::Data(HotVal::str("role button"))),
            _ => None,
        }
    }

    fn method_id(&self, name: &str) -> Option<u32> {
        FAST.iter().position(|m| *m == name).map(|i| i as u32)
    }

    fn node_call(
        &self,
        node: &mut Node,
        method: &str,
        id: Option<u32>,
        _: &mut Args<'_, Self>,
        _: &mut Ctx<'_, Self>,
    ) -> Result<NodeCall<Self>, String> {
        if id.is_none() || !self.has(&format!("method:{method}")) {
            return Ok(NodeCall::Declined);
        }
        self.note(format!("node_call {method}"));
        node.applied.push(method.to_string());
        Ok(NodeCall::Applied)
    }

    fn style_op(&self, method: &str, args: &[HotVal]) -> Option<u32> {
        if !args.is_empty() || !self.has(&format!("method:{method}")) {
            return None;
        }
        self.method_id(method)
    }

    fn apply_style_batch(
        &self,
        node: &mut Node,
        batch: &StyleBatch,
        _: &mut Ctx<'_, Self>,
    ) -> Result<bool, String> {
        let names: Vec<&str> = batch.ops().iter().map(|op| op.name()).collect();
        self.note(format!("batch {}", names.join(",")));
        node.applied.extend(names.iter().map(|n| n.to_string()));
        Ok(true)
    }

    fn node_method(
        &self,
        mut node: Node,
        method: &str,
        mut args: Vec<RtVal<Self>>,
        _: &mut Ctx<'_, Self>,
    ) -> Result<RtVal<Self>, String> {
        let known = FAST.contains(&method) || BY_VALUE.contains(&method);
        if !known || !self.has(&format!("method:{method}")) {
            return Err(format!("unknown method `.{method}()` on ProbeNode"));
        }
        self.note(format!("node_method {method}"));
        match method {
            "into_any_element" => Ok(RtVal::Element(format!(
                "{}[{}]",
                node.tag,
                node.applied.join(",")
            ))),
            "on_click" => {
                let Some(RtVal::Closure(cl)) = args.pop() else {
                    return Err("`.on_click` expects a closure".into());
                };
                self.handlers.borrow_mut().push(cl);
                node.applied.push(method.to_string());
                Ok(RtVal::Node(node))
            }
            _ => {
                node.applied.push(method.to_string());
                Ok(RtVal::Node(node))
            }
        }
    }

    fn node_type_name(&self, _: &Node) -> Option<String> {
        Some("ProbeNode".into())
    }

    fn value_method(
        &self,
        recv: &HotVal,
        method: &str,
        _: Vec<RtVal<Self>>,
        _: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        self.note(format!("value_method {method}"));
        if !self.has(&format!("vmethod:{method}")) {
            return Ok(None);
        }
        Ok(
            match (recv.downcast_opaque::<Rem>(), recv.as_str(), method) {
                (Some(r), _, "as_f32") => Some(RtVal::Data(HotVal::Float(f64::from(r.0)))),
                (_, Some(s), "shout") => Some(RtVal::Data(HotVal::str(s.to_uppercase()))),
                _ => None,
            },
        )
    }

    fn opaque_field(&self, value: &hot_ui::OpaqueVal, field: &str) -> Option<HotVal> {
        if !self.has(&format!("field:{field}")) {
            return None;
        }
        self.host().field(value, field)
    }

    fn binop(&self, op: BinOp, lhs: &HotVal, rhs: &HotVal) -> Result<Option<HotVal>, String> {
        self.note(format!("binop {op:?}"));
        if !self.has("binop") {
            return Ok(None);
        }
        match (lhs.downcast_opaque::<Px>(), rhs.downcast_opaque::<Px>(), op) {
            (Some(a), Some(b), BinOp::Add) => Ok(Some(HotVal::opaque(Px(a.0 + b.0)))),
            _ => Ok(None),
        }
    }

    fn into_element(&self, v: RtVal<Self>, _: &mut Ctx<'_, Self>) -> Result<String, String> {
        match v {
            RtVal::Element(e) => Ok(e),
            RtVal::Node(n) => Ok(format!("{}[{}]", n.tag, n.applied.join(","))),
            other => Ok(format!("{:?}", other.as_hot())),
        }
    }

    fn empty_element(&self, _: &mut Ctx<'_, Self>) -> String {
        String::new()
    }

    fn use_keyed_state(&self, _: &LocalStateHandle, _: HotVal, _: &mut Ctx<'_, Self>) {}

    fn read_state(&self, _: &(), _: &mut Ctx<'_, Self>) -> HotVal {
        HotVal::Unit
    }

    fn write_state(&self, _: &(), _: HotVal, _: bool, _: &mut Ctx<'_, Self>) {}

    fn error_element(&self, d: &HotDiagnostic, _: &mut Ctx<'_, Self>) -> String {
        d.one_line()
    }

    fn known_methods(&self) -> Vec<&'static str> {
        FAST.iter()
            .chain(BY_VALUE)
            .copied()
            .filter(|m| self.has(&format!("method:{m}")))
            .chain(
                ["as_f32", "shout"]
                    .into_iter()
                    .filter(|m| self.has(&format!("vmethod:{m}"))),
            )
            .collect()
    }

    fn known_fns(&self) -> Vec<&'static str> {
        ["div", "px", "rems", "Duration::from_secs"]
            .into_iter()
            .filter(|f| self.has(&format!("fn:{f}")))
            .collect()
    }

    fn spawn(&self, task: HotTask<Self>, ctx: &mut Ctx<'_, Self>) -> Result<(), String> {
        ctx.cx.tasks.push(task);
        Ok(())
    }
}

const SRC: &str = r#"
pub fn host_fn() -> String { theme::accent() }
pub fn host_fn_long() -> String { app::theme::accent() }
pub fn backend_fn() -> i64 { Duration::from_secs(2) }
pub fn core_ctor() -> AnyElement { div().into_any_element() }
pub fn host_const() -> String { brand::NAME }
pub fn host_const_in_format() -> String { format!("{NAME}") }
pub fn backend_value() -> i64 { limits::max }
pub fn backend_value_guess() -> String { format!("{:?}", Role::Button) }
pub fn backend_value_pattern() -> i64 { match 9 { limits::max => 1, _ => 0 } }
pub fn in_place() -> AnyElement { div().p_4().into_any_element() }
pub fn by_value() -> AnyElement { div().border().into_any_element() }
pub fn host_method() -> f64 { px(3.0).double().raw }
pub fn value_method() -> f64 { rems(3.0).as_f32() }
pub fn string_method() -> String { "hi".shout() }
pub fn field() -> f64 { px(3.0).raw }
pub fn binop() -> f64 { (px(1.0) + px(2.0)).raw }
"#;

/// One kind of outside item: the function of [`SRC`] that reaches it, a filter refusing it,
/// what the backend lacks to not have it, and what the backend logs when it is reached.
struct Case {
    f: &'static str,
    refuse: fn(OutsideItem<'_>) -> bool,
    lack: &'static str,
    reached: &'static str,
}

fn is_fn(item: OutsideItem<'_>, want: &[&str], host: bool) -> bool {
    matches!(item, OutsideItem::Function { path, host_table } if path == want && host_table == host)
}

fn is_value(item: OutsideItem<'_>, want: &[&str], host: bool) -> bool {
    matches!(item, OutsideItem::Value { path, host_table } if path == want && host_table == host)
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            f: "host_fn",
            refuse: |i| is_fn(i, &["theme", "accent"], true),
            lack: "host:theme::accent",
            reached: "host_fn theme::accent",
        },
        Case {
            f: "host_fn_long",
            refuse: |i| is_fn(i, &["theme", "accent"], true),
            lack: "host:theme::accent",
            reached: "host_fn theme::accent",
        },
        Case {
            f: "backend_fn",
            refuse: |i| is_fn(i, &["Duration", "from_secs"], false),
            lack: "fn:Duration::from_secs",
            reached: "call_fn Duration::from_secs",
        },
        Case {
            f: "core_ctor",
            refuse: |i| is_fn(i, &["div"], false),
            lack: "fn:div",
            reached: "fn_call div",
        },
        Case {
            f: "host_const",
            refuse: |i| is_value(i, &["brand", "NAME"], true),
            lack: "host:brand::NAME",
            reached: "",
        },
        Case {
            f: "host_const_in_format",
            refuse: |i| is_value(i, &["brand", "NAME"], true),
            lack: "host:brand::NAME",
            reached: "",
        },
        Case {
            f: "backend_value",
            refuse: |i| is_value(i, &["limits", "max"], false),
            lack: "value:limits::max",
            reached: "path_value limits::max",
        },
        Case {
            f: "backend_value_guess",
            refuse: |i| is_value(i, &["Role", "Button"], false),
            lack: "value:Role::Button",
            reached: "path_value Role::Button",
        },
        Case {
            f: "backend_value_pattern",
            refuse: |i| is_value(i, &["limits", "max"], false),
            lack: "value:limits::max",
            reached: "path_value limits::max",
        },
        Case {
            f: "in_place",
            refuse: |i| i == OutsideItem::ElementMethod("p_4"),
            lack: "method:p_4",
            reached: "node_call p_4",
        },
        Case {
            f: "by_value",
            refuse: |i| i == OutsideItem::ElementMethod("border"),
            lack: "method:border",
            reached: "node_method border",
        },
        Case {
            f: "host_method",
            refuse: |i| {
                i == OutsideItem::HostMethod {
                    type_name: "Px",
                    method: "double",
                }
            },
            lack: "host:Px.double",
            reached: "host_method double",
        },
        Case {
            f: "value_method",
            refuse: |i| {
                i == OutsideItem::ValueMethod {
                    type_name: "Rem",
                    method: "as_f32",
                }
            },
            lack: "vmethod:as_f32",
            reached: "value_method as_f32",
        },
        Case {
            f: "string_method",
            refuse: |i| {
                i == OutsideItem::ValueMethod {
                    type_name: "string",
                    method: "shout",
                }
            },
            lack: "vmethod:shout",
            reached: "value_method shout",
        },
        Case {
            f: "field",
            refuse: |i| {
                i == OutsideItem::Field {
                    type_name: "Px",
                    field: "raw",
                }
            },
            lack: "field:raw",
            reached: "field raw",
        },
        Case {
            f: "binop",
            refuse: |i| {
                i == OutsideItem::BinOp {
                    op: BinOp::Add,
                    lhs: "Px",
                    rhs: "Px",
                }
            },
            lack: "binop",
            reached: "binop Add",
        },
    ]
}

fn engine(src: &str) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module("m", src).expect("upserts");
    e
}

/// What `f` returns on `backend`, or its diagnostic in full (place, message and hint).
fn run(e: &HotEngine, backend: &Probe, f: &str) -> Result<String, String> {
    let mut app = App::default();
    e.call(backend, "m", f, Vec::new(), None, None, &mut app)
        .map(|v| match v {
            RtVal::Element(el) => el,
            other => format!("{:?}", other.into_hot().unwrap_or(HotVal::Unit)),
        })
        .map_err(|d| d.to_string())
}

#[test]
fn every_kind_of_item_is_allowed_or_refused_and_a_refused_one_is_missing() {
    for case in cases() {
        // Allowed: reached as without a filter.
        let mut e = engine(SRC);
        let unfiltered = run(&e, &Probe::new(), case.f);
        e.set_outside_filter(|_| true);
        let probe = Probe::new();
        let allowed = run(&e, &probe, case.f);
        assert_eq!(allowed, unfiltered, "{}", case.f);
        if !case.reached.is_empty() {
            assert!(
                probe.logged().iter().any(|l| l == case.reached),
                "{}: {:?}",
                case.f,
                probe.logged()
            );
        }

        // Refused: the backend never takes part, and the outcome is the one of a backend that
        // does not have the item, diagnostic and hint alike.
        let refuse = case.refuse;
        e.set_outside_filter(move |i| !refuse(i));
        let probe = Probe::new();
        let refused = run(&e, &probe, case.f);
        if !case.reached.is_empty() {
            assert!(
                !probe.logged().iter().any(|l| l == case.reached),
                "{}: {:?}",
                case.f,
                probe.logged()
            );
        }
        let missing = run(&engine(SRC), &Probe::lacking(&[case.lack]), case.f);
        assert_eq!(refused, missing, "{}", case.f);
        assert_ne!(refused, allowed, "{}: refusing it changes nothing", case.f);
    }
}

#[test]
fn refused_items_fail_where_they_are_named() {
    let mut e = engine(SRC);
    e.set_outside_filter(|i| {
        !matches!(
            i,
            OutsideItem::Function { .. }
                | OutsideItem::ElementMethod("border")
                | OutsideItem::Value { .. }
        )
    });
    let probe = Probe::new();
    for (f, needle, message) in [
        (
            "host_fn",
            "theme::accent()",
            "unknown function `theme::accent`",
        ),
        (
            "backend_fn",
            "Duration::from_secs(2)",
            "unknown function `Duration::from_secs`",
        ),
        ("core_ctor", "div().into", "unknown function `div`"),
        (
            "backend_value",
            "limits::max }",
            "unknown variable or path `limits::max`",
        ),
    ] {
        let d = run(&e, &probe, f).expect_err(f);
        let (line, col) = place_of(SRC, needle);
        assert!(d.contains(&format!(":{line}:{col}")), "{f}: {d}");
        assert!(d.contains(message), "{f}: {d}");
    }
    assert!(probe.logged().is_empty(), "{:?}", probe.logged());
}

#[test]
fn names_the_engine_declares_are_never_asked() {
    const GUEST: &str = r#"
pub struct Px { raw: f64 }
impl Px {
    pub fn double(&self) -> Px { Px { raw: self.raw * 2.0 } }
    pub fn as_f32(&self) -> f64 { self.raw }
}
pub const NAME: &str = "guest";
pub fn accent() -> String { String::from("guest accent") }
pub fn shout(s: &str) -> String { s.to_uppercase() }
pub fn all() -> String {
    let p = Px { raw: 1.5 }.double();
    format!("{} {} {} {} {} {}", theme::accent(), accent(), NAME, p.as_f32(), p.raw, shout("x"))
}
"#;
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module(
        "theme",
        "pub fn accent() -> String { String::from(\"theme\") }",
    )
    .expect("upserts");
    e.upsert_module("m", GUEST).expect("upserts");
    let unfiltered = run(&e, &Probe::new(), "all");
    assert!(unfiltered.is_ok(), "{unfiltered:?}");
    let asked = Rc::new(RefCell::new(Vec::<String>::new()));
    let log = asked.clone();
    e.set_outside_filter(move |i| {
        log.borrow_mut().push(format!("{i:?}"));
        false
    });
    let probe = Probe::new();
    assert_eq!(run(&e, &probe, "all"), unfiltered);
    assert!(asked.borrow().is_empty(), "{:?}", asked.borrow());
    assert!(probe.logged().is_empty(), "{:?}", probe.logged());
}

#[test]
fn a_refused_style_inside_a_foldable_run_fails_while_the_calls_before_it_apply() {
    const RUN: &str = r#"
pub fn view() -> AnyElement { div().gap_2().m_1().p_4().into_any_element() }
"#;
    // Without a filter the three calls fold into one batch.
    let probe = Probe::new();
    assert_eq!(
        run(&engine(RUN), &probe, "view"),
        Ok("div[gap_2,m_1,p_4]".into())
    );
    assert!(probe.logged().contains(&"batch gap_2,m_1,p_4".to_string()));

    // Under a filter that allows them, too.
    let mut e = engine(RUN);
    e.set_outside_filter(|_| true);
    let probe = Probe::new();
    assert_eq!(run(&e, &probe, "view"), Ok("div[gap_2,m_1,p_4]".into()));
    assert!(probe.logged().contains(&"batch gap_2,m_1,p_4".to_string()));

    // The last one refused: the two before it still fold and apply, and the refused one fails
    // at its call as a method the element does not have.
    e.set_outside_filter(|i| i != OutsideItem::ElementMethod("p_4"));
    let probe = Probe::new();
    let d = run(&e, &probe, "view").expect_err("p_4 is refused");
    let missing = run(&engine(RUN), &Probe::lacking(&["method:p_4"]), "view");
    assert_eq!(Err(d.clone()), missing);
    let (line, col) = place_of(RUN, "div()");
    assert!(d.contains(&format!(":{line}:{col}")), "{d}");
    assert!(d.contains("unknown method `.p_4()` on ProbeNode"), "{d}");
    assert_eq!(probe.logged(), vec!["fn_call div", "batch gap_2,m_1"]);

    // The middle one refused: the one before it applies alone (a batch needs two).
    e.set_outside_filter(|i| i != OutsideItem::ElementMethod("m_1"));
    let probe = Probe::new();
    let d = run(&e, &probe, "view").expect_err("m_1 is refused");
    assert!(d.contains("unknown method `.m_1()` on ProbeNode"), "{d}");
    assert_eq!(probe.logged(), vec!["fn_call div", "node_call gap_2"]);
}

const LATER: &str = r#"
pub fn clicky() -> AnyElement {
    div().on_click(|_, _, _| { let _ = theme::accent(); }).into_any_element()
}
pub fn tasky(cx: &mut App) -> i64 {
    cx.spawn(async move |cx| {
        let n = api::fetch().await;
        let _ = theme::accent();
        n
    })
    .detach();
    1
}
pub fn later() -> String {
    String::from("x")
}
pub fn keeper() -> impl Fn() -> String {
    || theme::accent()
}
"#;

/// Runs the detached tasks of `app` to their end: how each ended.
fn run_tasks(probe: &Probe, app: &mut App) -> Vec<String> {
    use std::task::{Context, Poll, Waker};
    let mut out = Vec::new();
    for mut task in std::mem::take(&mut app.tasks) {
        let mut input = None;
        loop {
            match task.resume(probe, None, app, input.take()) {
                TaskStep::Wait(mut fut) => {
                    match fut.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                        Poll::Ready(v) => input = Some(v),
                        Poll::Pending => panic!("the probe's futures are ready"),
                    }
                }
                TaskStep::Done(v) => {
                    out.push(format!("done {v:?}"));
                    break;
                }
                TaskStep::Failed(d) => {
                    out.push(format!("failed {}", d.message));
                    break;
                }
                _ => {
                    out.push("other".into());
                    break;
                }
            }
        }
    }
    out
}

#[test]
fn handlers_tasks_and_stored_closures_run_under_the_filter_of_their_engine() {
    let refuse_accent = |i: OutsideItem<'_>| !is_fn(i, &["theme", "accent"], true);
    let mut e = engine(LATER);
    let probe = Probe::new();
    let mut app = App::default();

    // Made before the filter is set: an event handler, a detached task, a closure the host
    // keeps.
    e.call(&probe, "m", "clicky", Vec::new(), None, None, &mut app)
        .expect("renders");
    e.call(&probe, "m", "tasky", vec![RtVal::Cx], None, None, &mut app)
        .expect("spawns");
    let Ok(RtVal::Closure(kept)) = e.call(&probe, "m", "keeper", Vec::new(), None, None, &mut app)
    else {
        panic!("keeper returns its closure");
    };
    let handler = probe.handlers.borrow()[0].clone();
    let click = |app: &mut App| {
        hot_ui::invoke_event_closure(
            &probe,
            &handler,
            vec![RtVal::Data(HotVal::Unit), RtVal::Window, RtVal::Cx],
            None,
            app,
        )
    };
    let call_kept = |app: &mut App| {
        Ctx {
            window: None,
            cx: app,
            backend: &probe,
        }
        .call_closure(&kept, Vec::new())
        .map(|v| format!("{:?}", v.into_hot().unwrap_or(HotVal::Unit)))
    };
    assert!(click(&mut app).is_ok());
    assert_eq!(call_kept(&mut app), Ok("\"blue\"".into()));

    e.set_outside_filter(refuse_accent);
    let before = probe.logged().len();
    let err = click(&mut app)
        .map(|_| ())
        .expect_err("the handler is filtered");
    assert!(err.contains("unknown function `theme::accent`"), "{err}");
    let ended = run_tasks(&probe, &mut app);
    assert_eq!(ended.len(), 1, "{ended:?}");
    assert!(
        ended[0].starts_with("failed unknown function `theme::accent`"),
        "{ended:?}"
    );
    let err = call_kept(&mut app).expect_err("the kept closure is filtered");
    assert!(err.contains("unknown function `theme::accent`"), "{err}");
    assert!(
        !probe.logged()[before..].contains(&"host_fn theme::accent".to_string()),
        "{:?}",
        probe.logged()
    );

    // Made after the filter is set, the same.
    e.call(&probe, "m", "tasky", vec![RtVal::Cx], None, None, &mut app)
        .expect("spawns");
    let ended = run_tasks(&probe, &mut app);
    assert!(ended[0].starts_with("failed unknown function"), "{ended:?}");
}

#[test]
fn a_filter_set_after_modules_ran_takes_effect_on_the_next_call() {
    for case in cases() {
        let mut e = engine(SRC);
        let probe = Probe::new();
        // Run twice, so every call site has remembered what it found.
        let first = run(&e, &probe, case.f);
        assert_eq!(run(&e, &probe, case.f), first, "{}", case.f);
        let refuse = case.refuse;
        e.set_outside_filter(move |i| !refuse(i));
        let refused = run(&e, &probe, case.f);
        let missing = run(&engine(SRC), &Probe::lacking(&[case.lack]), case.f);
        assert_eq!(refused, missing, "{}", case.f);
        // And a new filter that allows it again takes effect too.
        e.set_outside_filter(|_| true);
        assert_eq!(run(&e, &probe, case.f), first, "{}", case.f);
    }
}

#[test]
fn hints_and_near_misses_offer_only_allowed_items() {
    const TYPOS: &str = r#"
pub fn near() -> String { other::accent() }
pub fn ambiguous() -> String { theme::tint() }
pub fn fn_typo() -> AnyElement { dvi().into_any_element() }
pub fn method_typo() -> AnyElement { div().gap_3().into_any_element() }
pub fn value_typo() -> f64 { rems(1.0).as_f3() }
"#;
    let tints = |t: &mut HostTable<Probe>| {
        t.register_fn("a::theme::tint", |_, _| Ok(RtVal::Data(HotVal::str("a"))));
        t.register_fn("b::theme::tint", |_, _| Ok(RtVal::Data(HotVal::str("b"))));
    };
    let without_b = |t: &mut HostTable<Probe>| {
        t.register_fn("a::theme::tint", |_, _| Ok(RtVal::Data(HotVal::str("a"))));
    };
    let unfiltered = engine(TYPOS);
    let all = Probe::with_host(&[], tints);
    // Without a filter: every candidate is offered.
    let near = run(&unfiltered, &all, "near").expect_err("unknown");
    assert!(
        near.contains("`brand::accent`") && near.contains("`theme::accent`"),
        "{near}"
    );
    assert!(run(&unfiltered, &all, "ambiguous")
        .expect_err("ambiguous")
        .contains("b::theme::tint"));
    assert!(run(&unfiltered, &all, "fn_typo")
        .expect_err("typo")
        .contains("Did you mean `div(...)`?"));
    assert!(run(&unfiltered, &all, "method_typo")
        .expect_err("typo")
        .contains("Did you mean '.gap_2()'?"));
    assert!(run(&unfiltered, &all, "value_typo")
        .expect_err("typo")
        .contains("Did you mean '.as_f32()'?"));

    // Refused: what a backend without them offers.
    type Refuse = fn(OutsideItem<'_>) -> bool;
    let refusals: [(&str, Refuse, &str, &str); 5] = [
        (
            "near",
            |i| is_fn(i, &["brand", "accent"], true),
            "host:brand::accent",
            "brand::accent",
        ),
        (
            "ambiguous",
            |i| is_fn(i, &["b", "theme", "tint"], true),
            "",
            "b::theme::tint",
        ),
        (
            "fn_typo",
            |i| is_fn(i, &["div"], false),
            "fn:div",
            "div(...)",
        ),
        (
            "method_typo",
            |i| i == OutsideItem::ElementMethod("gap_2"),
            "method:gap_2",
            ".gap_2()",
        ),
        (
            "value_typo",
            |i| {
                i == OutsideItem::ValueMethod {
                    type_name: "Rem",
                    method: "as_f32",
                }
            },
            "vmethod:as_f32",
            ".as_f32()",
        ),
    ];
    for (f, refuse, lack, gone) in refusals {
        let mut e = engine(TYPOS);
        e.set_outside_filter(move |i| !refuse(i));
        let refused = run(&e, &Probe::with_host(&[], tints), f);
        let missing = run(&engine(TYPOS), &Probe::with_host(&[lack], without_b), f);
        assert_eq!(refused, missing, "{f}");
        let shown = refused.as_ref().map_or_else(|d| d.clone(), |v| v.clone());
        assert!(!shown.contains(gone), "{f}: {shown}");
        if f == "ambiguous" {
            // `a::theme::tint` answers alone.
            assert_eq!(refused, Ok("\"a\"".into()));
        }
    }
}

#[test]
fn without_a_filter_nothing_is_asked_and_an_allow_all_filter_changes_nothing() {
    let mut fns: Vec<&str> = cases().iter().map(|c| c.f).collect();
    fns.dedup();
    let plain = engine(SRC);
    let mut allow_all = engine(SRC);
    let asked = Rc::new(RefCell::new(0usize));
    let n = asked.clone();
    allow_all.set_outside_filter(move |_| {
        *n.borrow_mut() += 1;
        true
    });
    for f in fns {
        let a = Probe::new();
        let b = Probe::new();
        assert_eq!(run(&plain, &a, f), run(&allow_all, &b, f), "{f}");
        assert_eq!(a.logged(), b.logged(), "{f}");
    }
    assert!(*asked.borrow() > 0);
}
