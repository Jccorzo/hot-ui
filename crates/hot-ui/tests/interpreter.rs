//! Standalone GPUI-free integration tests for `hot-ui` and `hot-ui-macros`.

use hot_ui::{HotAction, HotCallback, HotSlots, HotValue};

#[cfg(feature = "dev")]
use std::cell::RefCell;
#[cfg(feature = "dev")]
use std::collections::HashMap;
#[cfg(feature = "dev")]
use std::rc::Rc;

#[cfg(feature = "dev")]
use hot_ui::{
    Ctx, HostTable, HotDiagnostic, HotVal, HotWidget, LocalStateHandle, RtVal, UiBackend,
};

#[derive(Clone, Debug, PartialEq, HotValue)]
struct CardProps {
    title: String,
    items: Vec<String>,
    subtitle: Option<String>,
    mode: CardMode,
}

#[derive(Clone, Copy, Debug, PartialEq, HotValue)]
enum CardMode {
    Hub,
    Git,
}

#[derive(Clone, Debug, PartialEq, HotAction)]
enum CardAction {
    Click,
    Select(usize),
    Rename { next: String },
}

#[cfg(feature = "dev")]
#[derive(Clone, Debug, Default, PartialEq, HotWidget)]
#[hot_widget(default)]
struct BadgeWidget {
    label: String,
    active: bool,
}

#[derive(Default)]
struct FakeWindow {
    #[cfg(feature = "dev")]
    states: HashMap<String, Rc<RefCell<HotVal>>>,
    #[cfg(feature = "dev")]
    notifies: usize,
}

#[derive(Default)]
struct FakeCx {
    actions: Vec<CardAction>,
}

type ClickFn = std::rc::Rc<dyn Fn(&mut FakeWindow, &mut FakeCx)>;

#[derive(Clone)]
struct FakeNode {
    tag: String,
    id: Option<String>,
    classes: Vec<String>,
    children: Vec<FakeElement>,
    on_click: Option<ClickFn>,
}

#[derive(Clone)]
struct FakeElement {
    summary: String,
    clicks: Vec<(String, ClickFn)>,
}

impl FakeNode {
    fn new(tag: &str) -> Self {
        FakeNode {
            tag: tag.to_string(),
            id: None,
            classes: Vec::new(),
            children: Vec::new(),
            on_click: None,
        }
    }
    fn id(mut self, id: &str) -> Self {
        self.id = Some(id.to_string());
        self
    }
    fn gap_2(mut self) -> Self {
        self.classes.push("gap_2".into());
        self
    }
    #[allow(dead_code)]
    fn p_4(mut self) -> Self {
        self.classes.push("p_4".into());
        self
    }
    fn child(mut self, el: impl Into<FakeElement>) -> Self {
        self.children.push(el.into());
        self
    }
    #[allow(dead_code)]
    fn children(mut self, els: impl IntoIterator<Item = FakeElement>) -> Self {
        self.children.extend(els);
        self
    }
    fn on_click(mut self, f: impl Fn(&mut FakeWindow, &mut FakeCx) + 'static) -> Self {
        self.on_click = Some(std::rc::Rc::new(f));
        self
    }
    fn into_any_element(self) -> FakeElement {
        let mut clicks = Vec::new();
        if let Some(cb) = self.on_click {
            clicks.push((self.id.clone().unwrap_or_default(), cb));
        }
        let mut parts = Vec::new();
        for c in self.children {
            clicks.extend(c.clicks);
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
        }
    }
}

impl From<&str> for FakeElement {
    fn from(s: &str) -> Self {
        FakeElement {
            summary: s.to_string(),
            clicks: Vec::new(),
        }
    }
}

impl From<String> for FakeElement {
    fn from(s: String) -> Self {
        FakeElement {
            summary: s,
            clicks: Vec::new(),
        }
    }
}

impl From<FakeNode> for FakeElement {
    fn from(n: FakeNode) -> Self {
        n.into_any_element()
    }
}

fn div() -> FakeNode {
    FakeNode::new("div")
}

#[cfg(feature = "dev")]
#[derive(Clone, Copy, Debug, PartialEq)]
struct FakePx(f32);

#[cfg(feature = "dev")]
#[derive(Clone)]
struct FakeBackend {
    host: Rc<HostTable<Self>>,
}

