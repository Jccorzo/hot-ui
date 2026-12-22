//! The committed corpus (`corpus.txt`), the allow-list of known failures (`known.txt`), and
//! running a case on the engine.
//!
//! `corpus.txt`:
//!
//! ```text
//! # comment lines
//! === prelude
//! <the prelude>
//! === prelude bag
//! <the items added to it for cases that start with `// with Bag`>
//! === <id> <descriptor>
//! <helper items and `pub fn case_<id>() -> String`>
//! --> <rustc's output, `\` and newlines escaped>   (or `--> !panic`)
//! ```

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

use hot_ui::{EvalLimits, HotEngine, HotVal};

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use super::common::Data;
use super::gen::BAG_MARK;

pub const PANIC: &str = "!panic";

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub desc: String,
    pub source: String,
    /// rustc's output, or [`PANIC`].
    pub expect: String,
}

pub struct Corpus {
    pub prelude: String,
    /// Added to `prelude` for the cases marked with [`BAG_MARK`].
    pub bag_prelude: String,
    pub entries: Vec<Entry>,
}

pub fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n")
}

pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some(o) => out.push(o),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn write(c: &Corpus, header: &str) -> String {
    let mut out = String::new();
    for line in header.lines() {
        out.push_str("# ");
        out.push_str(line);
        out.push('\n');
    }
    out.push_str("=== prelude\n");
    out.push_str(c.prelude.trim_end());
    out.push_str("\n=== prelude bag\n");
    out.push_str(c.bag_prelude.trim_end());
    out.push('\n');
    for e in &c.entries {
        out.push_str(&format!("=== {} {}\n", e.id, e.desc));
        out.push_str(e.source.trim_end());
        out.push('\n');
        let shown = if e.expect == PANIC {
            PANIC.to_string()
        } else {
            escape(&e.expect)
        };
        out.push_str(&format!("--> {shown}\n"));
    }
    out
}

pub fn parse(text: &str) -> Corpus {
    let mut prelude = String::new();
    let mut entries = Vec::new();
    let mut cur: Option<Entry> = None;
    let mut bag_prelude = String::new();
    let mut in_prelude = false;
    let mut in_bag = false;
    for line in text.lines() {
        if line.starts_with("# ") || line == "#" {
            continue;
        }
        if line == "=== prelude" {
            in_prelude = true;
            continue;
        }
        if line == "=== prelude bag" {
            in_prelude = false;
            in_bag = true;
            continue;
        }
        if let Some(head) = line.strip_prefix("=== ") {
            in_prelude = false;
            in_bag = false;
            let (id, desc) = head.split_once(' ').unwrap_or((head, ""));
            cur = Some(Entry {
                id: id.into(),
                desc: desc.into(),
                source: String::new(),
                expect: String::new(),
            });
            continue;
        }
        if let Some(want) = line.strip_prefix("--> ") {
            let mut e = cur.take().expect("`-->` after a case header");
            e.expect = if want == PANIC {
                PANIC.into()
            } else {
                unescape(want)
            };
            entries.push(e);
            continue;
        }
        if in_prelude {
            prelude.push_str(line);
            prelude.push('\n');
        } else if in_bag {
            bag_prelude.push_str(line);
            bag_prelude.push('\n');
        } else if let Some(e) = cur.as_mut() {
            e.source.push_str(line);
            e.source.push('\n');
        }
    }
    Corpus {
        prelude,
        bag_prelude,
        entries,
    }
}

/// The allow-list: `<id> <reason>` per line, `#` comments.
pub fn parse_known(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (id, why) = l.split_once(' ').unwrap_or((l, ""));
            (id.to_string(), why.trim().to_string())
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// The engine gave rustc's output (or failed where rustc panicked).
    Same,
    /// The engine failed where rustc gave a value.
    Diagnostic(String),
    /// The engine gave another value, or a value where rustc panicked.
    Wrong(String),
    /// The host panicked.
    HostPanic(String),
}

impl Verdict {
    pub fn is_failure(&self) -> bool {
        matches!(self, Verdict::Wrong(_) | Verdict::HostPanic(_))
    }
    pub fn label(&self) -> &'static str {
        match self {
            Verdict::Same => "same",
            Verdict::Diagnostic(_) => "diagnostic",
            Verdict::Wrong(_) => "WRONG",
            Verdict::HostPanic(_) => "HOST PANIC",
        }
    }
}

