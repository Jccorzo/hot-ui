//! Differential test: a corpus of views, each run through the tree-walking interpreter and the
//! bytecode VM on the test backend. Both must render the same element tree and record the same
//! diagnostics (file, line, column, message and hint).

#![cfg(feature = "dev")]

use hot_ui::registry::{set_engine, EngineKind};
use hot_ui::{HotDiagnostic, HotRegistry, HotValue};

mod common;
use common::*;

static REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Debug, PartialEq, HotValue)]
struct Props {
    title: String,
    count: i64,
    tags: Vec<String>,
    picked: Option<i64>,
}

#[hot_ui::hot_ui]
fn view(props: &Props, _window: &mut FakeWindow, _cx: &mut FakeCx) -> FakeElement {
    div()
        .id("compiled")
        .child(props.title.clone())
        .into_any_element()
}

/// A file whose view has `body`, with `items` (helpers, consts, impls) above it.
fn source(items: &str, body: &str) -> String {
    format!(
        r#"
{items}

#[hot_ui::hot_ui]
fn view(props: &Props, window: &mut FakeWindow, cx: &mut FakeCx) -> FakeElement {{
{body}
}}
"#
    )
}

/// What one engine made of one case: the rendered tree, and the diagnostics recorded.
#[derive(Debug, PartialEq)]
struct Outcome {
    tree: String,
    reload: Result<(), String>,
    diags: Vec<String>,
}

fn run(engine: EngineKind, src: &str) -> Outcome {
    set_engine(engine);
    HotRegistry::global().reset_for_test();
    let reload = HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), src)
        .map(|_| ())
        .map_err(|d: HotDiagnostic| d.one_line());
    let props = Props {
        title: "Ledger".into(),
        count: 4,
        tags: vec!["alpha".into(), "beta".into(), "gamma".into()],
        picked: Some(7),
    };
    let mut window = FakeWindow::default();
    let mut cx = FakeCx::default();
    let tree = view(&props, &mut window, &mut cx).summary;
    let diags = hot_ui::all_diagnostics()
        .iter()
        .map(|d| format!("{} [{:?}]", d.one_line(), d.hint))
        .collect();
    Outcome {
        tree,
        reload,
        diags,
    }
}

fn check(name: &str, items: &str, body: &str) -> Outcome {
    let src = source(items, body);
    let tree = run(EngineKind::TreeWalker, &src);
    let vm = run(EngineKind::Vm, &src);
    assert_eq!(tree, vm, "case `{name}`: the engines disagree\n{src}");
    if std::env::var("SHOW_CASES").is_ok() {
        eprintln!("CASE {name}: {} {:?}", vm.tree, vm.diags);
    }
    vm
}

/// Shows `expr` (any data) as the child of a `div`.
fn show(stmts: &str, expr: &str) -> String {
    format!("{stmts}\n    let __shown = {expr};\n    div().child(format!(\"{{:?}}\", __shown)).into_any_element()")
}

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

#[test]
fn both_engines_agree_on_the_corpus() {
    let _guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::register_backend_runner(FakeBackend::new);
    let mut errors = 0;
    for (name, stmts, expr) in CASES {
        let out = check(name, "enum Mode { Hub, Edit }", &show(stmts, expr));
        errors += usize::from(!out.diags.is_empty());
    }
    for (name, items, stmts, expr) in ITEMS_CASES {
        let out = check(name, items, &show(stmts, expr));
        errors += usize::from(!out.diags.is_empty());
    }
    // The error cases really are errors (so the comparison covers diagnostics too).
    assert!(errors >= 20, "only {errors} cases recorded a diagnostic");
}

#[test]
fn both_engines_agree_on_element_building() {
    let _guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::register_backend_runner(FakeBackend::new);
    let body = r#"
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
    "#;
    let out = check("element building", "", body);
    assert!(out.tree.contains("row-2"), "{}", out.tree);
    let bad = r#"
    div().gap_22().into_any_element()
    "#;
    let out = check("unknown builder method", "", bad);
    assert_eq!(out.diags.len(), 1, "{:?}", out.diags);
}
