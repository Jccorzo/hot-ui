# MERIDIAN showcase

A full GPUI desktop app built on [`gpui-kit`](https://crates.io/crates/gpui-kit): an orbital and terrain telemetry studio with a 3D scene, RF canvas, terminal, timeline and 14 declarative views written as `#[hot_ui]` functions in [`src/ui/`](src/ui). It is the reference integration for `hot-ui` and the workload behind the benchmarks.

It has its own workspace and lockfile, so building it does not touch the `hot-ui` crates' builds. It needs a recent stable Rust (it was built with 1.100) and has been run on macOS.

## Run it

```sh
cd examples/meridian

# Compiled: #[hot_ui] views are plain Rust functions, no interpreter linked.
cargo +stable run

# Live: edit any file in src/ui/ or hot-theme.json, save, and the window repaints.
cargo +stable run --features hot-ui
```

With `--features hot-ui`, a pill in the bottom-right corner shows `hot-ui | gen #N | X.Xms` after each reload, or the `file:line:col` of an error while the last good frame stays on screen. Set `MERIDIAN_HOT_THEME_PATH` to watch a theme file other than `hot-theme.json`.

Things to try:

- Change a spacing call such as `.gap_2p5()` in `src/ui/inspector.rs`.
- Type into an input, then move it to another container in the same view: the text and focus stay.
- Change `accent` in `hot-theme.json`.
- Save a half-typed call like `div().gap_2(` and watch the error pill; fix it and it clears.

## Tests

`tests/meridian_hot_ui.rs` renders the app headlessly in compiled and interpreted modes:

```sh
cargo +stable test --features capture
cargo +stable test --features capture,hot-ui
```

## Benchmarks

```sh
scripts/run_benchmarks.sh
```

It times three incremental `cargo build` runs (dev and release) on a one-line edit to `src/ui/inspector.rs`, then runs `examples/bench_hot_ui.rs`, which measures source reloads of every view, `hot-theme.json` reloads, and the 1440×900 frame cost compiled against interpreted. It restores `inspector.rs` when it exits and writes [`benchmarks/results.json`](benchmarks/results.json) and [`benchmarks/RESULTS.md`](benchmarks/RESULTS.md). The script needs `python3`.

## Capture frames

`examples/capture_demo.rs` renders a scripted session offscreen and writes PNG frames and a storyboard to `captures/` (git-ignored), or to the directory given as its first argument:

```sh
cargo +stable run --example capture_demo --features capture,hot-ui
```
