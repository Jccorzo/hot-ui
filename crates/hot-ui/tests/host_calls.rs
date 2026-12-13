//! The fast host-call interface: builder methods applied where the element stands
//! ([`UiBackend::node_call`]), core constructors called with their arguments where the VM holds
//! them ([`UiBackend::fn_call`]), and the lookups a call site keeps until the host table changes.

#![cfg(feature = "dev")]

use std::cell::RefCell;
use std::rc::Rc;

use hot_ui::{
    Ctx, EvalLimits, HostTable, HotDiagnostic, HotEngine, HotVal, LocalStateHandle, RtVal,
    UiBackend,
};

mod common;
use common::*;

const SRC: &str = r#"
fn label() -> String { "module".to_string() }

#[hot_ui::hot_ui]
fn view(window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
    div()
        .id("root")
        .gap_2()
        .child(div().p_4().child(label()))
        .child(h_flex().id("row").child("b"))
        .into_any_element()
}
"#;

fn engine() -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module("m", SRC).expect("compiles");
    e
}

fn render<B: UiBackend<Window = FakeWindow, Cx = FakeCx>>(e: &HotEngine, b: &B) -> B::Element {
    let mut window = FakeWindow::default();
    let mut cx = FakeCx::default();
    e.render(
        b,
        "m",
        "view",
        vec![RtVal::Window, RtVal::Cx],
        None,
        Some(&mut window),
        &mut cx,
    )
    .expect("renders")
}

#[test]
fn every_builder_method_of_the_test_backend_runs_where_the_element_stands() {
    let e = engine();
    let _ = hot_ui::vm::stats::take();
    let el = render(&e, &FakeBackend::new());
    let stats = hot_ui::vm::stats::take();
    assert_eq!(
        el.summary,
        "div#root[gap_2](div[p_4](module);h_flex#row(b))"
    );
    assert_eq!(stats.node_calls, 0, "{stats:?}");
    assert_eq!(stats.in_place, 9, "{stats:?}");
}

#[test]
fn a_backend_with_only_the_vec_interface_builds_the_same_tree() {
    let e = engine();
    let fast = render(&e, &FakeBackend::new());
    let _ = hot_ui::vm::stats::take();
    let plain = render(&e, &VecOnly::new());
    let stats = hot_ui::vm::stats::take();
    assert_eq!(plain.summary, fast.summary);
    // `gap_2`, `p_4` and the four `child` calls through `node_method_in_place`; the two `id`
    // calls and `into_any_element` by value.
    assert_eq!((stats.in_place, stats.node_calls), (6, 3), "{stats:?}");
}

#[test]
fn a_call_site_asks_each_backend_type_for_its_own_ids() {
    let e = engine();
    render(&e, &FakeBackend::new());
    render(&e, &VecOnly::new());
    let _ = hot_ui::vm::stats::take();
    let el = render(&e, &FakeBackend::new());
    let stats = hot_ui::vm::stats::take();
    assert!(el.summary.starts_with("div#root"), "{}", el.summary);
    assert_eq!((stats.in_place, stats.node_calls), (9, 0), "{stats:?}");
}

#[test]
fn a_core_constructor_call_follows_the_host_table_when_it_changes() {
    let e = engine();
    assert!(render(&e, &FakeBackend::new())
        .summary
        .starts_with("div#root"));
    let host_div = FakeBackend::with_host(|t| {
        t.register_fn("div", |_, _| Ok(RtVal::Node(FakeNode::new("host_div"))));
    });
    let el = render(&e, &host_div);
    assert!(el.summary.starts_with("host_div#root"), "{}", el.summary);
    assert!(render(&e, &FakeBackend::new())
        .summary
        .starts_with("div#root"));
}

#[test]
fn a_module_function_is_not_shadowed_by_a_host_function_of_the_same_name() {
    // Names resolve in the engine first: the host answers only what nothing there names.
    let e = engine();
    assert!(render(&e, &FakeBackend::new()).summary.contains("(module)"));
    let host_label = FakeBackend::with_host(|t| {
        t.register_fn("label", |_, _| Ok(RtVal::Data(HotVal::str("host"))));
        t.register_fn("ui::label", |_, _| Ok(RtVal::Data(HotVal::str("alias"))));
    });
    let el = render(&e, &host_label);
    assert!(el.summary.contains("(module)"), "{}", el.summary);
    assert!(render(&e, &FakeBackend::new()).summary.contains("(module)"));
}

