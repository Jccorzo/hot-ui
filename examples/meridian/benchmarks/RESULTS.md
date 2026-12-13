# MERIDIAN Showcase — `hot-ui` vs Traditional Cargo Build Benchmarks

- **Machine:** Darwin 27.2.0 (arm64)
- **Toolchain:** `rustc 1.100.0 (0ef1bc386 2026-11-09)`
- **Workload:** 1-line declarative UI spacing change in `src/ui/inspector.rs` (`.gap_2p5()` -> `.gap_3()`)
- **History:** the tree-walking interpreter (run of 2026-12-11, `tree_walker_results.json`) and the first run of the bytecode VM (2026-12-13, `first_vm_results.json`). **This run:** the bytecode VM today.
- **Cargo timings:** from an earlier run (2026-12-11), reused with --hot-only.

## Headline Iteration Loop Comparison

| Workflow | Median Latency | Speedup vs Cargo Dev | Preserves 3D Camera & Live Inputs? |
|---|---:|---:|:---:|
| Traditional `cargo build` (tuned dev incremental, 3 runs: 8.02s, 6.64s, 11.93s) | **8.02 s** | 1.0x | No (full process relaunch) |
| Traditional `cargo build --release` (incremental, 3 runs: 13.04s, 11.77s, 12.02s) | **12.02 s** | — | No (full process relaunch) |
| **`hot-ui` live Rust UI reload (`inspector.rs`, one-line edit)** | **5.00 ms** | **1,603x faster** (2,402x vs release) | **Yes** |
| **`hot-theme.json` live theme token reload** | **2.63 ms** | **3,055x faster** | **Yes** |

## Per-File `hot-ui` Source Reload Latency

"First" is the first reload of the file (every item parsed and lowered). The other columns are 15 reloads alternating between the file and a copy with a comment appended to the signature line of its first `#[hot_ui]` function (a one-line edit: that item is parsed and lowered again). "Tree-walker" is that interpreter's median for reloading the unchanged file; "First VM" is the median of the first VM run.

| View Module | Lines | Tree-walker (median) | First VM (median) | First | Median | Min | Max |
|---|---:|---:|---:|---:|---:|---:|---:|
| `src/ui/inspector.rs` | 1020 | 4.66 ms | 4.44 ms | 5.77 ms | **5.00 ms** | 4.23 ms | 5.64 ms |
| `src/ui/sidebar.rs` | 421 | 1.13 ms | 1.25 ms | 1.26 ms | **1.23 ms** | 1.20 ms | 1.29 ms |
| `src/ui/comms.rs` | 211 | 0.51 ms | 0.57 ms | 0.57 ms | **0.56 ms** | 0.55 ms | 0.60 ms |
| `src/ui/top_bar.rs` | 642 | 1.93 ms | 2.19 ms | 1.99 ms | **2.04 ms** | 1.98 ms | 2.09 ms |
| `src/ui/timeline.rs` | 229 | 0.56 ms | 0.65 ms | 0.65 ms | **0.60 ms** | 0.60 ms | 0.63 ms |
| `src/ui/telemetry_matrix.rs` | 899 | 2.43 ms | 2.90 ms | 2.70 ms | **2.88 ms** | 2.60 ms | 3.57 ms |
| `src/ui/mission_editor.rs` | 542 | 1.70 ms | 1.85 ms | 1.93 ms | **1.89 ms** | 1.87 ms | 1.96 ms |
| `src/ui/rf_lab.rs` | 517 | 1.44 ms | 1.64 ms | 1.66 ms | **1.66 ms** | 1.64 ms | 1.70 ms |
| `src/ui/settings_view.rs` | 590 | 1.77 ms | 2.00 ms | 1.99 ms | **2.01 ms** | 1.95 ms | 2.08 ms |
| `src/ui/maneuver_modal.rs` | 445 | 1.29 ms | 1.41 ms | 1.40 ms | **1.41 ms** | 1.36 ms | 1.48 ms |
| `src/ui/alerts_drawer.rs` | 470 | 1.26 ms | 1.36 ms | 1.38 ms | **1.33 ms** | 1.31 ms | 1.40 ms |
| `src/ui/mission_ops.rs` | 706 | 1.65 ms | 1.83 ms | 1.74 ms | **1.77 ms** | 1.71 ms | 1.82 ms |
| `src/ui/bus_simulator.rs` | 716 | 1.40 ms | 1.50 ms | 1.51 ms | **1.50 ms** | 1.44 ms | 1.56 ms |
| `src/ui/launch_control.rs` | 399 | 1.09 ms | 1.16 ms | 1.16 ms | **1.13 ms** | 1.10 ms | 1.18 ms |

## 1440×900 Frame Render Cost

This run renders 15 rounds, each 8 compiled frames (no view reloaded) followed by 8 frames with all 14 views interpreted, and reports medians over the rounds. Each round's overhead is the difference of two measurements taken moments apart, so load from other programs shifts both alike. The history columns rendered 60 frames of each kind one after the other.

| Mode | Tree-walker | First VM (2026-12-13) | This run (wall clock) | This run (thread CPU time) |
|---|---:|---:|---:|---:|
| Compiled Rust (`default` / `gen #0`) | 2658.3 µs | 2587.0 µs | 2493.6 µs | 2491.7 µs |
| All 14 views interpreted | 4676.9 µs | 3478.4 µs | 2853.3 µs | 2851.7 µs |
| Interpretation overhead | +2018.6 µs (+75.9%) | +891.4 µs (+34.5%) | +368.6 µs (+14.8%) | +370.0 µs (rounds 256 to 385) |

Per interpreted frame: 1928 element builder calls applied one by one, plus 335 more folded into 128 style batches (runs of style calls with literal arguments, applied in one backend call each). CPU time per frame with fusion off minus with it on: -4.1 µs (median over the rounds).

`size_of::<RtVal<GpuiBackend>>()` is 1392 bytes (`BuiltNode` is 1392).
