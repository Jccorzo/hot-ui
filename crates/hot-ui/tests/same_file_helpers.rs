//! Same-file helpers on the test backend, written as "source in, element tree and diagnostics
//! out": unannotated helper functions, associated functions of inherent `impl` blocks, `const`
//! items (top level and in `impl` blocks), and the file scope that a reload swaps as a whole.

#![cfg(feature = "dev")]

use hot_ui::{HotDiagnostic, HotRegistry, HotValue};

mod common;
use common::*;

static REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Debug, PartialEq, HotValue)]
struct Theme {
    accent: String,
    gap: i64,
}

#[derive(Clone, Debug, PartialEq, HotValue)]
struct ViewProps {
    title: String,
    items: Vec<String>,
    theme: Theme,
}

#[hot_ui::hot_ui]
fn view(props: &ViewProps, _window: &mut FakeWindow, _cx: &mut FakeCx) -> FakeElement {
    div()
        .id("compiled")
        .child(props.title.clone())
        .into_any_element()
}

fn props() -> ViewProps {
    ViewProps {
        title: "Deck".into(),
        items: vec!["alpha".into(), "be".into(), "gamma".into()],
        theme: Theme {
            accent: "blue".into(),
            gap: 3,
        },
    }
}

/// Holds the registry for one test and starts it from a clean state.
fn fresh() -> std::sync::MutexGuard<'static, ()> {
    let guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::register_backend_runner(FakeBackend::new);
    reset_registry();
    guard
}

/// Reloads this test file with `source`, as if it had been saved with that text.
fn reload(source: &str) -> Result<u64, HotDiagnostic> {
    HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), source)
}

/// Renders the view once and returns the element tree as text.
fn render() -> String {
    let mut window = FakeWindow::default();
    let mut cx = FakeCx::default();
    view(&props(), &mut window, &mut cx).summary
}

/// The 1-based line of the first line of `source` that contains `needle`.
fn line_of(source: &str, needle: &str) -> u32 {
    source
        .lines()
        .position(|l| l.contains(needle))
        .map(|i| i as u32 + 1)
        .unwrap_or_else(|| panic!("`{needle}` not in source"))
}

fn assert_clean() {
    let diags = hot_ui::all_diagnostics();
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
}

#[test]
fn free_helpers_take_reference_arguments() {
    let _g = fresh();
    let src = r#"
        fn pill(label: &str, count: usize, theme: &Theme) -> Div {
            div().id(label).child(format!("{label}:{count}:{}", theme.accent))
        }

        fn count_long(items: &[String], min: usize) -> usize {
            items.iter().filter(|s| s.len() >= min).count()
        }

        fn shout(text: &String) -> String {
            text.to_uppercase()
        }

        fn bump(total: &mut i64, by: i64) {
            *total += by;
        }

        fn push_tag(tags: &mut Vec<String>, tag: &str) {
            tags.push(tag.to_string());
        }

        fn relay(tags: &mut Vec<String>) {
            push_tag(tags, "relayed");
        }

        #[hot_ui::hot_ui]
        fn view(props: &ViewProps, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
            let mut total = 1;
            bump(&mut total, 2);
            let mut tags = Vec::new();
            push_tag(&mut tags, "a");
            push_tag(&mut tags, &props.title);
            relay(&mut tags);
            div()
                .child(pill(&props.title, props.items.len(), &props.theme))
                .child(format!(
                    "{}|{}|{total}|{}",
                    count_long(&props.items, 5),
                    shout(&props.title),
                    tags.join(",")
                ))
                .into_any_element()
        }
    "#;
    reload(src).expect("reloads");
    assert_eq!(
        render(),
        "div(div#Deck(Deck:3:blue);2|DECK|3|a,Deck,relayed)"
    );
    assert_clean();
}

