#!/usr/bin/env bash
set -euo pipefail

# Reproducible benchmark: traditional `cargo build` incremental rebuild vs `hot-ui` live reload
# on a real 1-line UI spacing edit in `src/ui/inspector.rs`.
#
# Writes:
#   benchmarks/results.json
#   benchmarks/RESULTS.md
#
# `--hot-only` skips the cargo rebuild timings (which need a release build of the app) and
# reuses the ones recorded in benchmarks/results.json, or in tree_walker_results.json.
# The history columns of RESULTS.md come from benchmarks/tree_walker_results.json, the run
# recorded with the tree-walking interpreter that came before the bytecode VM, and
# benchmarks/first_vm_results.json, the first run of the VM.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
cd "${ROOT_DIR}"

INSPECTOR_FILE="${ROOT_DIR}/src/ui/inspector.rs"
BACKUP_FILE="$(mktemp -t meridian-inspector-backup.XXXXXX)"
BENCH_DIR="${ROOT_DIR}/benchmarks"
mkdir -p "${BENCH_DIR}"
HOT_ONLY=0
if [[ "${1:-}" == "--hot-only" ]]; then
  HOT_ONLY=1
fi

cp "${INSPECTOR_FILE}" "${BACKUP_FILE}"
cleanup() {
  if [[ -f "${BACKUP_FILE}" ]]; then
    cp "${BACKUP_FILE}" "${INSPECTOR_FILE}"
    rm -f "${BACKUP_FILE}"
  fi
}
trap cleanup EXIT

now_ms() {
  python3 -c 'import time; print(f"{time.time() * 1000.0:.3f}")'
}

DEV_TIMES=()
REL_TIMES=()
if [[ "${HOT_ONLY}" == 0 ]]; then
echo "==> [1/5] Warm baseline build (tuned dev profile, zero hot-ui)..."
cargo +stable build --bin meridian >/dev/null

echo "==> [2/5] Benchmarking 3 real 1-line UI edits with tuned incremental cargo build (split-debuginfo=unpacked)..."
DEV_EDITS=(".gap_3()" ".gap_4()" ".gap_2()")
for idx in 0 1 2; do
  iter=$((idx + 1))
  repl="${DEV_EDITS[$idx]}"
  python3 -c "
orig = open('${BACKUP_FILE}').read()
assert '.gap_2p5()' in orig, 'expected .gap_2p5() in inspector.rs'
open('${INSPECTOR_FILE}', 'w').write(orig.replace('.gap_2p5()', '${repl}', 1))
"
  t0="$(now_ms)"
  cargo +stable build --bin meridian >/dev/null
  t1="$(now_ms)"
  elapsed_s="$(python3 -c "print(f'{(${t1} - ${t0}) / 1000.0:.3f}')")"
  DEV_TIMES+=("${elapsed_s}")
  echo "    dev (unpacked) incremental #${iter} (${repl}): ${elapsed_s}s"
done

# Restore original before release benchmark
cp "${BACKUP_FILE}" "${INSPECTOR_FILE}"

echo "==> [3/5] Benchmarking 3 real 1-line UI edits with incremental cargo build (--release)..."
cargo +stable build --release --bin meridian >/dev/null
for idx in 0 1 2; do
  iter=$((idx + 1))
  repl="${DEV_EDITS[$idx]}"
  python3 -c "
orig = open('${BACKUP_FILE}').read()
open('${INSPECTOR_FILE}', 'w').write(orig.replace('.gap_2p5()', '${repl}', 1))
"
  t0="$(now_ms)"
  cargo +stable build --release --bin meridian >/dev/null
  t1="$(now_ms)"
  elapsed_s="$(python3 -c "print(f'{(${t1} - ${t0}) / 1000.0:.3f}')")"
  REL_TIMES+=("${elapsed_s}")
  echo "    release incremental #${iter} (${repl}): ${elapsed_s}s"
done

# Restore clean inspector.rs before running hot-ui headless benchmark
cp "${BACKUP_FILE}" "${INSPECTOR_FILE}"
else
  echo "==> [1-3/5] Skipped cargo rebuild timings (--hot-only)"
fi

echo "==> [4/5] Benchmarking hot-ui live source reload, hot-theme.json, and 1440x900 frame latency..."
HOT_JSON="$(cargo +stable run --quiet --example bench_hot_ui --features capture,hot-ui)"

