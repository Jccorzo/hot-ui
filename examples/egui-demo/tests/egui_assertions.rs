//! egui's own debug assertions: with them on, a view that trips one panics interpreted exactly
//! where it does compiled, and takes the host along. The bridge does not check for that (its
//! promise is for egui with the assertions off, see `tests/contract.rs`).
//!
//! `Cargo.toml` switches them off for every other test, so this one has its own profile:
//! `cargo test --profile egui-asserts --test egui_assertions -- --ignored`.

#![cfg(feature = "vm")]

mod common;

use std::process::Command;

use egui_demo::EguiBackend;
use hot_ui::HotEngine;

const NAME: &str = "assertions_of_egui_panic_compiled_and_interpreted_alike";
const CASE: &str = "EGUI_ASSERTIONS_CASE";

/// Three frames of case `i`, compiled or interpreted.
fn run_case(i: usize, interpreted: bool) {
    let (name, src, compiled) = common::DEBUG_ONLY[i];
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine
        .upsert_module("m", &format!("pub fn view(ui: &mut egui::Ui) {{ {src} }}"))
        .unwrap_or_else(|d| panic!("{name}: {d:?}"));
    let ctx = egui::Context::default();
    for i in 0..3 {
        let out = ctx.run_ui(common::input(i, vec![]), |ui| {
            if !interpreted {
                compiled(ui);
            } else if let Err(d) = EguiBackend::current().run_view(&engine, "m", "view", ui, vec![])
            {
                println!("refused: {}", d.one_line());
            }
        });
        common::frame_text_cheap(out);
    }
    println!("survived");
}

/// Each case in a process of its own: a second assertion while the first one's panic unwinds
/// aborts.
#[test]
#[ignore = "needs egui's assertions: cargo test --profile egui-asserts --test egui_assertions -- --ignored"]
fn assertions_of_egui_panic_compiled_and_interpreted_alike() {
    if let Ok(case) = std::env::var(CASE) {
        let (i, how) = case.split_once(' ').expect("an index and how to run it");
        return run_case(i.parse().expect("an index"), how == "interpreted");
    }
    let exe = std::env::current_exe().expect("this test");
    let mut failures = Vec::new();
    for (i, (name, ..)) in common::DEBUG_ONLY.iter().enumerate() {
        for how in ["compiled", "interpreted"] {
            let out = Command::new(&exe)
                .args(["--ignored", "--exact", NAME, "--nocapture"])
                .env(CASE, format!("{i} {how}"))
                .output()
                .expect("runs");
            let (stdout, stderr) = (
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr),
            );
            // The first panic is one of egui's crates.
            let at = stderr.lines().find(|l| l.contains("panicked at"));
            let in_egui = at.is_some_and(|l| {
                ["egui-", "epaint-", "emath-", "ecolor-"]
                    .iter()
                    .any(|c| l.contains(c))
            });
            if out.status.success() || !in_egui || stdout.contains("refused:") {
                failures.push(format!("{name}, {how}: {at:?} {stdout}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// With its assertions on, egui prints an id with the source it was made from: an interpreted
/// one prints as compiled.
#[test]
#[ignore = "needs egui's assertions: cargo test --profile egui-asserts --test egui_assertions -- --ignored"]
fn ids_print_their_source_as_compiled() {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    let src = "pub fn view(ui: &mut egui::Ui) -> String { \
               let id = egui::Id::unique((\"printed\", -1, true)).with(egui::IdSalt::new(\"salt\")); \
               format!(\"{id:?}\") }";
    engine.upsert_module("m", src).expect("compiles");
    let mut got = None;
    let out = egui::Context::default().run_ui(common::input(0, vec![]), |ui| {
        got = Some(EguiBackend::current().run_view(&engine, "m", "view", ui, vec![]));
    });
    common::frame_text_cheap(out);
    let got = got.expect("ran").expect("runs");
    // (egui keeps the first source it sees for an id, so this one is written out.)
    assert_eq!(
        got.as_str(),
        Some("Id::unique((\"printed\", -1, true)).with(IdSalt::new(\"salt\"))")
    );
}
