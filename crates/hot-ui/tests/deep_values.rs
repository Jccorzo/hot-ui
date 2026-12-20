//! A value nested too deep is refused before it is built, and copying values is counted.
//!
//! Dropping, cloning and the other walks of a value recurse once per level on the native stack,
//! so a value nested tens of thousands deep overflows the stack and aborts the process: no
//! panic, nothing to catch. Guest code can nest a value one level per loop iteration. Every way
//! it can nest one (options, results, tuples, lists, `vec![x; n]`, `push`, `extend`, a field of
//! a struct or a place below a local, structs, enums, closures capturing closures, lists and
//! tuples of closures, a host function's result) is refused at `max_value_depth` with a
//! diagnostic at the guest's line. Each case runs in a child process on a 2 MiB stack, so an
//! abort is seen as a failed test rather than taking the harness down.
//!
//! Copying an option or an enum value copies its payload: nesting `Some` n deep copied n²
//! parts, uncounted, and a value that doubles at each step (`Node(t.clone(), t)`) copied 2ⁿ.
//! Each part copied now counts as one of the run's operations.

#![cfg(feature = "vm")]

mod common;
use common::*;

use std::alloc::{GlobalAlloc, Layout, System};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use hot_ui::{EvalLimits, HotEngine, HotVal, RtVal};