#[test]
fn pattern_parameters_destructure_their_argument() {
    let _g = fresh();
    let src = r#"
        fn area((w, h): (i64, i64)) -> i64 {
            w * h
        }

        fn describe(&(ref name, size): &(String, i64), Theme { accent, .. }: &Theme) -> String {
            format!("{name}={size}/{accent}")
        }

        #[hot_ui::hot_ui]
        fn view(props: &ViewProps, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
            let pair = (props.title.clone(), area((2, 5)));
            div().child(describe(&pair, &props.theme)).into_any_element()
        }
    "#;
    reload(src).expect("reloads");
    assert_eq!(render(), "div(Deck=10/blue)");
    assert_clean();
}

#[test]
fn associated_helpers_consts_and_self() {
    let _g = fresh();
    let src = r#"
        const GAP: i64 = 2;

        struct Card;

        impl Card {
            const PAD: i64 = GAP * 2;
            const WIDE: i64 = Self::PAD * 10 + Card::PAD;

            fn header(title: &str) -> Div {
                div().id("header").child(format!("{title}/{}", Self::PAD))
            }

            fn rows(items: &[String]) -> Vec<AnyElement> {
                items.iter().map(|it| Self::row(it)).collect()
            }

            fn row(text: &str) -> AnyElement {
                div().child(text.to_string()).into_any_element()
            }

            fn render(&self) -> Div {
                div()
            }
        }

        impl Default for Card {
            fn default() -> Self {
                Card
            }
        }

        #[hot_ui::hot_ui]
        fn view(props: &ViewProps, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
            div()
                .child(Card::header(&props.title))
                .children(Card::rows(&props.items[..2]))
                .child(format!("{}:{}", Card::PAD, Card::WIDE))
                .into_any_element()
        }
    "#;
    reload(src).expect("reloads");
    assert_eq!(render(), "div(div#header(Deck/4);div(alpha);div(be);4:44)");
    assert_clean();
}

#[test]
fn consts_fold_literals_and_arithmetic() {
    let _g = fresh();
    let src = r#"
        const GAP: i64 = 4;
        const DOUBLE: i64 = GAP * 2 + 1;
        const RATIO: f64 = DOUBLE as f64 / 2.0;
        const NEG: i64 = -GAP;
        const NAME: &str = "deck";
        const WIDE: bool = DOUBLE > GAP;

        #[hot_ui::hot_ui]
        fn view(props: &ViewProps, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
            let label = match props.theme.gap {
                GAP => "gap",
                _ => "other",
            };
            div()
                .child(format!("{GAP}|{DOUBLE}|{RATIO}|{NEG}|{NAME}|{WIDE}|{label}"))
                .into_any_element()
        }
    "#;
    reload(src).expect("reloads");
    assert_eq!(render(), "div(4|9|4.5|-4|deck|true|other)");
    assert_clean();
}

#[test]
fn a_const_cycle_is_a_diagnostic_at_the_use() {
    let _g = fresh();
    let src = r#"
        const A: i64 = B + 1;
        const B: i64 = A + 1;

        #[hot_ui::hot_ui]
        fn view(props: &ViewProps, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
            div().child(format!("{}", A)).into_any_element()
        }
    "#;
    reload(src).expect("a const cycle does not fail the reload");
    // No interpreted version ever rendered, so the compiled view shows.
    assert_eq!(render(), "div#compiled(Deck)");
    let diag = hot_ui::latest_diagnostic().expect("diagnostic");
    assert_eq!(diag.line, line_of(src, "format!(\"{}\", A)"), "{diag:?}");
    assert!(diag.message.contains("A -> B -> A"), "{diag:?}");
}

#[test]
fn an_unlowerable_helper_nobody_calls_does_not_fail_the_reload() {
    let _g = fresh();
    let src = r#"
        unsafe fn raw() -> i64 {
            1
        }

        async fn load() -> i64 {
            2
        }

        fn uses_unsafe() -> i64 {
            unsafe { raw() }
        }

        fn declares_items() -> i64 {
            struct Inner;
            3
        }

        struct Card;

        impl Card {
            async fn fetch() -> i64 {
                4
            }

            fn spawn_worker() {
                std::thread::spawn(move || loop {});
            }
        }

        #[hot_ui::hot_ui]
        fn view(props: &ViewProps, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
            div().child(props.title.clone()).into_any_element()
        }
    "#;
    reload(src).expect("helpers that cannot be interpreted are skipped");
    assert_clean();
    assert_eq!(render(), "div(Deck)");
    assert_clean();
}

