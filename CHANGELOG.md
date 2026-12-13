# Changelog

## Unreleased

- `bind_gpui_kit!` binds more `gpui-kit` widgets: `Switch`, `Radio`, `RadioGroup`, `Toggle`, `ToggleGroup`, `ButtonGroup`, `TabBar`, `Tab`, `Badge`, `Tag`, `Spinner`, `Skeleton`, `Kbd` (with `Keystroke::parse`), `Label`, `Separator`, `Progress`, `ProgressCircle`, `Avatar`, `Popover`, context menus (`PopupMenuItem`), `Dialog`, `AlertDialog`, `Notification`, and the window helpers `open_dialog`, `open_alert_dialog`, `push_notification`, `close_dialog`, `close_all_dialogs`, `has_active_dialog` and `clear_notifications`.
- Every kit widget takes the methods of the traits it implements (`Styled`, `ParentElement`, `Sizable`, `Disableable`, `Selectable`, the variant traits), so `Button` and `Checkbox` gain methods such as `tooltip_show_delay`, `tab_index` and `indeterminate`, and `Alert` gains `success`, `warning`, `error`, `icon`, `banner` and `on_close`.
- Typed callback payloads (`&bool`, `&usize`, `&Vec<usize>`, `&Vec<bool>`) reach interpreted closures, written as `|value, ..| *value` or `|&value, ..|`.
- Element ids accept runtime strings and `ElementId::Integer` / `ElementId::NamedInteger`; a negative integer id is now a diagnostic instead of a wrapped id.
- A boolean argument such as `.disabled(..)` or `.checked(..)` that is not a bool is now a diagnostic instead of a silent default.
- "Did you mean" hints include the kit's method and function names.
- `bind_gpui!` and `bind_gpui_kit!` are generated from smaller parts; the call sites do not change.

## 0.1.0

First release.

- `#[hot_ui]`: compiled as written without the `dev` feature; with it, reparsed and interpreted after each save.
- `#[derive(HotValue)]`, `#[derive(HotAction)]`, `#[derive(HotWidget)]`, `bind_gpui!` and `bind_gpui_kit!`.
- `HotSlots` for stateful child elements, `window.use_keyed_state` for view-local state.
- Last-known-good recovery with `file:line:col` diagnostics and typo suggestions.
- A debounced file watcher that wakes unfocused windows.