/// Counts allocations, so a test can bound the work of copying values by what it allocated.
struct Counting;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(new_size as u64, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// Each way of nesting a value one level deeper per iteration, as the body of
/// `pub fn NAME(n: i64) -> i64`, and the depth to try: deep enough that releasing (or copying)
/// the value overflows a 2 MiB stack, in a test build and in a release build, on 0.2.4.
const ROUTES: &[(&str, &str, i64)] = &[
    ("option", "let mut v = None; for _ in 0..n { v = Some(v); } 1", 60_000),
    ("ok", "let mut v = Ok(0); for _ in 0..n { v = Ok(v); } 1", 60_000),
    ("err", "let mut v = Err(0); for _ in 0..n { v = Err(v); } 1", 60_000),
    ("tuple", "let mut v = (0, 0); for _ in 0..n { v = (v, 0); } 1", 60_000),
    ("list", "let mut v = vec![]; for _ in 0..n { v = vec![v]; } 1", 60_000),
    ("repeat", "let mut v = vec![]; for _ in 0..n { v = vec![v; 1]; } 1", 60_000),
    (
        "push",
        "let mut v = vec![]; for _ in 0..n { let mut w = Vec::new(); w.push(v); v = w; } 1",
        60_000,
    ),
    (
        "extend",
        "let mut v = vec![]; for _ in 0..n { let mut w = Vec::new(); let one = vec![0]; w.extend(one); w.push(v); v = w; } 1",
        60_000,
    ),
    (
        "place_push",
        "let mut h = H { items: Vec::new() }; for _ in 0..n { let mut g = H { items: Vec::new() }; g.items.push(h); h = g; } 1",
        60_000,
    ),
    (
        "field",
        "let mut s = S { inner: vec![] }; for _ in 0..n { let mut t = S { inner: vec![] }; let w = vec![s]; t.inner = w; s = t; } 1",
        60_000,
    ),
    (
        "structs",
        "let mut v = N { next: None }; for _ in 0..n { v = N { next: Some(v) }; } 1",
        60_000,
    ),
    (
        "tuple_struct",
        "let mut v = P(0); for _ in 0..n { v = P(v); } 1",
        60_000,
    ),
    (
        "enum_tuple",
        "let mut v = L::Nil; for _ in 0..n { v = L::Cons(v); } 1",
        60_000,
    ),
    (
        "enum_named",
        "let mut v = M::Nil; for _ in 0..n { v = M::Cons { next: v }; } 1",
        60_000,
    ),
    (
        "closure",
        "let mut f = move || 0; for _ in 0..n { let g = f; f = move || g(); } 1",
        60_000,
    ),
    (
        "closure_tuple",
        "let mut v = (|| 0, 0); for _ in 0..n { v = (|| 0, v); } 1",
        60_000,
    ),
    (
        "closure_option",
        "let mut v = Some((|| 0, None)); for _ in 0..n { v = Some((|| 0, v)); } 1",
        60_000,
    ),
    (
        "closure_list",
        "let mut v = vec![]; for _ in 0..n { v = vec![(|| 0, v)]; } 1",
        60_000,
    ),
    ("host", "let mut v = 0; for _ in 0..n { v = wrap(v); } 1", 60_000),
    ("fold", "let v = (0..n).fold(None, |a, _| Some(a)); 1", 16_000),
];

const DECLS: &str = "pub struct N { next: Option<N> }
pub struct P(i64);
pub struct H { items: Vec<H> }
pub struct S { inner: Vec<S> }
pub enum L { Nil, Cons(L) }
pub enum M { Nil, Cons { next: M } }
";

/// The module: the declarations, then one function per route, each on its own line.
fn source() -> String {
    let mut src = DECLS.to_string();
    for (name, body, _) in ROUTES {
        src.push_str(&format!("pub fn {name}(n: i64) -> i64 {{ {body} }}\n"));
    }
    src
}

/// The line of route `name`'s function.
fn line_of(name: &str) -> u32 {
    let at = ROUTES.iter().position(|(n, _, _)| *n == name).unwrap();
    (DECLS.lines().count() + at + 1) as u32
}

/// The data backend with `wrap(x)`, a host function that returns `[x]`.
fn backend() -> Data {
    Data::with_host(|t| {
        t.register_fn("wrap", |mut args, _| {
            let v = args
                .pop()
                .and_then(|a| a.into_hot().ok())
                .unwrap_or_default();
            Ok(RtVal::Data(HotVal::list(vec![v])))
        });
    })
}

/// Enough operations, heap and collection length for any route to go as deep as it asks.
fn plenty() -> EvalLimits {
    EvalLimits::DEFAULT
        .with_max_render_ops(u32::MAX)
        .with_max_callback_ops(u32::MAX)
        .with_max_heap_bytes(usize::MAX)
}

fn engine(limits: EvalLimits, src: &str) -> HotEngine {
    let mut e = HotEngine::new(limits);
    if let Err(errs) = e.upsert_module("m", src) {
        panic!("the source compiles: {errs:?}\n{src}");
    }
    e
}

/// Runs `f(n)` of `m`: its value, or its diagnostic as "line: message".
fn run(e: &HotEngine, f: &str, n: i64) -> Result<HotVal, (u32, String)> {
    e.call(
        &backend(),
        "m",
        f,
        vec![RtVal::Data(HotVal::Int(n))],
        None,
        None,
        &mut (),
    )
    .map(|v| v.into_hot().unwrap_or(HotVal::Unit))
    .map_err(|d| (d.line, d.message))
}

const STACK: usize = 2 << 20;

/// The child half of [`in_child`]: runs the case named by `HOT_UI_DEEP_CASE` on a 2 MiB stack
/// and prints what it found; exits at once so nothing else runs in that process.
#[test]
fn child() {
    let Ok(case) = std::env::var("HOT_UI_DEEP_CASE") else {
        return;
    };
    let (name, n) = case.split_once(':').expect("name:n");
    let (name, n) = (name.to_string(), n.parse::<i64>().expect("n"));
    let out = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            if name == "migrate" {
                return migrate_deep(n as usize);
            }
            let e = engine(plenty(), &source());
            match run(&e, &name, n) {
                Ok(v) => format!("ok {v:?}"),
                Err((line, msg)) => format!("err {line}: {msg}"),
            }
        })
        .expect("a thread")
        .join()
        .expect("the thread finished");
    println!("CHILD-RESULT {out}");
    std::process::exit(0);
}

/// Runs route `name` at depth `n` in a child process: what it printed, or how it died.
fn in_child(name: &str, n: i64) -> Result<String, String> {
    let out = Command::new(std::env::current_exe().expect("the test binary"))
        .args(["--exact", "child", "--nocapture", "--test-threads=1"])
        .env("HOT_UI_DEEP_CASE", format!("{name}:{n}"))
        .output()
        .expect("the child runs");
    let text = String::from_utf8_lossy(&out.stdout);
    // The harness may have written `test child ... ` on the same line first.
    match text
        .lines()
        .find_map(|l| l.split_once("CHILD-RESULT ").map(|(_, r)| r))
    {
        Some(found) if out.status.success() => Ok(found.to_string()),
        _ => Err(format!(
            "the child died ({}): {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
                .lines()
                .rev()
                .take(3)
                .collect::<Vec<_>>()
                .join(" / ")
        )),
    }
}