#[cfg(feature = "dev")]
impl FakeBackend {
    fn new() -> Self {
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
        _args: Vec<RtVal<Self>>,
        _ctx: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        match path.last().map(String::as_str) {
            Some("div") => Ok(Some(RtVal::Node(FakeNode::new("div")))),
            Some("h_flex") => Ok(Some(RtVal::Node(FakeNode::new("h_flex")))),
            Some("v_flex") => Ok(Some(RtVal::Node(FakeNode::new("v_flex")))),
            _ => Ok(None),
        }
    }

    fn node_method(
        &self,
        mut node: Self::Node,
        method: &str,
        mut args: Vec<RtVal<Self>>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<RtVal<Self>, String> {
        match method {
            "id" => {
                let s = args.first().and_then(RtVal::as_str).unwrap_or("");
                node.id = Some(s.to_string());
                Ok(RtVal::Node(node))
            }
            "gap_2" => Ok(RtVal::Node(node.gap_2())),
            "p_4" => Ok(RtVal::Node(node.p_4())),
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

    fn known_methods(&self) -> Vec<&'static str> {
        vec![
            "id",
            "gap_2",
            "p_4",
            "child",
            "children",
            "on_click",
            "into_any_element",
        ]
    }
}

#[cfg(feature = "dev")]
static REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

type TestSlots = HotSlots<FakeElement>;
type TestCallback<A> = HotCallback<A, FakeWindow, FakeCx>;

#[test]
fn derives_round_trip_value_action_and_widget() {
    let props = CardProps {
        title: "Clone".into(),
        items: vec!["a".into(), "b".into()],
        subtitle: Some("sub".into()),
        mode: CardMode::Hub,
    };
    let hv = props.to_hot();
    assert_eq!(CardProps::from_hot(&hv), Some(props));

    let act = CardAction::Rename {
        next: "hello".into(),
    };
    assert_eq!(CardAction::from_hot_action(&act.to_hot_action()), Some(act));
    assert_eq!(
        CardAction::from_hot_action(&CardAction::Select(7).to_hot_action()),
        Some(CardAction::Select(7))
    );

    #[cfg(feature = "dev")]
    {
        let mut w = BadgeWidget::from_hot_args(&[HotVal::str("ok")]).unwrap();
        assert_eq!(
            w,
            BadgeWidget {
                label: "ok".into(),
                active: false
            }
        );
        assert!(w.apply_hot_method("active", &[]).unwrap());
        assert!(w.active);
        assert!(w.apply_hot_method("label", &[HotVal::str("done")]).unwrap());
        assert_eq!(w.label, "done");
    }
}

#[hot_ui::hot_ui]
fn compiled_card(
    props: &CardProps,
    slots: &mut TestSlots,
    on_action: TestCallback<CardAction>,
    _window: &mut FakeWindow,
    _cx: &mut FakeCx,
) -> FakeElement {
    let cb = on_action.clone();
    div()
        .id("root")
        .gap_2()
        .child(props.title.clone())
        .child(slots.take("input"))
        .on_click(move |w, cx| cb.emit(CardAction::Click, w, cx))
        .into_any_element()
}

#[test]
fn dual_mode_runs_compiled_before_reload_and_interprets_after() {
    #[cfg(feature = "dev")]
    let _guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(feature = "dev")]
    {
        hot_ui::register_backend_runner(FakeBackend::new);
        hot_ui::HotRegistry::global().reset_for_test();
    }

    let props = CardProps {
        title: "Native".into(),
        items: vec!["one".into(), "two".into(), "three".into()],
        subtitle: Some("desc".into()),
        mode: CardMode::Git,
    };
    let mut win = FakeWindow::default();
    let mut cx = FakeCx::default();
    let on_action = TestCallback::new(|a, _w: &mut FakeWindow, c: &mut FakeCx| c.actions.push(a));

    // Generation == 0 -> runs compiled native body.
    let mut slots = TestSlots::new().with("input", FakeElement::from("LIVE_INPUT"));
    let el = compiled_card(&props, &mut slots, on_action.clone(), &mut win, &mut cx);
    assert_eq!(el.summary, "div#root[gap_2](Native;LIVE_INPUT)");

    #[cfg(feature = "dev")]
    {
        // Hot-reload with iterator chain, keyed state, match, format!, and sibling #[hot_ui] call.
        let v2 = r#"
            #[hot_ui::hot_ui]
            fn render_badge(label: String, _window: &mut FakeWindow, _cx: &mut FakeCx) -> FakeElement {
                div().child(format!("[{label}]")).into_any_element()
            }

            #[hot_ui::hot_ui]
            fn compiled_card(
                props: &CardProps,
                slots: &mut TestSlots,
                on_action: TestCallback<CardAction>,
                window: &mut FakeWindow,
                cx: &mut FakeCx,
            ) -> FakeElement {
                let clicks = window.use_keyed_state("clicks", cx, |_, _| 0_i64);
                let count = *clicks.read(cx);
                let mode_tag = match props.mode {
                    CardMode::Hub => "HUB",
                    CardMode::Git => "GIT",
                };
                let rows = props
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i < 2)
                    .map(|(i, it)| div().child(format!("{i}:{it}")).into_any_element())
                    .collect::<Vec<_>>();
                let clicks_cb = clicks.clone();
                let act_cb = on_action.clone();
                h_flex()
                    .id("hot-root")
                    .p_4()
                    .child(format!("{}:{mode_tag}:{count}", props.title))
                    .child(render_badge("HOT".to_string(), window, cx))
                    .when_some(slots.try_take("input"), |el, s| el.child(s))
                    .children(rows)
                    .on_click(move |_, cx| {
                        clicks_cb.update(cx, |n, cx| {
                            *n += 1;
                            cx.notify();
                        });
                        act_cb.emit(CardAction::Select(42), window, cx);
                    })
                    .into_any_element()
            }
        "#;
        let gen =
            hot_ui::HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), v2)
                .expect("v2 reload succeeds");
        assert!(gen >= 1);

        // Render v2 and click twice to verify keyed state & typed action emission.
        let mut slots = TestSlots::new().with("input", FakeElement::from("LIVE_INPUT"));
        let el = compiled_card(&props, &mut slots, on_action.clone(), &mut win, &mut cx);
        assert_eq!(
            el.summary,
            "h_flex#hot-root[p_4](Native:GIT:0;div([HOT]);LIVE_INPUT;div(0:one);div(1:two))"
        );
        for (_, cb) in &el.clicks {
            cb(&mut win, &mut cx);
            cb(&mut win, &mut cx);
        }
        assert_eq!(win.notifies, 2);
        assert_eq!(
            cx.actions,
            vec![CardAction::Select(42), CardAction::Select(42)]
        );

        // Re-render: keyed state persisted count == 2!
        let mut slots = TestSlots::new().with("input", FakeElement::from("LIVE_INPUT"));
        let el2 = compiled_card(&props, &mut slots, on_action.clone(), &mut win, &mut cx);
        assert!(el2.summary.contains("Native:GIT:2"), "{}", el2.summary);

        // Reload v3 with broken syntax: LKG (v2) still renders cleanly, diagnostic records line/col!
        let broken =
            "#[hot_ui::hot_ui]\nfn compiled_card(\n) -> FakeElement {\n    div().gap_2(\n}\n";
        let err =
            hot_ui::HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), broken)
                .expect_err("broken syntax must error");
        assert!(err.line >= 4, "{err:?}");
        assert!(hot_ui::latest_diagnostic().is_some());

        let mut slots = TestSlots::new().with("input", FakeElement::from("LIVE_INPUT"));
        let lkg = compiled_card(&props, &mut slots, on_action.clone(), &mut win, &mut cx);
        assert!(
            lkg.summary.contains("Native:GIT:2"),
            "LKG preserved: {}",
            lkg.summary
        );

        // Reload v4 with method typo `.gap_22()`: runtime LKG recovery keeps v2 & logs Levenshtein hint!
        let typo = r#"
            #[hot_ui::hot_ui]
            fn compiled_card(
                props: &CardProps,
                slots: &mut TestSlots,
                on_action: TestCallback<CardAction>,
                window: &mut FakeWindow,
                cx: &mut FakeCx,
            ) -> FakeElement {
                div().gap_22().into_any_element()
            }
        "#;
        hot_ui::HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), typo)
            .expect("syntax valid");
        let mut slots = TestSlots::new().with("input", FakeElement::from("LIVE_INPUT"));
        let recovered = compiled_card(&props, &mut slots, on_action.clone(), &mut win, &mut cx);
        assert!(
            recovered.summary.contains("Native:GIT:2"),
            "runtime LKG preserved: {}",
            recovered.summary
        );
        let diag = hot_ui::latest_diagnostic().expect("runtime diagnostic recorded");
        assert_eq!(
            diag.hint.as_deref(),
            Some("Did you mean '.gap_2()'?"),
            "{diag:?}"
        );
    }
}

