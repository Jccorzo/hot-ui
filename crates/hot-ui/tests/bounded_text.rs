//! Text made from a value is bounded before it is allocated. A value with shared references is
//! small on the heap and huge as text: a list of 512 references to one list of 512 references
//! to one 1 KiB string is a few KiB of heap and 256 MiB of text, and one more level asks for
//! terabytes. Every route from a value to text (`format!` and its relatives, `.to_string()`,
//! `.join(..)`, `.collect::<String>()`, `dbg!`, a keyed state's key, and the diagnostics that
//! show a value) stops at the string limit with its diagnostic at the guest's call, having
//! allocated a few times the limit at most, and charges the values it visited to the run's
//! operations. A deeply nested value is written without recursing on the native stack, and a
//! value that fits is written byte for byte as before.
//!
//! The allocation is measured, not guessed: this test binary counts the bytes its thread
//! allocates (see [`Counting`]), and refuses to let one call grow past 1 GiB, which stands in
//! for the allocation failure that would abort the process.

#![cfg(feature = "vm")]

mod common;
use common::*;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use hot_ui::{EvalLimits, HotDiagnostic, HotEngine, HotVal, OutputStream, RtVal};

// ---------------------------------------------------------------------------------------------
// Counting the allocation of one call
// ---------------------------------------------------------------------------------------------

/// The global allocator of this test binary: while a thread has armed it, it counts the bytes
/// that thread holds and the most it held, and refuses (returns null for) an allocation that
/// would take the thread past [`HARD_CAP`] bytes above where it started.
struct Counting;

/// Past this many bytes above the start of a measured call, an allocation fails (and the
/// process aborts, as it would when the system runs out of memory).
const HARD_CAP: isize = 1 << 30;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static HELD: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
}

