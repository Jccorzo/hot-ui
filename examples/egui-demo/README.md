# egui demo

egui views written as `#[hot_ui]` functions, compiled as Rust and run on the `hot-ui` engine from the same source files through the bridge `hot_ui::bind_egui!(egui)` generates. It is the reference integration for egui and the workload behind the egui timings in the [README](../../README.md#showcase-and-benchmarks).

It has its own workspace and lockfile, so building it does not touch the `hot-ui` crates' builds. It pins egui and eframe 0.38.1, which need Rust 1.95 or later. Its [`Cargo.toml`](Cargo.toml) switches egui's own debug assertions off in dev builds (`[profile.dev.package]`), as the [README quickstart](../../README.md#quickstart-egui) tells an egui app to: the bridge's promise that no view takes the app down is made for that setting.

## Layout

- [`src/views/`](src/views): the views, one file per area (text, buttons, layout, containers, widgets, responses, a form over a state struct, a list, a task list edited in place, panels and windows, a bench). [`src/lib.rs`](src/lib.rs) compiles each file as a module of `views` and embeds its text in `sources::ALL`, so the engine runs the same functions; `engine()` loads them all into a `HotEngine`.
- [`src/main.rs`](src/main.rs): an `eframe` app that shows the views in tabs (Tasks, Form, List, Counter, Showcase, Panels), behind the `app` feature.
- [`tests/`](tests): headless egui frames, no display needed.

## Features

| Feature | What it builds |
|---|---|
| default (`vm`) | the views compiled, and the engine with the egui backend (`EguiBackend`); no watcher |
| `hot-ui` | `vm` plus `hot-ui/dev`: the `#[hot_ui]` registry and the watcher |
| `app` | the `eframe` binary |
| `--no-default-features` | the views compiled, with `hot_state` / `set_hot_state` over egui's own memory |

## Run it

```sh
cd examples/egui-demo

# Compiled: #[hot_ui] views are plain Rust functions.
cargo run --features app

# Live: edit a file under src/views/ and save; the next frame runs the edited view.
cargo run --features app,hot-ui
```

The app compiles (`cargo check --features app,hot-ui` runs in CI); it has not been run as part of this repository's checks, which have no display.

## Tests

```sh
cargo test                          # parity, writing widgets, aliases, ids, diagnostics, bridge names, keyed state
cargo test --features hot-ui        # plus reloads through the #[hot_ui] registry
cargo test --no-default-features    # keyed state without the engine

# With egui's assertions on, in a build of its own:
cargo test --profile egui-asserts --test egui_assertions -- --ignored
```

- `tests/parity.rs`: each view run compiled and interpreted in the same headless frames; what egui painted, its platform output and the view's value must be equal.
- `tests/writing.rs`: widgets that write through `&mut`, driven by the same clicks, drags and typing both ways; the frames, the values and the final state must be equal, and the input must have changed the state. The task list is added to, checked, moved and removed from this way.
- `tests/aliases.rs`: writing through `let r = &mut ..`, `if let` and `match` over a `&mut` place, `get_mut` and `as_mut`, compiled and interpreted in the same frames.
- `tests/ids.rs`: which integer id salts give the compiled id when interpreted (`make_persistent_id`, `push_id`, `Grid::new`).
- `tests/reload.rs` (`hot-ui`): views compiled before any reload and interpreted after one, every return shape, `&mut` state written back, keyed state carried across a reload in both directions, the three outcomes of a failed frame (discarded and redrawn by the last good version; skipped until the next save; both drawn in one frame when egui has no pass left to discard), the discard of a failed view without a `ui` on its own context, egui's memory and kept values as they were before a failed run, and a watcher started twice.
- `tests/review.rs` (`hot-ui`): the `colors` view (array fields) and a helper called inside a container closure, interpreted through the registry.
- `tests/writes.rs`: a writing widget writes its place only when egui changed the value: never when disabled, invisible, clipped out of a scroll area or in a collapsed header's body, and never for a click that changes nothing.
- `tests/diagnostics.rs`: mistakes in interpreted views are diagnostics with near-miss hints, at the right line, and never panic; numbers that harm the app are refused, and numbers egui accepts are accepted.
- `tests/contract.rs`: what the bridge promises. Each refusal is needed (compiled egui, given the same, panics, stalls or loses the container; NaN and an infinite linear slider are refused for the message), infinite content is refused exactly where egui loses the container, and what only trips an egui assertion runs.
- `tests/accepts.rs`, `tests/maxima.rs`: unusual legitimate values (negative, huge, infinite) and every maximum set to infinity draw the same frames compiled and interpreted.
- `tests/layout_guard.rs`: layouts far out of any screen leave the host able to draw, and a `show_rows` list of a billion rows matches compiled.
- `tests/egui_assertions.rs` (ignored; needs its own profile, see above): with egui's assertions on, interpreted code panics in egui where compiled code does.
- `tests/sweep.rs`: every method and function of the bridge, from its name tables, fed NaN, the infinities, -1, 0, `f32::MAX`, `1e30`, a tiny value, the integer extremes and huge strings in each argument: a diagnostic or a normal frame, never a panic, a stall or a container that stays broken. It takes about 15 s in a debug build on four cores. It and `tests/maxima.rs` run without the `hot-ui` feature only, where they would repeat the same calls.
- `tests/review2.rs`, `tests/review3.rs`, `tests/review5.rs`: views from reviews of the bridge that once panicked, stalled, or were refused though compiled egui runs them.
- `tests/filters.rs`: the engine's context and outside filters reach every `ui.` method and every effect outside the UI.
- `tests/contexts.rs`: a cloned context, a context used from two threads in turn, a context run inside another's frame, and a panic in compiled code the view calls.
- `tests/known_names.rs`: every name the bridge reports is one it dispatches.
- `tests/state.rs`: `hot_state` and `set_hot_state` in every build, a store per context, freed with it.

## Timing

```sh
cargo test --release --test timing -- --ignored --nocapture --test-threads=1
```

It prints the median frame time, and the time spent in the view, over 400 headless 800×600 frames after a warm-up, compiled and interpreted, for three views: 104 display widgets in a grid, 96 widgets with one `ui.horizontal(|ui| ..)` closure per row, and 100 widgets writing through `&mut` (25 rows of a checkbox, a slider, a text edit and a drag value). The README gives the interpreted / compiled ratios from six runs on 2026-12-22, not the absolute times: on the machine they were measured on, the same view's medians moved by about half from run to run. It also prints what the check on floating containers and the copy of egui's memory cost.