#[test]
fn calling_an_unlowerable_helper_is_a_diagnostic_at_the_call() {
    let _g = fresh();
    let src = r#"
        fn uses_unsafe() -> i64 {
            unsafe { 1 }
        }

        #[hot_ui::hot_ui]
        fn view(props: &ViewProps, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
            div().child(format!("{}", uses_unsafe())).into_any_element()
        }
    "#;
    reload(src).expect("the reload itself succeeds");
    assert_clean();
    assert_eq!(render(), "div#compiled(Deck)");
    let diag = hot_ui::latest_diagnostic().expect("diagnostic");
    assert_eq!(diag.line, line_of(src, "uses_unsafe())"), "{diag:?}");
    assert!(diag.message.contains("`uses_unsafe`"), "{diag:?}");
    assert!(diag.message.contains("unsafe"), "{diag:?}");
    assert!(
        diag.message
            .contains(&format!("line {}", line_of(src, "unsafe { 1 }"))),
        "the reason points at the unsupported code: {diag:?}"
    );

    let assoc = r#"
        struct Card;

        impl Card {
            unsafe fn fetch() -> i64 {
                4
            }
        }

        #[hot_ui::hot_ui]
        fn view(props: &ViewProps, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
            div().child(format!("{}", Card::fetch())).into_any_element()
        }
    "#;
    reload(assoc).expect("the reload itself succeeds");
    assert_eq!(render(), "div#compiled(Deck)");
    let diag = hot_ui::latest_diagnostic().expect("diagnostic");
    assert_eq!(diag.line, line_of(assoc, "Card::fetch()"), "{diag:?}");
    assert!(diag.message.contains("`Card::fetch`"), "{diag:?}");
    assert!(diag.message.contains("unsafe fn"), "{diag:?}");
}

#[test]
fn helpers_return_any_value_and_the_caller_keeps_chaining() {
    let _g = fresh();
    let src = r#"
        struct Stat {
            label: String,
            value: i64,
        }

        fn stat(label: &str, value: i64) -> Stat {
            Stat { label: label.to_string(), value }
        }

        fn base() -> Div {
            div().id("base")
        }

        fn maybe_badge(show: bool) -> Option<Div> {
            if show { Some(div().id("badge")) } else { None }
        }

        fn rows(list: &[String]) -> Vec<AnyElement> {
            list.iter().map(|s| div().child(s.clone()).into_any_element()).collect()
        }

        fn split(n: i64) -> (String, i64) {
            (format!("n{n}"), n * 2)
        }

        fn finished() -> AnyElement {
            div().id("done").into_any_element()
        }

        fn pair_of_nodes() -> (Div, Div) {
            (div().id("left"), div().id("right"))
        }

        #[hot_ui::hot_ui]
        fn view(props: &ViewProps, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
            let (s, d) = split(3);
            let st = stat("cpu", 7);
            let (left, right) = pair_of_nodes();
            base()
                .gap_2()
                .when_some(maybe_badge(true), |el, b| el.child(b))
                .when_some(maybe_badge(false), |el, b| el.child(b))
                .children(rows(&props.items))
                .child(format!("{s}:{d}:{}={}", st.label, st.value))
                .child(finished())
                .child(left.p_4())
                .child(right)
                .into_any_element()
        }
    "#;
    reload(src).expect("reloads");
    assert_eq!(
        render(),
        "div#base[gap_2](div#badge();div(alpha);div(be);div(gamma);n3:6:cpu=7;div#done();\
         div#left[p_4]();div#right())"
    );
    assert_clean();
}

