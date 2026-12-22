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
//
// Scope and lifetime match egui's memory, as without the engine: each context has its own
// values (the map is keyed by a token kept in the context's memory, `HotStateScope`), a value
// stays while its context's memory does (like egui's temporary data, an id no longer used is
// not forgotten), and the values of a context are freed once its memory is dropped (or
// cleared). A context used from two threads has a store on each (a `HotVal` cannot cross
// threads): the second thread starts from the `init` values, and the bridge says so once.

/// The token a context's memory keeps (under [`hot_state_scope_id`]) to name its values in
/// this thread's map, with the thread that made it. When the memory goes, so does the token,
/// and the map forgets the values.
#[derive(Clone)]
pub struct HotStateScope(::std::sync::Arc<::std::thread::ThreadId>);

/// Where a context's memory keeps its [`HotStateScope`].
pub fn hot_state_scope_id() -> __egui::Id {
    __egui::Id::unique("hot_ui::hot_state scope")
}

::std::thread_local! {
    static HOT_EGUI_STATE: ::std::cell::RefCell<
        ::std::vec::Vec<(
            ::std::sync::Weak<::std::thread::ThreadId>,
            ::std::collections::HashMap<__egui::Id, hot_ui::HotVal>,
        )>,
    > = const { ::std::cell::RefCell::new(::std::vec::Vec::new()) };
}

/// Runs `f` on the values `ctx` keeps on this thread.
fn hot_state_in<R>(
    ctx: &__egui::Context,
    f: impl ::std::ops::FnOnce(&mut ::std::collections::HashMap<__egui::Id, hot_ui::HotVal>) -> R,
) -> R {
    let scope = ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with::<HotStateScope>(hot_state_scope_id(), || {
            HotStateScope(::std::sync::Arc::new(::std::thread::current().id()))
        })
        .clone()
    });
    HOT_EGUI_STATE.with(|m| {
        let mut m = m.borrow_mut();
        let at = m
            .iter()
            .position(|(w, _)| ::std::ptr::eq(w.as_ptr(), ::std::sync::Arc::as_ptr(&scope.0)));
        let at = match at {
            ::std::option::Option::Some(at) => at,
            ::std::option::Option::None => {
                if *scope.0 != ::std::thread::current().id() {
                    hot_warn_other_thread();
                }
                // A context seen for the first time: forget those that are gone.
                m.retain(|(w, _)| w.strong_count() > 0);
                m.push((
                    ::std::sync::Arc::downgrade(&scope.0),
                    ::std::collections::HashMap::new(),
                ));
                m.len() - 1
            }
        };
        f(&mut m[at].1)
    })
}

/// Says once that a context's values stay on the thread that kept them.
fn hot_warn_other_thread() {
    static WARNED: ::std::sync::Once = ::std::sync::Once::new();
    WARNED.call_once(|| {
        ::std::eprintln!(
            "hot-ui: `hot_state` values stay on the thread that kept them: this context now runs \
             on another thread, where its values start from their `init` (run a context's frames \
             on one thread to keep them)"
        );
    });
}

/// The value kept under `key` in `ui`'s id scope, or `init` (which is then kept).
pub fn hot_state<T>(ui: &__egui::Ui, key: impl ::std::hash::Hash + ::std::fmt::Debug, init: T) -> T
where
    T: hot_ui::HotValue + ::std::clone::Clone + ::std::marker::Send + ::std::marker::Sync + 'static,
{
    let id = ui.make_persistent_id(key);
    // Converted with no borrow held: `from_hot` and `to_hot` are the app's code.
    let stored = hot_state_in(ui.ctx(), |m| m.get(&id).cloned());
    if let ::std::option::Option::Some(t) = stored.as_ref().and_then(T::from_hot) {
        return t;
    }
    let value = init.to_hot();
    hot_state_in(ui.ctx(), |m| m.insert(id, value));
    init
}

/// Keeps `value` under `key` in `ui`'s id scope.
pub fn set_hot_state<T>(ui: &__egui::Ui, key: impl ::std::hash::Hash + ::std::fmt::Debug, value: T)
where
    T: hot_ui::HotValue + ::std::clone::Clone + ::std::marker::Send + ::std::marker::Sync + 'static,
{
    let id = ui.make_persistent_id(key);
    let value = value.to_hot();
    hot_state_in(ui.ctx(), |m| m.insert(id, value));
}

/// How many values `hot_state` keeps on this thread, over the contexts still alive.
pub fn hot_state_len() -> usize {
    HOT_EGUI_STATE.with(|m| {
        m.borrow()
            .iter()
            .filter(|(w, _)| w.strong_count() > 0)
            .map(|(_, v)| v.len())
            .sum()
    })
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
    hot_state_in(ui.ctx(), |m| {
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
