//! The GPUI-free test backend shared by the integration tests: a fake window, app context,
//! node and element, a handful of fake widgets with typed callbacks, and (with `dev`) a
//! `UiBackend` that interprets the same API.

#![allow(dead_code, clippy::new_ret_no_self)]

use std::rc::Rc;

use hot_ui::HotVal;
#[cfg(feature = "dev")]
use std::cell::RefCell;
#[cfg(feature = "dev")]
use std::collections::HashMap;

#[cfg(feature = "dev")]
use hot_ui::{
    Args, Ctx, HostTable, HotDiagnostic, LocalStateHandle, NodeCall, RtVal, StyleBatch, UiBackend,
};

/// Resets the registry for one test.
#[cfg(feature = "dev")]
pub fn reset_registry() {
    hot_ui::HotRegistry::global().reset_for_test();
}

#[derive(Default)]
pub struct FakeWindow {
    #[cfg(feature = "dev")]
    pub states: HashMap<String, Rc<RefCell<HotVal>>>,
    #[cfg(feature = "dev")]
    pub notifies: usize,
}

/// The app context: every action a view emits lands in `actions` (as its interpreted value,
/// so one context serves every action type).
#[derive(Default)]
pub struct FakeCx {
    pub actions: Vec<HotVal>,
    /// Tasks handed over by `.detach()`, run by [`run_tasks`].
    #[cfg(feature = "dev")]
    pub tasks: Vec<FakeTask>,
    /// How each task [`run_tasks`] saw end did end (`done`, `failed` or `cancelled`), in order.
    #[cfg(feature = "dev")]
    pub ended: Vec<&'static str>,
}

/// A detached task and the host future it waits on.
#[cfg(feature = "dev")]
pub struct FakeTask {
    pub task: hot_ui::HotTask<FakeBackend>,
    pub waiting: Option<hot_ui::HostFuture>,
    pub started: bool,
}

/// The test backend's executor: one thread, no timers. Runs every detached task (and every
/// task those spawn) until each has ended or waits on a host future that is not ready; returns
/// how many tasks still wait. Tests resolve the futures by hand ([`Gate`]) and run it again.
/// `window` is `None` once the window is gone: a task that needs it is then resumed without
/// it, and [`hot_ui::HotTask::resume`] decides what that means.
#[cfg(feature = "dev")]
pub fn run_tasks(
    backend: &FakeBackend,
    mut window: Option<&mut FakeWindow>,
    cx: &mut FakeCx,
) -> usize {
    use std::task::{Context, Poll, Waker};
    let mut waiting = Vec::new();
    loop {
        let batch = std::mem::take(&mut cx.tasks);
        if batch.is_empty() {
            break;
        }
        for mut t in batch {
            let mut input = None;
            if let Some(fut) = t.waiting.as_mut() {
                match fut.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                    Poll::Ready(out) => input = Some(out),
                    Poll::Pending => {
                        waiting.push(t);
                        continue;
                    }
                }
                t.waiting = None;
            } else if t.started {
                continue;
            }
            t.started = true;
            let win = match window.as_deref_mut() {
                Some(w) if t.task.needs_window() => Some(w),
                _ => None,
            };
            match t.task.resume(backend, win, cx, input) {
                hot_ui::TaskStep::Wait(fut) => {
                    t.waiting = Some(fut);
                    cx.tasks.push(t);
                }
                hot_ui::TaskStep::Done(_) => cx.ended.push("done"),
                hot_ui::TaskStep::Failed(_) => cx.ended.push("failed"),
                hot_ui::TaskStep::Cancelled => cx.ended.push("cancelled"),
                _ => cx.ended.push("other"),
            }
        }
    }
    let n = waiting.len();
    cx.tasks = waiting;
    n
}

/// A future the test completes by hand: [`Gate::open`] gives its output.
#[cfg(feature = "dev")]
#[derive(Clone, Default)]
pub struct Gate(pub Rc<RefCell<Option<Result<HotVal, String>>>>);

#[cfg(feature = "dev")]
impl Gate {
    pub fn open(&self, out: Result<HotVal, String>) {
        *self.0.borrow_mut() = Some(out);
    }

    /// The future that ends when the gate opens.
    pub fn wait(&self) -> impl std::future::Future<Output = Result<HotVal, String>> + 'static {
        let gate = self.clone();
        std::future::poll_fn(move |_| match gate.0.borrow_mut().take() {
            Some(out) => std::task::Poll::Ready(out),
            None => std::task::Poll::Pending,
        })
    }
}