fn note(delta: isize) -> bool {
    ARMED
        .try_with(|armed| {
            if !armed.get() {
                return true;
            }
            let next = HELD.with(Cell::get) + delta;
            if delta > 0 && next > HARD_CAP {
                return false;
            }
            HELD.with(|h| h.set(next));
            PEAK.with(|p| p.set(p.get().max(next)));
            true
        })
        .unwrap_or(true)
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !note(layout.size() as isize) {
            return std::ptr::null_mut();
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note(-(layout.size() as isize));
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // The old and the new block are both held while the bytes move.
        if !note(new_size as isize) {
            return std::ptr::null_mut();
        }
        let out = unsafe { System.realloc(ptr, layout, new_size) };
        note(-(layout.size() as isize));
        out
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// Runs `f`, returning what it returns, the most bytes the thread held above what it held when
/// `f` started, and how long `f` took.
fn measured<T>(f: impl FnOnce() -> T) -> (T, usize, Duration) {
    HELD.with(|h| h.set(0));
    PEAK.with(|p| p.set(0));
    ARMED.with(|a| a.set(true));
    let started = Instant::now();
    let out = f();
    let took = started.elapsed();
    ARMED.with(|a| a.set(false));
    (out, PEAK.with(Cell::get).max(0) as usize, took)
}

// ---------------------------------------------------------------------------------------------
// The engine
// ---------------------------------------------------------------------------------------------

/// The limits a hostile embedder's guest runs under (Lignun's panel limits).
const STRING: usize = 16 * 1024;

fn limits() -> EvalLimits {
    EvalLimits::DEFAULT
        .with_max_render_ops(50_000)
        .with_max_collection_len(2_048)
        .with_max_string_bytes(STRING)
        .with_max_heap_bytes(4 * 1024 * 1024)
}

/// An engine running `src` as module `m`, its output going to the returned buffer.
fn engine(limits: EvalLimits, src: &str) -> (HotEngine, Rc<RefCell<usize>>) {
    let mut e = HotEngine::new(limits);
    let written: Rc<RefCell<usize>> = Rc::default();
    let w = written.clone();
    e.set_output(move |_: OutputStream, text: &str| *w.borrow_mut() += text.len());
    if let Err(errs) = e.upsert_module("m", src) {
        panic!("the source compiles: {errs:?}\n{src}");
    }
    (e, written)
}

/// Runs `f` of `m` with a window and an app context (the data backend has neither, so they are
/// placeholders), returning its value as debug text or its diagnostic.
fn run(e: &HotEngine, f: &str) -> Result<String, HotDiagnostic> {
    e.call(
        &Data::new(),
        "m",
        f,
        vec![RtVal::Window, RtVal::Cx],
        None,
        Some(&mut ()),
        &mut (),
    )
    .map(|v| {
        let s = format!("{:?}", v.into_hot().unwrap_or(HotVal::Unit));
        s.chars().take(200).collect()
    })
}

/// The bytes a string-limit diagnostic says the text asked for.
fn requested(d: &HotDiagnostic) -> Option<u128> {
    let m = &d.message;
    let start = m.find("string length (")? + "string length (".len();
    let rest = &m[start..];
    rest[..rest.find(' ')?].parse().ok()
}

/// A function `name` that builds `b`, the shared value of `width` × `width` references to one
/// string of `leaf` bytes (and `c`, one more level of `width`), then evaluates `body` on the
/// line that holds `MARK`.
fn shared_fn(name: &str, width: usize, leaf: usize, body: &str) -> String {
    format!(
        "pub fn {name}(window: &mut W, cx: &mut C) -> usize {{\n    let s = \"x\".repeat({leaf});\n    let a = vec![s; {width}];\n    let b = vec![a; {width}];\n    let c = vec![b.clone(); {width}];\n    let t = {body}; // MARK\n    0\n}}\n"
    )
}

/// The routes from a value to text that guest code can take with the shared value `b` (or `c`).
/// Each is a function body evaluated on the marked line.
const ROUTES: &[(&str, &str)] = &[
    ("format_debug", "format!(\"{:?}\", $V)"),
    ("format_display", "format!(\"{}\", $V)"),
    ("format_named", "format!(\"{$V:?}\")"),
    ("format_width", "format!(\"{:>8}\", $V)"),
    ("format_precision", "format!(\"{:.3}\", $V)"),
    ("format_after_text", "format!(\"head {} tail\", $V)"),
    ("tuple_to_string", "($V,).to_string()"),
    ("join", "$V.join(\",\")"),
    (
        "map_collect_join",
        "vec![$V.clone()].iter().map(|x| x.clone()).collect::<Vec<Vec<Vec<String>>>>().join(\",\")",
    ),
    ("collect_string", "$V.into_iter().collect::<String>()"),
    ("print", "print!(\"{:?}\", $V)"),
    ("println", "println!(\"{:?}\", $V)"),
    ("eprint", "eprint!(\"{:?}\", $V)"),
    ("eprintln", "eprintln!(\"{}\", $V)"),
    ("dbg", "dbg!($V)"),
    ("panic", "panic!(\"{:?}\", $V)"),
    (
        "keyed_state_key",
        "window.use_keyed_state($V, cx, |_, _| 0)",
    ),
];

/// The routes that put a value's text in a diagnostic: the diagnostic is the outcome, and its
/// text is cut at the string limit.
const DIAGNOSTIC_ROUTES: &[(&str, &str)] = &[
    (
        "unwrap_err",
        "{ let r: Result<i64, Vec<Vec<String>>> = Err($V); r.unwrap() }",
    ),
    (
        "expect_err",
        "{ let r: Result<i64, Vec<Vec<String>>> = Err($V); r.expect(\"no\") }",
    ),
];

fn source_of(routes: &[(&str, &str)], width: usize, leaf: usize, level: &str) -> String {
    routes
        .iter()
        .map(|(name, body)| shared_fn(name, width, leaf, &body.replace("$V", level)))
        .collect()
}

fn mark_line(src: &str, name: &str) -> u32 {
    let start = src
        .find(&format!("pub fn {name}("))
        .unwrap_or_else(|| panic!("no fn {name}"));
    let at = start + src[start..].find("// MARK").expect("a marked line");
    src[..at].matches('\n').count() as u32 + 1
}

/// The most a refused route may allocate: a few times the string limit.
const ALLOWED: usize = 4 * STRING;

/// How much a function that builds the same values but turns nothing into text allocates.
fn baseline(width: usize, leaf: usize) -> usize {
    let src = shared_fn("quiet", width, leaf, "b.len() + c.len()");
    let (e, _) = engine(limits(), &src);
    let (out, peak, _) = measured(|| run(&e, "quiet"));
    out.expect("building the shared values fits the limits");
    peak
}

#[test]
fn a_shared_value_turned_into_text_stops_at_the_string_limit_through_every_route() {
    let base = baseline(512, 1024);
    let src = source_of(ROUTES, 512, 1024, "b");
    let (e, _) = engine(limits(), &src);
    let mut failures = Vec::new();
    for (name, body) in ROUTES {
        let (out, peak, took) = measured(|| run(&e, name));
        let extra = peak.saturating_sub(base);
        eprintln!("{name}: {out:?}; {extra} bytes above the baseline; {took:?}");
        let Err(d) = out else {
            failures.push(format!("{name} ({body}): returned instead of failing"));
            continue;
        };
        if d.line != mark_line(&src, name) || !d.message.contains("string length") {
            failures.push(format!("{name}: wrong diagnostic: {d}"));
        }
        if requested(&d).is_none_or(|r| r > 2 * STRING as u128) {
            failures.push(format!(
                "{name}: built {:?} bytes first: {d}",
                requested(&d)
            ));
        }
        if extra > ALLOWED {
            failures.push(format!(
                "{name}: allocated {extra} bytes (at most {ALLOWED})"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_diagnostic_that_shows_a_shared_value_shows_at_most_the_string_limit_of_it() {
    let base = baseline(512, 1024);
    let src = source_of(DIAGNOSTIC_ROUTES, 512, 1024, "b");
    let (e, _) = engine(limits(), &src);
    let mut failures = Vec::new();
    for (name, _) in DIAGNOSTIC_ROUTES {
        let (out, peak, took) = measured(|| run(&e, name));
        let extra = peak.saturating_sub(base);
        let Err(d) = out else {
            failures.push(format!("{name}: returned instead of failing"));
            continue;
        };
        eprintln!(
            "{name}: {}...; {} bytes of message; {extra} bytes above the baseline; {took:?}",
            d.message.chars().take(80).collect::<String>(),
            d.message.len()
        );
        if d.line != mark_line(&src, name) || !d.message.contains("[[\"xxxx") {
            failures.push(format!("{name}: wrong diagnostic at line {}", d.line));
        }
        if d.message.len() > STRING + 256 {
            failures.push(format!("{name}: a message of {} bytes", d.message.len()));
        }
        if extra > ALLOWED {
            failures.push(format!(
                "{name}: allocated {extra} bytes (at most {ALLOWED})"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_next_level_of_sharing_is_refused_quickly_in_the_same_process() {
    // 2,048 × 2,048 × 2,048 references to one string of 1 KiB: 8 TiB as text.
    let routes: Vec<(&str, &str)> = ROUTES
        .iter()
        .chain(DIAGNOSTIC_ROUTES)
        .copied()
        .filter(|(n, _)| {
            [
                "format_debug",
                "format_display",
                "join",
                "collect_string",
                "dbg",
                "unwrap_err",
            ]
            .contains(n)
        })
        .collect();
    let base = baseline(2048, 1024);
    let src = source_of(&routes, 2048, 1024, "c");
    let (e, _) = engine(limits(), &src);
    let mut failures = Vec::new();
    for (name, _) in &routes {
        let (out, peak, took) = measured(|| run(&e, name));
        let extra = peak.saturating_sub(base);
        eprintln!("{name}: {out:?}; {extra} bytes above the baseline; {took:?}");
        match out {
            Err(d) if d.line == mark_line(&src, name) => {}
            other => failures.push(format!("{name}: {other:?}")),
        }
        if extra > ALLOWED {
            failures.push(format!(
                "{name}: allocated {extra} bytes (at most {ALLOWED})"
            ));
        }
        if took > Duration::from_secs(2) {
            failures.push(format!("{name}: took {took:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Runs `f` on a thread with a stack of `mb` MiB, so the outcome does not depend on the test
/// harness's stack size.
fn on_stack<T: Send + 'static>(mb: usize, f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(mb << 20)
        .spawn(f)
        .expect("a thread")
        .join()
        .expect("the thread finished")
}

/// 6,000 levels: 0.2.4 formats a nested value recursively and overflows a 4 MiB stack (in a
/// test build) from about 4,000 levels; building and dropping the value fits up to about 9,000.
const DEPTH: usize = 6_000;

#[test]
fn a_deeply_nested_value_is_written_without_overflowing_the_stack() {
    let got = on_stack(4, || {
        let src = format!(
            "pub fn nested() -> Vec<i64> {{ let mut x = Vec::new(); for _ in 0..{DEPTH} {{ x = vec![x]; }} x }}\n\
             pub fn debug(window: &mut W, cx: &mut C) -> String {{ format!(\"{{:?}}\", nested()) }}\n\
             pub fn display(window: &mut W, cx: &mut C) -> String {{ (nested(),).to_string() }}\n\
             pub fn options(window: &mut W, cx: &mut C) -> String {{ let mut x = None; for _ in 0..{DEPTH} {{ x = Some(x); }} format!(\"{{:?}}\", x) }}\n\
             pub fn shown(window: &mut W, cx: &mut C) -> i64 {{ let r: Result<i64, Vec<i64>> = Err(nested()); r.unwrap() }}\n"
        );
        // Values this deep are refused by default (`max_value_depth`), and nesting `Some` n
        // deep copies the option each time (n² parts copied, each one operation): both allowed
        // here, to see the text walk them.
        let limits = EvalLimits::DEFAULT
            .with_max_value_depth(DEPTH as u16 + 8)
            .with_max_render_ops(u32::MAX);
        let (e, _) = engine(limits, &src);
        let text = |f: &str| {
            e.call(
                &Data::new(),
                "m",
                f,
                vec![RtVal::Window, RtVal::Cx],
                None,
                Some(&mut ()),
                &mut (),
            )
            .map(|v| {
                v.into_hot()
                    .ok()
                    .and_then(|h| h.as_str().map(str::to_string))
            })
            .map_err(|d| d.to_string())
        };
        (
            text("debug"),
            text("display"),
            text("options"),
            text("shown").map(|_| String::new()),
        )
    });
    let list = format!("{}{}", "[".repeat(DEPTH + 1), "]".repeat(DEPTH + 1));
    assert_eq!(got.0, Ok(Some(list.clone())));
    assert_eq!(got.1, Ok(Some(format!("({list},)"))));
    let options = format!("{}None{}", "Some(".repeat(DEPTH), ")".repeat(DEPTH));
    assert_eq!(got.2, Ok(Some(options)));
    let shown = got.3.expect_err("unwrap of Err fails");
    assert!(
        shown.contains(&format!("on `Err({list})`")),
        "{}",
        &shown[..200.min(shown.len())]
    );
}

#[test]
fn width_and_precision_cannot_ask_for_a_huge_pad() {
    let src = "pub fn width(window: &mut W, cx: &mut C) -> String { format!(\"{:>100000000}\", 1) }\n\
               pub fn zeros(window: &mut W, cx: &mut C) -> String { format!(\"{:0100000000}\", 1) }\n\
               pub fn left(window: &mut W, cx: &mut C) -> String { format!(\"{:<100000000}\", 1) }\n\
               pub fn precision(window: &mut W, cx: &mut C) -> String { format!(\"{:.100000}\", 1.5) }\n\
               pub fn precision_int(window: &mut W, cx: &mut C) -> String { format!(\"{:.1000000000}\", 2) }\n\
               pub fn precision_width(window: &mut W, cx: &mut C) -> String { format!(\"{:>20.100000}\", 1.5) }\n";
    let (e, _) = engine(limits(), src);
    for (line, f) in [
        "width",
        "zeros",
        "left",
        "precision",
        "precision_int",
        "precision_width",
    ]
    .iter()
    .enumerate()
    {
        let (out, peak, took) = measured(|| run(&e, f));
        eprintln!("{f}: {out:?}; {peak} bytes; {took:?}");
        let d = out.expect_err("refused at the string limit");
        assert_eq!(d.line, line as u32 + 1, "{f}: {d}");
        assert!(d.message.contains("string length"), "{f}: {d}");
        assert!(peak <= ALLOWED, "{f}: allocated {peak} bytes");
    }

    // Within the default limits, a precision past what Rust's own formatter takes (65,535) is
    // written as Rust would write it: the exact digits, then zeros.
    let src = "pub fn wide() -> String { format!(\"{:.100000}\", 0.1) }\n\
               pub fn tiny() -> String { format!(\"{:.70000}\", 5e-324) }\n\
               pub fn big() -> String { format!(\"{:.65535}\", 1e300) }\n\
               pub fn odd() -> String { format!(\"{:.70000} {:.70000} {:.70000}\", 1.0 / 0.0, -1.0 / 0.0, 0.0 / 0.0) }\n";
    let (e, _) = engine(EvalLimits::DEFAULT, src);
    let text = |f: &str| match call_data(&e, "m", f, Vec::new()) {
        Ok(HotVal::Str(s)) => s.to_string(),
        other => panic!("{f}: {other:?}"),
    };
    let exact = |x: f64, prec: usize| {
        let head = format!("{x:.1100}");
        format!("{head}{}", "0".repeat(prec - 1100))
    };
    assert_eq!(text("wide"), exact(0.1, 100_000));
    assert_eq!(text("tiny"), exact(5e-324, 70_000));
    assert_eq!(text("big"), format!("{:.65535}", 1e300));
    assert_eq!(text("odd"), "inf -inf NaN");
}

/// Every value kind under every format spec, as 0.2.4 wrote them (these strings are what 0.2.4
/// produces; the test passes on it unchanged).
#[test]
fn values_that_fit_are_written_byte_for_byte_as_before() {
    let src = r#"
#[derive(Clone, Debug)]
struct Point { x: i64, label: String }
#[derive(Clone, Debug)]
struct Pair(i64, String);
#[derive(Clone, Debug)]
struct Unit;
#[derive(Clone, Debug)]
enum Shape { Dot, Line(i64, i64), Box { w: f64, h: f64 }, Wrap(Option<i64>) }

pub fn values() -> Vec<String> {
    let p = Point { x: 3, label: "a \"q\"\n".to_string() };
    let items = vec![
        format!("{} {:?}", (), ()),
        format!("{} {:?} {:>6} {:<6}|", true, false, true, false),
        format!("{} {:?} {:>5} {:<5}| {:^5}| {:05}", 42, -7, 42, 42, 42, -42),
        format!("{} {}", 18446744073709551615u64, -9223372036854775807i64 - 1),
        format!("{} {:?} {} {:?} {} {:?}", 2.0, 2.0, 2.5, 2.5, 1e20, 1e20),
        format!("{} {:?} {} {}", 0.1 + 0.2, -0.0, 1.0 / 0.0, 0.0 / 0.0),
        format!("{:.2} {:.0} {:8.3}| {:<8.1}| {:08.2} {:.2}", 3.14159, 2.5, 1.5, 1.5, -1.5, 7),
        format!("{} {:?} {:>3}| {:?}", 'x', 'y', 'z', '\n'),
        format!("{} {:?} {:>8}| {:^9}| {:.2}", "hi", "a\"b\\c\u{7}", "ab", "mid", "trunc"),
        format!("{:?} {} {:?}", vec![1, 2, 3], vec!["a", "b"], Vec::<i64>::new()),
        format!("{:?} {:?} {:?} {}", (1,), (1, "two", 3.5), ((), ()), (1, 2)),
        format!("{:?} {:?} {:?}", Some(1), None, Some(Some("s"))),
        format!("{:?} {}", p, p.clone()),
        format!("{:?} {:?}", Pair(1, "b".into()), Unit),
        format!("{:?} {:?} {:?} {:?}", Shape::Dot, Shape::Line(1, -2), Shape::Box { w: 1.0, h: 2.5 }, Shape::Wrap(None)),
        format!("{} {}", Shape::Line(1, 2), Shape::Dot),
        format!("{:?}", vec![Some(vec![(1, "a")]), None]),
        format!("{:>30}|{:<30}|{:^30}|", vec![1, 2], Some(3), (4, 5)),
        format!("{:12?}|{:>12?}|", "dbg", Some(1)),
        vec![1, 2, 3].iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", "),
        vec![vec![1], vec![2, 3]].iter().map(|x| x.clone()).collect::<Vec<_>>().join(" | "),
        vec!["a", "b"].into_iter().collect::<String>(),
        vec![1, 2].into_iter().collect::<String>(),
        (1, "x").to_string(),
        Shape::Box { w: 0.5, h: 1e-7 }.to_string(),
        p.to_string(),
        "MiXeD ß Σ".to_uppercase(),
        "MiXeD ß ΣΑΣ".to_lowercase(),
        5.to_string(),
        2.5.to_string(),
        'c'.to_string(),
        true.to_string(),
    ];
    items
}
"#;
    let (e, _) = engine(EvalLimits::DEFAULT, src);
    let got = match call_data(&e, "m", "values", Vec::new()) {
        Ok(HotVal::List(items)) => items
            .iter()
            .map(|v| v.as_str().expect("a string").to_string())
            .collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    // `()` is written as nothing and a zero-padded negative number as `00-42`: that is what
    // 0.2.4 does, and this test only pins it.
    let want = [
        " ",
        "true false   true false |",
        "42 -7    42 42   |  42  | 00-42",
        "18446744073709551615 -9223372036854775808",
        "2 2.0 2.5 2.5 100000000000000000000 1e20",
        "0.30000000000000004 -0.0 inf NaN",
        "3.14 2    1.500| 1.5     | 000-1.50 7.00",
        "x 'y'   z| '\\n'",
        "hi \"a\\\"b\\\\c\\u{7}\"       ab|    mid   | trunc",
        "[1, 2, 3] [\"a\", \"b\"] []",
        "(1,) (1, \"two\", 3.5) (, ) (1, 2)",
        "Some(1) None Some(Some(\"s\"))",
        "Point { x: 3, label: \"a \\\"q\\\"\\n\" } Point { x: 3, label: \"a \\\"q\\\"\\n\" }",
        "Pair(1, \"b\") Unit",
        "Dot Line(1, -2) Box { w: 1.0, h: 2.5 } Wrap(None)",
        "Line(1, 2) Dot",
        "[Some([(1, \"a\")]), None]",
        "                        [1, 2]|Some(3)                       |            (4, 5)            |",
        "       \"dbg\"|     Some(1)|",
        "1, 2, 3",
        "[1] | [2, 3]",
        "ab",
        "12",
        "(1, \"x\")",
        "Box { w: 0.5, h: 1e-7 }",
        "Point { x: 3, label: \"a \\\"q\\\"\\n\" }",
        "MIXED SS Σ",
        "mixed ß σας",
        "5",
        "2.5",
        "c",
        "true",
    ];
    let mut diffs = Vec::new();
    for (i, w) in want.iter().enumerate() {
        match got.get(i) {
            Some(g) if g == w => {}
            g => diffs.push(format!("{i}: want {w:?}\n    got {g:?}")),
        }
    }
    if got.len() != want.len() {
        diffs.push(format!("{} values, {} expected", got.len(), want.len()));
    }
    assert!(diffs.is_empty(), "{}", diffs.join("\n"));
}

/// Writing a value charges the values it visits to the run's operations: a value that fits the
/// string limit but has more parts than the run has operations left stops with the fuel
/// diagnostic, at the call, rather than doing that work for free.
#[test]
fn writing_a_value_charges_the_values_it_visits() {
    // 2,048 × 4 empty lists: 2,048 × 4 visits, a few bytes each (36 KiB of text).
    let src = "pub fn wide(window: &mut W, cx: &mut C) -> usize {\n    let a = vec![Vec::new(); 4];\n    let b = vec![a; 2048];\n    let t = format!(\"{:?}\", b); // MARK\n    t.len()\n}\n";
    let roomy = EvalLimits::DEFAULT.with_max_render_ops(100_000);
    let (e, _) = engine(roomy, src);
    let len = run(&e, "wide").expect("fits the default limits");
    let tight = roomy.with_max_render_ops(5_000);
    let (e, _) = engine(tight, src);
    let d = run(&e, "wide").expect_err("more parts than operations");
    assert!(d.message.contains("render fuel (5000 operations)"), "{d}");
    assert_eq!(d.line, mark_line(src, "wide"), "{d}");
    assert_eq!(len, "36864");
}
