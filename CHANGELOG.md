# Changelog

## Unreleased

- `bind_gpui_kit!` binds more `gpui-kit` widgets: `Switch`, `Radio`, `RadioGroup`, `Toggle`, `ToggleGroup`, `ButtonGroup`, `TabBar`, `Tab`, `Badge`, `Tag`, `Spinner`, `Skeleton`, `Kbd` (with `Keystroke::parse`), `Label`, `Separator`, `Progress`, `ProgressCircle`, `Avatar`, `Popover`, context menus (`PopupMenuItem`), `Dialog`, `AlertDialog`, `Notification`, and the window helpers `open_dialog`, `open_alert_dialog`, `push_notification`, `close_dialog`, `close_all_dialogs`, `has_active_dialog` and `clear_notifications`.
- Every kit widget takes the methods of the traits it implements (`Styled`, `ParentElement`, `Sizable`, `Disableable`, `Selectable`, the variant traits), so `Button` and `Checkbox` gain methods such as `tooltip_show_delay`, `tab_index` and `indeterminate`, and `Alert` gains `success`, `warning`, `error`, `icon`, `banner` and `on_close`.
- Typed callback payloads (`&bool`, `&usize`, `&Vec<usize>`, `&Vec<bool>`) reach interpreted closures, written as `|value, ..| *value` or `|&value, ..|`.
- Element ids accept runtime strings and `ElementId::Integer` / `ElementId::NamedInteger`; a negative integer id is now a diagnostic instead of a wrapped id.
- A boolean argument such as `.disabled(..)` or `.checked(..)` that is not a bool is now a diagnostic instead of a silent default.
- "Did you mean" hints include the kit's method and function names.
- `bind_gpui!` and `bind_gpui_kit!` are generated from smaller parts; the call sites do not change.
- Interpreted views call the unannotated functions, the associated functions of inherent `impl` blocks (`Type::name(..)`, `Self::name(..)`) and the consts (`NAME`, `Type::NAME`, `Self::NAME`) of their own file. A save swaps the whole file in at once (`FileScope`). A helper the interpreter cannot run fails only where it is called, with a diagnostic that names it and the reason.
- Helper parameters take `&`, `&mut` and patterns; a `&mut` argument writes back to the caller's variable. `ParamIr` gains `by_mut_ref`.
- Consts fold literal arithmetic on save; a const cycle is a diagnostic at the use instead of a stack overflow. A `match` arm that names a const compares against it instead of binding a new variable.
- `EvalLimits` (`max_render_ops`, `max_callback_ops`, `max_call_depth`, `max_collection_len`, `max_string_bytes`) bounds every interpreted run; set it with `HotRegistry::set_limits` or `WatchConfig::limits`. Exceeding a limit is a `HotEvalError` reported as a diagnostic with its location; the view falls back to the last version that rendered. These replace the fixed loop and call-depth caps, which silently truncated long ranges.
- Deep recursion in a debug build is reported as the call-depth limit instead of overflowing the thread's stack.
- `String::repeat` works in interpreted views.

## 0.1.0

First release.

- `#[hot_ui]`: compiled as written without the `dev` feature; with it, reparsed and interpreted after each save.
- `#[derive(HotValue)]`, `#[derive(HotAction)]`, `#[derive(HotWidget)]`, `bind_gpui!` and `bind_gpui_kit!`.
- `HotSlots` for stateful child elements, `window.use_keyed_state` for view-local state.
- Last-known-good recovery with `file:line:col` diagnostics and typo suggestions.
- A debounced file watcher that wakes unfocused windows.
