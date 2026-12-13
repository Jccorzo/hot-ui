//! Golden outputs: a corpus of views rendered on the test backend, then clicked, then rendered
//! again. The element trees, the actions the views emitted and every diagnostic recorded are
//! compared with the snapshot files in `tests/golden/`, one per case.
//!
//! The snapshots were first written by the tree-walking interpreter that came before the
//! bytecode VM, so they pin its behaviour: the VM renders the same trees and reports the same
//! diagnostics (file, line, column, message and hint). A case whose output changes on purpose is rewritten
//! with `HOT_UI_BLESS=1 cargo test -p hot-ui --features dev --test golden`; review the diff of
//! the snapshot before committing it.

#![cfg(feature = "dev")]

use std::fmt::Write as _;
use std::path::PathBuf;

use hot_ui::{HotAction, HotCallback, HotDiagnostic, HotRegistry, HotSlots, HotVal, HotValue};

mod common;
use common::*;

static REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

type TestSlots = HotSlots<FakeElement>;
type TestCallback<A> = HotCallback<A, FakeWindow, FakeCx>;

#[derive(Clone, Debug, PartialEq, HotValue)]
struct Props {
    title: String,
    count: i64,
    tags: Vec<String>,
    picked: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, HotAction)]
enum Act {
    Click,
    Select(usize),
    Rename { next: String },
}

#[hot_ui::hot_ui]
fn view(
    props: &Props,
    slots: &mut TestSlots,
    on_action: TestCallback<Act>,
    _window: &mut FakeWindow,
    _cx: &mut FakeCx,
) -> FakeElement {
    let _ = (slots, on_action);
    div()
        .id("compiled")
        .child(props.title.clone())
        .into_any_element()
}

/// A file whose view has `body`, with `items` (helpers, consts, types, impls) above it.
fn source(items: &str, body: &str) -> String {
    format!(
        r#"
{items}

#[hot_ui::hot_ui]
fn view(props: &Props, slots: &mut TestSlots, on_action: TestCallback<Act>, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {{
{body}
}}
"#
    )
}

/// Shows `expr` (any data) as the child of a `div`.
fn show(stmts: &str, expr: &str) -> String {
    format!("{stmts}\n    let __shown = {expr};\n    div().child(format!(\"{{:?}}\", __shown)).into_any_element()")
}

/// The payload a typed widget event is fired with, chosen by the widget id's prefix.
fn payload_for(event: &str) -> HotVal {
    match event.get(..2).unwrap_or("") {
        "sw" => HotVal::Bool(true),
        "rg" => HotVal::Int(1),
        "bg" => HotVal::list(vec![HotVal::Int(0), HotVal::Int(2)]),
        "tg" => HotVal::list(vec![
            HotVal::Bool(true),
            HotVal::Bool(false),
            HotVal::Bool(true),
        ]),
        _ => HotVal::Unit,
    }
}

fn diagnostics(out: &mut String) {
    for d in hot_ui::all_diagnostics() {
        let _ = writeln!(out, "{}", d.one_line());
    }
}

/// Everything one case does, as text: reload, render, diagnostics; then every click and typed
/// event in tree order, the actions and repaints they caused, a second render and its
/// diagnostics.
fn run(src: &str) -> String {
    HotRegistry::global().reset_for_test();
    let mut out = String::new();
    let reload = HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), src)
        .map(|_| ())
        .map_err(|d: HotDiagnostic| d.one_line());
    let _ = writeln!(out, "== reload\n{reload:?}");
    let props = Props {
        title: "Ledger".into(),
        count: 4,
        tags: vec!["alpha".into(), "beta".into(), "gamma".into()],
        picked: Some(7),
    };
    let on_action = TestCallback::new(|a: Act, _w: &mut FakeWindow, cx: &mut FakeCx| {
        cx.actions.push(a.to_hot_action())
    });
    let mut window = FakeWindow::default();
    let mut cx = FakeCx::default();
    let mut slots = TestSlots::new().with("input", FakeElement::from("LIVE_INPUT"));
    let el = view(&props, &mut slots, on_action.clone(), &mut window, &mut cx);
    let _ = writeln!(out, "== tree\n{}", el.summary);
    let _ = writeln!(out, "== diagnostics");
    diagnostics(&mut out);
    if el.clicks.is_empty() && el.events.is_empty() {
        return out;
    }
    let _ = writeln!(out, "== events");
    for (name, f) in &el.clicks {
        let _ = writeln!(out, "click {name}");
        f(&mut window, &mut cx);
    }
    for (name, f) in &el.events {
        let payload = payload_for(name);
        let _ = writeln!(out, "fire {name} {payload:?}");
        f(&payload, &mut window, &mut cx);
    }
    let _ = writeln!(out, "actions {:?}", cx.actions);
    let _ = writeln!(out, "repaints {}", window.notifies);
    let mut slots = TestSlots::new().with("input", FakeElement::from("LIVE_INPUT"));
    let el = view(&props, &mut slots, on_action, &mut window, &mut cx);
    let _ = writeln!(out, "== tree after events\n{}", el.summary);
    let _ = writeln!(out, "== diagnostics after events");
    diagnostics(&mut out);
    out
}

