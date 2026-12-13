# Writing `#[hot_ui]` views

This guide covers the choices you make once `hot-ui` is wired in (see the [README](../README.md) for setup). [`examples/meridian`](../examples/meridian) uses every pattern here.

## Keep the build modes apart

Put the interpreter behind a feature of your own, so default and release builds never compile it:

```toml
[dependencies]
hot-ui = "0.1"

[features]
hot-ui = ["hot-ui/dev"]
```

Keep all GPUI glue in one module (by convention `hot_bridge.rs`). It always exports `UiCallback<A>` and `UiSlots`, and only under the feature does it call `bind_gpui!`, register host items, and start the watcher. Test your UI in both modes: with the feature off, `#[hot_ui]` functions are the compiled code you ship.

## Props and actions, or keyed state

- **Props (`#[derive(HotValue)]`) and actions (`#[derive(HotAction)]`)** carry state your app or the parent view owns: data, form submission, navigation, settings. Build the `UiCallback` from `cx.weak_entity()` inside `Render::render`, so the closure is `'static` and never re-borrows the view that is rendering.
- **`window.use_keyed_state("key", cx, |_, _| init)`** holds state that belongs to the view alone: a collapsed section, a hover disclosure, a selected preview tab. Values survive reloads, and you can add a new `use_keyed_state` while the app runs.

## Keep stateful controls in slots

Inputs, editors, terminals and child `Entity<V>` views must stay owned by the parent view, or their focus, cursor and text reset on every reload. Pass them in through `UiSlots`:

```rust
let mut slots = UiSlots::new()
    .with("url_input", Input::new(&self.url_input).into_any_element())
    .with("name_input", Input::new(&self.name_input).into_any_element());
render_signup_card(&props, &mut slots, on_action, window, cx)
```

Place each slot anywhere in the view with `slots.take("url_input")` or `.when_some(slots.try_take("url_input"), |el, s| el.child(s))`. Moving a slot to another container and saving keeps the control's live state.

## Expose your own helpers

Anything a view calls besides GPUI builders (theme tokens, icon enums, shared helper functions, custom widgets) has to be registered with the interpreter in `register_host_setup`. Use `#[derive(HotWidget)]` plus `register_widget::<W>(table)` for widgets, and the `HostTable` registration methods for constants and functions. An unregistered call fails as a diagnostic, never as a panic.

## Kit widgets in interpreted views

With `bind_gpui_kit!`, an interpreted view builds `gpui-kit` widgets with the kit's own constructors and builder methods. The README lists the bound widgets. Each widget also takes the methods of the traits it implements, so `.small()`, `.disabled(..)`, `.selected(..)`, `.outline()`, `.child(..)` and the `Styled` methods work wherever the compiled code accepts them.

Callbacks receive the same payload types as compiled code, and both closure forms work:

```rust
Switch::new("armed")
    .checked(props.armed)
    .on_click(move |checked, window, cx| on_action.emit(Action::Armed(*checked), window, cx))

TabBar::new("tabs")
    .selected_index(props.tab)
    .children(tabs)
    .on_click(move |&ix, window, cx| on_tab.emit(Action::Tab(ix), window, cx))
```

`RadioGroup` and `TabBar` pass `&usize`, `ButtonGroup` passes `&Vec<usize>` and `ToggleGroup` passes `&Vec<bool>`. `Switch`, `Radio`, `Checkbox` and `Toggle` pass `&bool`.

Ids work as they do in compiled code: `"name"`, a runtime `String`, a `usize`, or `("name", ix)`. A negative number is an error, not an id.

Some things work differently when interpreted:

- `.context_menu(..)` needs an id on the element first (`div().id("rows").context_menu(..)`). Without one, the kit would key the menu by source location, which an interpreted view does not have, so the call is a diagnostic.
- Inside a context menu, `PopupMenu` takes `label`, `separator`, `link`, `item(PopupMenuItem::..)`, `min_w`, `max_w`, `max_h`, `scrollable` and `external_link_icon`. Menu items that dispatch GPUI actions or open submenus are not available; use `PopupMenuItem::new(..).on_click(..)`.
- `window.open_dialog`, `window.open_alert_dialog` and `window.push_notification` need the window to be opened through `gpui_kit::open_window`, which wraps it in the kit's `Root`. Without the `Root` the call is a diagnostic rather than a panic. Inside `Popover::content`, the state argument is `()`.
- A widget used as a value that is not an element (a `PopupMenu`, a `Notification`) renders as a bordered box that names the problem.

## When a save does not parse

If you save half-typed code (`div().gap_2(`) or a misspelled method (`.gap_22()`):

- The window keeps the last frame that rendered, with no panic and no blank frame.
- stderr prints one line with `file:line:col` and, for typos, a suggestion (`Did you mean '.gap_2()'?`).
- `hot_ui::latest_diagnostic()` and `hot_ui::status()` return the same information, for an on-screen indicator like MERIDIAN's corner pill.

Fixing the code and saving again clears the error.

## Live theme files

`WatchConfig::watch_extra_file` (or `hot_ui::watch_extra_file`) watches a non-Rust file, such as a JSON theme, next to your sources. Your wake handler receives the change event; parse the file on the GPUI main thread, apply it, and refresh the windows. Leave the old theme in place when the new file does not parse.

## What not to annotate

Use `#[hot_ui]` on declarative containers: panels, cards, headers, sidebars, modals, screens. Leave imperative `Element::paint` code, canvas painters and text layout compiled, and pass those surfaces in through slots.