pub type ClickFn = Rc<dyn Fn(&mut FakeWindow, &mut FakeCx)>;

/// A typed widget callback, fired with the payload as a value (`Bool`, `Int`, `List`).
pub type EventFn = Rc<dyn Fn(&HotVal, &mut FakeWindow, &mut FakeCx)>;

#[derive(Clone)]
pub struct FakeNode {
    pub tag: String,
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub children: Vec<FakeElement>,
    pub on_click: Option<ClickFn>,
    pub events: Vec<(String, EventFn)>,
}

#[derive(Clone)]
pub struct FakeElement {
    pub summary: String,
    pub clicks: Vec<(String, ClickFn)>,
    /// `("<id>.<method>", callback)` for every typed widget callback in the tree.
    pub events: Vec<(String, EventFn)>,
}

impl FakeElement {
    /// Fires the typed callback registered as `name` (`"<id>.<method>"`).
    pub fn fire(&self, name: &str, payload: HotVal, w: &mut FakeWindow, cx: &mut FakeCx) {
        let (_, f) = self
            .events
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("no event `{name}` in {}", self.summary));
        f(&payload, w, cx);
    }
}

impl FakeNode {
    pub fn new(tag: &str) -> Self {
        FakeNode {
            tag: tag.to_string(),
            id: None,
            classes: Vec::new(),
            children: Vec::new(),
            on_click: None,
            events: Vec::new(),
        }
    }
    pub fn id(mut self, id: &str) -> Self {
        self.id = Some(id.to_string());
        self
    }
    pub fn gap_2(mut self) -> Self {
        self.classes.push("gap_2".into());
        self
    }
    pub fn p_4(mut self) -> Self {
        self.classes.push("p_4".into());
        self
    }
    pub fn child(mut self, el: impl Into<FakeElement>) -> Self {
        self.children.push(el.into());
        self
    }
    pub fn children(mut self, els: impl IntoIterator<Item = FakeElement>) -> Self {
        self.children.extend(els);
        self
    }
    pub fn on_click(mut self, f: impl Fn(&mut FakeWindow, &mut FakeCx) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
    fn event(mut self, method: &str, f: EventFn) -> Self {
        let name = format!("{}.{method}", self.id.clone().unwrap_or_default());
        self.events.push((name, f));
        self
    }
    pub fn into_any_element(self) -> FakeElement {
        let mut clicks = Vec::new();
        if let Some(cb) = self.on_click {
            clicks.push((self.id.clone().unwrap_or_default(), cb));
        }
        let mut events = self.events;
        let mut parts = Vec::new();
        for c in self.children {
            clicks.extend(c.clicks);
            events.extend(c.events);
            parts.push(c.summary);
        }
        let id_part = self.id.map(|i| format!("#{i}")).unwrap_or_default();
        let cls = if self.classes.is_empty() {
            String::new()
        } else {
            format!("[{}]", self.classes.join(","))
        };
        FakeElement {
            summary: format!("{}{id_part}{cls}({})", self.tag, parts.join(";")),
            clicks,
            events,
        }
    }
}

impl From<&str> for FakeElement {
    fn from(s: &str) -> Self {
        FakeElement {
            summary: s.to_string(),
            clicks: Vec::new(),
            events: Vec::new(),
        }
    }
}

impl From<String> for FakeElement {
    fn from(s: String) -> Self {
        FakeElement {
            summary: s,
            clicks: Vec::new(),
            events: Vec::new(),
        }
    }
}

impl From<FakeNode> for FakeElement {
    fn from(n: FakeNode) -> Self {
        n.into_any_element()
    }
}

pub fn div() -> FakeNode {
    FakeNode::new("div")
}

pub fn h_flex() -> FakeNode {
    FakeNode::new("h_flex")
}

/// What a fake widget constructor accepts as an id, like `impl Into<ElementId>`: a string,
/// a `usize`, or a `(name, index)` pair.
pub struct FakeId(pub String);

impl From<&str> for FakeId {
    fn from(s: &str) -> Self {
        FakeId(s.to_string())
    }
}

impl From<String> for FakeId {
    fn from(s: String) -> Self {
        FakeId(s)
    }
}

impl From<usize> for FakeId {
    fn from(n: usize) -> Self {
        FakeId(n.to_string())
    }
}

impl From<(&str, usize)> for FakeId {
    fn from((s, n): (&str, usize)) -> Self {
        FakeId(format!("{s}-{n}"))
    }
}

impl From<(String, usize)> for FakeId {
    fn from((s, n): (String, usize)) -> Self {
        FakeId(format!("{s}-{n}"))
    }
}

/// A widget whose callbacks hand the closure a `&P` (`&bool`, `&usize`, `&Vec<usize>`,
/// `&Vec<bool>`), like the kit's switches, radio groups and button groups.
pub struct FakeWidget<P> {
    node: FakeNode,
    _payload: std::marker::PhantomData<P>,
}

impl<P: hot_ui::HotValue + 'static> FakeWidget<P> {
    fn new(tag: &str, id: impl Into<FakeId>) -> Self {
        FakeWidget {
            node: FakeNode::new(tag).id(&id.into().0),
            _payload: std::marker::PhantomData,
        }
    }
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.node = self.node.child(label.into());
        self
    }
    fn typed(
        mut self,
        method: &str,
        f: impl Fn(&P, &mut FakeWindow, &mut FakeCx) + 'static,
    ) -> Self {
        let f: EventFn = Rc::new(move |v, w, cx| {
            let p = P::from_hot(v).unwrap_or_else(|| panic!("payload {v:?} does not fit"));
            f(&p, w, cx)
        });
        self.node = self.node.event(method, f);
        self
    }
    pub fn on_click(self, f: impl Fn(&P, &mut FakeWindow, &mut FakeCx) + 'static) -> Self {
        self.typed("on_click", f)
    }
    pub fn on_change(self, f: impl Fn(&P, &mut FakeWindow, &mut FakeCx) + 'static) -> Self {
        self.typed("on_change", f)
    }
    pub fn into_any_element(self) -> FakeElement {
        self.node.into_any_element()
    }
}

