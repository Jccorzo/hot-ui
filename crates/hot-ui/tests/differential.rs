//! Differential test: a generated corpus of small programs, each run compiled by rustc (once,
//! when the corpus is regenerated) and interpreted by the engine (every `cargo test`). The
//! engine must give rustc's result or a diagnostic, never another result silently.
//!
//! - `differential/gen.rs` generates the programs (see its header for the dimensions).
//! - `differential/corpus.txt` holds every case rustc accepts, with rustc's output (`!panic`
//!   when it panicked). `differential/rejected.txt` counts the cases rustc rejected, by error.
//! - `differential/known.txt` lists the known failures (`<id> <reason>`): the test fails on a
//!   wrong value or a host panic outside it, and on a listed case that now passes.
//!
//! Regenerate the corpus (rustc on PATH; about a minute):
//!
//! ```text
//! cargo test -p hot-ui --all-features --test differential -- --ignored regenerate_corpus
//! ```
//!
//! Environment: `DIFF_REPORT=<file>` writes every case's verdict there (for triage);
//! `DIFF_BLESS=1` rewrites `known.txt` to the current failures, keeping known reasons.

#![cfg(feature = "vm")]

mod common;

mod differential {
    pub mod corpus;
    pub mod gen;
    pub mod regen;
    pub(crate) use super::common;
}

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use differential::corpus::{self, Verdict};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/differential")
}

#[test]
fn corpus_matches_rustc() {
    let text = std::fs::read_to_string(dir().join("corpus.txt")).expect("corpus.txt");
    let c = corpus::parse(&text);
    assert!(!c.entries.is_empty(), "empty corpus");
    let known_text = std::fs::read_to_string(dir().join("known.txt")).unwrap_or_default();
    let known = corpus::parse_known(&known_text);

    // Silence the default hook while cases run: a host panic is caught and reported.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let t = Instant::now();
    let verdicts = corpus::run_all(&c.prelude, &c.entries, 64);
    let took = t.elapsed();
    std::panic::set_hook(hook);

    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut diags: BTreeMap<String, usize> = BTreeMap::new();
    let mut new_failures = Vec::new();
    let mut fixed = Vec::new();
    let mut report = String::new();
    for (e, v) in c.entries.iter().zip(&verdicts) {
        *counts.entry(v.label()).or_default() += 1;
        if let Verdict::Diagnostic(m) = v {
            *diags.entry(m.clone()).or_default() += 1;
        }
        let detail = match v {
            Verdict::Same => String::new(),
            Verdict::Diagnostic(m) | Verdict::HostPanic(m) => m.clone(),
            Verdict::Wrong(got) => format!("engine {got} | rustc {}", e.expect),
        };
        report.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            v.label(),
            e.id,
            e.desc,
            detail
        ));
        match (v.is_failure(), known.contains_key(&e.id)) {
            (true, false) => new_failures.push(format!(
                "{} {} [{}] {}\n{}",
                v.label(),
                e.id,
                e.desc,
                detail,
                e.source
            )),
            (false, true) => fixed.push(format!("{} ({}) now gives {}", e.id, e.desc, v.label())),
            _ => {}
        }
    }
    let ids: std::collections::BTreeSet<&str> = c.entries.iter().map(|e| e.id.as_str()).collect();
    let stale: Vec<&String> = known.keys().filter(|k| !ids.contains(k.as_str())).collect();

    eprintln!(
        "differential: {} cases in {:.1}s: {:?}",
        c.entries.len(),
        took.as_secs_f64(),
        counts
    );
    let mut top: Vec<(&String, &usize)> = diags.iter().collect();
    top.sort_by(|a, b| b.1.cmp(a.1));
    for (m, n) in top.iter().take(10) {
        eprintln!("  diagnostic x{n}: {m}");
    }
    if let Ok(path) = std::env::var("DIFF_REPORT") {
        std::fs::write(path, &report).expect("write report");
    }
    if std::env::var("DIFF_BLESS").is_ok() {
        let mut out = String::from(KNOWN_HEADER);
        for (e, v) in c.entries.iter().zip(&verdicts) {
            if v.is_failure() {
                let why = known
                    .get(&e.id)
                    .cloned()
                    .unwrap_or_else(|| format!("TODO {}", e.desc));
                out.push_str(&format!("{} {}\n", e.id, why));
            }
        }
        std::fs::write(dir().join("known.txt"), out).expect("write known.txt");
        return;
    }
    let mut msg = String::new();
    if !new_failures.is_empty() {
        msg.push_str(&format!(
            "{} case(s) give a result rustc does not, or panic the host, and are not in known.txt:\n\n{}\n",
            new_failures.len(),
            new_failures.iter().take(20).cloned().collect::<Vec<_>>().join("\n")
        ));
    }
    if !fixed.is_empty() {
        msg.push_str(&format!(
            "{} case(s) in known.txt now pass; remove them:\n{}\n",
            fixed.len(),
            fixed.join("\n")
        ));
    }
    if !stale.is_empty() {
        msg.push_str(&format!(
            "known.txt lists ids not in the corpus: {stale:?}\n"
        ));
    }
    assert!(msg.is_empty(), "{msg}");
}

const KNOWN_HEADER: &str = "# Known differential failures: `<case id> <reason>`, one per line. The test fails when a\n# case outside this list gives a wrong value or panics the host, and when a listed case passes.\n";

/// Rebuilds `corpus.txt` and `rejected.txt` with rustc. See the file header.
#[test]
#[ignore = "needs rustc on PATH; rewrites the committed corpus"]
fn regenerate_corpus() {
    let (c, summary) = differential::regen::regenerate();
    let header = "Differential corpus, generated by `cargo test -p hot-ui --all-features --test differential\n-- --ignored regenerate_corpus`. Do not edit by hand. Each case: `=== <id> <descriptor>`, its\nsource, and `--> ` rustc's output (`!panic` when it panicked).";
    std::fs::write(dir().join("corpus.txt"), corpus::write(&c, header)).expect("write corpus");
    std::fs::write(dir().join("rejected.txt"), summary).expect("write rejected");
    eprintln!("corpus: {} cases", c.entries.len());
}

/// Runs every `pub fn case_<name>() -> String` of the file `DIFF_PROBE` names (over the
/// prelude) with rustc and the engine and prints both: for minimizing a failure.
#[test]
#[ignore = "needs rustc on PATH and DIFF_PROBE=<file>"]
fn probe() {
    let path = std::env::var("DIFF_PROBE").expect("DIFF_PROBE=<file>");
    let src = std::fs::read_to_string(path).expect("read the probe file");
    let names: Vec<String> = src
        .split("pub fn case_")
        .skip(1)
        .filter_map(|s| s.split('(').next().map(str::to_string))
        .collect();
    // One case holding the whole file, run once per function name.
    let cases: Vec<differential::gen::Case> = names
        .iter()
        .enumerate()
        .map(|(k, n)| differential::gen::Case {
            id: n.clone(),
            desc: format!("probe {n}"),
            source: if k == 0 { src.clone() } else { String::new() },
        })
        .collect();
    let dir = differential::regen::scratch_dir();
    let o = differential::regen::compile_and_run(&cases, &dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(o.rejected.is_empty(), "rustc rejects: {:?}", o.rejected);
    let entries: Vec<corpus::Entry> = o.kept.clone();
    let verdicts = corpus::run_all(differential::gen::PRELUDE, &entries, 64);
    for (e, v) in entries.iter().zip(&verdicts) {
        eprintln!(
            "case_{}: rustc {} => {}: {:?}",
            e.id,
            e.expect,
            v.label(),
            v
        );
    }
}