fn slug(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

/// Runs one case and compares it with its snapshot (or writes the snapshot when blessing).
/// Returns a description of the mismatch, if any.
fn check(name: &str, items: &str, body: &str) -> Option<String> {
    let src = source(items, body);
    let got = run(&src);
    let path = golden_dir().join(format!("{}.txt", slug(name)));
    if std::env::var_os("HOT_UI_BLESS").is_some() {
        std::fs::write(&path, &got).expect("write snapshot");
        return None;
    }
    let want = std::fs::read_to_string(&path).unwrap_or_default();
    (got != want).then(|| {
        format!(
            "case `{name}` differs from {}\n--- source\n{src}\n--- expected\n{want}\n--- got\n{got}",
            path.display()
        )
    })
}

/// Expressions shown as the view's text: `(name, statements, expression)`.
const CASES: &[(&str, &str, &str)] = &[
    // literals and operators
    ("int arithmetic", "", "1 + 2 * 3 - 10 / 3 % 4"),
    ("float arithmetic", "", "1.5 * 2.0 + 0.25 - 4.0 / 8.0"),
    ("comparisons and logic", "", "(1 < 2) && !(3 >= 4) || (2 == 3) && (1 != 1)"),
    ("bit operations", "", "((6 & 3) | (1 << 4)) ^ (64 >> 2)"),
    ("unary", "", "(-(3 - 10), !true, !0)"),
    ("string concat", "", "String::from(\"led\") + \"ger\" + &props.title"),
    ("compound assignment", "let mut n = 3; n += 4; n *= 2; n -= 1; n /= 2; n %= 4; let mut s = String::new(); s += \"ab\"; s += \"cd\";", "(n, s)"),
    ("casts", "", "(3.7 as i64, 5 as f64, -1i64 as u8, true as i64, 'a' as u32, 300 as u8)"),
    // control flow
    ("if else chain", "let n = props.count;", "if n > 10 { \"big\" } else if n > 3 { \"mid\" } else { \"small\" }"),
    ("if let", "", "if let Some(p) = props.picked { p * 2 } else { 0 }"),
    ("let chain", "", "if let Some(p) = props.picked && p > 5 && props.count == 4 { \"yes\" } else { \"no\" }"),
    ("let else", "let Some(p) = props.picked else { return div().child(\"none\").into_any_element(); };", "p + 1"),
    ("while", "let mut i = 0; let mut acc = 0; while i < 10 { acc += i; i += 1; }", "acc"),
    ("while let", "let mut stack = vec![1, 2, 3]; let mut seen = Vec::new(); while let Some(x) = stack.pop() { seen.push(x * 10); }", "seen"),
    ("loop break value", "let mut i = 0;", "loop { i += 3; if i > 10 { break i * 2; } }"),
    ("for range continue break", "let mut out = Vec::new(); for i in 0..=20 { if i % 2 == 0 { continue; } if i > 11 { break; } out.push(i); }", "out"),
    ("for over list with enumerate", "let mut out = String::new(); for (i, t) in props.tags.iter().enumerate() { out.push_str(&format!(\"{i}:{t};\")); }", "out"),
    ("for with tuple pattern", "let pairs = vec![(1, 'a'), (2, 'b')]; let mut n = 0; for (k, _c) in pairs { n += k; }", "n"),
    ("nested loops", "let mut n = 0; for a in 0..4 { for b in 0..a { n += a * b; } }", "n"),
    ("blocks and shadowing", "let x = 1; let x = { let y = x + 1; y * 10 }; let x = x + 1;", "x"),
    ("early return", "if props.count == 4 { return div().child(\"early\").into_any_element(); }", "0"),
    // patterns
    ("match literals ranges guards", "let f = |n: i64| match n { 0 => \"zero\", 1 | 2 => \"small\", 3..=9 if n % 2 == 1 => \"odd\", 3..=9 => \"even\", _ => \"big\" };", "(f(0), f(2), f(5), f(6), f(42))"),
    ("match bindings", "let v = (3, Some(\"x\"));", "match v { (n @ 1..=5, Some(s)) => format!(\"{n}{s}\"), (_, None) => String::new(), _ => \"other\".to_string() }"),
    ("match on option and result", "let r: Result<i64, String> = Ok(3); let e: Result<i64, String> = Err(\"bad\".into());", "(match r { Ok(v) => v, Err(_) => -1 }, match e { Ok(v) => v.to_string(), Err(m) => m }, match props.picked { Some(n) if n > 5 => n, Some(_) => 0, None => -1 })"),
    ("slice patterns", "let xs = vec![1, 2, 3, 4];", "match xs.as_slice() { [first, .., last] => first + last, _ => 0 }"),
    ("struct pattern", "", "match props { Props { count: 4, title, .. } => title.clone(), _ => String::new() }"),
    ("enum paths", "", "match Mode::Hub { Mode::Hub => \"hub\", Mode::Edit => \"edit\" }"),
    ("matches macro", "", "(matches!(props.picked, Some(7)), matches!(props.count, 1 | 2), matches!(props.count, 3..=5))"),
    // closures
    ("closure call", "let add = |a: i64, b: i64| a + b; let k = 10; let addk = move |a: i64| a + k;", "(add(2, 3), addk(5))"),
    ("closure captures in map", "let k = props.count;", "props.tags.iter().map(|t| format!(\"{t}{k}\")).collect::<Vec<_>>().join(\",\")"),
    ("closure destructures params", "let pairs = vec![(1, 2), (3, 4)];", "pairs.iter().map(|(a, b)| a * b).sum::<i64>()"),
    ("nested closures", "let outer = |x: i64| { let inner = |y: i64| y * x; inner(x + 1) };", "outer(3)"),
    // iterators and collections
    ("iterator chain", "", "(1..=10).filter(|n| n % 3 != 0).map(|n| n * n).fold(0, |a, n| a + n)"),
    ("iterator queries", "let xs = vec![4, 8, 15, 16, 23, 42];", "(xs.iter().any(|x| *x > 40), xs.iter().all(|x| *x > 1), xs.iter().position(|x| *x == 15), xs.iter().find(|x| **x > 10), xs.len(), xs.first(), xs.last())"),
    ("iterator shaping", "let xs = vec![1, 2, 3, 4, 5];", "(xs.iter().rev().take(2).collect::<Vec<_>>(), xs.iter().skip(3).collect::<Vec<_>>(), xs.iter().zip(props.tags.iter()).map(|(n, t)| format!(\"{n}{t}\")).collect::<Vec<_>>())"),
    ("flat map and flatten", "let nested = vec![vec![1, 2], vec![], vec![3]];", "(nested.clone().into_iter().flatten().collect::<Vec<_>>(), (0..3).flat_map(|i| vec![i; i as usize]).collect::<Vec<_>>())"),
    ("filter map and find map", "let raw = vec![\"1\", \"x\", \"3\"];", "raw.iter().filter_map(|s| if *s == \"x\" { None } else { Some(s.len()) }).count()"),
    ("collect string", "", "props.tags.iter().map(|t| t.to_uppercase()).collect::<String>()"),
    ("vec mutation", "let mut v = vec![5, 3, 9]; v.push(1); v.extend(vec![7, 2]); v.retain(|x| *x != 9); v.sort_by_key(|x| *x); let last = v.pop();", "(v, last)"),
    ("vec repeat and index", "let v = vec![0; 4]; let w = vec![1, 2, 3, 4, 5];", "(v, w[2], &w[1..3], &w[..2], &w[3..], &w[1..=2])"),
    ("tuples", "let t = (1, \"two\", 3.0); let (a, b, c) = t;", "(t.0, t.1, a + 1, b, c * 2.0)"),
    // options and results
    ("option methods", "let some = props.picked; let none: Option<i64> = None;", "(some.map(|v| v * 2), none.map(|v: i64| v * 2), some.unwrap_or(0), none.unwrap_or(9), some.and_then(|v| if v > 5 { Some(v) } else { None }), some.filter(|v| *v > 100), some.is_some_and(|v| v == 7), none.is_none(), some.ok_or(\"none\"), none.map_or(1, |v: i64| v), some.map_or_else(|| 0, |v| v + 1))"),
    ("result methods", "let ok: Result<i64, String> = Ok(2); let err: Result<i64, String> = Err(\"no\".into());", "(ok.clone().map(|v| v + 1), err.clone().unwrap_or(5), ok.is_ok(), err.is_err(), ok.clone().ok(), err.err())"),
    ("try operator", "let parse = |s: &str| -> Option<i64> { let n = if s == \"x\" { None } else { Some(s.len() as i64) }; let m = n?; Some(m * 10) };", "(parse(\"abc\"), parse(\"x\"))"),
    // strings
    ("string methods", "let s = \"  Hello, World  \";", "(s.trim(), s.trim().to_lowercase(), s.contains(\"World\"), s.trim().starts_with(\"Hell\"), s.trim().ends_with('d'), s.replace(\"l\", \"L\"), s.trim().len(), s.trim().chars().count())"),
    ("string splitting", "let s = \"a,b,,c\";", "(s.split(',').collect::<Vec<_>>(), s.split_once(','), \"k=v\".split_once('='), \"one\\ntwo\".lines().count(), \"x y  z\".split_whitespace().collect::<Vec<_>>())"),
    ("string slicing", "let s = String::from(\"interpreter\");", "(&s[0..5], &s[5..], s.strip_prefix(\"inter\"), s.trim_end_matches('r'), \"ab\".repeat(3), s.eq_ignore_ascii_case(\"INTERPRETER\"))"),
    ("numbers", "", "((-5i64).abs(), 3.max(9), 3.min(9), 15.clamp(0, 10), 2.5f64.floor(), 2.5f64.ceil(), 2.4f64.round(), 10.saturating_sub(20), 7i64.wrapping_add(1))"),
    // format specs
    ("format widths", "let n = 42; let f = 3.14159; let s = \"ab\";", "format!(\"[{:>5}][{:<5}][{:^7}][{:05}][{:.2}][{s:>4}]\", n, n, s, n, f)"),
    ("format args", "let name = \"Ada\"; let n = 3;", "format!(\"{0}-{1}-{0} {name} {x} {{lit}} {n:?} {:?}\", \"a\", \"b\", Some(1), x = n * 2)"),
    ("format debug of data", "", "format!(\"{:?} {:?} {:?}\", props.tags, props.picked, (1, 'c', \"s\"))"),
    ("dbg returns value", "", "dbg!(props.count * 2)"),
    // structs and fields
    ("struct literal and update", "let p = Props { title: \"New\".into(), ..props.clone() };", "(p.title, p.count, p.tags.len())"),
    ("field reads", "", "(props.title.clone(), props.count + 1, props.tags[1].clone(), props.picked)"),
    ("field assignment", "let mut p = props.clone(); p.count = 9; p.title = format!(\"{}!\", p.title);", "(p.count, p.title)"),
    // element building
    ("node combinators", "", "{ let _ = 0; 0 }"),
    // errors
    ("division by zero", "let z = props.count - 4;", "10 / z"),
    ("remainder by zero", "let z = props.count - 4;", "10 % z"),
    ("integer overflow", "let big = 9223372036854775807i64;", "big + props.count"),
    ("negation overflow", "let small = -9223372036854775807i64 - 1;", "-small"),
    ("unwrap on none", "let none: Option<i64> = None;", "none.unwrap()"),
    ("index out of bounds", "", "props.tags[10].clone()"),
    ("bad slice", "let v = vec![1, 2];", "&v[1..5]"),
    ("unknown variable", "", "missing_name + 1"),
    ("unknown method with hint", "", "props.title.to_uppercse()"),
    ("unknown function", "", "frobnicate(3)"),
    ("non exhaustive match", "", "match props.count { 1 => 1, 2 => 2 }"),
    ("try on wrong type", "let f = || -> Option<i64> { let n = 3?; Some(n) };", "f()"),
    ("if on non bool", "", "if props.count { 1 } else { 2 }"),
    ("and on non bool", "", "props.count && true"),
    ("bad cast", "", "props.tags as i64"),
    ("panic macro", "", "{ if props.count == 4 { panic!(\"count was {}\", props.count); } 0 }"),
    ("wrong closure arity", "let f = |a: i64| a;", "f(1, 2)"),
    ("calling a non closure", "let n = 3;", "(n)(1)"),
    ("unbounded range", "", "(0..).len()"),
    ("for over non list", "let mut n = 0; for x in 5 { n += x; }", "n"),
    ("use of moved element", "let d = div(); let a = d; let b = d;", "0"),
];

/// Expressions with items above the view: `(name, items, statements, expression)`.
const ITEMS_CASES: &[(&str, &str, &str, &str)] = &[
    (
        "consts and helpers",
        "const LIMIT: i64 = 3;\nconst DOUBLE: i64 = LIMIT * 2;\nfn triple(n: i64) -> i64 { n * 3 }\nfn fact(n: i64) -> i64 { if n <= 1 { 1 } else { n * fact(n - 1) } }",
        "",
        "(LIMIT, DOUBLE, triple(props.count), fact(10))",
    ),
    (
        "associated helpers",
        "struct Card;\nimpl Card {\n    const WIDTH: i64 = 12;\n    fn label(n: i64) -> String { format!(\"card {n}\") }\n    fn wide() -> i64 { Self::WIDTH * 2 }\n}",
        "",
        "(Card::label(props.count), Card::wide(), Card::WIDTH)",
    ),
    (
        "mut ref write back",
        "fn bump(total: &mut i64, by: i64) { *total += by; }",
        "let mut total = 1; bump(&mut total, 5); bump(&mut total, props.count);",
        "total",
    ),
    (
        "const patterns",
        "const LIMIT: i64 = 4;",
        "",
        "match props.count { LIMIT => \"at limit\", _ => \"other\" }",
    ),
    (
        "unlowerable helper call",
        "fn risky() -> i64 { unsafe { 1 } }",
        "",
        "risky()",
    ),
    (
        "const cycle",
        "const A: i64 = B + 1;\nconst B: i64 = A + 1;",
        "",
        "A",
    ),
];

/// Whole view bodies: element building, keyed state, callbacks, slots and typed widgets.
const VIEWS: &[(&str, &str, &str)] = &[
    (
        "element building",
        "",
        r#"
    let rows: Vec<FakeElement> = props
        .tags
        .iter()
        .enumerate()
        .map(|(i, t)| div().id(format!("row-{i}")).child(t.clone()).into_any_element())
        .collect();
    h_flex()
        .id("root")
        .gap_2()
        .when(props.count > 3, |d| d.p_4())
        .when_some(props.picked, |d, p| d.child(format!("picked {p}")))
        .children(rows)
        .child(v_flex().child("tail"))
        .into_any_element()
    "#,
    ),
    ("unknown builder method", "", "    div().gap_22().into_any_element()"),
    (
        "constant style runs",
        "",
        r#"
    h_flex()
        .gap_2()
        .p_4()
        .child(div().gap_2().p_4().id("fused").p_4().gap_2().child("a"))
        .child(div().p_4().gap_2().child("b").gap_2().p_4())
        .into_any_element()
    "#,
    ),
    (
        "unknown method after a constant style run",
        "",
        "    div().p_4().gap_2().gap_22().into_any_element()",
    ),
    (
        "keyed state counter",
        "",
        r#"
    let clicks = window.use_keyed_state("clicks", cx, |_, _| 0_i64);
    let n = *clicks.read(cx);
    div()
        .id("count")
        .child(format!("clicks {n}"))
        .on_click(move |_, _w, cx| {
            clicks.update(cx, |v, cx| {
                *v += 2;
                cx.notify();
            });
        })
        .into_any_element()
    "#,
    ),
    (
        "keyed state struct field mutation",
        "#[derive(Clone, Debug, Default)]\nstruct Cart { items: Vec<i64>, note: String }",
        r#"
    let cart = window.use_keyed_state("cart", cx, |_, _| Cart::default());
    let c = cart.read(cx).clone();
    div()
        .id("cart")
        .child(format!("{:?} {}", c.items, c.note))
        .on_click(move |_, _w, cx| {
            cart.update(cx, |c, cx| {
                c.items.push(c.items.len() as i64 + 1);
                c.items.push(7);
                c.note.push_str("+");
                cx.notify();
            });
        })
        .into_any_element()
    "#,
    ),
    (
        "emit actions",
        "",
        r#"
    let a = on_action.clone();
    let b = on_action.clone();
    let c = on_action.clone();
    let title = props.title.clone();
    div()
        .id("root")
        .child(div().id("one").on_click(move |_, w, cx| a.emit(Act::Click, w, cx)))
        .child(div().id("two").on_click(move |_, w, cx| b.emit(Act::Select(3), w, cx)))
        .child(div().id("three").on_click(move |_, w, cx| {
            c.emit(Act::Rename { next: format!("{title}!") }, w, cx)
        }))
        .into_any_element()
    "#,
    ),
    (
        "slots",
        "",
        r#"
    let missing = slots.try_take("missing");
    div()
        .child(slots.take("input"))
        .when_some(missing, |d, s| d.child(s))
        .child(format!("{}", slots.try_take("input").is_none()))
        .into_any_element()
    "#,
    ),
    (
        "typed widgets",
        "",
        r#"
    let (a, b, c, d) = (on_action.clone(), on_action.clone(), on_action.clone(), on_action.clone());
    div()
        .id("deck")
        .child(Switch::new("sw").label("Arm").on_change(move |checked, w, cx| {
            a.emit(Act::Select(if *checked { 1 } else { 0 }), w, cx)
        }))
        .child(RadioGroup::new(("rg", 2_usize)).on_change(move |&ix: &usize, w, cx| {
            b.emit(Act::Select(ix), w, cx)
        }))
        .child(ButtonGroup::new("bg").on_click(move |ixs, w, cx| c.emit(Act::Select(ixs.len()), w, cx)))
        .child(ToggleGroup::new("tg").on_click(move |flags: &Vec<bool>, w, cx| {
            d.emit(Act::Select(flags.iter().filter(|f| **f).count()), w, cx)
        }))
        .into_any_element()
    "#,
    ),
    (
        "callback error",
        "",
        r#"
    let z = props.count - 4;
    div()
        .id("bad")
        .on_click(move |_, _w, _cx| {
            let _ = 10 / z;
        })
        .into_any_element()
    "#,
    ),
    (
        "element helpers",
        "fn pill(label: &str) -> FakeElement {\n    div().id(label).child(label.to_string()).into_any_element()\n}",
        "    div().children(props.tags.iter().map(|t| pill(t))).into_any_element()",
    ),
    (
        "element moved into a closure called twice",
        "",
        r#"
    let d = div().id("x");
    let f = move || d;
    let a = f();
    let b = f();
    a.into_any_element()
    "#,
    ),
];

/// Data cases added to the corpus where it was thin: declared types, helpers, limits, host
/// values and more library methods.
const MORE_CASES: &[(&str, &str, &str, &str)] = &[
    (
        "declared struct",
        "#[derive(Clone, Debug, Default)]\nstruct Card { title: String, size: i64, tags: Vec<String> }\nimpl Card { fn area(size: i64) -> i64 { size * size } }",
        "let c = Card { title: props.title.clone(), size: 3, tags: Vec::new() }; let d = Card { size: 5, ..Default::default() };",
        "(c.title.clone(), c.size, Card::area(c.size), d.size, d.title.len(), c.tags.len())",
    ),
    (
        "enum with data",
        "enum Shape { Circle(f64), Rect { w: f64, h: f64 }, Empty }\nfn area(s: &Shape) -> f64 { match s { Shape::Circle(r) => 3.0 * r * r, Shape::Rect { w, h } => w * h, Shape::Empty => 0.0 } }",
        "",
        "(area(&Shape::Circle(2.0)), area(&Shape::Rect { w: 2.0, h: 3.5 }), area(&Shape::Empty))",
    ),
    (
        "method with self in a watched file",
        "struct Meter { v: i64 }\nimpl Meter { fn double(&self) -> i64 { self.v * 2 } }",
        "",
        "Meter { v: 4 }.double()",
    ),
    ("endless loop", "", "let mut n = 0; loop { n += 1; }", "n"),
    (
        "deep recursion",
        "fn down(n: i64) -> i64 { down(n + 1) }",
        "",
        "down(0)",
    ),
    (
        "host values",
        "",
        "",
        "(brand::APP_NAME, APP_NAME, (px(4.0) + px(2.5)).as_f32(), px(3.0) * 2.0 == px(6.0))",
    ),
    (
        "labeled break",
        "",
        "let mut found = (0, 0); 'outer: for a in 0..5 { for b in 0..5 { if a * b == 6 { found = (a, b); break 'outer; } } }",
        "found",
    ),
    (
        "collection and char methods",
        "",
        "let v = vec![3, 1, 2, 3, 1];",
        "({ let mut w = v.clone(); w.sort(); w.dedup(); w }, v.contains(&2), v.iter().rev().cloned().collect::<Vec<_>>(), 'a'.is_alphabetic(), 'q'.to_ascii_uppercase(), vec![\"a\", \"b\"].join(\"-\"), v.iter().max(), v.iter().min(), v.iter().sum::<i64>())",
    ),
    (
        "closure returned from a helper",
        "fn adder(k: i64) -> impl Fn(i64) -> i64 { move |x| x + k }",
        "let f = adder(3);",
        "f(4)",
    ),
    (
        "string building in a loop",
        "",
        "let mut s = String::new(); for i in 0..5 { s.push_str(&i.to_string()); s.push(','); }",
        "s",
    ),
    (
        "nested options and parsing",
        "",
        "",
        "(Some(Some(3)).flatten(), Some(4).xor(None::<i64>), Ok::<i64, String>(2).and_then(|v| if v > 1 { Ok(v * 3) } else { Err(\"small\".to_string()) }), \"42\".parse::<i64>(), \"x\".parse::<i64>().is_err())",
    ),
    (
        "if let else if let",
        "",
        "let a: Option<i64> = None; let b = Some(2);",
        "if let Some(x) = a { x } else if let Some(y) = b { y * 10 } else { 0 }",
    ),
    (
        "tuple struct",
        "struct Pair(i64, i64);",
        "",
        "{ let p = Pair(2, 5); p.0 * p.1 }",
    ),
    (
        "clone on declared and plain values",
        "struct Meter { v: i64 }\nimpl Meter { fn clone(&self) -> Meter { Meter { v: self.v + 1 } } }",
        "let m = Meter { v: 1 }; let t = props.title.clone(); let p = props.clone();",
        "(m.clone().clone().v, t.clone(), p.clone().count, Some(2).clone(), (1, \"a\").clone(), props.tags.clone().len())",
    ),
    ("unknown field", "", "", "props.missing"),
    (
        "wrong argument count to a helper",
        "fn two(a: i64, b: i64) -> i64 { a + b }",
        "",
        "two(1)",
    ),
    ("chars nth", "", "", "props.title.chars().nth(2)"),
    (
        "float formatting",
        "",
        "",
        "format!(\"{:.3} {:e} {:8.2}|\", 3.14159, 1500.0, -2.5)",
    ),
    (
        "integer methods",
        "",
        "",
        "(7i64.pow(3), 2i64.pow(10), 17 / 5, -17 / 5, -17 % 5, (-17i64).rem_euclid(5), 10i64.checked_div(0), 255u8 as i8)",
    ),
    (
        "helper calling a helper",
        "fn sq(n: i64) -> i64 { n * n }\nfn sum_sq(xs: &[i64]) -> i64 { xs.iter().map(|x| sq(*x)).sum() }",
        "",
        "sum_sq(&[1, 2, 3])",
    ),
    (
        "mutable struct local",
        "#[derive(Clone, Debug)]\nstruct Acc { total: i64, seen: Vec<i64> }",
        "let mut acc = Acc { total: 0, seen: Vec::new() }; for i in 1..=4 { acc.total += i; acc.seen.push(i); }",
        "(acc.total, acc.seen)",
    ),
    (
        "mutation of nested places",
        "#[derive(Clone, Debug, Default)]\nstruct Row { cells: Vec<i64>, label: String }\n#[derive(Clone, Debug, Default)]\nstruct Sheet { rows: Vec<Row> }\nfn fill(v: &mut Vec<i64>) { v.push(9); }",
        "let mut s = Sheet::default(); s.rows.push(Row::default()); s.rows[0].cells.push(1); s.rows[0].cells.push(2); fill(&mut s.rows[0].cells); s.rows[0].label.push_str(\"r\"); let last = s.rows[0].cells.pop();",
        "(s.rows[0].cells.clone(), s.rows[0].label.clone(), last)",
    ),
];

#[test]
fn the_corpus_matches_its_snapshots() {
    let _ = hot_ui::vm::stats::take();
    corpus_matches_its_snapshots();
    // The test backend applies styles and children in place: the snapshots were written by an
    // interpreter that moved every element, so they also check that both ways agree. It also
    // folds runs of constant style calls on a `div` into one batch.
    let stats = hot_ui::vm::stats::take();
    assert!(stats.in_place > 0 && stats.node_calls > 0, "{stats:?}");
    assert!(stats.batches > 0 && stats.fused > 0, "{stats:?}");
}

/// Style fusion off: every builder call on its own renders the same trees and reports the same
/// diagnostics as the fused runs.
#[test]
fn the_corpus_matches_its_snapshots_without_style_fusion() {
    let was = hot_ui::vm::stats::set_style_fusion(false);
    let _ = hot_ui::vm::stats::take();
    corpus_matches_its_snapshots();
    hot_ui::vm::stats::set_style_fusion(was);
    let stats = hot_ui::vm::stats::take();
    assert_eq!((stats.batches, stats.fused), (0, 0), "{stats:?}");
}

fn corpus_matches_its_snapshots() {
    let _guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::register_backend_runner(FakeBackend::new);
    let mut failures = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    let mut record = |name: &str, res: Option<String>| {
        assert!(names.insert(slug(name)), "two cases are named `{name}`");
        failures.extend(res);
    };
    for (name, stmts, expr) in CASES {
        record(
            name,
            check(name, "enum Mode { Hub, Edit }", &show(stmts, expr)),
        );
    }
    for (name, items, stmts, expr) in ITEMS_CASES.iter().chain(MORE_CASES) {
        record(name, check(name, items, &show(stmts, expr)));
    }
    for (name, items, body) in VIEWS {
        record(name, check(name, items, body));
    }
    // Every snapshot belongs to a case (a renamed case leaves no stale file behind).
    for entry in std::fs::read_dir(golden_dir()).expect("tests/golden exists") {
        let file = entry.unwrap().file_name().to_string_lossy().to_string();
        let stem = file.trim_end_matches(".txt");
        assert!(names.contains(stem), "snapshot {file} has no case");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