echo "==> [5/5] Writing benchmarks/results.json and benchmarks/RESULTS.md..."
python3 - "${BENCH_DIR}" "${DEV_TIMES[*]:-}" "${REL_TIMES[*]:-}" "${HOT_JSON}" <<'PY'
import json
import os
import platform
import statistics
import subprocess
import sys
from datetime import datetime, timezone

bench_dir = sys.argv[1]
hot = json.loads(sys.argv[4])
before = json.load(open(os.path.join(bench_dir, "tree_walker_results.json")))
tw = before["hot_ui"]
first = json.load(open(os.path.join(bench_dir, "first_vm_results.json")))
fv = first["hot_ui"]

json_path = os.path.join(bench_dir, "results.json")
if sys.argv[2].strip():
    dev_runs = [float(x) for x in sys.argv[2].split()]
    rel_runs = [float(x) for x in sys.argv[3].split()]
    cargo_source = "this run"
else:
    prev = json.load(open(json_path)) if os.path.exists(json_path) else before
    dev_runs = prev["cargo_dev_incremental_runs_s"]
    rel_runs = prev["cargo_release_incremental_runs_s"]
    # The run that measured them, carried over from run to run.
    cargo_source = prev.get("cargo_timings_from")
    if not cargo_source or cargo_source == "this run":
        cargo_source = "an earlier run (" + prev["timestamp_utc"][:10] + "), reused with --hot-only"

dev_median_s = statistics.median(dev_runs)
rel_median_s = statistics.median(rel_runs)
insp_ms = hot["inspector_reload_median_ms"]
theme_ms = hot["theme_json_reload_median_ms"]
speedup_dev = (dev_median_s * 1000.0) / insp_ms if insp_ms > 0 else 0.0
speedup_rel = (rel_median_s * 1000.0) / insp_ms if insp_ms > 0 else 0.0

rustc_ver = subprocess.check_output(["rustc", "+stable", "--version"], text=True).strip()
machine = f"{platform.system()} {platform.release()} ({platform.machine()})"

combined = {
    "timestamp_utc": datetime.now(timezone.utc).isoformat(),
    "machine": machine,
    "rustc": rustc_ver,
    "cargo_timings_from": cargo_source,
    "cargo_dev_incremental_runs_s": dev_runs,
    "cargo_dev_incremental_median_s": round(dev_median_s, 3),
    "cargo_release_incremental_runs_s": rel_runs,
    "cargo_release_incremental_median_s": round(rel_median_s, 3),
    "hot_ui": hot,
    "speedup_vs_cargo_dev": round(speedup_dev, 1),
    "speedup_vs_cargo_release": round(speedup_rel, 1),
}
with open(json_path, "w") as f:
    json.dump(combined, f, indent=2)
    f.write("\n")

tw_by_file = {fr["file"]: fr for fr in tw["file_reloads"]}
fv_by_file = {fr["file"]: fr for fr in fv["file_reloads"]}
rows = []
for fr in hot["file_reloads"]:
    old = tw_by_file.get(fr["file"])
    old_s = f"{old['median_ms']:.2f} ms" if old else "—"
    vm1 = fv_by_file.get(fr["file"])
    vm1_s = f"{vm1['median_ms']:.2f} ms" if vm1 else "—"
    rows.append(
        f"| `{fr['file']}` | {fr['lines']} | {old_s} | {vm1_s} | {fr['cold_ms']:.2f} ms | **{fr['median_ms']:.2f} ms** | {fr['min_ms']:.2f} ms | {fr['max_ms']:.2f} ms |"
    )
fv_date = first["timestamp_utc"][:10]
spread = hot["frame_overhead_cpu_spread_us"]

