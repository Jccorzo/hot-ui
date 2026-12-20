//! The text a run hands to the host as elements is bounded per run, not only per piece.
//!
//! A bridge made by `bind_gpui!` turns a child that is data into text with
//! `hot_ui::value::spec::display_within_limit`, which refuses one text longer than the string
//! limit. A run could still hand over that much text once per operation: 50,000 children of a
//! 16 KiB string in one render are 800 MB copied to the host, outside the run's heap count. All
//! the text one run hands over now counts against one budget (the run's `max_heap_bytes`), and
//! the conversion that would pass it is refused with the string-limit diagnostic at the guest's
//! call. The host function `show` here does what the bridge does with a child.

#![cfg(feature = "vm")]

mod common;
use common::*;

use std::cell::Cell;
use std::rc::Rc;

use hot_ui::{EvalLimits, HotEngine, HotVal, RtVal};

/// The limits of a panel render in Lignun, which embeds hot-ui.
fn panel_limits() -> EvalLimits {
    EvalLimits::DEFAULT
        .with_max_render_ops(50_000)
        .with_max_callback_ops(5_000)
        .with_max_call_depth(32)
        .with_max_collection_len(2_048)
        .with_max_string_bytes(16 * 1024)
        .with_max_heap_bytes(4 * 1024 * 1024)
}

const SRC: &str = "pub fn shown(n: i64) -> i64 { let s = \"x\".repeat(16000); let mut total = 0; for _ in 0..n { total += show(s.clone()); } total }
pub fn shown_list(n: i64) -> i64 { let s = \"x\".repeat(1000); let row = vec![s; 15]; let mut total = 0; for _ in 0..n { total += show(row.clone()); } total }
";

/// The data backend with `show(x)`: the text of `x` as a bridge makes it for a child element,
/// its length, and the bytes handed over in all, in `handed`.
fn backend(handed: Rc<Cell<u64>>) -> Data {
    Data::with_host(move |t| {
        t.register_fn("show", move |mut args, _| {
            let v = args
                .pop()
                .and_then(|a| a.into_hot().ok())
                .unwrap_or_default();
            let text = hot_ui::value::spec::display_within_limit(&v)?;
            handed.set(handed.get() + text.len() as u64);
            Ok(RtVal::Data(HotVal::Int(text.len() as i64)))
        });
    })
}

fn run(e: &HotEngine, f: &str, n: i64, handed: &Rc<Cell<u64>>) -> Result<i64, (u32, String)> {
    handed.set(0);
    e.call(
        &backend(handed.clone()),
        "m",
        f,
        vec![RtVal::Data(HotVal::Int(n))],
        None,
        None,
        &mut (),
    )
    .map(|v| match v.into_hot() {
        Ok(HotVal::Int(i)) => i,
        _ => -1,
    })
    .map_err(|d| (d.line, d.message))
}

#[test]
fn the_text_one_run_hands_to_the_host_is_bounded() {
    let mut e = HotEngine::new(panel_limits());
    e.upsert_module("m", SRC).expect("compiles");
    let handed = Rc::new(Cell::new(0));
    let budget = 4 * 1024 * 1024;
    for (f, line) in [("shown", 1), ("shown_list", 2)] {
        // 1,000 texts of 16,000 bytes: 16 MB, four times the run's heap.
        let got = run(&e, f, 1_000, &handed);
        println!("{f}: {got:?}, {} bytes handed over", handed.get());
        match &got {
            Err((l, msg)) => {
                assert_eq!(*l, line, "{f}: {msg}");
                assert!(
                    msg.starts_with("limit exceeded: string length"),
                    "{f}: {msg}"
                );
            }
            Ok(total) => panic!("{f}: handed over {total} bytes of text in one run"),
        }
        assert!(handed.get() <= budget, "{f}: {} bytes", handed.get());
        // Each run has its own budget: a run that stays within it is not refused.
        let within = run(&e, f, 100, &handed);
        assert!(
            matches!(within, Ok(t) if t >= 1_500_000 && t as u64 == handed.get()),
            "{f}: {within:?}"
        );
    }
}
