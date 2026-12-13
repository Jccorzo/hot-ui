//! What guest code can reach of the process it runs in. A sandboxed engine has no output of its
//! own: `println!`, `eprintln!`, `print!`, `eprint!` and `dbg!` are refused at their place unless
//! the embedder gave the engine an output (`HotEngine::set_output`), and paths that reach the
//! process (`std::process`, `std::env`, `std::thread`, the clock, ..) are refused. Macros that
//! stop a run (`panic!`, `unreachable!`, `todo!`, `unimplemented!`) are diagnostics at their
//! place, and so are the `assert!` family, which the engine does not run: never a host panic. An engine that is
//! not sandboxed prints as before.

#![cfg(feature = "vm")]

mod common;
use common::*;

use std::cell::RefCell;
use std::rc::Rc;

use hot_ui::{CompileConfig, EvalLimits, HotEngine, OutputStream};

const PRINTS: &str = "pub fn f() -> i64 {\n    println!(\"out {}\", 1);\n    eprintln!(\"err\");\n    print!(\"a\");\n    eprint!(\"b\");\n    dbg!(2)\n}";

#[test]
fn a_sandboxed_engine_refuses_output_macros_at_their_place() {
    let mut e = HotEngine::with_config(EvalLimits::DEFAULT, CompileConfig::sandboxed());
    let errs = e.upsert_module("m", PRINTS).expect_err("refused");
    let got: Vec<(u32, u32, bool)> = errs
        .iter()
        .map(|d| (d.line, d.column, d.message.contains("output")))
        .collect();
    assert_eq!(
        got,
        vec![
            (2, 5, true),
            (3, 5, true),
            (4, 5, true),
            (5, 5, true),
            (6, 5, true)
        ],
        "{errs:?}"
    );
}

#[test]
fn an_output_sink_receives_guest_output_in_a_sandboxed_engine() {
    let mut e = HotEngine::with_config(EvalLimits::DEFAULT, CompileConfig::sandboxed());
    let seen: Rc<RefCell<Vec<(OutputStream, String)>>> = Rc::default();
    let s = seen.clone();
    e.set_output(move |stream, text| s.borrow_mut().push((stream, text.to_string())));
    e.upsert_module("m", PRINTS).expect("upserts with a sink");
    assert_eq!(show_data(&e, "m", "f"), "2");
    assert_eq!(
        *seen.borrow(),
        vec![
            (OutputStream::Stdout, "out 1\n".to_string()),
            (OutputStream::Stderr, "err\n".to_string()),
            (OutputStream::Stdout, "a".to_string()),
            (OutputStream::Stderr, "b".to_string()),
            (OutputStream::Stderr, "[m.rs:6:5] = 2\n".to_string()),
        ]
    );
}

#[test]
fn an_engine_that_is_not_sandboxed_still_prints() {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module("m", PRINTS).expect("upserts");
    assert_eq!(show_data(&e, "m", "f"), "2");
}

#[test]
fn paths_into_the_process_are_refused_by_the_sandbox() {
    for (src, what) in [
        ("pub fn f() { std::process::exit(1) }", "`std::process`"),
        (
            "pub fn f() -> String { std::env::var(\"HOME\").unwrap() }",
            "`std::env`",
        ),
        ("use std::env;\npub fn f() {}", "`std::env`"),
        (
            "pub fn f() { std::thread::sleep(std::time::Duration::from_millis(1)) }",
            "`std::thread`",
        ),
        (
            "pub fn f() { let t = std::time::Instant::now(); }",
            "`std::time::Instant`",
        ),
        (
            "use std::time::{Duration, SystemTime};\npub fn f() {}",
            "`std::time::SystemTime`",
        ),
        ("use std::time::*;\npub fn f() {}", "`std::time`"),
        ("pub fn f() { let _ = std::io::stdout(); }", "`std::io`"),
        ("pub fn f() { let _ = std::fs::read(\"x\"); }", "`std::fs`"),
        (
            "pub fn f() { let _ = ::std::net::TcpStream::connect(\"x\"); }",
            "`std::net`",
        ),
        ("pub fn f() -> &'static str { env!(\"HOME\") }", "`env!`"),
    ] {
        let mut e = HotEngine::with_config(EvalLimits::DEFAULT, CompileConfig::sandboxed());
        let errs = e.upsert_module("m", src).expect_err(src);
        assert!(
            errs.iter().any(|d| d.message.starts_with(what)),
            "{src}: {errs:?}"
        );
    }
    // A duration is a plain value.
    let mut e = HotEngine::with_config(EvalLimits::DEFAULT, CompileConfig::sandboxed());
    e.upsert_module("m", "use std::time::Duration;\npub fn f() -> i64 { 1 }")
        .expect("a duration is allowed");
}

#[test]
fn macros_that_stop_a_run_are_diagnostics() {
    let src = r#"
pub fn panics() -> i64 { panic!("boom {}", 1) }
pub fn unreachable_() -> i64 { unreachable!("no") }
pub fn todo_() -> i64 { todo!() }
pub fn unimplemented_() -> i64 { unimplemented!() }
pub fn assert_() -> i64 { assert!(1 > 2, "bad {}", 3); 0 }
pub fn assert_eq_() -> i64 { assert_eq!(1, 2); 0 }
pub fn assert_ne_() -> i64 { assert_ne!(1, 1); 0 }
pub fn debug_assert_() -> i64 { debug_assert!(false); 0 }
pub fn not_reached() -> i64 { if 1 > 2 { panic!("no"); } 5 }
"#;
    let mut e = HotEngine::with_config(EvalLimits::DEFAULT, CompileConfig::sandboxed());
    e.upsert_module("m", src).expect("upserts");
    for (f, needle) in [
        ("panics", "panic!(\"boom"),
        ("unreachable_", "unreachable!"),
        ("todo_", "todo!"),
        ("unimplemented_", "unimplemented!"),
        ("assert_", "assert!(1 > 2"),
        ("assert_eq_", "assert_eq!(1, 2)"),
        ("assert_ne_", "assert_ne!(1, 1)"),
        ("debug_assert_", "debug_assert!(false)"),
    ] {
        let d = fails_data(&e, "m", f);
        assert_eq!((d.line, d.col), place_of(src, needle), "{f}: {d}");
    }
    assert_eq!(show_data(&e, "m", "not_reached"), "5");
}