impl<P: hot_ui::HotValue + 'static> From<FakeWidget<P>> for FakeElement {
    fn from(w: FakeWidget<P>) -> Self {
        w.into_any_element()
    }
}

/// The fake widget types: tag and payload of each.
const FAKE_WIDGETS: &[(&str, &str)] = &[
    ("Switch", "switch"),
    ("RadioGroup", "radio_group"),
    ("ButtonGroup", "button_group"),
    ("ToggleGroup", "toggle_group"),
];

pub struct Switch;
impl Switch {
    pub fn new(id: impl Into<FakeId>) -> FakeWidget<bool> {
        FakeWidget::new("switch", id)
    }
}

pub struct RadioGroup;
impl RadioGroup {
    pub fn new(id: impl Into<FakeId>) -> FakeWidget<usize> {
        FakeWidget::new("radio_group", id)
    }
}

pub struct ButtonGroup;
impl ButtonGroup {
    pub fn new(id: impl Into<FakeId>) -> FakeWidget<Vec<usize>> {
        FakeWidget::new("button_group", id)
    }
}

pub struct ToggleGroup;
impl ToggleGroup {
    pub fn new(id: impl Into<FakeId>) -> FakeWidget<Vec<bool>> {
        FakeWidget::new("toggle_group", id)
    }
}

/// The interpreted side of [`FakeId`]: the same three forms, and an error (never a silently
/// wrapped id) for anything else, a negative index included.
#[cfg(feature = "dev")]
pub fn fake_id(v: Option<&RtVal<FakeBackend>>) -> Result<String, String> {
    let bad = || "expects an element id: a string, a usize or a (name, index) tuple".to_string();
    match v.and_then(RtVal::as_hot) {
        Some(HotVal::Str(s)) => Ok(s.to_string()),
        Some(HotVal::Int(n)) => usize::try_from(*n)
            .map(|n| n.to_string())
            .map_err(|_| bad()),
        Some(HotVal::Tuple(items)) if items.len() == 2 => {
            let name = items[0].as_str().ok_or_else(bad)?;
            let ix = items[1]
                .as_int()
                .and_then(|i| usize::try_from(i).ok())
                .ok_or_else(bad)?;
            Ok(format!("{name}-{ix}"))
        }
        _ => Err(bad()),
    }
}

#[cfg(feature = "dev")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FakePx(pub f32);