#[cfg(feature = "dev")]
#[test]
fn interpreter_extended_syntax_and_std_features_work_end_to_end() {
    let _guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::register_backend_runner(FakeBackend::new);
    hot_ui::HotRegistry::global().reset_for_test();

    // Test let-chains, module consts, inline const, host const, local pure helper,
    // Pixels arithmetic via UiBackend::binop, while let, range slicing, Result,
    // Option::map_or/map_or_else, Iterator::flatten, Vec::{extend, retain, sort_by_key},
    // String::{push_str, split_once, rsplit_once, trim_end_matches, eq_ignore_ascii_case},
    // wrapping_add/sub, f32::from/usize::from, HotSlots::*_indexed.
    let src = r#"
        const MODULE_BASE: i64 = 10;
        const MODULE_TAG: &str = "CONST_OK";

        fn local_helper(x: i64) -> i64 {
            x * 2 + MODULE_BASE
        }

        #[hot_ui::hot_ui]
        fn compiled_card(
            props: &CardProps,
            slots: &mut TestSlots,
            _on_action: TestCallback<CardAction>,
            _window: &mut FakeWindow,
            _cx: &mut FakeCx,
        ) -> FakeElement {
            const INLINE_OFFSET: i64 = 5;

            // let-chain
            let chain_res = if let Some(sub) = props.subtitle.clone() && !sub.is_empty() && let Some(first) = props.items.first() {
                format!("{sub}:{first}")
            } else {
                "miss".to_string()
            };

            // module const + host const + local pure helper
            let helper_val = local_helper(3) + INLINE_OFFSET;
            let app = brand::APP_NAME;

            // Pixels arithmetic & std methods
            let p = (px(10.) + px(6.)) * 2.0 - px(4.);
            let ratio = p / px(4.);
            let opt_a = props.subtitle.clone().map_or("none".to_string(), |s| s.to_uppercase());
            let opt_b = None.map_or_else(|| "fallback".to_string(), |s: String| s);
            let flat = vec![vec![1, 2], vec![3]].into_iter().flatten().collect::<Vec<_>>();
            let mut nums = vec![3, 1];
            nums.extend(vec![4, 2]);
            nums.retain(|x| *x > 1);
            nums.sort_by_key(|x| *x);
            let mut buf = String::from("hi");
            buf.push_str("!");
            let wrapped = 10_i64.wrapping_add(5).wrapping_sub(3);
            let conv = f32::from(true) + (usize::from(true) as f32);

            // while let, slice range indexing, Result, string helpers, indexed slots
            let mut stack = vec!["c", "b", "a"];
            let mut popped = String::new();
            while let Some(tok) = stack.pop() {
                popped.push_str(tok);
            }
            let sliced = props.items[1..3].join(",");
            let res_ok: Result<i64, &str> = Ok(42);
            let res_err: Result<i64, &str> = Err("boom");
            let r_val = res_ok.ok().unwrap_or(0) + res_err.ok().unwrap_or(1);
            let (left, right) = "a:b:c".split_once(':').unwrap();
            let (rleft, rright) = "a:b:c".rsplit_once(':').unwrap();
            let trimmed = "hello///".trim_end_matches('/');
            let ci = "Hello".eq_ignore_ascii_case("HELLO");

            div()
                .id("extended-syntax")
                .child(format!("{chain_res}|{MODULE_TAG}|{app}|{helper_val}"))
                .child(format!("{:.0}|{opt_a}|{opt_b}|{flat:?}|{nums:?}|{buf}|{wrapped}|{conv:.0}", ratio))
                .child(format!("{popped}|{sliced}|{r_val}|{left}-{right}|{rleft}-{rright}|{trimmed}|{ci}"))
                .child(slots.take_indexed("ed", 0))
                .when_some(slots.try_take_indexed("ed", 1), |d, el| d.child(el))
                .into_any_element()
        }
    "#;

    hot_ui::HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), src)
        .expect("extended syntax source lowers cleanly");

    let props = CardProps {
        title: "T".into(),
        items: vec!["one".into(), "two".into(), "three".into(), "four".into()],
        subtitle: Some("sub".into()),
        mode: CardMode::Hub,
    };
    let mut win = FakeWindow::default();
    let mut cx = FakeCx::default();
    let on_action = TestCallback::noop();
    let mut slots = TestSlots::new()
        .with_indexed("ed", 0, FakeElement::from("ED0"))
        .with_indexed("ed", 1, FakeElement::from("ED1"))
        .with("extra_unused", FakeElement::from("UNUSED"));

    let el = compiled_card(&props, &mut slots, on_action, &mut win, &mut cx);
    assert!(
        hot_ui::all_diagnostics().is_empty(),
        "unexpected diagnostics: {:?}",
        hot_ui::all_diagnostics()
    );
    assert!(
        el.summary.contains("sub:one|CONST_OK|demo|21"),
        "{}",
        el.summary
    );
    assert!(
        el.summary
            .contains("7|SUB|fallback|[1, 2, 3]|[2, 3, 4]|hi!|12|2"),
        "{}",
        el.summary
    );
    assert!(
        el.summary
            .contains("abc|two,three|43|a-b:c|a:b-c|hello|true"),
        "{}",
        el.summary
    );
    assert!(el.summary.contains("ED0;ED1"), "{}", el.summary);
}

