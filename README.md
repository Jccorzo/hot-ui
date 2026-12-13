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

- **Dual-mode `#[hot_ui]`:** Native compiled code when `not(feature = "dev")` (and while `generation == 0`); AST-interpreted on disk edits under `feature = "dev"`, with a `#[cold]` shadow function keeping `rust-analyzer` autocomplete, hover types, and `rustc` checks 100% active.
- **Stateful child preservation (`HotSlots`):** Pass live `Input`, `Editor`, or child `Entity<V>` views through named slots (`slots.take("url_input")` / `slots.try_take("url_input")`) so typed text and focus survive layout reloads.
- **Zero-compile local state (`window.use_keyed_state`):** Store ephemeral toggles and counters in GPUI's `Window` state table via a universal `Entity<HotVal>` carrier — live counts survive hot reloads, and brand-new `use_keyed_state` variables work without recompiling.
- **Last-Known-Good (LKG) fault recovery:** Half-typed syntax (`div().gap_2(`) or method typos (`.gap_22()`) never panic or flash blank; the previous valid frame stays rendered while stderr and `hot_ui::latest_diagnostic()` report the exact `file:line:col` with Levenshtein `"Did you mean '.gap_2()'?"` suggestions.
- **Atomic-save watcher + unfocused window refresh:** Watches parent `src/` and `examples/` directories recursively with a 20 ms per-path debounce window and wakes GPUI's foreground event loop via an async wake channel so saving in an external editor repaints unfocused windows immediately.
- **Embeddable bytecode engine (`vm` feature):** `HotEngine` compiles modules given as source text (structs, enums, `impl` blocks, consts, cross-module `use`) to bytecode and runs them on any backend under fuel, depth, size and heap limits, optionally sandboxed; it has no file, thread or clock access and builds for `wasm32-unknown-unknown`. `HOT_UI_ENGINE=vm` runs `#[hot_ui]` views on it instead of the tree-walking interpreter. See [Embedding the engine](docs/GUIDE.md#embedding-the-engine).
- **Safe by construction:** `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`.

## Showcase and benchmarks

[`examples/meridian`](https://github.com/Jccorzo/hot-ui/blob/main/examples/meridian) is a full GPUI app (an orbital telemetry studio built on `gpui-kit`) with 15 `#[hot_ui]` views. Its benchmark measures a one-line spacing edit in a 1,020-line view on an Apple Silicon Mac:

| Workflow | Median |
|---|---:|
| `cargo build`, incremental dev profile | 8.02 s |
| `cargo build --release`, incremental | 12.02 s |
| `hot-ui` reload of the edited view | **4.66 ms** |
| `hot-theme.json` theme reload | **2.82 ms** |

Interpreting all 14 views costs about 2 ms more per 1440×900 frame than the compiled build (4.68 ms against 2.66 ms); release builds have no interpreter at all. Full tables are in [`benchmarks/RESULTS.md`](https://github.com/Jccorzo/hot-ui/blob/main/examples/meridian/benchmarks/RESULTS.md), and [`scripts/run_benchmarks.sh`](https://github.com/Jccorzo/hot-ui/blob/main/examples/meridian/scripts/run_benchmarks.sh) reproduces them.

## Quickstart

### 1. Add `hot-ui` to `Cargo.toml`

```toml
[dependencies]
hot-ui = "0.1"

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
- Iterator chains (`.iter()`, `.into_iter()`, `.enumerate()`, `.filter()`, `.filter_map()`, `.map()`, `.flat_map()`, `.take()`, `.skip()`, `.rev()`, `.zip()`, `.chain()`, `.any()`, `.all()`, `.find()`, `.fold()`, `.sum()`, `.collect::<Vec<_>>()`)
- Live macros: `format!`, `println!`, `eprintln!`, `print!`, `eprint!`, `dbg!`, `vec!`, `matches!`, `panic!`
- Fluent GPUI builder chains (`.id(...)`, `.hover(|s| ...)`, `.active(|s| ...)`, `.when(...)`, `.when_some(...)`, `.map(...)`, `.on_click(...)`, `.on_mouse_down(...)`, `.child(...)`, `.children(...)`, `.role(...)`, `.aria_label(...)`)
- Calling sibling `#[hot_ui]` functions dynamically through `HotRegistry`
- Same-file helpers: plain functions, associated functions of inherent `impl` blocks (`Card::header(..)`, `Self::header(..)`), and `const` items (`GAP`, `Card::PAD`, `Self::PAD`), with `&`, `&mut` and pattern parameters; helpers return any value and may recurse
- Every run is bounded by `EvalLimits` (operations per render and per callback, call depth, list and string sizes); a run that trips one is a diagnostic and the last good frame stays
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

- [`docs/GUIDE.md`](https://github.com/Jccorzo/hot-ui/blob/main/docs/GUIDE.md): choosing props, actions, slots and keyed state, and how last-known-good recovery behaves.
- [`CHANGELOG.md`](https://github.com/Jccorzo/hot-ui/blob/main/CHANGELOG.md)

`hot-ui` needs Rust 1.94 or later.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/Jccorzo/hot-ui/blob/main/LICENSE-APACHE) or [MIT license](https://github.com/Jccorzo/hot-ui/blob/main/LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