/// The methods and functions the test backend serves through the fast interface, by id.
#[cfg(feature = "dev")]
const FAST_METHODS: &[&str] = &["gap_2", "p_4", "id", "into_any_element", "child"];
#[cfg(feature = "dev")]
const FAST_FNS: &[&str] = &["div", "h_flex", "v_flex"];

#[cfg(feature = "dev")]
#[derive(Clone)]
pub struct FakeBackend {
    host: Rc<HostTable<Self>>,
}

#[cfg(feature = "dev")]
impl FakeBackend {
    pub fn new() -> Self {
        let mut table = HostTable::new();
        table.register_const("brand::APP_NAME", HotVal::str("demo"));
        table.register_fn("px", |args, _| {
            let v = args.first().and_then(RtVal::as_f64).unwrap_or(0.0) as f32;
            Ok(RtVal::Data(HotVal::opaque(FakePx(v))))
        });
        table.register_methods("FakePx", &["as_f32"], |recv, method, _, _| {
            if let Some(p) = recv.downcast_opaque::<FakePx>() {
                if method == "as_f32" {
                    return Ok(Some(RtVal::Data(HotVal::Float(f64::from(p.0)))));
                }
            }
            Ok(None)
        });
        FakeBackend {
            host: Rc::new(table),
        }
    }

    /// The test backend with more host functions, constants or methods registered.
    pub fn with_host(register: impl FnOnce(&mut HostTable<Self>)) -> Self {
        let mut b = FakeBackend::new();
        let table = Rc::get_mut(&mut b.host).expect("a new table has one owner");
        register(table);
        b
    }
}

#[cfg(feature = "dev")]
impl UiBackend for FakeBackend {
    type Window = FakeWindow;
    type Cx = FakeCx;
    type Node = FakeNode;
    type Element = FakeElement;
    type State = Rc<RefCell<HotVal>>;

    fn host(&self) -> &HostTable<Self> {
        &self.host
    }

    fn binop(
        &self,
        op: hot_ui::ir::BinOp,
        lhs: &HotVal,
        rhs: &HotVal,
    ) -> Result<Option<HotVal>, String> {
        use hot_ui::ir::BinOp;
        if let (Some(a), Some(b)) = (
            lhs.downcast_opaque::<FakePx>(),
            rhs.downcast_opaque::<FakePx>(),
        ) {
            return Ok(Some(match op {
                BinOp::Add => HotVal::opaque(FakePx(a.0 + b.0)),
                BinOp::Sub => HotVal::opaque(FakePx(a.0 - b.0)),
                BinOp::Div => HotVal::Float(f64::from(a.0 / b.0)),
                BinOp::Eq => HotVal::Bool(a.0 == b.0),
                BinOp::Ne => HotVal::Bool(a.0 != b.0),
                BinOp::Lt => HotVal::Bool(a.0 < b.0),
                BinOp::Le => HotVal::Bool(a.0 <= b.0),
                BinOp::Gt => HotVal::Bool(a.0 > b.0),
                BinOp::Ge => HotVal::Bool(a.0 >= b.0),
                _ => return Ok(None),
            }));
        }
        if let (Some(a), Some(f)) = (lhs.downcast_opaque::<FakePx>(), rhs.as_float()) {
            return Ok(Some(match op {
                BinOp::Mul => HotVal::opaque(FakePx(a.0 * f as f32)),
                BinOp::Div => HotVal::opaque(FakePx(a.0 / f as f32)),
                _ => return Ok(None),
            }));
        }
        if let (Some(f), Some(b)) = (lhs.as_float(), rhs.downcast_opaque::<FakePx>()) {
            if op == BinOp::Mul {
                return Ok(Some(HotVal::opaque(FakePx(f as f32 * b.0))));
            }
        }
        Ok(None)
    }

    fn call_fn(
        &self,
        path: &[String],
        args: Vec<RtVal<Self>>,
        _ctx: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        if let [.., ty, f] = path {
            if f == "new" {
                if let Some((_, tag)) = FAKE_WIDGETS.iter().find(|(name, _)| name == ty) {
                    let id = fake_id(args.first()).map_err(|e| format!("`{ty}::new` {e}"))?;
                    return Ok(Some(RtVal::Node(FakeNode::new(tag).id(&id))));
                }
            }
        }
        match path.last().map(String::as_str) {
            Some("div") => Ok(Some(RtVal::Node(FakeNode::new("div")))),
            Some("h_flex") => Ok(Some(RtVal::Node(FakeNode::new("h_flex")))),
            Some("v_flex") => Ok(Some(RtVal::Node(FakeNode::new("v_flex")))),
            _ => Ok(None),
        }
    }