#[cfg(feature = "dev")]
#[test]
fn cross_file_lazy_sibling_and_per_fn_runtime_error_clear() {
    let _guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::register_backend_runner(FakeBackend::new);
    hot_ui::HotRegistry::global().reset_for_test();

    // Create a sibling file on disk and register its HotFnMeta WITHOUT reloading it first.
    let tmp_dir = std::env::temp_dir().join(format!("hot_ui_lazy_sib_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let sib_path = tmp_dir.join("lazy_sibling.rs");
    std::fs::write(
        &sib_path,
        r#"
        const SIB_PREFIX: &str = "LAZY";

        #[hot_ui::hot_ui]
        pub fn lazy_badge(name: String) -> FakeElement {
            div().child(format!("{SIB_PREFIX}:{name}")).into_any_element()
        }
        "#,
    )
    .expect("write sibling file");
    let sib_path_str: &'static str =
        Box::leak(sib_path.to_string_lossy().into_owned().into_boxed_str());
    let sib_meta = hot_ui::HotFnMeta {
        name: "lazy_badge",
        manifest_dir: "",
        file_macro: sib_path_str,
        module_path: "lazy_sibling",
    };
    hot_ui::HotRegistry::global()
        .resolve_meta(&sib_meta)
        .expect("resolve sibling meta");

    // Now reload caller file calling `lazy_badge(...)` across files.
    let caller_src = r#"
        #[hot_ui::hot_ui]
        fn compiled_card(
            props: &CardProps,
            slots: &mut TestSlots,
            _on_action: TestCallback<CardAction>,
            _window: &mut FakeWindow,
            _cx: &mut FakeCx,
        ) -> FakeElement {
            let _ = slots.try_take("input");
            if props.title == "FAIL" {
                div().nonexistent_method().into_any_element()
            } else {
                div().child(lazy_badge(props.title.clone())).into_any_element()
            }
        }
    "#;
    hot_ui::HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), caller_src)
        .expect("caller reloads");

    let mut win = FakeWindow::default();
    let mut cx = FakeCx::default();
    let on_action = TestCallback::noop();

    // 1. Trigger a runtime error when title == "FAIL".
    let bad_props = CardProps {
        title: "FAIL".into(),
        items: vec![],
        subtitle: None,
        mode: CardMode::Hub,
    };
    let mut slots = TestSlots::new().with("input", FakeElement::from("X"));
    let _ = compiled_card(&bad_props, &mut slots, on_action.clone(), &mut win, &mut cx);
    assert_eq!(hot_ui::all_diagnostics().len(), 1);

    // 2. Clean render clears the per-fn runtime error AND invokes lazy cross-file sibling!
    let ok_props = CardProps {
        title: "OK".into(),
        items: vec![],
        subtitle: None,
        mode: CardMode::Hub,
    };
    let mut slots = TestSlots::new().with("input", FakeElement::from("X"));
    let el = compiled_card(&ok_props, &mut slots, on_action, &mut win, &mut cx);
    assert!(el.summary.contains("div(LAZY:OK)"), "{}", el.summary);
    assert!(
        hot_ui::all_diagnostics().is_empty(),
        "clean render must clear per-fn runtime diagnostic: {:?}",
        hot_ui::all_diagnostics()
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
