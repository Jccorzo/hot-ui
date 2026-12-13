//! Typed widget callbacks on the test backend: payloads (`&bool`, `&usize`, `&Vec<usize>`,
//! `&Vec<bool>`) reach interpreted closures written with `*value`, `|&value, ..|` and typed
//! `&Vec<..>` parameters, and widget ids accept the same forms as `impl Into<ElementId>`.

#![cfg(feature = "dev")]

use hot_ui::{HotAction, HotCallback, HotSlots, HotVal, HotValue};

mod common;
use common::*;

static REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

type TestSlots = HotSlots<FakeElement>;
type TestCallback<A> = HotCallback<A, FakeWindow, FakeCx>;

#[derive(Clone, Debug, PartialEq, HotValue)]
struct DeckProps {
    armed: bool,
    lane: usize,
}

#[derive(Clone, Debug, PartialEq, HotAction)]
enum DeckAction {
    Armed(bool),
    Mode(usize),
    Picked(Vec<usize>),
    Flags(usize),
}

#[hot_ui::hot_ui]
fn deck(
    props: &DeckProps,
    _slots: &mut TestSlots,
    on_action: TestCallback<DeckAction>,
    _window: &mut FakeWindow,
    _cx: &mut FakeCx,
) -> FakeElement {
    let (a, b, c, d) = (
        on_action.clone(),
        on_action.clone(),
        on_action.clone(),
        on_action.clone(),
    );
    div()
        .id("deck")
        .child(
            Switch::new("arm")
                .label("Arm")
                .on_change(move |checked, w, cx| a.emit(DeckAction::Armed(*checked), w, cx)),
        )
        .child(
            RadioGroup::new(("mode", props.lane))
                .on_change(move |ix, w, cx| b.emit(DeckAction::Mode(*ix), w, cx)),
        )
        .child(
            ButtonGroup::new(7_usize)
                .on_click(move |ixs, w, cx| c.emit(DeckAction::Picked(ixs.clone()), w, cx)),
        )
        .child(
            ToggleGroup::new(format!("flags-{}", props.armed)).on_click(move |flags, w, cx| {
                d.emit(
                    DeckAction::Flags(flags.iter().filter(|f| **f).count()),
                    w,
                    cx,
                )
            }),
        )
        .into_any_element()
}

/// Each form an interpreted handler may take for its payload.
const HOT_DECK: &str = r#"
    #[hot_ui::hot_ui]
    fn deck(
        props: &DeckProps,
        _slots: &mut TestSlots,
        on_action: TestCallback<DeckAction>,
        _window: &mut FakeWindow,
        _cx: &mut FakeCx,
    ) -> FakeElement {
        let (a, b, c, d) = (
            on_action.clone(),
            on_action.clone(),
            on_action.clone(),
            on_action.clone(),
        );
        div()
            .id("deck")
            .child(
                Switch::new("arm")
                    .label("Arm")
                    .on_change(move |&checked, w, cx| a.emit(DeckAction::Armed(checked), w, cx)),
            )
            .child(
                RadioGroup::new(("mode", props.lane))
                    .on_change(move |&ix: &usize, w, cx| b.emit(DeckAction::Mode(ix), w, cx)),
            )
            .child(
                ButtonGroup::new(7_usize).on_click(move |ixs: &Vec<usize>, w, cx| {
                    c.emit(DeckAction::Picked(ixs.clone()), w, cx)
                }),
            )
            .child(
                ToggleGroup::new(format!("flags-{}", props.armed)).on_click(move |flags, w, cx| {
                    d.emit(
                        DeckAction::Flags(flags.iter().filter(|f| **f).count()),
                        w,
                        cx,
                    )
                }),
            )
            .into_any_element()
    }
"#;

fn fire_all(el: &FakeElement, w: &mut FakeWindow, cx: &mut FakeCx) {
    el.fire("arm.on_change", HotVal::Bool(true), w, cx);
    el.fire("mode-2.on_change", HotVal::Int(1), w, cx);
    el.fire(
        "7.on_click",
        HotVal::list(vec![HotVal::Int(0), HotVal::Int(2)]),
        w,
        cx,
    );
    el.fire(
        "flags-false.on_click",
        HotVal::list(vec![
            HotVal::Bool(true),
            HotVal::Bool(false),
            HotVal::Bool(true),
        ]),
        w,
        cx,
    );
}

fn expected_actions() -> Vec<HotVal> {
    vec![
        DeckAction::Armed(true).to_hot_action(),
        DeckAction::Mode(1).to_hot_action(),
        DeckAction::Picked(vec![0, 2]).to_hot_action(),
        DeckAction::Flags(2).to_hot_action(),
    ]
}

fn recorder() -> TestCallback<DeckAction> {
    TestCallback::new(|a: DeckAction, _w: &mut FakeWindow, cx: &mut FakeCx| {
        cx.actions.push(a.to_hot_action())
    })
}