    fn node_method_in_place(
        &self,
        node: &mut Self::Node,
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

    /// The fast interface: the builder methods the fake applies where the element stands,
    /// dispatched on the number `method_id` gave the name, reading the arguments where the VM
    /// holds them.
    fn method_id(&self, name: &str) -> Option<u32> {
        FAST_METHODS
            .iter()
            .position(|m| *m == name)
            .map(|i| i as u32)
    }

    fn fn_id(&self, path: &[String]) -> Option<u32> {
        match path {
            [one] => FAST_FNS.iter().position(|f| *f == one).map(|i| i as u32),
            _ => None,
        }
    }

    fn node_call(
        &self,
        node: &mut Self::Node,
        method: &str,
        id: Option<u32>,
        args: &mut Args<'_, Self>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<NodeCall<Self>, String> {
        let Some(id) = id else {
            return Ok(NodeCall::Declined);
        };
        assert_eq!(FAST_METHODS[id as usize], method, "the id names the method");
        match id {
            0 | 1 => node.classes.push(method.to_string()),
            2 => node.id = Some(args.str(0).unwrap_or("").to_string()),
            3 => {
                let n = std::mem::replace(node, FakeNode::new("moved"));
                return Ok(NodeCall::Value(RtVal::Element(n.into_any_element())));
            }
            _ => {
                let el = match args.take_node(0) {
                    Some(n) => n.into_any_element(),
                    None => {
                        let v = args.take(0).ok_or("child expects 1 argument")?;
                        self.into_element(v, ctx)?
                    }
                };
                node.children.push(el);
            }
        }
        Ok(NodeCall::Applied)
    }

    /// Style fusion: `gap_2` and `p_4` without arguments fold; a `div` takes a batch, any other
    /// element runs the calls one by one.
    fn style_op(&self, method: &str, args: &[HotVal]) -> Option<u32> {
        match method {
            "gap_2" | "p_4" if args.is_empty() => self.method_id(method),
            _ => None,
        }
    }

    fn apply_style_batch(
        &self,
        node: &mut Self::Node,
        batch: &StyleBatch,
        _ctx: &mut Ctx<'_, Self>,
    ) -> Result<bool, String> {
        if node.tag != "div" {
            return Ok(false);
        }
        for op in batch.ops() {
            node.classes
                .push(FAST_METHODS[op.id() as usize].to_string());
        }
        Ok(true)
    }

    fn fn_call(
        &self,
        path: &[String],
        id: Option<u32>,
        args: &mut Args<'_, Self>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        match id {
            Some(i) => Ok(Some(RtVal::Node(FakeNode::new(FAST_FNS[i as usize])))),
            None => self.call_fn(path, args.take_vec(), ctx),
        }
    }