md = f"""# MERIDIAN Showcase — `hot-ui` vs Traditional Cargo Build Benchmarks

- **Machine:** {machine}
- **Toolchain:** `{rustc_ver}`
- **Workload:** 1-line declarative UI spacing change in `src/ui/inspector.rs` (`.gap_2p5()` -> `.gap_3()`)
- **History:** the tree-walking interpreter (run of {before['timestamp_utc'][:10]}, `tree_walker_results.json`) and the first run of the bytecode VM ({fv_date}, `first_vm_results.json`). **This run:** the bytecode VM today.
- **Cargo timings:** from {cargo_source}.

## Headline Iteration Loop Comparison

| Workflow | Median Latency | Speedup vs Cargo Dev | Preserves 3D Camera & Live Inputs? |
|---|---:|---:|:---:|
| Traditional `cargo build` (tuned dev incremental, 3 runs: {', '.join(f'{x:.2f}s' for x in dev_runs)}) | **{dev_median_s:.2f} s** | 1.0x | No (full process relaunch) |
| Traditional `cargo build --release` (incremental, 3 runs: {', '.join(f'{x:.2f}s' for x in rel_runs)}) | **{rel_median_s:.2f} s** | — | No (full process relaunch) |
| **`hot-ui` live Rust UI reload (`inspector.rs`, one-line edit)** | **{insp_ms:.2f} ms** | **{speedup_dev:,.0f}x faster** ({speedup_rel:,.0f}x vs release) | **Yes** |
| **`hot-theme.json` live theme token reload** | **{theme_ms:.2f} ms** | **{(dev_median_s * 1000.0 / theme_ms):,.0f}x faster** | **Yes** |

## Per-File `hot-ui` Source Reload Latency

"First" is the first reload of the file (every item parsed and lowered). The other columns are {hot['reload_iterations']} reloads alternating between the file and a copy with a comment appended to the signature line of its first `#[hot_ui]` function (a one-line edit: that item is parsed and lowered again). "Tree-walker" is that interpreter's median for reloading the unchanged file; "First VM" is the median of the first VM run.

| View Module | Lines | Tree-walker (median) | First VM (median) | First | Median | Min | Max |
|---|---:|---:|---:|---:|---:|---:|---:|
{chr(10).join(rows)}

## 1440×900 Frame Render Cost

This run renders {hot['frame_rounds']} rounds, each {hot['frame_block']} compiled frames (no view reloaded) followed by {hot['frame_block']} frames with all 14 views interpreted, and reports medians over the rounds. Each round's overhead is the difference of two measurements taken moments apart, so load from other programs shifts both alike. The history columns rendered 60 frames of each kind one after the other.

| Mode | Tree-walker | First VM ({fv_date}) | This run (wall clock) | This run (thread CPU time) |
|---|---:|---:|---:|---:|
| Compiled Rust (`default` / `gen #0`) | {tw['frame_compiled_us']:.1f} µs | {fv['frame_compiled_us']:.1f} µs | {hot['frame_compiled_us']:.1f} µs | {hot['frame_compiled_cpu_us']:.1f} µs |
| All 14 views interpreted | {tw['frame_hot_interpreted_us']:.1f} µs | {fv['frame_hot_interpreted_us']:.1f} µs | {hot['frame_hot_interpreted_us']:.1f} µs | {hot['frame_hot_interpreted_cpu_us']:.1f} µs |
| Interpretation overhead | +{tw['frame_overhead_us']:.1f} µs ({tw['frame_overhead_pct']:+.1f}%) | +{fv['frame_overhead_us']:.1f} µs ({fv['frame_overhead_pct']:+.1f}%) | +{hot['frame_overhead_us']:.1f} µs ({hot['frame_overhead_pct']:+.1f}%) | +{hot['frame_overhead_cpu_us']:.1f} µs (rounds {spread[0]:.0f} to {spread[1]:.0f}) |

Per interpreted frame: {hot['builder_calls_per_frame']:.0f} element builder calls applied one by one, plus {hot['fused_calls_per_frame']:.0f} more folded into {hot['style_batches_per_frame']:.0f} style batches (runs of style calls with literal arguments, applied in one backend call each). CPU time per frame with fusion off minus with it on: {hot['style_fusion_saving_cpu_us']:+.1f} µs (median over the rounds).

`size_of::<RtVal<GpuiBackend>>()` is {hot['rtval_size_bytes']} bytes (`BuiltNode` is {hot['built_node_size_bytes']}).
"""

md_path = os.path.join(bench_dir, "RESULTS.md")
with open(md_path, "w") as f:
    f.write(md)

print(f"\n==> Wrote {json_path} and {md_path}")
print(f"    hot-ui inspector.rs:  {insp_ms:.2f} ms (one-line edit)")
print(f"    hot-theme.json:       {theme_ms:.2f} ms")
print(f"    1440x900 frame:       {hot['frame_compiled_us']:.1f} us compiled vs {hot['frame_hot_interpreted_us']:.1f} us hot-ui (overhead {hot['frame_overhead_cpu_us']:.1f} us of CPU time)")
PY