#[test]
fn typed_payloads_and_ids_match_in_compiled_and_interpreted_views() {
    let _guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::register_backend_runner(FakeBackend::new);
    hot_ui::HotRegistry::global().reset_for_test();

    let props = DeckProps {
        armed: false,
        lane: 2,
    };
    let on_action = recorder();

    // Compiled.
    let mut w = FakeWindow::default();
    let mut cx = FakeCx::default();
    let compiled = deck(
        &props,
        &mut TestSlots::new(),
        on_action.clone(),
        &mut w,
        &mut cx,
    );
    fire_all(&compiled, &mut w, &mut cx);
    assert_eq!(cx.actions, expected_actions());

    // Interpreted: `|&checked, ..|`, `|&ix: &usize, ..|`, `|ixs: &Vec<usize>, ..|`, `**f`.
    hot_ui::HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), HOT_DECK)
        .expect("reload succeeds");
    let mut cx = FakeCx::default();
    let hot = deck(&props, &mut TestSlots::new(), on_action, &mut w, &mut cx);
    assert!(
        hot_ui::all_diagnostics().is_empty(),
        "{:?}",
        hot_ui::all_diagnostics()
    );
    assert_eq!(hot.summary, compiled.summary);
    fire_all(&hot, &mut w, &mut cx);
    assert!(
        hot_ui::all_diagnostics().is_empty(),
        "{:?}",
        hot_ui::all_diagnostics()
    );
    assert_eq!(cx.actions, expected_actions());
}

#[test]
fn deref_payload_and_short_closures_bind_the_value() {
    let _guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::register_backend_runner(FakeBackend::new);
    hot_ui::HotRegistry::global().reset_for_test();

    // `*checked` on a by-reference payload, a payload-only closure and a `(value, cx)` closure.
    let src = r#"
        #[hot_ui::hot_ui]
        fn deck(
            props: &DeckProps,
            _slots: &mut TestSlots,
            on_action: TestCallback<DeckAction>,
            window: &mut FakeWindow,
            _cx: &mut FakeCx,
        ) -> FakeElement {
            let a = on_action.clone();
            let b = on_action.clone();
            let seen = window.use_keyed_state("seen", _cx, |_, _| 0_usize);
            let seen_cb = seen.clone();
            div()
                .id("deck")
                .child(
                    Switch::new("arm")
                        .on_change(move |checked, w, cx| a.emit(DeckAction::Armed(!*checked), w, cx)),
                )
                .child(RadioGroup::new(("mode", props.lane)).on_change(move |ix, cx| {
                    seen_cb.update(cx, |n, _| *n += *ix);
                }))
                .child(ButtonGroup::new(7_usize).on_click(move |ixs| {
                    let _ = ixs.len();
                }))
                .child(ToggleGroup::new("flags").on_click(move |flags: &Vec<bool>, w, cx| {
                    b.emit(DeckAction::Flags(flags.len()), w, cx)
                }))
                .into_any_element()
        }
    "#;
    hot_ui::HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), src)
        .expect("reload succeeds");

    let props = DeckProps {
        armed: true,
        lane: 0,
    };
    let mut w = FakeWindow::default();
    let mut cx = FakeCx::default();
    let el = deck(&props, &mut TestSlots::new(), recorder(), &mut w, &mut cx);
    el.fire("arm.on_change", HotVal::Bool(true), &mut w, &mut cx);
    el.fire("mode-0.on_change", HotVal::Int(3), &mut w, &mut cx);
    el.fire("mode-0.on_change", HotVal::Int(4), &mut w, &mut cx);
    el.fire(
        "7.on_click",
        HotVal::list(vec![HotVal::Int(1)]),
        &mut w,
        &mut cx,
    );
    el.fire(
        "flags.on_click",
        HotVal::list(vec![HotVal::Bool(false), HotVal::Bool(true)]),
        &mut w,
        &mut cx,
    );
    assert!(
        hot_ui::all_diagnostics().is_empty(),
        "{:?}",
        hot_ui::all_diagnostics()
    );
    assert_eq!(
        cx.actions,
        vec![
            DeckAction::Armed(false).to_hot_action(),
            DeckAction::Flags(2).to_hot_action(),
        ]
    );
    let seen = w
        .states
        .values()
        .next()
        .expect("keyed state created")
        .borrow()
        .clone();
    assert_eq!(seen, HotVal::Int(7));
}

#[test]
fn an_id_that_is_not_an_element_id_is_a_diagnostic() {
    let _guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::register_backend_runner(FakeBackend::new);
    hot_ui::HotRegistry::global().reset_for_test();

    let props = DeckProps {
        armed: false,
        lane: 2,
    };
    // A negative index must not wrap into a huge id.
    let src = HOT_DECK.replace("(\"mode\", props.lane)", "(\"mode\", 0 - 1)");
    hot_ui::HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), &src)
        .expect("reload succeeds");
    let mut w = FakeWindow::default();
    let mut cx = FakeCx::default();
    let el = deck(&props, &mut TestSlots::new(), recorder(), &mut w, &mut cx);
    let diags = hot_ui::all_diagnostics();
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert!(
        diags[0].message.contains("expects an element id"),
        "{:?}",
        diags[0]
    );
    assert!(diags[0].line > 0 && diags[0].col > 0, "{:?}", diags[0]);
    // The last good render (the compiled body) is kept.
    assert!(el.summary.contains("radio_group#mode-2"), "{}", el.summary);
}