    fn node_method(
        &self,
        mut node: Self::Node,
        method: &str,
        mut args: Vec<RtVal<Self>>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<RtVal<Self>, String> {
        let is_widget = FAKE_WIDGETS.iter().any(|(_, tag)| *tag == node.tag);
        match method {
            "id" => {
                let s = args.first().and_then(RtVal::as_str).unwrap_or("");
                node.id = Some(s.to_string());
                Ok(RtVal::Node(node))
            }
            "gap_2" => Ok(RtVal::Node(node.gap_2())),
            "p_4" => Ok(RtVal::Node(node.p_4())),
            "label" if is_widget => {
                let el = self.into_element(args.remove(0), ctx)?;
                Ok(RtVal::Node(node.child(el)))
            }
            "child" => {
                let el = self.into_element(args.remove(0), ctx)?;
                Ok(RtVal::Node(node.child(el)))
            }
            "children" => {
                let arg = args.remove(0);
                let mut out = Vec::new();
                match arg {
                    RtVal::List(items) => {
                        for it in items {
                            out.push(self.into_element(it, ctx)?);
                        }
                    }
                    RtVal::Data(HotVal::List(items)) => {
                        for it in items.iter() {
                            out.push(self.into_element(RtVal::Data(it.clone()), ctx)?);
                        }
                    }
                    _ => {}
                }
                Ok(RtVal::Node(node.children(out)))
            }
            "on_click" | "on_change" if is_widget => {
                let RtVal::Closure(cl) = args.remove(0) else {
                    return Err(format!("{method} expects closure"));
                };
                let backend = ctx.backend.clone();
                let f: EventFn = Rc::new(move |payload, w, cx| {
                    let call_args = match cl.arity() {
                        0 => Vec::new(),
                        1 => vec![RtVal::Data(payload.clone())],
                        2 => vec![RtVal::Data(payload.clone()), RtVal::Cx],
                        _ => vec![RtVal::Data(payload.clone()), RtVal::Window, RtVal::Cx],
                    };
                    let _ = hot_ui::dispatch::invoke_event_closure(
                        &backend,
                        &cl,
                        call_args,
                        Some(w),
                        cx,
                    );
                });
                Ok(RtVal::Node(node.event(method, f)))
            }
            "on_click" => {
                let RtVal::Closure(cl) = args.remove(0) else {
                    return Err("on_click expects closure".into());
                };
                let backend = ctx.backend.clone();
                node.on_click = Some(Rc::new(move |w, cx| {
                    let call_args = match cl.arity() {
                        0 => Vec::new(),
                        2 => vec![RtVal::Window, RtVal::Cx],
                        _ => vec![RtVal::Data(HotVal::Unit), RtVal::Window, RtVal::Cx],
                    };
                    let _ = hot_ui::dispatch::invoke_event_closure(
                        &backend,
                        &cl,
                        call_args,
                        Some(w),
                        cx,
                    );
                }));
                Ok(RtVal::Node(node))
            }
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
    ) -> Result<Self::Element, String> {
        match value {
            RtVal::Node(n) => Ok(n.into_any_element()),
            RtVal::Element(e) => Ok(e),
            RtVal::Data(h) => Ok(FakeElement::from(h.display())),
            _ => Err("cannot convert to FakeElement".into()),
        }
    }

    fn empty_element(&self, _ctx: &mut Ctx<'_, Self>) -> Self::Element {
        FakeElement::from("<empty>")
    }

    fn use_keyed_state(
        &self,
        key: &LocalStateHandle,
        init: HotVal,
        ctx: &mut Ctx<'_, Self>,
    ) -> Self::State {
        let win = ctx.window.as_deref_mut().expect("window required");
        win.states
            .entry(key.storage_key())
            .or_insert_with(|| Rc::new(RefCell::new(init)))
            .clone()
    }

    fn read_state(&self, state: &Self::State, _ctx: &mut Ctx<'_, Self>) -> HotVal {
        state.borrow().clone()
    }

    fn write_state(
        &self,
        state: &Self::State,
        value: HotVal,
        notify: bool,
        ctx: &mut Ctx<'_, Self>,
    ) {
        *state.borrow_mut() = value;
        if notify {
            if let Some(w) = ctx.window.as_deref_mut() {
                w.notifies += 1;
            }
        }
    }

    fn error_element(&self, diag: &HotDiagnostic, _ctx: &mut Ctx<'_, Self>) -> Self::Element {
        FakeElement::from(format!("ERR:{}", diag.one_line()))
    }

    fn spawn(&self, task: hot_ui::HotTask<Self>, ctx: &mut Ctx<'_, Self>) -> Result<(), String> {
        ctx.cx.tasks.push(FakeTask {
            task,
            waiting: None,
            started: false,
        });
        Ok(())
    }

    fn known_methods(&self) -> Vec<&'static str> {
        vec![
            "id",
            "gap_2",
            "p_4",
            "label",
            "child",
            "children",
            "on_click",
            "on_change",
            "into_any_element",
        ]
    }
}

/// A backend without UI, for engine tests that only compute values (`vm` alone is enough):
/// elements are the debug text of the value.
#[cfg(feature = "vm")]
#[derive(Clone)]
pub struct Data(Rc<hot_ui::HostTable<Data>>);

#[cfg(feature = "vm")]
impl Data {
    pub fn new() -> Self {
        Data(Rc::new(hot_ui::HostTable::new()))
    }

