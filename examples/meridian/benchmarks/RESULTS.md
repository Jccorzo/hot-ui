# MERIDIAN Showcase — `hot-ui` vs Traditional Cargo Build Benchmarks

- **Machine:** Darwin 27.2.0 (arm64)
- **Toolchain:** `rustc 1.100.0 (0ef1bc386 2026-11-09)`
- **Workload:** 1-line declarative UI spacing change in `src/ui/inspector.rs` (`.gap_2p5()` -> `.gap_3()`)

## Headline Iteration Loop Comparison

| Workflow | Median Latency | Speedup vs Cargo Dev | Preserves 3D Camera & Live Inputs? |
|---|---:|---:|:---:|
| Traditional `cargo build` (tuned dev incremental, 3 runs: 8.02s, 6.64s, 11.93s) | **8.02 s** | 1.0x | No (full process relaunch) |
| Traditional `cargo build --release` (incremental, 3 runs: 13.04s, 11.77s, 12.02s) | **12.02 s** | — | No (full process relaunch) |
| **`hot-ui` live Rust UI reload (`inspector.rs`)** | **4.66 ms** | **1,721x faster** (2,580x vs release) | **Yes** |
| **`hot-theme.json` live theme token reload** | **2.82 ms** | **2,843x faster** | **Yes** |

## Per-File `hot-ui` Source Reload Latency (15 iterations each)

| View Module | Lines | Min | Median | Max |
|---|---:|---:|---:|---:|
| `src/ui/inspector.rs` | 1020 | 4.08 ms | **4.66 ms** | 5.82 ms |
| `src/ui/sidebar.rs` | 421 | 1.09 ms | **1.13 ms** | 1.43 ms |
| `src/ui/comms.rs` | 211 | 0.49 ms | **0.51 ms** | 0.70 ms |
| `src/ui/top_bar.rs` | 642 | 1.83 ms | **1.93 ms** | 2.30 ms |
| `src/ui/timeline.rs` | 229 | 0.54 ms | **0.56 ms** | 0.93 ms |
| `src/ui/telemetry_matrix.rs` | 899 | 2.33 ms | **2.43 ms** | 2.78 ms |
| `src/ui/mission_editor.rs` | 542 | 1.57 ms | **1.70 ms** | 1.91 ms |
| `src/ui/rf_lab.rs` | 517 | 1.38 ms | **1.44 ms** | 1.70 ms |
| `src/ui/settings_view.rs` | 588 | 1.61 ms | **1.77 ms** | 2.08 ms |
| `src/ui/maneuver_modal.rs` | 445 | 1.21 ms | **1.29 ms** | 1.56 ms |
| `src/ui/alerts_drawer.rs` | 470 | 1.17 ms | **1.26 ms** | 1.46 ms |
| `src/ui/mission_ops.rs` | 706 | 1.54 ms | **1.65 ms** | 2.04 ms |
| `src/ui/bus_simulator.rs` | 716 | 1.31 ms | **1.40 ms** | 1.72 ms |
| `src/ui/launch_control.rs` | 399 | 1.00 ms | **1.09 ms** | 1.33 ms |

## 1440×900 Frame Render Cost (60 frames)

| Mode | Avg Frame Build Time | Delta |
|---|---:|---:|
| Compiled Rust (`default` / `gen #0`) | 2658.3 µs | baseline |
| `hot-ui` Live Interpreted (all 14 declarative views active) | 4676.9 µs | +2018.6 µs (+75.9%) |
