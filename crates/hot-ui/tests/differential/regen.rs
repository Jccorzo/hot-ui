//! Regeneration: compiles generated cases with rustc, drops those rustc rejects (iterating
//! until the program compiles), runs the rest, and writes `corpus.txt` and `rejected.txt`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use super::corpus::{self, Corpus, Entry, PANIC};
use super::gen::{self, Case};
use super::{families, fuzz};

/// What became of a batch of cases.
pub struct Outcome {
    pub kept: Vec<Entry>,
    /// Per rejected case id, its first error (normalized).
    pub rejected: BTreeMap<String, String>,
}

fn normalize(msg: &str) -> String {
    // Replace `..` spans (names, types) so errors group by kind.
    let mut out = String::new();
    let mut inside = false;
    for c in msg.chars() {
        if c == '`' {
            if !inside {
                out.push_str("`_`");
            }
            inside = !inside;
        } else if !inside {
            out.push(c);
        }
    }
    out.trim().to_string()
}

fn harness(cases: &[&Case]) -> (String, Vec<(usize, usize, usize)>) {
    // Returns the program and, per case index, its first and last line (1-based).
    let mut src = format!("{}{}", gen::PRELUDE, gen::BAG_PRELUDE);
    let mut spans = Vec::new();
    let mut lines = src.lines().count();
    for (k, c) in cases.iter().enumerate() {
        src.push('\n');
        lines += 1;
        let start = lines + 1;
        src.push_str(&c.source);
        lines += c.source.lines().count();
        spans.push((k, start, lines));
    }
    src.push_str("\nfn main() {\n    std::panic::set_hook(Box::new(|_| {}));\n    let cases: Vec<(&str, fn() -> String)> = vec![\n");
    for c in cases {
        src.push_str(&format!("        (\"{0}\", case_{0}),\n", c.id));
    }
    src.push_str(
        r#"    ];
    for (id, f) in cases {
        match std::panic::catch_unwind(f) {
            Ok(s) => println!("{id}\t{}", s.replace('\\', "\\\\").replace('\n', "\\n")),
            Err(_) => println!("{id}\t!panic"),
        }
    }
}
"#,
    );
    (src, spans)
}

