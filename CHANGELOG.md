# Changelog

## Unreleased

### Breaking

- `#[hot_ui]` functions run on the bytecode VM; the tree-walking interpreter is gone. Removed with it: the `eval` module (`eval_fn`, `eval_fn_in_scope` and their helpers), `registry::set_engine`, `registry::engine`, `registry::EngineKind`, and the `HOT_UI_ENGINE` environment variable.
- `HotClosure` holds a VM closure; its tree-walker variant is gone.
- `bind_gpui!`, `bind_gpui_kit!` and `#[derive(HotWidget)]` need the `vm` feature of `hot-ui` (or `hot-ui-macros`), which `dev` includes. The generated code calls `hot_ui::invoke_event_closure`; `dispatch::invoke_event_closure` is now a re-export of it.
- Watched files declare their structs, enums and type aliases to the engine, so a view can build a struct declared in its own file; reading a field that compiled props do not have asks for a recompile instead of reporting an unknown field.
- An endless `loop` reports the fuel limit at the `loop` keyword.
- `types::FieldDef::name` and `types::VariantDef::name` are `Arc<str>` (were `Rc<str>`), so declarations read on the watcher thread can be declared on the UI thread.

### Added

- New `vm` feature: a bytecode compiler and VM, with `HotEngine` to embed it (modules from source text, declared structs, enums, aliases and `impl` blocks, cross-module calls, `CompileConfig::sandboxed`, versioned types with `TypeRegistry` and `migrate_value`, a disassembler). It has no file, thread or clock access and builds for `wasm32-unknown-unknown`. `dev` now includes `vm`; the default build is unchanged.
- `hot-ui-macros` has features of its own: `vm` (the GPUI bridge macros and `HotWidget`) and `dev` (adds `#[hot_ui]` registry dispatch and the watcher glue). `hot-ui/vm` and `hot-ui/dev` turn them on.
- Keyed state survives a reload that changes its struct: it is migrated field by field by name on its first read, or reset to its initializer with a diagnostic when it cannot follow the new type.
- Upserts and file reloads parse and lower only the top-level items whose text changed (or whose line moved).
- `UiBackend::node_method_in_place` lets a backend apply element methods without moving the element; the generated GPUI bridge implements it for `Styled` methods and `child`/`children`. `HotCustomNode::apply_method_in_place` does the same for custom nodes, and `register_node_transition_for` scopes a node transition to the methods it intercepts (`HotScopedTransition`).
- `vm::stats` counts in-place element calls, by-value element calls, field cache hits and fused style calls per thread, for benchmarks.
- A faster host-call interface for backends: `UiBackend::method_id` and `fn_id` name a method or function by an integer id once per call site, and `node_call` and `fn_call` read the arguments where the VM holds them (`Args`, `NodeCall`). Each defaults to the `Vec<RtVal>` methods, and `HostTable` functions keep their `Vec<RtVal>` signatures; `HostTable::stamp` tells call sites when the table changed. The generated GPUI bridge implements the fast path for every builder method of `div`s and stateful `div`s and for the core constructors (`div`, `h_flex`, `v_flex`, `px`, `rems`, `relative`), and gains `apply_interactive_method_args` and `apply_stateful_method_args`.
- Style fusion: a run of builder calls with literal arguments is applied in one backend call when the backend folds it (`UiBackend::style_op`, `UiBackend::apply_style_batch`, `StyleBatch`, `StyleOp`; `HotCustomNode::style_mut` for custom nodes). The GPUI bridge folds every `Styled` method.
- `FileScope` records the types, aliases and `use` paths of its file (`types`, `aliases`, `uses`); `types::TypeDecl` is a declaration read from source.

### Changed

- `EvalLimits::max_heap_bytes` (default 64 MiB) bounds the bytes one VM run allocates; exceeding it is `HotEvalError::HeapLimitExceeded`.
- Interpreting all 14 views of the MERIDIAN showcase costs about 0.37 ms per 1440x900 frame over the compiled build, down from 0.9 ms: builder methods and core constructors are dispatched by id with their arguments read in place, values of `#[derive(HotValue)]` types share one shape per type (so their field reads hit the inline cache and their field names are not allocated per value), closures keep their captures as stack slots, path and method lookups no longer build string keys, and runs of literal style calls are fused.
- Integer overflow in `+`, `-`, `*`, `/`, `%`, `<<`, `>>` and unary `-` is a diagnostic instead of wrapping, on both engines. Integer `as` casts truncate to the target width (`300 as u8` is 44), and float casts saturate.
- `str::split` takes a `char` pattern.
- Reading a variable whose value was moved (an element under construction used twice) is reported as "use of moved value" instead of an unknown variable.
- `StructVal` has a private field (its shape); build one with `StructVal::new` or `HotVal::new_struct`. `HotDiagnostic`, `Span`, `BinOp`, `levenshtein` and `closest_match` move to the `diag` module and are re-exported where they were.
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