    /// The data backend with host functions or constants registered.
    #[allow(dead_code)]
    pub fn with_host(register: impl FnOnce(&mut hot_ui::HostTable<Data>)) -> Self {
        let mut t = hot_ui::HostTable::new();
        register(&mut t);
        Data(Rc::new(t))
    }
}

/// What `f` of `module` returns on `backend`, or its diagnostic as one line.
#[cfg(feature = "vm")]
#[allow(dead_code)]
pub fn call_on(e: &hot_ui::HotEngine, backend: &Data, module: &str, f: &str) -> String {
    match e.call(backend, module, f, Vec::new(), None, None, &mut ()) {
        Ok(v) => format!("{:?}", v.into_hot().unwrap_or(HotVal::Unit)),
        Err(d) => d.one_line(),
    }
}

#[cfg(feature = "vm")]
impl hot_ui::UiBackend for Data {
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
        _: Vec<hot_ui::RtVal<Self>>,
        _: &mut hot_ui::Ctx<'_, Self>,
    ) -> Result<Option<hot_ui::RtVal<Self>>, String> {
        Ok(None)
    }
    fn node_method(
        &self,
        _: (),
        m: &str,
        _: Vec<hot_ui::RtVal<Self>>,
        _: &mut hot_ui::Ctx<'_, Self>,
    ) -> Result<hot_ui::RtVal<Self>, String> {
        Err(format!("unknown method `.{m}()`"))
    }
    fn value_method(
        &self,
        _: &HotVal,
        _: &str,
        _: Vec<hot_ui::RtVal<Self>>,
        _: &mut hot_ui::Ctx<'_, Self>,
    ) -> Result<Option<hot_ui::RtVal<Self>>, String> {
        Ok(None)
    }
    fn known_methods(&self) -> Vec<&'static str> {
        Vec::new()
    }
    fn into_element(
        &self,
        v: hot_ui::RtVal<Self>,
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
    fn error_element(&self, d: &hot_ui::HotDiagnostic, _: &mut hot_ui::Ctx<'_, Self>) -> String {
        d.one_line()
    }
}

/// Runs `f` of `module` on [`Data`] with `args`.
#[cfg(feature = "vm")]
pub fn call_data(
    e: &hot_ui::HotEngine,
    module: &str,
    f: &str,
    args: Vec<HotVal>,
) -> Result<HotVal, hot_ui::HotDiagnostic> {
    let args = args.into_iter().map(hot_ui::RtVal::Data).collect();
    e.call(&Data::new(), module, f, args, None, None, &mut ())
        .map(|v| v.into_hot().unwrap_or(HotVal::Unit))
}

/// The debug text of what `f` of `module` returns; panics with the diagnostic when it fails.
#[cfg(feature = "vm")]
pub fn show_data(e: &hot_ui::HotEngine, module: &str, f: &str) -> String {
    match call_data(e, module, f, Vec::new()) {
        Ok(v) => format!("{v:?}"),
        Err(d) => panic!("{module}::{f} failed: {d}"),
    }
}

/// The diagnostic `f` of `module` fails with; panics when it returns a value.
#[cfg(feature = "vm")]
pub fn fails_data(e: &hot_ui::HotEngine, module: &str, f: &str) -> hot_ui::HotDiagnostic {
    match call_data(e, module, f, Vec::new()) {
        Ok(v) => panic!("{module}::{f} returned {v:?} instead of failing"),
        Err(d) => d,
    }
}

/// The 1-based line and column of the first occurrence of `needle` in `src`.
pub fn place_of(src: &str, needle: &str) -> (u32, u32) {
    let at = src
        .find(needle)
        .unwrap_or_else(|| panic!("`{needle}` not in the source"));
    let line = src[..at].matches('\n').count() as u32 + 1;
    let col = src[..at].rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1;
    (line, col)
}

/// The `Ui` of [`ImmBackend`], an immediate-mode toolkit in the shape of egui's: widgets are
/// drawn by calling methods on it, and what was drawn is the log.
#[cfg(feature = "dev")]
#[derive(Default)]
pub struct Ui {
    pub log: Vec<String>,
}

#[cfg(feature = "dev")]
impl Ui {
    pub fn label(&mut self, text: &str) {
        self.log.push(format!("label:{text}"));
    }

    pub fn button(&mut self, text: &str) -> ImmResponse {
        self.log.push(format!("button:{text}"));
        ImmResponse {
            text: text.to_string(),
        }
    }
}

/// What a widget of [`Ui`] returns: a host value (`egui::Response`).
#[cfg(feature = "dev")]
#[derive(Clone, Debug, PartialEq)]
pub struct ImmResponse {
    pub text: String,
}