#[test]
fn registering_anything_changes_the_host_table_stamp() {
    let mut t: HostTable<FakeBackend> = HostTable::new();
    let other: HostTable<FakeBackend> = HostTable::new();
    assert_ne!(t.stamp(), other.stamp());
    let mut seen = vec![t.stamp()];
    t.register_fn("f", |_, _| Ok(RtVal::Data(HotVal::Unit)));
    seen.push(t.stamp());
    t.register_const("C", HotVal::Int(1));
    seen.push(t.stamp());
    t.register_methods("T", &["m"], |_, _, _, _| Ok(None));
    seen.push(t.stamp());
    t.register_fields::<FakePx>(|_, _| None);
    seen.push(t.stamp());
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), 5);
}

/// A backend written against the `Vec<RtVal>` interface only: it overrides neither
/// `node_call` nor `fn_call`, so the VM reaches it through their default implementations.
#[derive(Clone)]
struct VecOnly {
    host: Rc<HostTable<Self>>,
}

impl VecOnly {
    fn new() -> Self {
        VecOnly {
            host: Rc::new(HostTable::new()),
        }
    }
}

impl UiBackend for VecOnly {
    type Window = FakeWindow;
    type Cx = FakeCx;
    type Node = FakeNode;
    type Element = FakeElement;
    type State = Rc<RefCell<HotVal>>;

    fn host(&self) -> &HostTable<Self> {
        &self.host
    }

    fn call_fn(
        &self,
        path: &[String],
        _args: Vec<RtVal<Self>>,
        _ctx: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        Ok(match path {
            [one] if matches!(one.as_str(), "div" | "h_flex") => {
                Some(RtVal::Node(FakeNode::new(one)))
            }
            _ => None,
        })
    }

    fn node_method_in_place(
        &self,
        node: &mut FakeNode,
        method: &str,
        args: &mut Vec<RtVal<Self>>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<bool, String> {
        match method {
            "gap_2" | "p_4" => node.classes.push(method.to_string()),
            "child" => {
                let el = self.into_element(args.remove(0), ctx)?;
                node.children.push(el);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn node_method(
        &self,
        node: FakeNode,
        method: &str,
        args: Vec<RtVal<Self>>,
        _ctx: &mut Ctx<'_, Self>,
    ) -> Result<RtVal<Self>, String> {
        match method {
            "id" => Ok(RtVal::Node(node.id(args[0].as_str().unwrap_or("")))),
            "into_any_element" => Ok(RtVal::Element(node.into_any_element())),
            _ => Err(format!("unknown method `.{method}()` on FakeNode")),
        }
    }

    fn value_method(
        &self,
        _recv: &HotVal,
        _method: &str,
        _args: Vec<RtVal<Self>>,
        _ctx: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        Ok(None)
    }

    fn into_element(
        &self,
        value: RtVal<Self>,
        _ctx: &mut Ctx<'_, Self>,
    ) -> Result<FakeElement, String> {
        match value {
            RtVal::Node(n) => Ok(n.into_any_element()),
            RtVal::Element(e) => Ok(e),
            RtVal::Data(h) => Ok(FakeElement::from(h.display())),
            _ => Err("cannot convert to FakeElement".into()),
        }
    }

    fn empty_element(&self, _ctx: &mut Ctx<'_, Self>) -> FakeElement {
        FakeElement::from("<empty>")
    }

    fn use_keyed_state(
        &self,
        _key: &LocalStateHandle,
        init: HotVal,
        _ctx: &mut Ctx<'_, Self>,
    ) -> Self::State {
        Rc::new(RefCell::new(init))
    }

    fn read_state(&self, state: &Self::State, _ctx: &mut Ctx<'_, Self>) -> HotVal {
        state.borrow().clone()
    }

    fn write_state(
        &self,
        state: &Self::State,
        value: HotVal,
        _notify: bool,
        _ctx: &mut Ctx<'_, Self>,
    ) {
        *state.borrow_mut() = value;
    }

    fn error_element(&self, diag: &HotDiagnostic, _ctx: &mut Ctx<'_, Self>) -> FakeElement {
        FakeElement::from(format!("ERR:{}", diag.one_line()))
    }

    fn known_methods(&self) -> Vec<&'static str> {
        vec!["id", "gap_2", "p_4", "child", "into_any_element"]
    }
}