fn panic_text(p: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-text panic>".into()
    }
}

/// Runs every entry on the engine, `chunk` cases per module (a module that does not upsert is
/// retried one case per module). Verdicts in entry order.
pub fn run_all(c: &Corpus, chunk: usize) -> Vec<Verdict> {
    // The cases over the second prelude run in modules (and engines) of their own.
    let both = format!("{}{}", c.prelude, c.bag_prelude);
    let mut out: Vec<Option<Verdict>> = vec![None; c.entries.len()];
    for bag in [false, true] {
        let at: Vec<usize> = (0..c.entries.len())
            .filter(|&k| c.entries[k].source.starts_with(BAG_MARK) == bag)
            .collect();
        let part: Vec<Entry> = at.iter().map(|&k| c.entries[k].clone()).collect();
        let prelude = if bag { &both } else { &c.prelude };
        for (k, v) in at.into_iter().zip(run_part(prelude, &part, chunk)) {
            out[k] = Some(v);
        }
    }
    out.into_iter()
        .map(|v| v.expect("every case ran"))
        .collect()
}

/// One result per entry, the groups spread over the machine's cores (each has its own engine).
fn run_part(prelude: &str, entries: &[Entry], chunk: usize) -> Vec<Verdict> {
    let groups: Vec<&[Entry]> = entries.chunks(chunk).collect();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    let next = AtomicUsize::new(0);
    let done = Mutex::new(vec![Vec::new(); groups.len()]);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let n = next.fetch_add(1, Ordering::Relaxed);
                let Some(group) = groups.get(n) else {
                    return;
                };
                let verdicts = run_group(prelude, group, &format!("d{n}"));
                done.lock().expect("no thread panics")[n] = verdicts;
            });
        }
    });
    done.into_inner().expect("no thread panics").concat()
}

fn run_group(prelude: &str, group: &[Entry], module: &str) -> Vec<Verdict> {
    let mut src = String::from(prelude);
    for e in group {
        src.push_str(&e.source);
        src.push('\n');
    }
    let mut engine = HotEngine::new(EvalLimits::DEFAULT);
    let up = catch_unwind(AssertUnwindSafe(|| engine.upsert_module(module, &src)));
    match up {
        Ok(Ok(_)) => group.iter().map(|e| run_one(&engine, module, e)).collect(),
        _ => group.iter().map(|e| run_alone(prelude, e)).collect(),
    }
}

fn run_alone(prelude: &str, e: &Entry) -> Verdict {
    let mut engine = HotEngine::new(EvalLimits::DEFAULT);
    let src = format!("{prelude}{}", e.source);
    match catch_unwind(AssertUnwindSafe(|| engine.upsert_module("one", &src))) {
        Err(p) => Verdict::HostPanic(format!("upsert: {}", panic_text(p))),
        Ok(Err(errs)) => {
            let msg = format!("{errs:?}");
            if e.expect == PANIC {
                Verdict::Same
            } else {
                Verdict::Diagnostic(format!("upsert: {msg}"))
            }
        }
        Ok(Ok(_)) => run_one(&engine, "one", e),
    }
}

fn run_one(engine: &HotEngine, module: &str, e: &Entry) -> Verdict {
    let f = format!("case_{}", e.id);
    let got = catch_unwind(AssertUnwindSafe(|| {
        engine.call(&Data::new(), module, &f, Vec::new(), None, None, &mut ())
    }));
    match got {
        Err(p) => Verdict::HostPanic(panic_text(p)),
        Ok(Err(d)) => {
            if e.expect == PANIC {
                Verdict::Same
            } else {
                Verdict::Diagnostic(d.message.clone())
            }
        }
        Ok(Ok(v)) => {
            let v = v.into_hot().unwrap_or(HotVal::Unit);
            match v.as_str() {
                Some(s) if s == e.expect => Verdict::Same,
                Some(s) => Verdict::Wrong(s.to_string()),
                None => Verdict::Wrong(format!("{v:?}")),
            }
        }
    }
}