/// Compiles `cases` (dropping what rustc rejects) and runs them, in `dir`.
pub fn compile_and_run(cases: &[Case], dir: &Path) -> Outcome {
    let mut live: Vec<&Case> = cases.iter().collect();
    let mut rejected = BTreeMap::new();
    let src_path = dir.join("cases.rs");
    let bin_path = dir.join("cases_bin");
    for round in 0.. {
        assert!(round < 40, "rustc did not converge");
        let (src, spans) = harness(&live);
        std::fs::write(&src_path, &src).expect("write cases.rs");
        let t = Instant::now();
        let out = Command::new("rustc")
            .args([
                "--edition",
                "2021",
                "-C",
                "opt-level=0",
                "-C",
                "debug-assertions=on",
            ])
            .args(["--cap-lints", "allow", "--error-format", "short", "-o"])
            .arg(&bin_path)
            .arg(&src_path)
            .output()
            .expect("run rustc (is it on PATH?)");
        let stderr = String::from_utf8_lossy(&out.stderr);
        eprintln!(
            "rustc round {round}: {} cases, {:.1}s, {}",
            live.len(),
            t.elapsed().as_secs_f64(),
            if out.status.success() { "ok" } else { "errors" }
        );
        if out.status.success() {
            break;
        }
        let mut bad: BTreeMap<usize, String> = BTreeMap::new();
        let mut unmapped = Vec::new();
        for line in stderr.lines() {
            let Some(rest) = line.strip_prefix(&format!("{}:", src_path.display())) else {
                if line.starts_with("error") && !line.starts_with("error: aborting") {
                    unmapped.push(line.to_string());
                }
                continue;
            };
            let mut parts = rest.splitn(3, ':');
            let ln: usize = parts.next().and_then(|l| l.parse().ok()).unwrap_or(0);
            let _col = parts.next();
            let msg = parts.next().unwrap_or("").trim();
            if !msg.starts_with("error") {
                continue;
            }
            match spans.iter().find(|(_, s, e)| ln >= *s && ln <= *e) {
                Some((k, _, _)) => {
                    bad.entry(*k).or_insert_with(|| normalize(msg));
                }
                None => unmapped.push(line.to_string()),
            }
        }
        if bad.is_empty() {
            panic!(
                "rustc failed outside the cases:\n{}",
                stderr.lines().take(40).collect::<Vec<_>>().join("\n")
            );
        }
        let drop: BTreeSet<usize> = bad.keys().copied().collect();
        for (k, why) in bad {
            rejected.insert(live[k].id.clone(), why);
        }
        live = live
            .into_iter()
            .enumerate()
            .filter(|(k, _)| !drop.contains(k))
            .map(|(_, c)| c)
            .collect();
    }
    // Run.
    let out_path = dir.join("cases_out.txt");
    let out_file = std::fs::File::create(&out_path).expect("create the output file");
    let mut child = Command::new(&bin_path)
        .stdout(out_file)
        .spawn()
        .expect("run the compiled cases");
    let start = Instant::now();
    loop {
        if child.try_wait().expect("wait").is_some() {
            break;
        }
        if start.elapsed() > Duration::from_secs(300) {
            let _ = child.kill();
            panic!("the compiled cases ran over 300s (an endless loop?)");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let stdout = std::fs::read_to_string(&out_path).expect("read the output");
    let mut got: BTreeMap<&str, &str> = BTreeMap::new();
    for line in stdout.lines() {
        if let Some((id, v)) = line.split_once('\t') {
            got.insert(id, v);
        }
    }
    let kept = live
        .iter()
        .map(|c| {
            let v = got
                .get(c.id.as_str())
                .unwrap_or_else(|| panic!("no output for case {}", c.id));
            Entry {
                id: c.id.clone(),
                desc: c.desc.clone(),
                source: c.source.clone(),
                expect: if *v == PANIC {
                    PANIC.into()
                } else {
                    corpus::unescape(v)
                },
            }
        })
        .collect();
    Outcome { kept, rejected }
}

pub fn scratch_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("hot-ui-differential");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

/// The whole regeneration; returns the corpus and the rejection summary text.
pub fn regenerate() -> (Corpus, String) {
    let dir = scratch_dir();
    let mut kept: Vec<Entry> = Vec::new();
    let mut rejected: BTreeMap<String, String> = BTreeMap::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut sources: BTreeMap<String, String> = BTreeMap::new();

    // By-value half.
    let val: Vec<Case> = gen::all_val().iter().map(gen::build_val).collect();
    let mut batches: Vec<Vec<Case>> = vec![
        val,
        families::all(1200),
        fuzz::all(3000, 5),
        fuzz::all(3000, 900_000_001),
    ];
    // `&mut` half, first selection.
    let first: Vec<gen::MutCombo> = gen::initial_mut();
    batches.push(first.iter().map(gen::build_mut).collect());
    for batch in batches {
        let batch: Vec<Case> = batch
            .into_iter()
            .filter(|c| seen.insert(c.id.clone()))
            .collect();
        for c in &batch {
            sources.insert(c.id.clone(), format!("{}\n{}", c.desc, c.source));
        }
        let o = compile_and_run(&batch, &dir);
        kept.extend(o.kept);
        rejected.extend(o.rejected);
    }
    // Pairs lost to rejection: top up, a few rounds.
    let want = gen::feasible_pairs();
    let mut tried: BTreeSet<gen::MutCombo> = first.into_iter().collect();
    for round in 0..4 {
        let survivors: Vec<gen::MutCombo> = kept
            .iter()
            .filter_map(|e| gen::parse_mut_desc(&e.desc))
            .collect();
        let covered = gen::covered_pairs(&survivors);
        let missing: BTreeSet<_> = want.difference(&covered).copied().collect();
        eprintln!(
            "pairwise: {} of {} pairs uncovered after round {round}",
            missing.len(),
            want.len()
        );
        if missing.is_empty() {
            break;
        }
        let more = gen::pairwise(&missing, &BTreeSet::new(), &tried, 100 + round, 60);
        tried.extend(more.iter().copied());
        let batch: Vec<Case> = more
            .iter()
            .map(gen::build_mut)
            .filter(|c| seen.insert(c.id.clone()))
            .collect();
        for c in &batch {
            sources.insert(c.id.clone(), format!("{}\n{}", c.desc, c.source));
        }
        if batch.is_empty() {
            break;
        }
        let o = compile_and_run(&batch, &dir);
        kept.extend(o.kept);
        rejected.extend(o.rejected);
    }
    let survivors: Vec<gen::MutCombo> = kept
        .iter()
        .filter_map(|e| gen::parse_mut_desc(&e.desc))
        .collect();
    let covered = gen::covered_pairs(&survivors);
    let uncovered: Vec<_> = want.difference(&covered).collect();

    let mut by_reason: BTreeMap<&str, usize> = BTreeMap::new();
    for why in rejected.values() {
        *by_reason.entry(why.as_str()).or_default() += 1;
    }
    let mut reasons: Vec<(&str, usize)> = by_reason.into_iter().collect();
    reasons.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let mut summary = format!(
        "# Cases rustc rejected at the last regeneration, by first error.\n# generated {}, kept {}, rejected {}\n# feasible dimension pairs {}, uncovered by kept cases {}\n",
        kept.len() + rejected.len(),
        kept.len(),
        rejected.len(),
        want.len(),
        uncovered.len()
    );
    for (a, va, b, vb) in &uncovered {
        summary.push_str(&format!(
            "# uncovered: {}={} {}={}\n",
            gen::MUT_DIMS[*a],
            gen::dim_value(*a, *va),
            gen::MUT_DIMS[*b],
            gen::dim_value(*b, *vb)
        ));
    }
    for (why, n) in reasons {
        summary.push_str(&format!("{n:6} {why}\n"));
    }
    if std::env::var("DIFF_KEEP_SCRATCH").is_ok() {
        let mut list = String::new();
        for (id, why) in &rejected {
            list.push_str(&format!("=== {id}\t{why}\n{}\n", sources[id]));
        }
        std::fs::write(dir.join("rejected-cases.txt"), list).expect("write the rejected list");
        eprintln!("scratch kept in {}", dir.display());
    } else {
        let _ = std::fs::remove_dir_all(&dir);
    }
    kept.sort_by(|a, b| a.desc.cmp(&b.desc));
    (
        Corpus {
            prelude: gen::PRELUDE.to_string(),
            bag_prelude: gen::BAG_PRELUDE.to_string(),
            entries: kept,
        },
        summary,
    )
}
