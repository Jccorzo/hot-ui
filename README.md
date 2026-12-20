# `hot-ui`

[![crates.io](https://img.shields.io/crates/v/hot-ui.svg)](https://crates.io/crates/hot-ui)
[![docs.rs](https://docs.rs/hot-ui/badge.svg)](https://docs.rs/hot-ui)
[![CI](https://github.com/Jccorzo/hot-ui/actions/workflows/ci.yml/badge.svg)](https://github.com/Jccorzo/hot-ui/actions/workflows/ci.yml)

**Zero-GPUI-dependency, dual-mode Rust UI interpreter for GPUI applications.**

Edit a `#[hot_ui]` view function in your Rust editor, hit Save, and watch your live GPUI window repaint in `< 5 ms` — without recompiling, without losing text-input focus, and without dropping ephemeral local UI state.

In production builds (when `dev` is off), `#[hot_ui]` compiles away completely to the untouched native Rust function.

## Why "Bring Your Own GPUI"?

GPUI has multiple distributions and pinned versions (`gpui`, `gpui-pre`, `gpui-fast`, `gpui-kit`). `hot-ui` and `hot-ui-macros` depend on **zero** GPUI crates. Instead, your application crate calls `hot_ui::bind_gpui!(gpui);` once to generate a local backend bound directly to your exact GPUI version.

## Features

- **Dual-mode `#[hot_ui]`:** Native compiled code when `not(feature = "dev")` (and while `generation == 0`); after a save under `feature = "dev"`, compiled to bytecode and run on the VM, with a `#[cold]` shadow function keeping `rust-analyzer` autocomplete, hover types, and `rustc` checks 100% active.
- **Stateful child preservation (`HotSlots`):** Pass live `Input`, `Editor`, or child `Entity<V>` views through named slots (`slots.take("url_input")` / `slots.try_take("url_input")`) so typed text and focus survive layout reloads.
- **Zero-compile local state (`window.use_keyed_state`):** Store ephemeral toggles and counters in GPUI's `Window` state table via a universal `Entity<HotVal>` carrier — live counts survive hot reloads, and brand-new `use_keyed_state` variables work without recompiling.
- **Last-Known-Good (LKG) fault recovery:** Half-typed syntax (`div().gap_2(`) or method typos (`.gap_22()`) never panic or flash blank; the previous valid frame stays rendered while stderr and `hot_ui::latest_diagnostic()` report the exact `file:line:col` with Levenshtein `"Did you mean '.gap_2()'?"` suggestions.
- **Atomic-save watcher + unfocused window refresh:** Watches parent `src/` and `examples/` directories recursively with a 20 ms per-path debounce window and wakes GPUI's foreground event loop via an async wake channel so saving in an external editor repaints unfocused windows immediately.
- **Embeddable bytecode engine (`vm` feature):** `HotEngine` compiles modules given as source text (structs, enums, `impl` blocks, consts, cross-module `use` and `crate::`/`super::` paths over a module tree named like a crate's) to bytecode and runs them on any backend under fuel, depth, size and heap limits, optionally sandboxed; it has no file, thread or clock access and builds for `wasm32-unknown-unknown`. The same engine runs `#[hot_ui]` views; a save re-parses only the items whose text changed. See [Embedding the engine](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md#embedding-the-engine).
- **Async callbacks:** `cx.spawn(async move |cx| ..).detach()` and `window.spawn(cx, ..)` in an interpreted callback, with `async fn`, `async` blocks and `.await` interpreted too. A task keeps the version of the file it started in, and every step gets its own fuel. See [Async callbacks](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md#async-callbacks).
- **Wire codec (`wire` feature):** values of types declared in interpreted code to and from postcard bytes and JSON, byte for byte what a compiled `#[derive(Serialize, Deserialize)]` type produces, with bounded decoding of untrusted input. See [The wire codec](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md#the-wire-codec-wire-feature).
- **Values that outlive a reload:** keyed state whose struct changed is migrated field by field by name, or reset with a diagnostic when it cannot follow.
- **Safe by construction:** `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`.

## Cargo features

| Feature | What it adds | Dependencies |
|---|---|---|
| default | `#[hot_ui]`, `HotValue`, `HotAction`, `HotSlots`, `HotCallback`; views are plain compiled Rust | `hot-ui-macros` only |
| `vm` | the bytecode compiler and VM (`HotEngine`), run limits (`EvalLimits`), async tasks, the GPUI bridge macros `bind_gpui!` / `bind_gpui_kit!` and `#[derive(HotWidget)]`; no files, threads or clock, builds for `wasm32-unknown-unknown`, `aarch64-apple-ios` and `aarch64-linux-android` | `syn`, `proc-macro2`, `quote`, `rustc-hash` |
| `wire` | `vm` plus the postcard and JSON codec for declared types | adds `postcard`, `serde`, `serde_json` |
| `dev` | `vm` plus the file watcher and `#[hot_ui]` dispatch to the reloaded source | adds `notify` |

Turn `dev` on only in development builds (for example through a `hot-ui` feature of your app). `vm` alone embeds the engine in a release build without the watcher: modules given as source text, run on your backend under limits, optionally sandboxed ([Embedding the engine](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md#embedding-the-engine)).

## Showcase and benchmarks

[`examples/meridian`](https://github.com/Jccorzo/hot-ui/blob/main/examples/meridian) is a full GPUI app (an orbital telemetry studio built on `gpui-kit`) with 15 `#[hot_ui]` views. Its benchmark measures a one-line spacing edit in a 1,020-line view on an Apple Silicon Mac:

| Workflow | Median |
|---|---:|
| `cargo build`, incremental dev profile | 8.02 s |
| `cargo build --release`, incremental | 12.02 s |
| `hot-ui` reload of the edited view | **5.00 ms** |
| `hot-theme.json` theme reload | **2.63 ms** |

Interpreting all 14 views costs about 0.37 ms more per 1440×900 frame than the compiled build (2.85 ms against 2.49 ms; the first version of this VM cost 0.9 ms more, and the tree-walking interpreter it replaced 2.0 ms); release builds have no interpreter at all. On a generated 1,000-line module of 96 functions, re-upserting after a one-function edit takes about 0.13 ms in a release build (measured 2026-12-13) (`crates/hot-ui/tests/vm_bench.rs`). The cargo timings are from the run of 2026-12-11. Full tables are in [`benchmarks/RESULTS.md`](https://github.com/Jccorzo/hot-ui/blob/main/examples/meridian/benchmarks/RESULTS.md), and [`scripts/run_benchmarks.sh`](https://github.com/Jccorzo/hot-ui/blob/main/examples/meridian/scripts/run_benchmarks.sh) reproduces them.

## Quickstart

### 1. Add `hot-ui` to `Cargo.toml`

```toml
[dependencies]
hot-ui = "0.2"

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

## Supported Rust Subset in Interpreted Mode

- `let` / `let mut`, tuple & struct destructuring, `*n += 1`, `*open = !*open`
- `if` / `else if` / `else`, `if let`, `match` (guards, OR-patterns `A | B`, struct/tuple/unit variants, `Some`/`None`, ranges, `_`)
- `for`, `while`, `loop`, `break`, `continue`, `return`, `?` on `Option`
- Iterator chains (`.iter()`, `.into_iter()`, `.enumerate()`, `.filter()`, `.filter_map()`, `.map()`, `.flat_map()`, `.take()`, `.skip()`, `.rev()`, `.zip()`, `.chain()`, `.any()`, `.all()`, `.find()`, `.fold()`, `.sum()`, `.collect()` into a `Vec<..>` or a `String`, named by a turbofish, the `let`'s type or the function's return type, through type aliases; another target, such as `Option<Vec<_>>` or a set, is a compile error)
- Live macros: `format!`, `println!`, `eprintln!`, `print!`, `eprint!`, `dbg!`, `vec!`, `matches!`, `panic!`
- Fluent GPUI builder chains (`.id(...)`, `.hover(|s| ...)`, `.active(|s| ...)`, `.when(...)`, `.when_some(...)`, `.map(...)`, `.on_click(...)`, `.on_mouse_down(...)`, `.child(...)`, `.children(...)`, `.role(...)`, `.aria_label(...)`)
- Calling sibling `#[hot_ui]` functions dynamically through `HotRegistry`
- Same-file helpers: plain functions, associated functions of inherent `impl` blocks (`Card::header(..)`, `Self::header(..)`), and `const` items (`GAP`, `Card::PAD`, `Self::PAD`), with `&`, `&mut` and pattern parameters; helpers return any value and may recurse
- `async fn`, `async` blocks and closures, `.await`, and `cx.spawn(async move |cx| ..).detach()` / `window.spawn(cx, ..)` in callbacks
- Every run is bounded by `EvalLimits` (operations per render and per callback, call depth, list and string sizes, bytes allocated); a run that trips one is a diagnostic and the last good frame stays. Integer overflow is a diagnostic and `as` casts truncate, as in a debug build of Rust
- Integers from `i64::MIN` to `u64::MAX`, so every `u64` and `usize` value is exact; a literal that does not fit its type is a diagnostic at the literal
- In an embedded engine, paths across modules as Rust resolves them: `crate::`, `self::`, `super::`, every form of `use` (groups, renames, `pub use`, globs), for functions, consts, types, enum variants and associated items
- Closure parameters by reference: `|checked, window, cx| .. *checked ..`, `|&checked, window, cx|`, `|ixs: &Vec<usize>, window, cx|`

## Supported `gpui-kit` widgets

`bind_gpui_kit!` lets interpreted views build these `gpui-kit` widgets with the kit's own constructors and builder methods. Each widget also takes the methods of the traits it implements (`Styled`, `ParentElement`, `Sizable`, `Disableable`, `Selectable`, `ButtonVariants`, `ToggleVariants`, and the interactive and stateful element methods).

| Area | Widgets | Callback payload |
|---|---|---|
| Inputs | `Button`, `ButtonGroup`, `Checkbox`, `Switch`, `Radio`, `RadioGroup`, `Toggle`, `ToggleGroup` | `Switch`, `Radio`, `Checkbox`, `Toggle`: `&bool`; `RadioGroup`: `&usize`; `ButtonGroup`: `&Vec<usize>`; `ToggleGroup`: `&Vec<bool>` |
| Navigation | `TabBar`, `Tab` | `TabBar`: `&usize` |
| Display | `Icon` (from your own icon type), `Label`, `Badge`, `Tag`, `Kbd` with `Keystroke::parse`, `Separator`, `Spinner`, `Skeleton`, `Progress`, `ProgressCircle`, `Avatar`, `Alert`, `StatusBar` | |
| Overlays | `Popover`, `.tooltip(..)` (a string or `\|window, cx\| Tooltip::new(..).build(window, cx)`), `.context_menu(..)` with `PopupMenuItem`, `DialogFooter`, and through `window.open_dialog`, `window.open_alert_dialog` and `window.push_notification`: `Dialog`, `AlertDialog`, `Notification` | `Popover::on_open_change`: `&bool` |

Element ids take the same forms as `impl Into<ElementId>`: a string literal, a runtime `String` or `SharedString`, a `usize`, or a `(name, index)` pair. A negative index is a diagnostic, not a wrapped id. [`docs/GUIDE.md`](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md#kit-widgets-in-interpreted-views) lists what interpreted views cannot do with them.

## What Not to Annotate

Keep `#[hot_ui]` on declarative panels, cards, headers, sidebars, modals, and screens. Do **not** annotate 60–120 FPS imperative `Element::paint` loops, canvas geometry painters, or text/glyph run layouters — pass those through `HotSlots` instead.

## More

- [`docs/GUIDE.md`](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md): choosing props, actions, slots and keyed state, how last-known-good recovery behaves, limits, async callbacks, embedding the engine and the wire codec.
- [`CHANGELOG.md`](https://github.com/Jccorzo/hot-ui/blob/main/CHANGELOG.md), including the breaking changes and how to move from 0.1

`hot-ui` needs Rust 1.94 or later.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/Jccorzo/hot-ui/blob/main/LICENSE-APACHE) or [MIT license](https://github.com/Jccorzo/hot-ui/blob/main/LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
