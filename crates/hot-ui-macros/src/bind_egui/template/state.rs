// State a view keeps between frames by key: `hot_state(ui, key, init)` and
// `set_hot_state(ui, key, value)`, one store for compiled and interpreted runs, so a counter
// survives a reload (compiled before, interpreted after, compiled again when the edit is
// undone).
//
// Why not egui's own memory (`ui.data_mut(|d| d.get_temp_mut_or::<T>(id, ..))`): an interpreted
// value is an `Rc`-based `hot_ui::HotVal`, and egui's `IdTypeMap` stores `Send + Sync` values
// only; and the engine does not hand a turbofish (`get_temp::<i64>`) to the backend, so an
// interpreted call could not name the Rust type to store either. Here, with the engine built
// in, both runs store the value as a `HotVal` in a thread-local map keyed by the `egui::Id`
// `ui.make_persistent_id(key)` gives (the same id in both runs): the compiled function
// converts through `HotValue` (`to_hot` to store, `from_hot` to read), so the types stay
// honest. A stored value of another type than the one asked for reads as absent: `init` is
// used and replaces it. Without the engine (`bind_egui!` without hot-ui's `vm` feature) the
// same two functions store the real `T` in egui's memory.

::std::thread_local! {
    static HOT_EGUI_STATE: ::std::cell::RefCell<
        ::std::collections::HashMap<__egui::Id, hot_ui::HotVal>,
    > = ::std::cell::RefCell::new(::std::collections::HashMap::new());
}

/// The value kept under `key` in `ui`'s id scope, or `init` (which is then kept).
pub fn hot_state<T>(ui: &__egui::Ui, key: impl ::std::hash::Hash + ::std::fmt::Debug, init: T) -> T
where
    T: hot_ui::HotValue + ::std::clone::Clone + ::std::marker::Send + ::std::marker::Sync + 'static,
{
    let id = ui.make_persistent_id(key);
    HOT_EGUI_STATE.with(|m| {
        let mut m = m.borrow_mut();
        if let ::std::option::Option::Some(t) = m.get(&id).and_then(T::from_hot) {
            return t;
        }
        m.insert(id, init.to_hot());
        init
    })
}

/// Keeps `value` under `key` in `ui`'s id scope.
pub fn set_hot_state<T>(ui: &__egui::Ui, key: impl ::std::hash::Hash + ::std::fmt::Debug, value: T)
where
    T: hot_ui::HotValue + ::std::clone::Clone + ::std::marker::Send + ::std::marker::Sync + 'static,
{
    let id = ui.make_persistent_id(key);
    HOT_EGUI_STATE.with(|m| m.borrow_mut().insert(id, value.to_hot()));
}

/// `hot_state(ui, key, init)` and `set_hot_state(ui, key, value)` called from interpreted code.
pub fn hot_state_call<S: ArgSource + ?Sized>(
    f: FnM,
    args: &S,
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<hot_ui::RtVal<EguiBackend>, ::std::string::String> {
    let c = f.name();
    hot_arity(args, c, 3)?;
    hot_expect_ui(args, c, 0)?;
    let salt = hot_salt(args, c, 1)?;
    let value = hot_arg(args, c, 2, "a value", |v| {
        ::std::option::Option::Some(v.clone())
    })?;
    let (ui, _, _) = hot_split_ctx(ctx, c)?;
    let id = ui.make_persistent_id(salt);
    HOT_EGUI_STATE.with(|m| {
        let mut m = m.borrow_mut();
        if f == FnM::HotState {
            if let ::std::option::Option::Some(v) = m.get(&id) {
                if hot_same_kind(v, &value) {
                    return ::std::result::Result::Ok(hot_data(v.clone()));
                }
            }
        }
        m.insert(id, value.clone());
        ::std::result::Result::Ok(hot_data(if f == FnM::HotState {
            value
        } else {
            hot_ui::HotVal::Unit
        }))
    })
}

/// Whether a stored value can stand for `init`: the same kind of value (and, for a struct or
/// an enum, the same type name), as `T::from_hot` would accept it compiled.
fn hot_same_kind(stored: &hot_ui::HotVal, init: &hot_ui::HotVal) -> bool {
    match (stored, init) {
        (hot_ui::HotVal::Struct(a), hot_ui::HotVal::Struct(b)) => a.name == b.name,
        (hot_ui::HotVal::Enum { ty: a, .. }, hot_ui::HotVal::Enum { ty: b, .. }) => {
            a == b || a.is_empty() || b.is_empty()
        }
        (hot_ui::HotVal::Opaque(a), hot_ui::HotVal::Opaque(b)) => {
            a.value_type_id() == b.value_type_id()
        }
        (a, b) => a.type_name() == b.type_name(),
    }
}

/// Forgets every value kept with `hot_state` on this thread.
pub fn clear_hot_state() {
    HOT_EGUI_STATE.with(|m| m.borrow_mut().clear());
}

/// The source of an engine module named `hot_egui` that forwards `hot_state` and
/// `set_hot_state` to the bridge. A view calls them as `crate::hot_egui::hot_state(..)`; the
/// `#[hot_ui]` registry hands such a path to the backend as it is, but a `HotEngine` with its
/// own module tree resolves `crate::hot_egui` among its modules: upsert this under the name
/// `hot_egui` there.
pub const HOT_EGUI_ENGINE_MODULE: &str = "\
pub fn hot_state<T>(ui: &mut egui::Ui, key: &str, init: T) -> T {
    __hot_egui_bridge::hot_state(ui, key, init)
}
pub fn set_hot_state<T>(ui: &mut egui::Ui, key: &str, value: T) {
    __hot_egui_bridge::set_hot_state(ui, key, value)
}
";