#[test]
fn helpers_recurse_within_the_call_depth() {
    let _g = fresh();
    let src = r#"
        fn fact(n: i64) -> i64 {
            if n <= 1 { 1 } else { n * fact(n - 1) }
        }

        fn is_even(n: i64) -> bool {
            if n == 0 { true } else { is_odd(n - 1) }
        }

        fn is_odd(n: i64) -> bool {
            if n == 0 { false } else { is_even(n - 1) }
        }

        #[hot_ui::hot_ui]
        fn view(props: &ViewProps, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
            div().child(format!("{}|{}", fact(10), is_even(20))).into_any_element()
        }
    "#;
    reload(src).expect("reloads");
    assert_eq!(render(), "div(3628800|true)");
    assert_clean();
}

#[test]
fn a_reload_swaps_the_file_scope_as_a_whole() {
    let _g = fresh();
    let v1 = r#"
        const LABEL: &str = "one";

        fn tag() -> String {
            format!("{LABEL}-helper")
        }

        struct Card;

        impl Card {
            fn title() -> String {
                "card1".to_string()
            }
        }

        #[hot_ui::hot_ui]
        fn view(props: &ViewProps, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
            div().child(format!("{}|{}|{LABEL}", tag(), Card::title())).into_any_element()
        }
    "#;
    reload(v1).expect("v1 reloads");
    assert_eq!(render(), "div(one-helper|card1|one)");

    // A save that does not parse leaves every item of the old scope in place.
    let broken = "const LABEL: &str = \"two\";\nfn tag() -> String {\n";
    reload(broken).expect_err("syntax error");
    assert_eq!(render(), "div(one-helper|card1|one)");

    // The view fails to lower in v3 while its helpers, consts and `impl` change. The view keeps
    // running as it was in v1, with v1's helpers, never v1's view over v3's helpers.
    let v3 = r#"
        const LABEL: &str = "three";

        fn tag() -> String {
            format!("{LABEL}-changed")
        }

        struct Card;

        impl Card {
            fn title() -> String {
                "card3".to_string()
            }
        }

        #[hot_ui::hot_ui]
        fn view(props: &ViewProps, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
            let n = unsafe { 1 };
            div().child(format!("{}|{}|{LABEL}", tag(), Card::title())).into_any_element()
        }
    "#;
    reload(v3).expect_err("the view does not lower");
    assert_eq!(render(), "div(one-helper|card1|one)");

    // A helper that fails at run time in v4 sends the whole view back to v1.
    let v4 = r#"
        const LABEL: &str = "four";

        fn tag() -> String {
            div().no_such_method();
            format!("{LABEL}-broken")
        }

        #[hot_ui::hot_ui]
        fn view(props: &ViewProps, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
            div().child(format!("{}|{LABEL}", tag())).into_any_element()
        }
    "#;
    reload(v4).expect("v4 reloads");
    assert_eq!(render(), "div(one-helper|card1|one)");
    let diag = hot_ui::latest_diagnostic().expect("runtime diagnostic");
    assert_eq!(diag.line, line_of(v4, "no_such_method"), "{diag:?}");

    // Fixing the file renders the new version and clears the diagnostics.
    let v5 = v4
        .replace("div().no_such_method();", "")
        .replace("four", "five");
    reload(&v5).expect("v5 reloads");
    assert_eq!(render(), "div(five-broken|five)");
    assert_clean();
}

#[test]
fn a_reload_that_moves_unchanged_items_reports_their_new_lines() {
    let _g = fresh();
    let body = r#"
fn crash(items: &[String]) -> String {
    items[9].clone()
}

#[hot_ui::hot_ui]
fn view(props: &ViewProps, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {
    div().child(crash(&props.items)).into_any_element()
}
"#;
    for prefix in ["", "// a comment\n\n\n", "const GAP: i64 = 2;\n"] {
        let src = format!("{prefix}{body}");
        reload(&src).expect("reloads");
        render();
        let diag = hot_ui::latest_diagnostic().expect("runtime diagnostic");
        assert_eq!(diag.line, line_of(&src, "items[9]"), "{prefix:?}: {diag}");
        reset_registry();
    }
}