/// A shared handle with interior mutability passed by `&` (`egui::Context`).
#[cfg(feature = "dev")]
#[derive(Clone, Default)]
pub struct ImmContext(pub std::sync::Arc<std::sync::Mutex<Vec<String>>>);

#[cfg(feature = "dev")]
impl ImmContext {
    pub fn log(&self, text: &str) {
        self.0.lock().unwrap().push(text.to_string());
    }

    pub fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

/// The element type of [`ImmBackend`], which none of its views return.
#[cfg(feature = "dev")]
#[derive(Debug, PartialEq)]
pub struct ImmFrame(pub String);

/// An immediate-mode backend: `Window = Ui`, `Cx = ()`. A failed run is logged in the `Ui`
/// (`run_failed:<message>`); `retry` is its [`UiBackend::retry_failed_version`].
#[cfg(feature = "dev")]
#[derive(Clone)]
pub struct ImmBackend {
    host: Rc<HostTable<Self>>,
    retry: bool,
}

#[cfg(feature = "dev")]
impl ImmBackend {
    pub fn new(retry: bool) -> Self {
        ImmBackend {
            host: Rc::new(HostTable::new()),
            retry,
        }
    }
}

#[cfg(feature = "dev")]
impl UiBackend for ImmBackend {
    type Window = Ui;
    type Cx = ();
    type Node = ();
    type Element = ImmFrame;
    type State = ();

    fn host(&self) -> &HostTable<Self> {
        &self.host
    }

    fn call_fn(
        &self,
        _: &[String],
        _: Vec<RtVal<Self>>,
        _: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        Ok(None)
    }

    fn node_method(
        &self,
        _: (),
        method: &str,
        _: Vec<RtVal<Self>>,
        _: &mut Ctx<'_, Self>,
    ) -> Result<RtVal<Self>, String> {
        Err(format!("unknown method `.{method}()`"))
    }

    fn value_method(
        &self,
        recv: &HotVal,
        method: &str,
        args: Vec<RtVal<Self>>,
        _: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        match (recv.downcast_opaque::<ImmContext>(), method) {
            (Some(c), "log") => {
                c.log(args.first().and_then(RtVal::as_str).unwrap_or_default());
                Ok(Some(RtVal::Data(HotVal::Unit)))
            }
            _ => Ok(None),
        }
    }

    fn window_method(
        &self,
        method: &str,
        args: Vec<RtVal<Self>>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        let ui = ctx.window.as_deref_mut().ok_or("no Ui")?;
        let text = args.first().and_then(RtVal::as_str).unwrap_or_default();
        match method {
            "label" => {
                ui.label(text);
                Ok(Some(RtVal::Data(HotVal::Unit)))
            }
            "button" => Ok(Some(RtVal::Data(HotVal::opaque(ui.button(text))))),
            "fail" => Err("the widget failed".to_string()),
            _ => Ok(None),
        }
    }

    fn into_element(&self, value: RtVal<Self>, _: &mut Ctx<'_, Self>) -> Result<ImmFrame, String> {
        match value {
            RtVal::Data(h) => Ok(ImmFrame(h.display())),
            other => Err(format!("cannot make a frame of {}", other.kind_name())),
        }
    }

    fn empty_element(&self, _: &mut Ctx<'_, Self>) -> ImmFrame {
        ImmFrame(String::new())
    }

    fn use_keyed_state(&self, _: &LocalStateHandle, _: HotVal, _: &mut Ctx<'_, Self>) {}

    fn read_state(&self, _: &(), _: &mut Ctx<'_, Self>) -> HotVal {
        HotVal::Unit
    }

    fn write_state(&self, _: &(), _: HotVal, _: bool, _: &mut Ctx<'_, Self>) {}

    fn error_element(&self, diag: &HotDiagnostic, _: &mut Ctx<'_, Self>) -> ImmFrame {
        ImmFrame(format!("ERR:{}", diag.one_line()))
    }

    fn run_failed(&self, diag: &HotDiagnostic, ctx: &mut Ctx<'_, Self>) {
        if let Some(ui) = ctx.window.as_deref_mut() {
            ui.log.push(format!("run_failed:{}", diag.message));
        }
    }

    fn retry_failed_version(&self) -> bool {
        self.retry
    }

    fn known_methods(&self) -> Vec<&'static str> {
        vec!["label", "button", "fail", "log"]
    }
}