#[test]
fn every_way_of_nesting_a_value_too_deep_is_refused_at_the_guests_line() {
    let mut failures = Vec::new();
    for (name, _, n) in ROUTES {
        let got = in_child(name, *n);
        println!("{name} ({n} deep): {got:?}");
        let want = format!("err {}: limit exceeded: value depth", line_of(name));
        match &got {
            Ok(found) if found.starts_with(&want) => {}
            other => failures.push(format!("{name}: {other:?}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Each route at the deepest it may go (a list of closures holds fewer levels): built, handed
/// back to the host, compared, written as text and released, on a 2 MiB stack.
#[test]
fn a_value_as_deep_as_the_limit_is_built_and_released() {
    let got = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(|| {
            let mut src = DECLS.to_string();
            for (name, body, _) in ROUTES {
                src.push_str(&format!("pub fn {name}(n: i64) -> i64 {{ {body} }}\n"));
            }
            let e = engine(EvalLimits::DEFAULT.with_max_render_ops(10_000_000), &src);
            let mut out = Vec::new();
            for (name, _, _) in ROUTES {
                // Find the deepest n that is not refused: every route nests at most two levels
                // per iteration, so it is between 60 and 128.
                let mut ok = 0;
                for n in 0..=128 {
                    match run(&e, name, n) {
                        Ok(_) => ok = n,
                        Err((_, msg)) if msg.contains("value depth") => break,
                        Err((line, msg)) => {
                            out.push(format!("{name} at {n}: {line}: {msg}"));
                            break;
                        }
                    }
                }
                if ok < 7 {
                    out.push(format!("{name}: only {ok} deep"));
                }
            }
            out
        })
        .expect("a thread")
        .join()
        .expect("no overflow");
    assert!(got.is_empty(), "{}", got.join("\n"));
}

/// A value at the limit, returned to the host, written as text, compared and dropped there.
#[test]
fn a_value_at_the_limit_that_reaches_the_host_is_released_there() {
    let src = "pub fn deep(n: i64) -> Vec<i64> { let mut v = vec![]; for _ in 1..n { v = vec![v]; } v }\n\
               pub fn chain(n: i64) -> Option<i64> { let mut v = None; for _ in 0..n { v = Some(v); } v }\n";
    // The default `max_value_depth`.
    let max = 128i64;
    let got = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            let e = engine(EvalLimits::DEFAULT, src);
            let a = run(&e, "deep", max).expect("a list as deep as the limit");
            let b = run(&e, "chain", max).expect("an option chain as deep as the limit");
            let same = a == a.clone() && b == b.clone();
            let text = format!("{a:?}").len() + format!("{b:#?}").len();
            drop((a, b));
            (same, text)
        })
        .expect("a thread")
        .join()
        .expect("no overflow");
    assert!(got.0);
    assert!(got.1 > 2 * max as usize);
}

/// The limits of a panel run in Lignun, which embeds hot-ui: 50,000 operations a render.
fn panel_limits() -> EvalLimits {
    EvalLimits::DEFAULT
        .with_max_render_ops(50_000)
        .with_max_callback_ops(5_000)
        .with_max_call_depth(32)
        .with_max_collection_len(2_048)
        .with_max_string_bytes(16 * 1024)
        .with_max_heap_bytes(4 * 1024 * 1024)
}

/// Runs `f` with no arguments: its value, or its diagnostic, and the allocations it made and
/// the bytes they asked for.
fn counted(e: &HotEngine, f: &str) -> (Result<HotVal, (u32, String)>, u64, u64) {
    let (allocs, bytes) = (
        ALLOCATIONS.load(Ordering::Relaxed),
        BYTES.load(Ordering::Relaxed),
    );
    let got = e
        .call(&backend(), "m", f, Vec::new(), None, None, &mut ())
        .map(|v| v.into_hot().unwrap_or(HotVal::Unit))
        .map_err(|d| (d.line, d.message));
    (
        got,
        ALLOCATIONS.load(Ordering::Relaxed) - allocs,
        BYTES.load(Ordering::Relaxed) - bytes,
    )
}

/// Copying values over and over is counted: each case stops at the render's 50,000 operations
/// at its loop, having allocated in proportion to that, not to the copies it asked for.
#[test]
fn copying_values_is_counted_against_the_runs_operations() {
    let src = "pub enum T { Leaf, Node(T, T) }
pub fn doubling() -> i64 { let mut t = T::Leaf; for _ in 0..22 { t = T::Node(t.clone(), t); } 1 }
pub fn chain_reads() -> i64 { let mut v = None; for _ in 0..100 { v = Some(v); } let mut k = 0; for _ in 0..40000 { let w = v.clone(); k += 1; } k }
pub fn closures() -> i64 { let hs: Vec<_> = (0..2000).map(|i| move || i).collect(); let mut k = 0; for _ in 0..40000 { let c = hs; k += 1; } k }
pub fn shared_push() -> i64 { let mut a = vec![0; 2000]; let mut k = 0; for _ in 0..40000 { let b = a.clone(); a.push(1); a.pop(); k += 1; } k }
pub fn taken_apart() -> i64 { let a = vec![0; 2000]; let mut k = 0; for _ in 0..40000 { let b: Vec<i64> = a.iter().skip(1999).collect(); k += 1; } k }
pub fn sliced() -> i64 { let a = vec![0; 2000]; let mut k = 0; for _ in 0..40000 { let b = &a[0..2000]; k += b.len() as i64; k -= 1999; } k }
pub fn mixed_push() -> i64 { let a = vec![0; 2000]; let mut k = 0; for _ in 0..40000 { let mut b = a.clone(); b.push(move || 1); k += 1; } k }
";
    let e = engine(panel_limits(), src);
    let mut failures = Vec::new();
    // Copying 50,000 parts (and the 50,000 operations of the loop) allocates a few MiB.
    const BYTES_BOUND: u64 = 64 << 20;
    for (line, f) in [
        (2, "doubling"),
        (3, "chain_reads"),
        (4, "closures"),
        (5, "shared_push"),
        (6, "taken_apart"),
        (7, "sliced"),
        (8, "mixed_push"),
    ] {
        let (got, allocs, bytes) = counted(&e, f);
        println!("{f}: {got:?}, {allocs} allocations, {bytes} bytes");
        match &got {
            Err((l, msg)) if *l == line && msg.contains("render fuel (50000 operations)") => {}
            other => failures.push(format!("{f}: {other:?}")),
        }
        if allocs > 2_000_000 || bytes > BYTES_BOUND {
            failures.push(format!("{f}: {allocs} allocations, {bytes} bytes"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Takes `v` apart without recursing (a value this deep cannot be dropped by the compiler's
/// recursive drop on a small stack): what the host must do with a deep value it made itself.
fn take_apart(v: HotVal) {
    let mut todo = vec![v];
    while let Some(v) = todo.pop() {
        match v {
            HotVal::List(items) => {
                if let Ok(items) = std::rc::Rc::try_unwrap(items) {
                    todo.extend(items);
                }
            }
            HotVal::Opt(Some(b)) => todo.push(*b),
            _ => {}
        }
    }
}

/// A kept value made by the host, `n` lists deep around a struct of a type that a reload
/// changed: checked for stale types and carried over, on a 2 MiB stack.
fn migrate_deep(n: usize) -> String {
    let mut e = engine(
        EvalLimits::DEFAULT,
        "pub struct Line { pub qty: u32 }\npub fn make() -> Line { Line { qty: 3 } }\n",
    );
    let line = e
        .call(&backend(), "m", "make", Vec::new(), None, None, &mut ())
        .ok()
        .and_then(|v| v.into_hot().ok())
        .expect("a line");
    if let Err(errs) = e.upsert_module(
        "m",
        "pub struct Line { pub qty: u32, pub note: String }\npub fn make() -> i64 { 0 }\n",
    ) {
        panic!("{errs:?}");
    }
    let mut v = line;
    for _ in 0..n {
        v = HotVal::list(vec![v]);
    }
    let stale = e.with_types(|t| t.is_stale(&v));
    let checked = e.with_types(|t| t.migrate_checked(&v)).map(|m| m.is_some());
    let migrated = e.migrate_value(&v);
    let kind = migrated.type_name();
    take_apart(migrated);
    take_apart(v);
    format!("stale {stale}, checked {checked:?}, migrated {kind}")
}

#[test]
fn carrying_over_a_kept_value_nested_too_deep_does_not_overflow_the_stack() {
    let got = in_child("migrate", 100_000);
    println!("{got:?}");
    let found = got.expect("the child finished");
    assert!(
        found.starts_with("stale true, checked Err(") && found.ends_with("migrated list"),
        "{found}"
    );
    assert!(found.contains("nested more than"), "{found}");
    // As deep as the walk goes (255 lists around a struct): carried over.
    let got = in_child("migrate", 255);
    assert_eq!(
        got.as_deref(),
        Ok("stale true, checked Ok(true), migrated list"),
        "{got:?}"
    );
}
