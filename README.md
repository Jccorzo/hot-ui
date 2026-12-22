# `hot-ui`

[![crates.io](https://img.shields.io/crates/v/hot-ui.svg)](https://crates.io/crates/hot-ui)
[![docs.rs](https://docs.rs/hot-ui/badge.svg)](https://docs.rs/hot-ui)
[![CI](https://github.com/Jccorzo/hot-ui/actions/workflows/ci.yml/badge.svg)](https://github.com/Jccorzo/hot-ui/actions/workflows/ci.yml)

**Hot-reloadable Rust UI functions for GPUI and egui apps, with no dependency on either toolkit.**

Edit a `#[hot_ui]` view function in your Rust editor, hit Save, and the running app shows the edited view without recompiling:

- in a **GPUI** app, the window repaints in `< 5 ms` without losing text-input focus or ephemeral local UI state;
- in an **egui** app, the next frame runs the edited view over the same `&mut` state your `eframe::App` owns, and values kept by key carry over.

In production builds (when `dev` is off), `#[hot_ui]` compiles away completely to the untouched native Rust function.

## Why bring your own toolkit?

`hot-ui` and `hot-ui-macros` depend on **zero** UI crates. Your application crate generates the backend once, bound to the exact toolkit crate it already uses:

- **GPUI** has multiple distributions and pinned versions (`gpui`, `gpui-pre`, `gpui-fast`, `gpui-kit`). Call `hot_ui::bind_gpui!(gpui);` (and `hot_ui::bind_gpui_kit!(gpui_kit);` for the kit's widgets).
- **egui** is on 0.x releases, and each app pins one. Call `hot_ui::bind_egui!(egui);`. The bridge is written against egui 0.38.1, the version [`examples/egui-demo`](https://github.com/Jccorzo/hot-ui/blob/main/examples/egui-demo) pins and tests.

## Features

- **Dual-mode `#[hot_ui]`:** Native compiled code when `not(feature = "dev")` (and while `generation == 0`); after a save under `feature = "dev"`, compiled to bytecode and run on the VM, with a `#[cold]` shadow function keeping `rust-analyzer` autocomplete, hover types, and `rustc` checks 100% active.
- **GPUI views:** functions that build and return an element (`-> AnyElement`), with props, actions, callbacks and slots.
- **egui views:** `fn view(ui: &mut egui::Ui, state: &mut State) -> R`, immediate mode as egui writes it. The view returns its declared type (`()`, data, an `egui::Response`, an `Option` of one), and the final value of each `&mut` parameter is copied back to the caller after a successful interpreted run, so the state the app owns is the state the edited view changes. Widgets that write through `&mut` (`ui.checkbox(&mut s.on, ..)`, `ui.add(Slider::new(&mut s.level, 0..=100))`, text edits, combo boxes, windows with `.open(&mut open)`) write into interpreted variables, fields and list elements. See [Supported egui surface](#supported-egui-surface).
- **Stateful child preservation (`HotSlots`, GPUI):** Pass live `Input`, `Editor`, or child `Entity<V>` views through named slots (`slots.take("url_input")` / `slots.try_take("url_input")`) so typed text and focus survive layout reloads.
- **Zero-compile local state:** in GPUI, `window.use_keyed_state` stores ephemeral toggles and counters in GPUI's `Window` state table via a universal `Entity<HotVal>` carrier; in egui, `hot_state(ui, key, init)` and `set_hot_state(ui, key, value)` keep a value by key in one store that compiled and interpreted runs share. Live counts survive hot reloads, and brand-new keyed state works without recompiling.
- **Last-Known-Good (LKG) fault recovery:** Half-typed syntax (`div().gap_2(`) or method typos (`.gap_22()`) never panic or flash blank; the previous valid version keeps running while stderr and `hot_ui::latest_diagnostic()` report the exact `file:line:col` with Levenshtein `"Did you mean '.gap_2()'?"` suggestions. In egui, a reloaded view that fails halfway through a frame has already drawn part of it: the bridge asks egui to discard that pass, and the pass egui runs again starts from egui's memory as it was before the view ran and shows the last version that ran cleanly (see [What a failed frame looks like](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md#what-a-failed-frame-looks-like)).
- **Atomic-save watcher + unfocused window refresh:** Watches parent `src/` and `examples/` directories recursively with a 20 ms per-path debounce window, and on a reload wakes GPUI's foreground event loop through an async wake channel, so saving in an external editor repaints unfocused windows immediately. With egui, the watcher thread calls `Context::request_repaint` on the context you gave it.
- **Embeddable bytecode engine (`vm` feature):** `HotEngine` compiles modules given as source text (structs, enums, `impl` blocks, consts, cross-module `use` and `crate::`/`super::` paths over a module tree named like a crate's) to bytecode and runs them on any backend under fuel, depth, size and heap limits, optionally sandboxed; it has no file, thread or clock access and builds for `wasm32-unknown-unknown`. The same engine runs `#[hot_ui]` views; a save re-parses only the items whose text changed. See [Embedding the engine](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md#embedding-the-engine).
- **Async callbacks (GPUI):** `cx.spawn(async move |cx| ..).detach()` and `window.spawn(cx, ..)` in an interpreted callback, with `async fn`, `async` blocks and `.await` interpreted too. A task keeps the version of the file it started in, and every step gets its own fuel. See [Async callbacks](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md#async-callbacks).
- **Wire codec (`wire` feature):** values of types declared in interpreted code to and from postcard bytes and JSON, byte for byte what a compiled `#[derive(Serialize, Deserialize)]` type produces, with bounded decoding of untrusted input. See [The wire codec](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md#the-wire-codec-wire-feature).
- **Values that outlive a reload:** keyed state whose struct changed is migrated field by field by name, or reset with a diagnostic when it cannot follow.
- **Safe by construction:** `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`.

## Cargo features

| Feature | What it adds | Dependencies |
|---|---|---|
| default | `#[hot_ui]`, `HotValue`, `HotAction`, `HotSlots`, `HotCallback`; views are plain compiled Rust. `bind_egui!` emits only `hot_state` / `set_hot_state` (over egui's own memory) and an empty `install_hot_ui_backend`, so views that use them compile in every build | `hot-ui-macros` only |
| `vm` | the bytecode compiler and VM (`HotEngine`), run limits (`EvalLimits`), async tasks, the GPUI bridge macros `bind_gpui!` / `bind_gpui_kit!` and `#[derive(HotWidget)]`, and the whole egui backend from `bind_egui!` (`EguiBackend`, `EguiBackend::run_view`, `register_host_setup`); no files, threads or clock, builds for `wasm32-unknown-unknown`, `aarch64-apple-ios` and `aarch64-linux-android` | `syn`, `proc-macro2`, `quote`, `rustc-hash` |
| `wire` | `vm` plus the postcard and JSON codec for declared types | adds `postcard`, `serde`, `serde_json` |
| `dev` | `vm` plus the file watcher and `#[hot_ui]` dispatch to the reloaded source; `bind_gpui!` and `bind_egui!` add `start_hot_ui_watcher` | adds `notify` |

Turn `dev` on only in development builds (for example through a `hot-ui` feature of your app). `vm` alone embeds the engine in a release build without the watcher: modules given as source text, run on your backend under limits, optionally sandboxed ([Embedding the engine](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md#embedding-the-engine)). No feature makes `hot-ui` depend on `gpui` or `egui`: the bridges are generated in your crate, against the toolkit crate you name.

## Showcase and benchmarks

[`examples/meridian`](https://github.com/Jccorzo/hot-ui/blob/main/examples/meridian) is a full GPUI app (an orbital telemetry studio built on `gpui-kit`) with 15 `#[hot_ui]` views. Its benchmark measures a one-line spacing edit in a 1,020-line view on an Apple Silicon Mac:

| Workflow | Median |
|---|---:|
| `cargo build`, incremental dev profile | 8.02 s |
| `cargo build --release`, incremental | 12.02 s |
| `hot-ui` reload of the edited view | **5.00 ms** |
| `hot-theme.json` theme reload | **2.63 ms** |

Interpreting all 14 views costs about 0.37 ms more per 1440×900 frame than the compiled build (2.85 ms against 2.49 ms; the first version of this VM cost 0.9 ms more, and the tree-walking interpreter it replaced 2.0 ms); release builds have no interpreter at all. On a generated 1,000-line module of 96 functions, re-upserting after a one-function edit takes about 0.13 ms in a release build (measured 2026-12-13) (`crates/hot-ui/tests/vm_bench.rs`). The cargo timings are from the run of 2026-12-11. Full tables are in [`benchmarks/RESULTS.md`](https://github.com/Jccorzo/hot-ui/blob/main/examples/meridian/benchmarks/RESULTS.md), and [`scripts/run_benchmarks.sh`](https://github.com/Jccorzo/hot-ui/blob/main/examples/meridian/scripts/run_benchmarks.sh) reproduces them.

[`examples/egui-demo`](https://github.com/Jccorzo/hot-ui/blob/main/examples/egui-demo) holds egui views that are compiled as Rust and run on the engine from the same source, with headless tests that compare what egui paints both ways, frame by frame, and the state each leaves. Interpreted frame time over compiled frame time, per headless 800×600 frame, in a release build (`cargo test --release --test timing -- --ignored --nocapture --test-threads=1`, median of 400 frames per run, six runs, Linux container, 2026-12-22):

| View | Interpreted ÷ compiled, fastest of six runs | Ratio within each run, over the six |
|---|---:|---:|
| 104 display widgets (labels, small buttons, a grid) | 2.1× | 2.07× to 2.25× |
| 96 widgets, one `ui.horizontal(\|ui\| ..)` closure per row | 2.1× | 2.14× to 2.39× |
| 100 widgets writing through `&mut` (checkbox, slider, text edit, drag value per row) | 1.7× | 1.58× to 2.33× |

The first column divides the fastest interpreted median by the fastest compiled median. Absolute times are not given because they do not hold still on this machine: it alternates between a fast and a slow mode, and a view's median moves by about half from run to run, compiled as well as interpreted (the compiled 104-widget view read 117 µs in one run and 171 µs in another).

## Quickstart: GPUI

### 1. Add `hot-ui` to `Cargo.toml`

```toml
[dependencies]
hot-ui = "0.3"

[features]
hot-ui = ["hot-ui/dev"]
```

### 2. Bind your GPUI crate once

For plain `gpui`:

```rust
// src/hot_bridge.rs
pub type UiCallback<A> = hot_ui::HotCallback<A, gpui::Window, gpui::App>;
pub type UiSlots = hot_ui::HotSlots<gpui::AnyElement>;

#[cfg(feature = "hot-ui")]
hot_ui::bind_gpui!(gpui);
```

For `gpui-kit` (adding `TestSupportExt`, `ScrollableElement`, `h_flex`, `v_flex` and the widgets listed under [Supported `gpui-kit` widgets](#supported-gpui-kit-widgets)):

```rust
// src/hot_bridge.rs
pub type UiCallback<A> = hot_ui::HotCallback<A, gpui_kit::Window, gpui_kit::App>;
pub type UiSlots = hot_ui::HotSlots<gpui_kit::AnyElement>;

#[cfg(feature = "hot-ui")]
hot_ui::bind_gpui!(gpui_kit);
#[cfg(feature = "hot-ui")]
hot_ui::bind_gpui_kit!(gpui_kit);
```

Start the background watcher during app initialization:

```rust
#[cfg(feature = "hot-ui")]
pub fn init(cx: &mut gpui::App) {
    let cfg = hot_ui::WatchConfig::for_crate(env!("CARGO_MANIFEST_DIR"));
    start_hot_ui_watcher(cx, cfg, |_evt, _cx| {});
}
```

### 3. Write a `#[hot_ui]` view

```rust
use hot_ui::{HotAction, HotValue};

#[derive(Clone, Debug, HotValue)]
pub struct CardProps {
    pub title: String,
    pub subtitle: Option<String>,
}

#[derive(Clone, Debug, HotAction)]
pub enum CardAction {
    Submit,
    Clear,
}

#[hot_ui::hot_ui]
pub fn render_card(
    props: &CardProps,
    slots: &mut UiSlots,
    on_action: UiCallback<CardAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let clicks = window.use_keyed_state("card-clicks", cx, |_, _| 0_i64);
    let count = *clicks.read(cx);
    let clicks_cb = clicks.clone();
    let submit_cb = on_action.clone();

    v_flex()
        .id("my-card")
        .p_4()
        .gap_2()
        .child(format!("{} ({count})", props.title))
        .when_some(slots.try_take("prompt"), |el, input| el.child(input))
        .child(
            div()
                .id("inc-btn")
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    clicks_cb.update(cx, |n, cx| {
                        *n += 1;
                        cx.notify();
                    });
                    submit_cb.emit(CardAction::Submit, window, cx);
                })
                .child("Submit"),
        )
        .into_any_element()
}
```

Construct `UiCallback` from a weak entity handle (`cx.weak_entity()`) inside `Render::render`:

```rust
let view = cx.weak_entity();
let on_action = UiCallback::new(move |action, window, cx| {
    let _ = view.update(cx, |this, cx| this.handle_card_action(action, window, cx));
});
let mut slots = UiSlots::new().with("prompt", Input::new(&self.input).into_any_element());
render_card(&props, &mut slots, on_action, window, cx)
```

### 4. Custom widgets with `#[derive(HotWidget)]`

```rust
#[derive(Clone, Default, hot_ui::HotWidget)]
#[hot_widget(default)]
pub struct StatusPill {
    pub label: String,
    pub active: bool,
}
```

Register it inside `register_host_setup(|table| register_widget::<StatusPill>(table))`, then call `StatusPill::new("Ready").active()` inside any `#[hot_ui]` view.

## Quickstart: egui

`examples/egui-demo` is a complete app on `eframe`; the steps below are taken from it.

### 1. Add `hot-ui` to `Cargo.toml`

```toml
[dependencies]
egui = "0.38"
eframe = "0.38"
hot-ui = "0.3"

[features]
hot-ui = ["hot-ui/dev"]
```

Then switch egui's own debug assertions off in dev builds:

```toml
[profile.dev.package]
egui = { debug-assertions = false, overflow-checks = false }
epaint = { debug-assertions = false, overflow-checks = false }
emath = { debug-assertions = false, overflow-checks = false }
ecolor = { debug-assertions = false, overflow-checks = false }
```

egui checks its invariants with `debug_assert!`, so in a debug build a half-finished edit that trips one (a negative size, `add_space` in a grid) would take the running app down, as it does compiled. With the assertions off for egui's four crates, nothing a view does through the bridge panics, aborts or stalls the app, and your own crates keep their checks. In a workspace the block goes in the root `Cargo.toml`: cargo ignores profiles anywhere else. Without it, interpreted code trips egui's assertions exactly where compiled code does.

### 2. Bind your egui crate once, and start the watcher

```rust
// src/main.rs (or src/lib.rs)
hot_ui::bind_egui!(egui);
```

No `#[cfg]` is needed: without `vm` the macro emits only the keyed-state helpers `hot_state` / `set_hot_state` and an empty `install_hot_ui_backend`. With `dev` it also emits `start_hot_ui_watcher`, which registers the backend for `#[hot_ui]` functions, starts the file watcher, and asks the egui `Context` for a repaint after each reload:

```rust
fn main() -> eframe::Result {
    eframe::run_native(
        "my app",
        eframe::NativeOptions::default(),
        Box::new(|cc| {
            #[cfg(feature = "hot-ui")]
            start_hot_ui_watcher(
                &cc.egui_ctx,
                hot_ui::WatchConfig::for_crate(env!("CARGO_MANIFEST_DIR")),
            );
            #[cfg(not(feature = "hot-ui"))]
            let _ = cc;
            Ok(Box::new(App::default()))
        }),
    )
}
```

### 3. Write a `#[hot_ui]` view with state

```rust
#[derive(Clone, Debug, Default, PartialEq, hot_ui::HotValue)]
pub struct Counter {
    pub name: String,
    pub count: i64,
}

#[hot_ui::hot_ui]
pub fn counter(ui: &mut egui::Ui, state: &mut Counter) {
    ui.text_edit_singleline(&mut state.name);
    if ui.button("Add one").clicked() {
        state.count += 1;
    }
    ui.label(format!("{}: {}", state.name, state.count));
}
```

`ui: &mut egui::Ui` is the `Ui` the view draws into; a view takes no context parameter. `state: &mut Counter` is copied into the interpreted run, and its final value is copied back when the run succeeds, which needs `HotValue` on the type. The view may return `()`, data, an `egui::Response` or an `Option` of one.

### 4. Call it from `eframe::App`

```rust
#[derive(Default)]
struct App {
    counter: Counter,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            counter(ui, &mut self.counter);
        });
    }
}
```

Run it with `cargo run --features hot-ui`, edit `counter` and save: the watcher reloads the file and requests a repaint, and from then on `counter` runs the saved source over the same `self.counter`. Without the feature, `counter` is the plain compiled function. [`docs/GUIDE.md`](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md#egui-views) covers state, closures, keyed state and what happens when an edited view fails.

## Supported Rust Subset in Interpreted Mode

- `let` / `let mut`, tuple & struct destructuring, `*n += 1`, `*open = !*open`
- Assignment, plain and compound (`+=`, ..), to a local, a field, a nested field, a list element or a field of one (`o.inner.x = 1`, `v[i] += x`, `rows[i].on = true`), of a local or of a `&mut` parameter, and through `*`
- `if` / `else if` / `else`, `if let`, `match` (guards, OR-patterns `A | B`, struct/tuple/unit variants, `Some`/`None`, ranges, `_`)
- `for`, `while`, `loop`, `break`, `continue`, `return`, `?` on `Option`, and labeled loops (`break 'outer`, `break 'outer value`, `continue 'outer`). `for x in &mut v`, `for x in v.iter_mut()` (also with `.enumerate()`) and `for x in v` over a `&mut Vec` change the elements in place, over any list place (`&mut v[a..b]`, `rows[j].iter_mut()`), with the element destructured or not (`for (a, b) in &mut pairs`, `for Row { n, .. } in rows.iter_mut()`); a widget or a `move` closure that keeps an element past the loop still edits the list
- Ranges are values (`0..n`, `a..=b`, float ranges such as `0.0..=1.0`, reversed and empty ranges): a range handed to a widget or kept in a variable is not built as a list, and `for` goes through an integer range number by number
- Iterator chains (`.iter()`, `.into_iter()`, `.enumerate()`, `.filter()`, `.filter_map()`, `.map()`, `.flat_map()`, `.take()`, `.skip()`, `.rev()`, `.zip()`, `.chain()`, `.any()`, `.all()`, `.find()`, `.fold()`, `.sum()`, `.for_each()`, `.collect()` into a `Vec<..>` or a `String`, named by a turbofish, the `let`'s type or the function's return type, through type aliases; another target, such as `Option<Vec<_>>` or a set, is a compile error)
- Methods that change a list or a string where it is (a local, a field or element below one, a `&mut` parameter): `push`, `pop`, `extend`, `retain`, `sort_by_key`, `remove`, `insert`, `clear`, `truncate`, `swap`, `drain`, `dedup`, `sort`, `sort_by`, `reverse`; on a string `push`, `push_str`, `pop`, `clear`, `truncate`, `insert`, `insert_str`, `remove`. `cmp` and `partial_cmp`, with `std::cmp::Ordering`. Sorting is stable and never panics; `sort` and `sort_by_key` over floats are a diagnostic that points at `sort_by(|a, b| a.total_cmp(b))`
- `Option`'s `take`, `replace`, `insert`, `get_or_insert` and `get_or_insert_with`, on a place
- Integer methods `pow`, `rem_euclid`, `signum` and `abs_diff` besides `abs`, `min`, `max`, `clamp` and the `checked_`, `saturating_` and `wrapping_` ones; float methods `powi`, `powf`, `total_cmp`, `is_nan`, `is_finite`, `is_infinite`; the constants of `f32` and `f64` (`f32::MAX`, `f64::EPSILON`, `f64::INFINITY`, ..), `std::f32::consts` and `std::f64::consts`, and `char::MAX`, with their values
- Live macros: `format!`, `println!`, `eprintln!`, `print!`, `eprint!`, `dbg!`, `vec!`, `matches!`, `panic!`
- Fluent GPUI builder chains (`.id(...)`, `.hover(|s| ...)`, `.active(|s| ...)`, `.when(...)`, `.when_some(...)`, `.map(...)`, `.on_click(...)`, `.on_mouse_down(...)`, `.child(...)`, `.children(...)`, `.role(...)`, `.aria_label(...)`)
- Calling sibling `#[hot_ui]` functions dynamically through `HotRegistry`
- Same-file helpers: plain functions, associated functions of inherent `impl` blocks (`Card::header(..)`, `Self::header(..)`), and `const` items (`GAP`, `Card::PAD`, `Self::PAD`), with `&`, `&mut` and pattern parameters; helpers return any value and may recurse
- `async fn`, `async` blocks and closures, `.await`, and `cx.spawn(async move |cx| ..).detach()` / `window.spawn(cx, ..)` in callbacks
- Every run is bounded by `EvalLimits` (operations per render and per callback, call depth, list and string sizes, bytes allocated); a run that trips one is a diagnostic and the last good frame stays. Integer overflow is a diagnostic and `as` casts truncate, as in a debug build of Rust
- Integers from `i64::MIN` to `u64::MAX`, so every `u64` and `usize` value is exact; a literal that does not fit its type is a diagnostic at the literal
- In an embedded engine, paths across modules as Rust resolves them: `crate::`, `self::`, `super::`, every form of `use` (groups, renames, `pub use`, globs), for functions, consts, types, enum variants and associated items
- Closure parameters by reference: `|checked, window, cx| .. *checked ..`, `|&checked, window, cx|`, `|ixs: &Vec<usize>, window, cx|`
- Closures without `move` share the variables they change with the function that made them, as in Rust: `ui.horizontal(|ui| if ui.button("+").clicked() { n += 1 })` changes the function's `n`. A `move` closure keeps its own copy of a plain variable, and the changes it makes to that copy last from call to call (a `move` counter counts); copying or cloning the closure copies them. It shares the `&mut` parameters and `&mut` bindings it captures. A closure parameter given `&mut x` is the place, typed (`|v: &mut i64|`) or not (`|v|`), whether the closure is called by name or through a value (`(handlers[i])(&mut x)`)
- `&mut` places, as Rust has them: `&mut place` arguments, a `&mut` parameter passed on as it is (`ui.checkbox(open, ..)`, `helper(state)`), `let r = &mut place` (and aliases of aliases), patterns over a `&mut` place in `if let`, `while let`, `match`, `let` and `let .. else` (with `ref mut`, nested patterns and slice elements), `get_mut(i)`, `first_mut()`, `last_mut()` (on a list or a part of one, `v[1..]`) and `Option::as_mut()` matched or unwrapped, and `std::mem::swap`, `replace` and `take`. A widget or host function given a place (`ui.checkbox(&mut s.on, ..)`, a `HostTable` function) receives the place itself (`RtVal::MutRef`), also when the widget was built in a helper or a closure and added later. Every `&mut` form either writes through to its place or is a diagnostic (the forms refused are under [egui limits](#egui-limits)), and a value argument is never changed by a callee, whatever the parameter looks like
- In an embedded engine, methods of the module's own types, `&mut self` ones included, on variables, fields, list elements, enum payloads and temporaries; they win over a builtin method of the same name. In a file watched by `#[hot_ui]`, methods that take `self` are not run: use associated functions
- An embedder's filters (`HotEngine::set_context_filter`, `set_outside_filter`) reach every `ui.` method and every effect the egui bridge has outside the UI: see [Sandboxing egui views](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md#sandboxing-egui-views)

## Supported `gpui-kit` widgets

`bind_gpui_kit!` lets interpreted views build these `gpui-kit` widgets with the kit's own constructors and builder methods. Each widget also takes the methods of the traits it implements (`Styled`, `ParentElement`, `Sizable`, `Disableable`, `Selectable`, `ButtonVariants`, `ToggleVariants`, and the interactive and stateful element methods).

| Area | Widgets | Callback payload |
|---|---|---|
| Inputs | `Button`, `ButtonGroup`, `Checkbox`, `Switch`, `Radio`, `RadioGroup`, `Toggle`, `ToggleGroup` | `Switch`, `Radio`, `Checkbox`, `Toggle`: `&bool`; `RadioGroup`: `&usize`; `ButtonGroup`: `&Vec<usize>`; `ToggleGroup`: `&Vec<bool>` |
| Navigation | `TabBar`, `Tab` | `TabBar`: `&usize` |
| Display | `Icon` (from your own icon type), `Label`, `Badge`, `Tag`, `Kbd` with `Keystroke::parse`, `Separator`, `Spinner`, `Skeleton`, `Progress`, `ProgressCircle`, `Avatar`, `Alert`, `StatusBar` | |
| Overlays | `Popover`, `.tooltip(..)` (a string or `\|window, cx\| Tooltip::new(..).build(window, cx)`), `.context_menu(..)` with `PopupMenuItem`, `DialogFooter`, and through `window.open_dialog`, `window.open_alert_dialog` and `window.push_notification`: `Dialog`, `AlertDialog`, `Notification` | `Popover::on_open_change`: `&bool` |

Element ids take the same forms as `impl Into<ElementId>`: a string literal, a runtime `String` or `SharedString`, a `usize`, or a `(name, index)` pair. A negative index is a diagnostic, not a wrapped id. [`docs/GUIDE.md`](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md#kit-widgets-in-interpreted-views) lists what interpreted views cannot do with them.

## Supported egui surface

`bind_egui!` answers the names below, and only these: they are the name tables in [`template/names.rs`](https://github.com/Jccorzo/hot-ui/blob/main/crates/hot-ui-macros/src/bind_egui/template/names.rs), from which the backend's `known_methods` and `known_fns` are read, and `examples/egui-demo/tests/known_names.rs` checks that each one is dispatched. Anything else is a diagnostic with a near-miss hint ("unknown method `.lable()` on Ui (Did you mean '.label()'?)", "unknown function `egui::Buton::new` (Did you mean `Button::new(...)`?)"); a painting call (`ui.painter()`) gets a message that says to keep painting in compiled code. A path is matched by its last two segments, so `egui::Button::new` and `Button::new` after `use egui::Button;` are the same function.

**`ui` methods**

| Area | Methods |
|---|---|
| Text and links | `label`, `heading`, `strong`, `weak`, `small`, `monospace`, `code`, `colored_label`, `hyperlink`, `hyperlink_to`, `link` |
| Buttons | `button`, `small_button`, `selectable_label`, `radio`, `separator`, `spinner` |
| Adding widgets | `add`, `add_sized`, `add_enabled`, `add_visible` |
| With a `\|ui\| ..` closure | `horizontal`, `horizontal_wrapped`, `horizontal_centered`, `horizontal_top`, `vertical`, `vertical_centered`, `vertical_centered_justified`, `centered_and_justified`, `group`, `scope`, `indent`, `collapsing`, `with_layout`, `push_id`, `add_enabled_ui`, `menu_button` |
| Writing through `&mut` | `checkbox`, `toggle_value`, `radio_value`, `selectable_value`, `text_edit_singleline`, `text_edit_multiline`, `code_editor`, `drag_angle`, `drag_angle_tau`, `color_edit_button_srgba`, `color_edit_button_srgb`, `color_edit_button_rgb`, `color_edit_button_srgba_premultiplied`, `color_edit_button_srgba_unmultiplied`, `color_edit_button_rgba_premultiplied`, `color_edit_button_rgba_unmultiplied` |
| Spacing and grid rows | `add_space`, `end_row`, `set_row_height` |
| Sizes | `set_min_width`, `set_max_width`, `set_width`, `set_min_height`, `set_max_height`, `set_height`, `set_min_size`, `set_max_size`, `take_available_width`, `take_available_height`, `take_available_space`, `shrink_width_to_current`, `shrink_height_to_current` |
| Enabled, visible, opacity | `disable`, `set_invisible`, `set_opacity`, `multiply_opacity`, `opacity`, `is_enabled`, `is_visible`, `is_sizing_pass` |
| Queries | `available_width`, `available_height`, `available_size`, `available_size_before_wrap`, `min_rect`, `max_rect`, `min_size`, `pixels_per_point`, `ctx`, `visuals`, `style`, `id`, `scope_id`, `make_persistent_id`, `text_style_height` |
| Allocating space | `allocate_space`, `allocate_exact_size`, `allocate_response` |
| Menus and popups | `close` |

**Constructors**

| Area | Functions |
|---|---|
| Widgets | `Button::new`, `Button::selectable`, `Label::new`, `Separator::default`, `Spinner::new`, `Spinner::default`, `ProgressBar::new`, `Hyperlink::new`, `Hyperlink::from_label_and_url`, `Link::new`, `RadioButton::new` |
| Widgets over a `&mut` place | `Checkbox::new`, `Checkbox::without_text`, `Slider::new`, `DragValue::new`, `TextEdit::singleline`, `TextEdit::multiline` |
| Windows, panels, areas, modals, combo boxes, menus, popups | `Window::new`, `Panel::left`, `Panel::right`, `Panel::top`, `Panel::bottom`, `CentralPanel::default`, `CentralPanel::no_frame`, `CentralPanel::default_margins`, `Area::new`, `Modal::new`, `ComboBox::from_label`, `ComboBox::from_id_salt`, `ComboBox::new`, `MenuBar::new`, `MenuBar::default`, `Popup::from_response`, `Popup::menu`, `Popup::context_menu` |
| Containers | `Frame::new`, `Frame::default`, `Frame::group`, `Frame::canvas`, `Frame::dark_canvas`, `Frame::window`, `Frame::menu`, `Frame::popup`, `Frame::central_panel`, `Frame::side_top_panel`, `ScrollArea::vertical`, `ScrollArea::horizontal`, `ScrollArea::both`, `ScrollArea::neither`, `ScrollArea::new`, `CollapsingHeader::new`, `Grid::new` |
| Keyed state | `hot_state`, `set_hot_state` |
| Values | `RichText::new`, `WidgetText::from`, `Color32::from_rgb`, `Color32::from_rgba_unmultiplied`, `Color32::from_rgba_premultiplied`, `Color32::from_gray`, `Color32::from_black_alpha`, `Color32::from_white_alpha`, `Color32::from_hex`, `Vec2::new`, `Vec2::splat`, `vec2`, `Pos2::new`, `pos2`, `Rect::from_min_max`, `Rect::from_min_size`, `Rect::from_center_size`, `Stroke::new`, `Margin::same`, `Margin::symmetric`, `CornerRadius::same`, `Layout::left_to_right`, `Layout::right_to_left`, `Layout::top_down`, `Layout::top_down_justified`, `Layout::bottom_up`, `Layout::centered_and_justified`, `Sense::hover`, `Sense::click`, `Sense::drag`, `Sense::click_and_drag`, `Id::unique`, `Id::new`, `IdSalt::new`, `FontId::new`, `FontId::proportional`, `FontId::monospace` |

`Window`, `Area` and `Modal` show on the `Context` (`.show(ui.ctx(), |ui| ..)`, or a `&egui::Context` parameter); the other windows, panels and containers show on a `ui`. Widgets are shown with `ui.add(w)`, `ui.add_sized(..)` or `w.ui(ui)`; a container given to `ui.add` is a diagnostic that says to call `.show(ui, |ui| ..)`. `Slider::new` and `DragValue::range` take an inclusive range (`0..=10`, `0.0..=1.0`), as their compiled types do.

The bridge takes the numbers egui takes, `f32::INFINITY` included, however large or negative, and refuses with a diagnostic at the call only what harms the app:

Make ids as egui 0.38 advises: `Id::unique(..)` for an id unique in the app, `IdSalt::new(..)` for one unique within its parent. An `IdSalt` is accepted wherever a salt is (`push_id`, `id_salt`, `Grid::new`, ..), and the ids are those of compiled code; the deprecated `Id::new` still works.

- NaN, except where egui itself ignores it (`ui.set_opacity(f32::NAN)`), and what panics, hangs or exhausts memory in any build: a text size outside 0 to 4096, or a large text with too many distinct characters for the font atlas; more than 128 text sizes in one pass; `Grid::start_row` above 4,194,304; a `show_index` length above 65,536; `indent` in a horizontal layout; a linear `Slider` with an infinite end (`.logarithmic(true)` takes one).
- What would make egui lose a floating container for good: a position of a `Window`, `Area` or `Popup` that is not finite, a starting size of minus infinity, or content that becomes infinite inside a `Window`, `Area`, `Modal` or `Popup`. The same content in a panel or a plain `ui` runs as compiled.

That promise holds with egui's debug assertions off, as in the [quickstart](#quickstart-egui); with them on, `ui.set_min_width(-3.0)` asserts interpreted as it does compiled. `examples/egui-demo/tests/contract.rs` checks that each refusal is needed, `accepts.rs` that unusual legitimate values draw what compiled egui draws.

A widget over a place writes the place only when egui changed the value: a disabled or invisible widget, one clipped out of a scroll area, or one in a collapsed header's body writes nothing. egui values print in `format!` and `{:?}` as compiled code prints them (`Vec2`, `Pos2`, `Rect`, `Color32`, `Align`, ..).

**Builder methods.** One table for every builder; a method applies to the builders egui defines it on, and called on another one (`Button::new("x").striped(true)`) it is a diagnostic naming the builder.

| Area | Methods |
|---|---|
| Showing | `ui`, `show` |
| Widgets | `fill`, `stroke`, `corner_radius`, `sense`, `wrap_mode`, `wrap`, `truncate`, `selected`, `small`, `frame`, `frame_when_inactive`, `min_size`, `shortcut_text`, `left_text`, `right_text`, `gap`, `extend`, `halign`, `selectable`, `show_tooltip_when_elided`, `spacing`, `horizontal`, `vertical`, `grow`, `shrink`, `size`, `color`, `desired_width`, `desired_height`, `text`, `show_percentage`, `animate`, `open_in_new_tab` |
| Widgets over a `&mut` place | `indeterminate`, `text_color`, `orientation`, `clamping`, `smart_aim`, `step_by`, `trailing_fill`, `logarithmic`, `show_value`, `drag_value_speed`, `prefix`, `suffix`, `min_decimals`, `max_decimals`, `fixed_decimals`, `integer`, `update_while_editing`, `speed`, `range`, `clamp_existing_to_range`, `hint_text`, `password`, `desired_rows`, `char_limit`, `interactive`, `code_editor`, `margin`, `background_color`, `clip_text`, `lock_focus`, `cursor_at_end`, `horizontal_align` |
| Containers | `inner_margin`, `outer_margin`, `multiply_with_opacity`, `max_width`, `max_height`, `min_scrolled_width`, `min_scrolled_height`, `id_salt`, `auto_shrink`, `hscroll`, `vscroll`, `animated`, `stick_to_right`, `stick_to_bottom`, `vertical_scroll_offset`, `horizontal_scroll_offset`, `default_open`, `open`, `enabled`, `show_rows`, `show_background`, `show_unindented`, `num_columns`, `striped`, `min_col_width`, `min_row_height`, `max_col_width`, `start_row` |
| Windows, panels, areas, modals, combo boxes, menus, popups | `id`, `interactable`, `movable`, `collapsible`, `resizable`, `title_bar`, `default_pos`, `fixed_pos`, `current_pos`, `default_size`, `fixed_size`, `default_width`, `default_height`, `min_width`, `min_height`, `max_size`, `anchor`, `pivot`, `constrain`, `scroll`, `auto_sized`, `order`, `fade_in`, `fade_out`, `show_inside`, `show_collapsible`, `show_separator_line`, `exact_size`, `drag_to_open`, `backdrop_color`, `show_ui`, `show_index`, `selected_text`, `width`, `height`, `close_behavior`, `at_pointer`, `at_position` |

`Window::open(&mut open)` and `Panel::show_collapsible(ui, &mut open, ..)` take a place and write it back, as the widgets over a place do.

**Responses.** `egui::Response`: `clicked`, `secondary_clicked`, `middle_clicked`, `double_clicked`, `triple_clicked`, `long_touched`, `clicked_elsewhere`, `hovered`, `contains_pointer`, `highlighted`, `has_focus`, `gained_focus`, `lost_focus`, `request_focus`, `surrender_focus`, `drag_started`, `dragged`, `drag_stopped`, `drag_delta`, `is_pointer_button_down_on`, `changed`, `mark_changed`, `enabled`, `visible`, `hover_pos`, `interact_pointer_pos`, `on_hover_text`, `on_hover_text_at_pointer`, `on_disabled_hover_text`, `on_hover_ui`, `on_disabled_hover_ui`, `on_hover_ui_at_pointer`, `on_hover_cursor`, `highlight`, `is_tooltip_open`, `context_menu`, `context_menu_opened`, `interact`, `union`, `scroll_to_me`, and the fields `rect`, `interact_rect`, `id`, `sense`. What a closure-taking method or container returns has its fields: `InnerResponse` `inner` and `response`; `CollapsingResponse` `header_response`, `body_response`, `body_returned`, `openness` and the methods `fully_open`, `fully_closed`; `ModalResponse` `inner`, `response`, `backdrop_response` and `should_close`; `ScrollAreaOutput` `inner`, `id`, `content_size`, `inner_rect`.

**Value methods and fields**

| Type | Methods, fields and operators |
|---|---|
| `RichText` | `size`, `extra_letter_spacing`, `line_height`, `family`, `font`, `text_style`, `heading`, `monospace`, `code`, `strong`, `weak`, `underline`, `strikethrough`, `italics`, `small`, `small_raised`, `raised`, `background_color`, `color`, `text`, `is_empty` |
| `Color32` | `r`, `g`, `b`, `a`, `gamma_multiply`, `linear_multiply`, `to_opaque`, `additive`, `is_opaque`, `lerp_to_gamma`, `blend`, `intensity`; `==`, `!=` |
| `Vec2`, `Pos2`, `Rect` | `length`, `length_sq`, `normalized`, `rot90`, `min_elem`, `max_elem`, `abs`, `floor`, `round`, `ceil`, `to_vec2`, `to_pos2`, `distance`, `width`, `height`, `center`, `contains`, `expand`, `shrink`, `translate`, `area`, `left_top`, `right_bottom`; fields `x`, `y` (`Vec2`, `Pos2`) and `min`, `max` (`Rect`); `Vec2 + - * / Vec2`, `Vec2 * f`, `Vec2 / f`, `f * Vec2`, `Pos2 + Vec2`, `Pos2 - Vec2`, `Pos2 - Pos2` |
| `Layout` | `with_main_wrap`, `with_main_align`, `with_cross_align`, `with_main_justify`, `with_cross_justify`, `is_horizontal`, `is_vertical` |
| `Align` | `flip`, `to_factor` |
| `Id` | `with`, `with_salt`, `value` |
| `IdSalt` | `value` |
| `Sense` | `union`, `interactive` |
| `Context` | `request_repaint`, `time`, `pixels_per_point`, `is_pointer_over_egui`, `content_rect`, `cumulative_pass_nr` |
| `Stroke`, `FontId`, `Margin`, `Visuals` | fields `width`, `color`; `size`, `family`; `left`, `right`, `top`, `bottom`; `dark_mode`, `override_text_color`, `hyperlink_color`, `faint_bg_color`, `extreme_bg_color`, `warn_fg_color`, `error_fg_color`, `window_fill`, `panel_fill`, `window_stroke` |
| every value type | `clone`, `into`, `to_string` |

**Constants and unit variants**

| Type | Names |
|---|---|
| `Color32` | `TRANSPARENT`, `BLACK`, `DARK_GRAY`, `GRAY`, `LIGHT_GRAY`, `WHITE`, `BROWN`, `DARK_RED`, `RED`, `LIGHT_RED`, `CYAN`, `MAGENTA`, `YELLOW`, `ORANGE`, `LIGHT_YELLOW`, `KHAKI`, `DARK_GREEN`, `GREEN`, `LIGHT_GREEN`, `DARK_BLUE`, `BLUE`, `LIGHT_BLUE`, `PURPLE`, `GOLD`, `DEBUG_COLOR`, `PLACEHOLDER` |
| `Align`, `Align2` | `Align::Min`, `Center`, `Max`, `LEFT`, `RIGHT`, `TOP`, `BOTTOM`; `Align2::LEFT_TOP`, `CENTER_TOP`, `RIGHT_TOP`, `LEFT_CENTER`, `CENTER_CENTER`, `RIGHT_CENTER`, `LEFT_BOTTOM`, `CENTER_BOTTOM`, `RIGHT_BOTTOM` |
| `Direction` | `LeftToRight`, `RightToLeft`, `TopDown`, `BottomUp` |
| `TextStyle`, `FontFamily`, `TextWrapMode` | `TextStyle::Small`, `Body`, `Monospace`, `Button`, `Heading`; `FontFamily::Proportional`, `Monospace`; `TextWrapMode::Extend`, `Wrap`, `Truncate` |
| `Vec2`, `Pos2`, `Rect`, `Stroke`, `Margin`, `CornerRadius` | `Vec2::ZERO`, `X`, `Y`, `INFINITY`; `Pos2::ZERO`; `Rect::NOTHING`, `EVERYTHING`; `Stroke::NONE`; `Margin::ZERO`; `CornerRadius::ZERO` |
| `Sense` | `HOVER`, `CLICK`, `DRAG` |
| `CursorIcon` | `Default`, `PointingHand`, `Text`, `Grab`, `Grabbing`, `NotAllowed`, `Help`, `Wait`, `Move` |
| `SliderClamping`, `SliderOrientation` | `SliderClamping::Never`, `Edits`, `Always`; `SliderOrientation::Horizontal`, `Vertical` |
| `Order`, `PopupCloseBehavior` | `Order::Background`, `Middle`, `Foreground`, `Tooltip`, `Debug`; `PopupCloseBehavior::CloseOnClick`, `CloseOnClickOutside`, `IgnoreClicks` |

Your own items (theme getters, helpers, custom widgets) are registered with `register_host_setup(|table| ..)`, which `bind_egui!` emits next to `EguiBackend`.

### egui limits

What does not work yet. Unless marked silent, each is a diagnostic at its line, and the view falls back to its last good version or to the compiled function; a silent one runs and differs from the compiled function.

- `&mut` forms the engine refuses, each with a message that says what to write instead: a `&mut` kept in data (a tuple, list, struct, `Some`, `Ok` or `Err`, `refs.push(x)`) or returned from a function (a function returning `&mut`, `&mut Self` included); reassigning a reference itself (`r = &mut other`); `get_mut`, `first_mut`, `last_mut` or `as_mut` kept as an `Option` or mapped (match or unwrap it instead); `iter_mut()` outside a `for` loop; `let s = &mut v[a..b]`; `rest @ ..` under `&mut`; a `&mut` name used in an `async` block; `std::mem::take` of a host value (use `std::mem::replace`); `*w = ..` where `w` holds a copy; a method that takes `self: Box<Self>`, `Rc`, `Arc` or `Pin`.
- A closure parameter without a type that was given `&mut x` cannot be destructured (`|(a, b)|`), bound to another name (`let w = v`, `match v { w => .. }`) or kept in data: write its type (`|v: &mut i64|`), and it can be bound to another name.
- A labeled block (`'a: { .. break 'a x .. }`) is a diagnostic; use a labeled `loop` that ends in `break`.
- Silent: integers carry no type. `255u8 + 1` is 256, `0usize - 1` is -1 (a length that goes below zero, `v.len() - 1` on an empty list, is a diagnostic), `wrapping_*` and shifts wrap at 64 bits. `checked_sub` and `saturating_sub` of two non-negative numbers subtract as unsigned unless the source shows a signed type at the call: `self.n.checked_sub(7)` with `n` at 3 is `None`; write `(self.n as i64).checked_sub(7)`. `as f32` keeps the `f64` value. See [Integers and floats](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md#integers-and-floats).
- Silent: a compound assignment to a string element whose right side is a call or a block (`names[i] += next(&mut i)`) reads the index after the right side ran; Rust reads it before. Compute the right side first.
- A bare `Some(..)` is always `Option::Some`, also where a `use E::*` brings in a variant `E::Some` of your own; write `E::Some(..)`.
- Iterator methods and `collect` on an integer range build its numbers as a list: `(0..1_000_000_000).take(3)` is a diagnostic past `EvalLimits::max_collection_len` (16,384 by default). `for` over a range, and a range kept or handed to a widget, are not built.
- List methods other than those under [Supported Rust Subset](#supported-rust-subset-in-interpreted-mode) (`sort_unstable`, `append`, `split_off`, ..) are unknown methods, and so are `Box::new` and `drop`. Items (`fn`, `struct`, ..) inside a view are not supported.
- Nesting is bounded by `EvalLimits::max_call_depth` (64): each helper call and each container closure counts, so a helper that nests itself through `ui.scope(|ui| ..)` ran 8 levels deep and stopped at 10 with the default limits.
- Silent: a negative integer id salt (`ui.push_id(-1, ..)`, `Grid::new(n)`) is hashed as an `i32`, the type of an unsuffixed literal; a negative `i8`, `i16`, `i64` or `isize` salt gets another id than compiled. The bridge prints a note the first time it sees one.
- Integer and float places are edited at `i64` and `f64`: a widget over a `u8` or `f32` field can reach values the field cannot hold (see [Numbers in places](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md#numbers-in-places)).
- `ui.columns`, `ui.data_mut` and `ctx.data_mut` (use `hot_state`), `Tooltip::for_widget`, painting (`ui.painter()`, `Painter`, `Shape`), the clipboard and `open_url` are not bound.
- `hot_state` values live per context and per thread: a context whose frames move to another thread starts there from the `init` values, and the bridge prints a note to stderr the first time.

## What Not to Annotate

Keep `#[hot_ui]` on declarative panels, cards, headers, sidebars, modals, and screens. Do **not** annotate 60–120 FPS imperative `Element::paint` loops, canvas geometry painters, or text/glyph run layouters — pass those through `HotSlots` instead. In egui, keep custom painting (`ui.painter()`, `Painter`, `Shape`) in compiled functions and call them from the view's caller; the bridge does not bind the painter.

## More

- [`docs/GUIDE.md`](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md): choosing props, actions, slots and keyed state, egui views, how last-known-good recovery behaves, limits, how the engine is checked against rustc, async callbacks, embedding the engine and the wire codec.
- [`CHANGELOG.md`](https://github.com/Jccorzo/hot-ui/blob/main/CHANGELOG.md), including the breaking changes and how to move from 0.1

`hot-ui` needs Rust 1.94 or later. egui 0.38 needs Rust 1.95, so an egui app does too.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/Jccorzo/hot-ui/blob/main/LICENSE-APACHE) or [MIT license](https://github.com/Jccorzo/hot-ui/blob/main/LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
