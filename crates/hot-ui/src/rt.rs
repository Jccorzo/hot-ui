//! The runtime library both engines share: methods on data, lists, options, strings and numbers,
//! slots, state, window and context; binary operators, casts and `format!` arguments.
//!
//! An engine provides a [`Runtime`] (its diagnostics, limit checks and closure calls) and gets the
//! same behaviour, the same messages and the same limits as the other.

use crate::backend::{Ctx, HotClosure, RtVal, UiBackend};
use crate::diag::{closest_match, BinOp, HotDiagnostic, Span};
use crate::fmtspec::FmtArg;
use crate::slots::HotSlots;
use crate::value::{EnumFields, HotVal, LocalStateHandle};
use std::rc::Rc;

/// Built-in method names included in Levenshtein typo suggestions alongside backend methods.
pub(crate) const BUILTIN_METHODS: &[&str] = &[
    "len",
    "is_empty",
    "contains",
    "starts_with",
    "ends_with",
    "trim",
    "trim_start",
    "trim_end",
    "to_string",
    "to_owned",
    "to_lowercase",
    "to_uppercase",
    "repeat",
    "as_str",
    "as_ref",
    "as_deref",
    "clone",
    "cloned",
    "copied",
    "into",
    "unwrap",
    "unwrap_or",
    "unwrap_or_else",
    "unwrap_or_default",
    "map_or",
    "map_or_else",
    "is_some",
    "is_none",
    "is_some_and",
    "is_none_or",
    "is_ok",
    "is_err",
    "ok",
    "err",
    "then",
    "then_some",
    "iter",
    "into_iter",
    "enumerate",
    "filter",
    "filter_map",
    "map",
    "flat_map",
    "flatten",
    "take",
    "skip",
    "rev",
    "zip",
    "chain",
    "any",
    "all",
    "find",
    "find_map",
    "position",
    "count",
    "fold",
    "sum",
    "collect",
    "join",
    "first",
    "last",
    "get",
    "push",
    "push_str",
    "pop",
    "extend",
    "retain",
    "sort_by_key",
    "split_once",
    "rsplit_once",
    "trim_end_matches",
    "eq_ignore_ascii_case",
    "wrapping_add",
    "wrapping_sub",
    "when",
    "when_some",
    "when_none",
    "emit",
    "read",
    "update",
    "notify",
    "use_keyed_state",
    "try_take",
    "take_indexed",
    "try_take_indexed",
];

/// The built-in methods every plain value has, structs and enums included: a method of one of
/// these names declared for a type must run instead (it is never quietly replaced by these).
pub(crate) const UNIVERSAL_METHODS: &[&str] = &[
    "clone",
    "cloned",
    "copied",
    "as_ref",
    "into",
    "to_string",
    "to_owned",
];

/// How a run stops early: with an error, or (in a spawned task) suspended on a host future.
pub(crate) enum Flow {
    Err(HotDiagnostic),
    /// A task's `.await` of a host future: the run stops with its frames where they are, to be
    /// resumed with the future's output (see `crate::vm::coro`).
    Suspend(crate::vm::coro::HostFuture),
}

pub(crate) type EResult<T> = Result<T, Flow>;

/// What the shared runtime library needs from the engine running it.
pub(crate) trait Runtime<'a, B: UiBackend> {
    /// The backend of the run.
    fn backend(&self) -> &'a B;
    /// The window and app context of the run.
    fn ctx(&mut self) -> Ctx<'_, B>;
    /// The slots the running view was given, when it was given any.
    fn slots(&mut self) -> Option<&mut HotSlots<B::Element>>;
    /// Whether `cx.notify()` ran since the flag was last reset.
    fn notified(&mut self) -> &mut bool;
    /// A diagnostic at `span` in the running file.
    fn diag(&self, span: Span, msg: impl Into<String>, hint: Option<String>) -> HotDiagnostic;
    /// Refuses a collection of `len` items when it is over the limit.
    fn check_len(&self, len: u128, span: Span) -> EResult<()>;
    /// Refuses a string of `len` bytes when it is over the limit.
    fn check_str(&self, len: u128, span: Span) -> EResult<()>;
    /// Runs a closure and also returns the final value of its first parameter (so
    /// `state.update(cx, |n, cx| { *n += 1; })` sees the change to `n`).
    fn invoke_closure_tracking_first(
        &mut self,
        closure: &HotClosure<B>,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<(RtVal<B>, Option<RtVal<B>>)>;

    /// Carries a keyed state's value over to the types the running module declares now:
    /// `Ok(None)` when it is current, `Ok(Some(new))` when it was migrated, `Err(why)` when it
    /// cannot be (see [`crate::types::TypeRegistry::migrate_checked`]).
    fn migrate_state(&self, value: &HotVal) -> Result<Option<HotVal>, String>;

    /// Records a diagnostic without failing the run.
    fn report(&self, diag: HotDiagnostic);

    /// Runs a closure value with `args`.
    fn call_rt_closure(
        &mut self,
        closure_val: RtVal<B>,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<RtVal<B>> {
        let RtVal::Closure(c) = closure_val else {
            return self.err(
                span,
                format!("expected closure, got {}", closure_val.kind_name()),
            );
        };
        Ok(self.invoke_closure_tracking_first(&c, args, span)?.0)
    }

    /// Fails at `span` with `msg`.
    fn err<T>(&self, span: Span, msg: impl Into<String>) -> EResult<T> {
        Err(Flow::Err(self.diag(span, msg, None)))
    }

    /// Fails at `span` with `msg` and a hint.
    fn err_hint<T>(&self, span: Span, msg: impl Into<String>, hint: Option<String>) -> EResult<T> {
        Err(Flow::Err(self.diag(span, msg, hint)))
    }

    /// A "did you mean" hint for an unknown method.
    fn method_hint(&self, typo: &str) -> Option<String> {
        let backend = self.backend();
        let backend_methods = backend.known_methods();
        let host_methods = backend.host().method_names();
        let candidates = backend_methods
            .iter()
            .copied()
            .chain(host_methods.iter().copied())
            .chain(BUILTIN_METHODS.iter().copied());
        closest_match(typo, candidates).map(|s| format!("Did you mean '.{s}()'?"))
    }
}

/// `Some`, `Ok`, `String::new`, `f32::from` and the other std constructors; gives the
/// arguments back when `segs` is not one of them.
pub(crate) fn eval_builtin_call<'a, B: UiBackend, R: Runtime<'a, B> + ?Sized>(
    rt: &mut R,
    segs: &[String],
    args: Vec<RtVal<B>>,
    span: Span,
) -> EResult<Result<RtVal<B>, Vec<RtVal<B>>>> {
    let last = segs.last().map(String::as_str).unwrap_or("");
    // Built-in constructors & std helpers.
    if (segs.len() == 1 && last == "Some")
        || (segs.len() == 2 && segs[0] == "Option" && last == "Some")
    {
        let v = args
            .into_iter()
            .next()
            .ok_or_else(|| Flow::Err(rt.diag(span, "`Some` expects 1 argument", None)))?;
        return Ok(Ok(pack_opt(Some(v))));
    }
    if (segs.len() == 1 && (last == "Ok" || last == "Err"))
        || (segs.len() == 2 && segs[0] == "Result" && (last == "Ok" || last == "Err"))
    {
        let v = args
            .into_iter()
            .next()
            .ok_or_else(|| Flow::Err(rt.diag(span, format!("`{last}` expects 1 argument"), None)))?
            .into_hot()
            .map_err(|o| {
                Flow::Err(rt.diag(
                    span,
                    format!("`{last}` expects plain data, got {}", o.kind_name()),
                    None,
                ))
            })?;
        return Ok(Ok(RtVal::Data(HotVal::Enum {
            ty: Rc::from("Result"),
            variant: Rc::from(last),
            fields: EnumFields::Tuple(vec![v]),
        })));
    }
    if segs.len() == 2 && segs[0] == "String" && last == "new" {
        return Ok(Ok(RtVal::Data(HotVal::str(""))));
    }
    if segs.len() == 2 && segs[0] == "String" && last == "from" {
        let s = args
            .first()
            .and_then(RtVal::as_str)
            .unwrap_or("")
            .to_string();
        return Ok(Ok(RtVal::Data(HotVal::str(s))));
    }
    if segs.len() == 2 && segs[0] == "Vec" && last == "new" {
        return Ok(Ok(RtVal::Data(HotVal::list(Vec::new()))));
    }
    if segs.len() == 2 && segs[0] == "Default" && last == "default" {
        return Ok(Ok(RtVal::Data(HotVal::Unit)));
    }
    if segs.len() == 2 && last == "from" {
        match segs[0].as_str() {
            "f32" | "f64" => {
                let v = args
                    .first()
                    .and_then(RtVal::as_hot)
                    .ok_or_else(|| Flow::Err(rt.diag(span, "`f32::from` expects a value", None)))?;
                let f = match v {
                    HotVal::Bool(b) => f64::from(u8::from(*b)),
                    other => other.as_float().ok_or_else(|| {
                        Flow::Err(rt.diag(
                            span,
                            format!("cannot convert {} to float", other.type_name()),
                            None,
                        ))
                    })?,
                };
                return Ok(Ok(RtVal::Data(HotVal::Float(f))));
            }
            "usize" | "isize" | "u8" | "u16" | "u32" | "u64" | "i8" | "i16" | "i32" | "i64" => {
                let v = args.first().and_then(RtVal::as_hot).ok_or_else(|| {
                    Flow::Err(rt.diag(span, format!("`{}::from` expects a value", segs[0]), None))
                })?;
                let i = match v {
                    HotVal::Int(n) => *n,
                    HotVal::Bool(b) => i64::from(*b),
                    HotVal::Char(c) => i64::from(*c as u32),
                    other => {
                        return rt.err(
                            span,
                            format!("cannot convert {} to {}", other.type_name(), segs[0]),
                        );
                    }
                };
                return Ok(Ok(RtVal::Data(HotVal::Int(i))));
            }
            _ => {}
        }
    }

    Ok(Err(args))
}

#[inline(never)]
pub(crate) fn ctor_call<'a, B: UiBackend, R: Runtime<'a, B> + ?Sized>(
    rt: &mut R,
    segs: &[String],
    args: Vec<RtVal<B>>,
    span: Span,
) -> EResult<RtVal<B>> {
    let last = segs.last().map(String::as_str).unwrap_or("");
    if last.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
        let ty = if segs.len() >= 2 {
            segs[segs.len() - 2].as_str()
        } else {
            ""
        };
        let mut hot_args = Vec::with_capacity(args.len());
        for a in args {
            hot_args.push(a.into_hot().map_err(|o| {
                Flow::Err(rt.diag(
                    span,
                    format!("enum variant `{last}` expects data, got {}", o.kind_name()),
                    None,
                ))
            })?);
        }
        return Ok(RtVal::Data(HotVal::Enum {
            ty: Rc::from(ty),
            variant: Rc::from(last),
            fields: EnumFields::Tuple(hot_args),
        }));
    }
    let backend = rt.backend();
    let mut ctx = rt.ctx();
    match backend.call_fn(segs, args, &mut ctx) {
        Ok(Some(v)) => Ok(v),
        Ok(None) => {
            let joined = segs.join("::");
            let hint = fn_hint(rt, &joined);
            rt.err_hint(span, format!("unknown function `{joined}`"), hint)
        }
        Err(m) => rt.err(span, m),
    }
}

pub(crate) fn fn_hint<'a, B: UiBackend, R: Runtime<'a, B> + ?Sized>(
    rt: &R,
    typo: &str,
) -> Option<String> {
    let backend_fns = rt.backend().known_fns();
    let host_fns = rt.backend().host().function_names();
    let candidates = backend_fns
        .iter()
        .copied()
        .chain(host_fns.iter().map(String::as_str));
    closest_match(typo, candidates).map(|s| format!("Did you mean `{s}(...)`?"))
}

/// Calls a closure from outside a run (an event handler, a `.hover` style closure) on the engine
/// that created it.
pub(crate) fn call_closure_any<B: UiBackend>(
    backend: &B,
    closure: &HotClosure<B>,
    args: Vec<RtVal<B>>,
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Result<RtVal<B>, String> {
    crate::vm::call_closure(backend, closure, args, window, cx)
}

pub(crate) fn eval_slots_method<'a, B: UiBackend, R: Runtime<'a, B> + ?Sized>(
    rt: &mut R,
    method: &str,
    args: Vec<RtVal<B>>,
    span: Span,
) -> EResult<RtVal<B>> {
    let name = args.first().and_then(RtVal::as_str).map(str::to_string);
    match method {
        "take" => {
            let key =
                name.ok_or_else(|| Flow::Err(rt.diag(span, "`.take(name)` expects &str", None)))?;
            let taken = match rt.slots() {
                Some(slots) => match slots.try_take(&key) {
                    Some(el) => Some(el),
                    None => {
                        eprintln!("[hot-ui] {}", slots.missing_message(&key));
                        None
                    }
                },
                None => {
                    return rt.err(
                        span,
                        "cannot access `slots` outside render (e.g. inside an event handler)",
                    );
                }
            };
            match taken {
                Some(el) => Ok(RtVal::Element(el)),
                None => {
                    let backend = rt.backend();
                    let mut ctx = rt.ctx();
                    Ok(RtVal::Element(backend.empty_element(&mut ctx)))
                }
            }
        }
        "try_take" => {
            let key = name
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.try_take(name)` expects &str", None)))?;
            let taken = match rt.slots() {
                Some(slots) => slots.try_take(&key),
                None => {
                    return rt.err(span, "cannot access `slots` outside render");
                }
            };
            Ok(RtVal::Opt(taken.map(|el| Box::new(RtVal::Element(el)))))
        }
        "take_indexed" => {
            let prefix = name.ok_or_else(|| {
                Flow::Err(rt.diag(span, "`.take_indexed(prefix, index)` expects &str", None))
            })?;
            let idx = args
                .get(1)
                .and_then(RtVal::as_hot)
                .and_then(HotVal::as_int)
                .ok_or_else(|| {
                    Flow::Err(rt.diag(span, "`.take_indexed(prefix, index)` expects usize", None))
                })?
                .max(0) as usize;
            let key = format!("{prefix}_{idx}");
            let taken = match rt.slots() {
                Some(slots) => match slots.try_take(&key) {
                    Some(el) => Some(el),
                    None => {
                        eprintln!("[hot-ui] {}", slots.missing_message(&key));
                        None
                    }
                },
                None => {
                    return rt.err(
                        span,
                        "cannot access `slots` outside render (e.g. inside an event handler)",
                    );
                }
            };
            match taken {
                Some(el) => Ok(RtVal::Element(el)),
                None => {
                    let backend = rt.backend();
                    let mut ctx = rt.ctx();
                    Ok(RtVal::Element(backend.empty_element(&mut ctx)))
                }
            }
        }
        "try_take_indexed" => {
            let prefix = name.ok_or_else(|| {
                Flow::Err(rt.diag(
                    span,
                    "`.try_take_indexed(prefix, index)` expects &str",
                    None,
                ))
            })?;
            let idx = args
                .get(1)
                .and_then(RtVal::as_hot)
                .and_then(HotVal::as_int)
                .ok_or_else(|| {
                    Flow::Err(rt.diag(
                        span,
                        "`.try_take_indexed(prefix, index)` expects usize",
                        None,
                    ))
                })?
                .max(0) as usize;
            let taken = match rt.slots() {
                Some(slots) => slots.try_take_indexed(&prefix, idx),
                None => {
                    return rt.err(span, "cannot access `slots` outside render");
                }
            };
            Ok(RtVal::Opt(taken.map(|el| Box::new(RtVal::Element(el)))))
        }
        "contains" => {
            let key = name
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.contains(name)` expects &str", None)))?;
            let yes = rt.slots().map(|s| s.contains(&key)).unwrap_or(false);
            Ok(RtVal::Data(HotVal::Bool(yes)))
        }
        "is_empty" => {
            let yes = rt.slots().map(|s| s.is_empty()).unwrap_or(true);
            Ok(RtVal::Data(HotVal::Bool(yes)))
        }
        _ => rt.err_hint(
            span,
            format!("unknown method `.{method}()` on HotSlots"),
            rt.method_hint(method),
        ),
    }
}

pub(crate) fn eval_window_method<'a, B: UiBackend, R: Runtime<'a, B> + ?Sized>(
    rt: &mut R,
    method: &str,
    mut args: Vec<RtVal<B>>,
    span: Span,
) -> EResult<RtVal<B>> {
    if method == "use_keyed_state" {
        if args.len() != 3 {
            return rt.err(
                span,
                "`window.use_keyed_state(key, cx, |window, cx| init)` expects 3 arguments",
            );
        }
        let init_closure = args.pop().unwrap();
        let _cx_arg = args.pop().unwrap();
        let key_arg = args.pop().unwrap();
        let key_str = match key_arg.as_hot() {
            Some(HotVal::Str(s)) => s.to_string(),
            Some(other) => other.display(),
            None => return rt.err(span, "keyed state key must be a string or data"),
        };
        let handle = LocalStateHandle::new(&key_str);
        let init_val = rt
            .call_rt_closure(init_closure, vec![RtVal::Window, RtVal::Cx], span)?
            .into_hot()
            .map_err(|o| {
                Flow::Err(rt.diag(
                    span,
                    format!(
                        "`use_keyed_state` initializer must return plain data, got {}",
                        o.kind_name()
                    ),
                    None,
                ))
            })?;
        let backend = rt.backend();
        let state = {
            let mut ctx = rt.ctx();
            backend.use_keyed_state(&handle, init_val.clone(), &mut ctx)
        };
        // A value stored before a reload that changed its type is migrated once, here, at the
        // first read after the reload, and stored back.
        let stored = {
            let mut ctx = rt.ctx();
            backend.read_state(&state, &mut ctx)
        };
        let replacement = match rt.migrate_state(&stored) {
            Ok(None) => None,
            Ok(Some(migrated)) => Some(migrated),
            Err(why) => {
                rt.report(rt.diag(
                    span,
                    format!("keyed state `{key_str}` was reset to its initializer: {why}"),
                    Some("Its type changed in a way its stored value cannot follow.".into()),
                ));
                Some(init_val)
            }
        };
        if let Some(value) = replacement {
            let mut ctx = rt.ctx();
            backend.write_state(&state, value, false, &mut ctx);
        }
        return Ok(RtVal::State(state));
    }
    let backend = rt.backend();
    let mut ctx = rt.ctx();
    match backend.window_method(method, args, &mut ctx) {
        Ok(Some(v)) => Ok(v),
        Ok(None) => rt.err_hint(
            span,
            format!("unknown method `.{method}()` on Window"),
            rt.method_hint(method),
        ),
        Err(m) => rt.err(span, m),
    }
}

pub(crate) fn eval_cx_method<'a, B: UiBackend, R: Runtime<'a, B> + ?Sized>(
    rt: &mut R,
    method: &str,
    args: Vec<RtVal<B>>,
    span: Span,
) -> EResult<RtVal<B>> {
    if method == "notify" {
        *rt.notified() = true;
        return Ok(RtVal::Data(HotVal::Unit));
    }
    let backend = rt.backend();
    let mut ctx = rt.ctx();
    match backend.cx_method(method, args, &mut ctx) {
        Ok(Some(v)) => Ok(v),
        Ok(None) => rt.err_hint(
            span,
            format!("unknown method `.{method}()` on App context"),
            rt.method_hint(method),
        ),
        Err(m) => rt.err(span, m),
    }
}

pub(crate) fn eval_state_method<'a, B: UiBackend, R: Runtime<'a, B> + ?Sized>(
    rt: &mut R,
    state: B::State,
    method: &str,
    mut args: Vec<RtVal<B>>,
    span: Span,
) -> EResult<RtVal<B>> {
    match method {
        "read" => {
            let backend = rt.backend();
            let mut ctx = rt.ctx();
            Ok(RtVal::Data(backend.read_state(&state, &mut ctx)))
        }
        "update" => {
            if args.len() != 2 {
                return rt.err(
                    span,
                    "`state.update(cx, |val, cx| ...)` expects 2 arguments",
                );
            }
            let closure_val = args.pop().unwrap();
            let RtVal::Closure(closure) = closure_val else {
                return rt.err(span, "`state.update` second argument must be a closure");
            };
            let cur = {
                let backend = rt.backend();
                let mut ctx = rt.ctx();
                backend.read_state(&state, &mut ctx)
            };
            let prev_notified = *rt.notified();
            *rt.notified() = false;
            let (ret, updated_arg0) = rt.invoke_closure_tracking_first(
                &closure,
                vec![RtVal::Data(cur), RtVal::Cx],
                span,
            )?;
            let did_notify = *rt.notified();
            *rt.notified() = prev_notified;
            if let Some(new_val) = updated_arg0.and_then(|v| v.into_hot().ok()) {
                let backend = rt.backend();
                let mut ctx = rt.ctx();
                backend.write_state(&state, new_val, did_notify, &mut ctx);
            }
            Ok(ret)
        }
        "clone" => Ok(RtVal::State(state)),
        _ => rt.err(span, format!("unknown method `.{method}()` on keyed state")),
    }
}

pub(crate) fn eval_opt_method<'a, B: UiBackend, R: Runtime<'a, B> + ?Sized>(
    rt: &mut R,
    opt: Option<RtVal<B>>,
    method: &str,
    mut args: Vec<RtVal<B>>,
    span: Span,
) -> EResult<RtVal<B>> {
    match method {
        "is_some" => Ok(RtVal::Data(HotVal::Bool(opt.is_some()))),
        "is_none" => Ok(RtVal::Data(HotVal::Bool(opt.is_none()))),
        "as_ref" | "as_deref" | "cloned" | "copied" | "clone" => Ok(pack_opt(opt)),
        "is_some_and" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.is_some_and` expects closure", None)))?;
            match opt {
                Some(v) => rt.call_rt_closure(cl, vec![v], span),
                None => Ok(RtVal::Data(HotVal::Bool(false))),
            }
        }
        "is_none_or" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.is_none_or` expects closure", None)))?;
            match opt {
                Some(v) => rt.call_rt_closure(cl, vec![v], span),
                None => Ok(RtVal::Data(HotVal::Bool(true))),
            }
        }
        "map" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.map` expects closure", None)))?;
            match opt {
                Some(v) => {
                    let out = rt.call_rt_closure(cl, vec![v], span)?;
                    Ok(pack_opt(Some(out)))
                }
                None => Ok(RtVal::Data(HotVal::none())),
            }
        }
        "map_or" => {
            if args.len() != 2 {
                return rt.err(span, "`.map_or(default, |v| ...)` expects 2 arguments");
            }
            let cl = args.pop().unwrap();
            let default = args.pop().unwrap();
            match opt {
                Some(v) => rt.call_rt_closure(cl, vec![v], span),
                None => Ok(default),
            }
        }
        "map_or_else" => {
            if args.len() != 2 {
                return rt.err(
                    span,
                    "`.map_or_else(|| default, |v| ...)` expects 2 arguments",
                );
            }
            let map_cl = args.pop().unwrap();
            let def_cl = args.pop().unwrap();
            match opt {
                Some(v) => rt.call_rt_closure(map_cl, vec![v], span),
                None => rt.call_rt_closure(def_cl, Vec::new(), span),
            }
        }
        "ok_or" => {
            let err_val = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.ok_or` expects error", None)))?
                .into_hot()
                .map_err(|o| {
                    Flow::Err(rt.diag(
                        span,
                        format!("`.ok_or` error must be data, got {}", o.kind_name()),
                        None,
                    ))
                })?;
            match opt {
                Some(v) => {
                    let hv = v.into_hot().map_err(|o| {
                        Flow::Err(rt.diag(
                            span,
                            format!("`Ok` expects plain data, got {}", o.kind_name()),
                            None,
                        ))
                    })?;
                    Ok(RtVal::Data(HotVal::Enum {
                        ty: Rc::from("Result"),
                        variant: Rc::from("Ok"),
                        fields: EnumFields::Tuple(vec![hv]),
                    }))
                }
                None => Ok(RtVal::Data(HotVal::Enum {
                    ty: Rc::from("Result"),
                    variant: Rc::from("Err"),
                    fields: EnumFields::Tuple(vec![err_val]),
                })),
            }
        }
        "ok_or_else" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.ok_or_else` expects closure", None)))?;
            match opt {
                Some(v) => {
                    let hv = v.into_hot().map_err(|o| {
                        Flow::Err(rt.diag(
                            span,
                            format!("`Ok` expects plain data, got {}", o.kind_name()),
                            None,
                        ))
                    })?;
                    Ok(RtVal::Data(HotVal::Enum {
                        ty: Rc::from("Result"),
                        variant: Rc::from("Ok"),
                        fields: EnumFields::Tuple(vec![hv]),
                    }))
                }
                None => {
                    let err_val = rt
                        .call_rt_closure(cl, Vec::new(), span)?
                        .into_hot()
                        .map_err(|o| {
                            Flow::Err(rt.diag(
                                span,
                                format!("`Err` expects plain data, got {}", o.kind_name()),
                                None,
                            ))
                        })?;
                    Ok(RtVal::Data(HotVal::Enum {
                        ty: Rc::from("Result"),
                        variant: Rc::from("Err"),
                        fields: EnumFields::Tuple(vec![err_val]),
                    }))
                }
            }
        }
        "and_then" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.and_then` expects closure", None)))?;
            match opt {
                Some(v) => rt.call_rt_closure(cl, vec![v], span),
                None => Ok(RtVal::Data(HotVal::none())),
            }
        }
        "filter" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.filter` expects closure", None)))?;
            match opt {
                Some(v) => {
                    let probe = v.try_clone().ok_or_else(|| {
                        Flow::Err(rt.diag(
                            span,
                            "`.filter` on Option requires cloneable value",
                            None,
                        ))
                    })?;
                    let keep = rt
                        .call_rt_closure(cl, vec![probe], span)?
                        .as_bool()
                        .unwrap_or(false);
                    Ok(pack_opt(if keep { Some(v) } else { None }))
                }
                None => Ok(RtVal::Data(HotVal::none())),
            }
        }
        "unwrap" => opt.ok_or_else(|| {
            Flow::Err(rt.diag(span, "called `Option::unwrap()` on a `None` value", None))
        }),
        "expect" => {
            let msg = args
                .first()
                .and_then(RtVal::as_str)
                .unwrap_or("called expect on None")
                .to_string();
            opt.ok_or_else(|| Flow::Err(rt.diag(span, msg, None)))
        }
        "unwrap_or" => {
            let def = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.unwrap_or` expects default", None)))?;
            Ok(opt.unwrap_or(def))
        }
        "unwrap_or_else" => {
            let cl = args.pop().ok_or_else(|| {
                Flow::Err(rt.diag(span, "`.unwrap_or_else` expects closure", None))
            })?;
            match opt {
                Some(v) => Ok(v),
                None => rt.call_rt_closure(cl, Vec::new(), span),
            }
        }
        "unwrap_or_default" => Ok(opt.unwrap_or(RtVal::Data(HotVal::str("")))),
        "or" => {
            let alt = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.or` expects Option", None)))?;
            match opt {
                Some(v) => Ok(pack_opt(Some(v))),
                None => Ok(alt),
            }
        }
        "or_else" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.or_else` expects closure", None)))?;
            match opt {
                Some(v) => Ok(pack_opt(Some(v))),
                None => rt.call_rt_closure(cl, Vec::new(), span),
            }
        }
        "into_iter" | "iter" => Ok(pack_list(opt.into_iter().collect())),
        _ => rt.err_hint(
            span,
            format!("unknown method `.{method}()` on Option"),
            rt.method_hint(method),
        ),
    }
}

pub(crate) fn eval_list_method<'a, B: UiBackend, R: Runtime<'a, B> + ?Sized>(
    rt: &mut R,
    items: Vec<RtVal<B>>,
    method: &str,
    mut args: Vec<RtVal<B>>,
    turbofish: Option<&str>,
    span: Span,
) -> EResult<RtVal<B>> {
    match method {
        "len" | "count" => Ok(RtVal::Data(HotVal::Int(items.len() as i64))),
        "is_empty" => Ok(RtVal::Data(HotVal::Bool(items.is_empty()))),
        "iter" | "into_iter" | "cloned" | "copied" | "clone" | "as_slice" => Ok(pack_list(items)),
        "collect" => {
            if turbofish.is_some_and(|t| t.contains("String")) {
                let mut s = String::new();
                for item in items {
                    if let Some(h) = item.as_hot() {
                        let piece = h.display();
                        rt.check_str(s.len() as u128 + piece.len() as u128, span)?;
                        s.push_str(&piece);
                    }
                }
                Ok(RtVal::Data(HotVal::str(s)))
            } else {
                Ok(pack_list(items))
            }
        }
        "enumerate" => {
            let out: Vec<RtVal<B>> = items
                .into_iter()
                .enumerate()
                .map(|(i, v)| pack_tuple(vec![RtVal::Data(HotVal::Int(i as i64)), v]))
                .collect();
            Ok(pack_list(out))
        }
        "rev" => {
            let mut out = items;
            out.reverse();
            Ok(pack_list(out))
        }
        "take" => {
            let n = args
                .first()
                .and_then(RtVal::as_hot)
                .and_then(HotVal::as_int)
                .unwrap_or(0)
                .max(0) as usize;
            Ok(pack_list(items.into_iter().take(n).collect()))
        }
        "skip" => {
            let n = args
                .first()
                .and_then(RtVal::as_hot)
                .and_then(HotVal::as_int)
                .unwrap_or(0)
                .max(0) as usize;
            Ok(pack_list(items.into_iter().skip(n).collect()))
        }
        "first" => Ok(pack_opt(items.into_iter().next())),
        "last" => Ok(pack_opt(items.into_iter().last())),
        "get" => {
            let ix = args
                .first()
                .and_then(RtVal::as_hot)
                .and_then(HotVal::as_int)
                .unwrap_or(-1);
            if ix >= 0 && (ix as usize) < items.len() {
                Ok(pack_opt(Some(items.into_iter().nth(ix as usize).unwrap())))
            } else {
                Ok(RtVal::Data(HotVal::none()))
            }
        }
        "contains" => {
            let needle = args.first().and_then(RtVal::as_hot);
            let found =
                needle.is_some_and(|n| items.iter().any(|it| it.as_hot().is_some_and(|h| h == n)));
            Ok(RtVal::Data(HotVal::Bool(found)))
        }
        "join" => {
            let sep = args.first().and_then(RtVal::as_str).unwrap_or("");
            let parts: Vec<String> = items
                .into_iter()
                .filter_map(|it| it.as_hot().map(HotVal::display))
                .collect();
            let total: u128 = parts.iter().map(|p| p.len() as u128).sum::<u128>()
                + (sep.len() as u128) * (parts.len().saturating_sub(1) as u128);
            rt.check_str(total, span)?;
            Ok(RtVal::Data(HotVal::str(parts.join(sep))))
        }
        "zip" => {
            let other = args
                .pop()
                .and_then(into_rt_vec)
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.zip` expects iterable", None)))?;
            let out = items
                .into_iter()
                .zip(other)
                .map(|(a, b)| pack_tuple(vec![a, b]))
                .collect();
            Ok(pack_list(out))
        }
        "chain" => {
            let other = args
                .pop()
                .and_then(into_rt_vec)
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.chain` expects iterable", None)))?;
            rt.check_len(items.len() as u128 + other.len() as u128, span)?;
            let mut out = items;
            out.extend(other);
            Ok(pack_list(out))
        }
        "map" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.map` expects closure", None)))?;
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let c = cl.try_clone().ok_or_else(|| {
                    Flow::Err(rt.diag(span, "`.map` closure must be callable repeatedly", None))
                })?;
                out.push(rt.call_rt_closure(c, vec![item], span)?);
            }
            Ok(pack_list(out))
        }
        "filter" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.filter` expects closure", None)))?;
            let mut out = Vec::new();
            for item in items {
                let probe = item.try_clone().ok_or_else(|| {
                    Flow::Err(rt.diag(span, "`.filter` items must be cloneable", None))
                })?;
                let c = cl.try_clone().ok_or_else(|| {
                    Flow::Err(rt.diag(span, "`.filter` closure must be callable repeatedly", None))
                })?;
                if rt
                    .call_rt_closure(c, vec![probe], span)?
                    .as_bool()
                    .unwrap_or(false)
                {
                    out.push(item);
                }
            }
            Ok(pack_list(out))
        }
        "filter_map" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.filter_map` expects closure", None)))?;
            let mut out = Vec::new();
            for item in items {
                let c = cl.try_clone().ok_or_else(|| {
                    Flow::Err(rt.diag(
                        span,
                        "`.filter_map` closure must be callable repeatedly",
                        None,
                    ))
                })?;
                let res = rt.call_rt_closure(c, vec![item], span)?;
                if let Some(Some(v)) = into_rt_opt(res) {
                    out.push(v);
                }
            }
            Ok(pack_list(out))
        }
        "flat_map" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.flat_map` expects closure", None)))?;
            let mut out = Vec::new();
            for item in items {
                let c = cl.try_clone().ok_or_else(|| {
                    Flow::Err(rt.diag(
                        span,
                        "`.flat_map` closure must be callable repeatedly",
                        None,
                    ))
                })?;
                let res = rt.call_rt_closure(c, vec![item], span)?;
                if let Some(sub) = into_rt_vec(res) {
                    rt.check_len(out.len() as u128 + sub.len() as u128, span)?;
                    out.extend(sub);
                }
            }
            Ok(pack_list(out))
        }
        "flatten" => {
            let mut out = Vec::new();
            for item in items {
                match item {
                    RtVal::List(sub) => {
                        rt.check_len(out.len() as u128 + sub.len() as u128, span)?;
                        out.extend(sub);
                    }
                    RtVal::Data(HotVal::List(sub)) => {
                        rt.check_len(out.len() as u128 + sub.len() as u128, span)?;
                        out.extend(Rc::unwrap_or_clone(sub).into_iter().map(RtVal::Data));
                    }
                    RtVal::Opt(Some(inner)) => out.push(*inner),
                    RtVal::Opt(None) | RtVal::Data(HotVal::Opt(None)) => {}
                    RtVal::Data(HotVal::Opt(Some(inner))) => out.push(RtVal::Data(*inner)),
                    RtVal::Data(HotVal::Enum {
                        variant,
                        fields: EnumFields::Tuple(mut elems),
                        ..
                    }) if &*variant == "Ok" && elems.len() == 1 => {
                        out.push(RtVal::Data(elems.remove(0)));
                    }
                    RtVal::Data(HotVal::Enum { variant, .. }) if &*variant == "Err" => {}
                    other => {
                        return rt.err(
                            span,
                            format!(
                                "`.flatten()` expects list, Option, or Result items, got {}",
                                other.kind_name()
                            ),
                        );
                    }
                }
            }
            Ok(pack_list(out))
        }
        "any" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.any` expects closure", None)))?;
            for item in items {
                let c = cl.try_clone().ok_or_else(|| {
                    Flow::Err(rt.diag(span, "`.any` closure must be callable repeatedly", None))
                })?;
                if rt
                    .call_rt_closure(c, vec![item], span)?
                    .as_bool()
                    .unwrap_or(false)
                {
                    return Ok(RtVal::Data(HotVal::Bool(true)));
                }
            }
            Ok(RtVal::Data(HotVal::Bool(false)))
        }
        "all" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.all` expects closure", None)))?;
            for item in items {
                let c = cl.try_clone().ok_or_else(|| {
                    Flow::Err(rt.diag(span, "`.all` closure must be callable repeatedly", None))
                })?;
                if !rt
                    .call_rt_closure(c, vec![item], span)?
                    .as_bool()
                    .unwrap_or(false)
                {
                    return Ok(RtVal::Data(HotVal::Bool(false)));
                }
            }
            Ok(RtVal::Data(HotVal::Bool(true)))
        }
        "find" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.find` expects closure", None)))?;
            for item in items {
                let probe = item.try_clone().ok_or_else(|| {
                    Flow::Err(rt.diag(span, "`.find` items must be cloneable", None))
                })?;
                let c = cl.try_clone().ok_or_else(|| {
                    Flow::Err(rt.diag(span, "`.find` closure must be callable repeatedly", None))
                })?;
                if rt
                    .call_rt_closure(c, vec![probe], span)?
                    .as_bool()
                    .unwrap_or(false)
                {
                    return Ok(pack_opt(Some(item)));
                }
            }
            Ok(RtVal::Data(HotVal::none()))
        }
        "find_map" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.find_map` expects closure", None)))?;
            for item in items {
                let c = cl.try_clone().ok_or_else(|| {
                    Flow::Err(rt.diag(
                        span,
                        "`.find_map` closure must be callable repeatedly",
                        None,
                    ))
                })?;
                if let Some(Some(v)) = into_rt_opt(rt.call_rt_closure(c, vec![item], span)?) {
                    return Ok(pack_opt(Some(v)));
                }
            }
            Ok(RtVal::Data(HotVal::none()))
        }
        "position" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.position` expects closure", None)))?;
            for (i, item) in items.into_iter().enumerate() {
                let c = cl.try_clone().ok_or_else(|| {
                    Flow::Err(rt.diag(
                        span,
                        "`.position` closure must be callable repeatedly",
                        None,
                    ))
                })?;
                if rt
                    .call_rt_closure(c, vec![item], span)?
                    .as_bool()
                    .unwrap_or(false)
                {
                    return Ok(RtVal::Data(HotVal::some(HotVal::Int(i as i64))));
                }
            }
            Ok(RtVal::Data(HotVal::none()))
        }
        "fold" => {
            if args.len() != 2 {
                return rt.err(span, "`.fold(init, |acc, x| ...)` expects 2 arguments");
            }
            let cl = args.pop().unwrap();
            let mut acc = args.pop().unwrap();
            for item in items {
                let c = cl.try_clone().ok_or_else(|| {
                    Flow::Err(rt.diag(span, "`.fold` closure must be callable repeatedly", None))
                })?;
                acc = rt.call_rt_closure(c, vec![acc, item], span)?;
            }
            Ok(acc)
        }
        "sum" => {
            let mut int_sum = 0i64;
            let mut float_sum = 0.0f64;
            let mut is_float = false;
            for item in items {
                match item.as_hot() {
                    Some(HotVal::Int(i)) => {
                        int_sum += i;
                        float_sum += *i as f64;
                    }
                    Some(HotVal::Float(f)) => {
                        is_float = true;
                        float_sum += f;
                    }
                    _ => {}
                }
            }
            Ok(RtVal::Data(if is_float {
                HotVal::Float(float_sum)
            } else {
                HotVal::Int(int_sum)
            }))
        }
        _ => rt.err_hint(
            span,
            format!("unknown method `.{method}()` on list/iterator"),
            rt.method_hint(method),
        ),
    }
}

pub(crate) fn eval_data_method<'a, B: UiBackend, R: Runtime<'a, B> + ?Sized>(
    rt: &mut R,
    val: HotVal,
    method: &str,
    args: Vec<RtVal<B>>,
    turbofish: Option<&str>,
    span: Span,
) -> EResult<RtVal<B>> {
    // Delegate Option and List HotVals to their shared implementations (with O(1) fast paths
    // on `Rc<Vec<HotVal>>` for non-consuming read queries so large lists never clone).
    match val {
        HotVal::Opt(opt) => {
            return eval_opt_method(rt, opt.map(|b| RtVal::Data(*b)), method, args, span);
        }
        HotVal::List(items) => {
            match method {
                "len" | "count" => return Ok(RtVal::Data(HotVal::Int(items.len() as i64))),
                "is_empty" => return Ok(RtVal::Data(HotVal::Bool(items.is_empty()))),
                "first" => {
                    return Ok(RtVal::Data(match items.first() {
                        Some(v) => HotVal::some(v.clone()),
                        None => HotVal::none(),
                    }));
                }
                "last" => {
                    return Ok(RtVal::Data(match items.last() {
                        Some(v) => HotVal::some(v.clone()),
                        None => HotVal::none(),
                    }));
                }
                "get" => {
                    let ix = args
                        .first()
                        .and_then(RtVal::as_hot)
                        .and_then(HotVal::as_int)
                        .unwrap_or(-1);
                    return Ok(RtVal::Data(if ix >= 0 && (ix as usize) < items.len() {
                        HotVal::some(items[ix as usize].clone())
                    } else {
                        HotVal::none()
                    }));
                }
                "contains" => {
                    let found = args
                        .first()
                        .and_then(RtVal::as_hot)
                        .is_some_and(|n| items.iter().any(|it| it == n));
                    return Ok(RtVal::Data(HotVal::Bool(found)));
                }
                "iter" | "into_iter" | "cloned" | "copied" | "clone" | "as_slice" => {
                    return Ok(RtVal::Data(HotVal::List(items)));
                }
                _ => {}
            }
            let rt_items = Rc::unwrap_or_clone(items)
                .into_iter()
                .map(RtVal::Data)
                .collect();
            return eval_list_method(rt, rt_items, method, args, turbofish, span);
        }
        _ => {}
    }

    // Universal clone / into / to_string (`UNIVERSAL_METHODS`).
    match method {
        "clone" | "cloned" | "copied" | "as_ref" | "into" => return Ok(RtVal::Data(val)),
        "to_string" | "to_owned" => {
            if let HotVal::Str(_) = val {
                return Ok(RtVal::Data(val));
            }
            if !matches!(val, HotVal::Opaque(_)) {
                return Ok(RtVal::Data(HotVal::str(val.display())));
            }
        }
        _ => {}
    }

    // String methods.
    if let HotVal::Str(ref s) = val {
        match method {
            "len" => return Ok(RtVal::Data(HotVal::Int(s.len() as i64))),
            "is_empty" => return Ok(RtVal::Data(HotVal::Bool(s.is_empty()))),
            "as_str" => return Ok(RtVal::Data(val)),
            "trim" => return Ok(RtVal::Data(HotVal::str(s.trim()))),
            "trim_start" => return Ok(RtVal::Data(HotVal::str(s.trim_start()))),
            "trim_end" => return Ok(RtVal::Data(HotVal::str(s.trim_end()))),
            "to_lowercase" => return Ok(RtVal::Data(HotVal::str(s.to_lowercase()))),
            "to_uppercase" => return Ok(RtVal::Data(HotVal::str(s.to_uppercase()))),
            "to_ascii_lowercase" => {
                return Ok(RtVal::Data(HotVal::str(s.to_ascii_lowercase())));
            }
            "to_ascii_uppercase" => {
                return Ok(RtVal::Data(HotVal::str(s.to_ascii_uppercase())));
            }
            "contains" => {
                let pat = args.first().and_then(RtVal::as_str).unwrap_or("");
                return Ok(RtVal::Data(HotVal::Bool(s.contains(pat))));
            }
            "starts_with" => {
                let pat = args.first().and_then(RtVal::as_str).unwrap_or("");
                return Ok(RtVal::Data(HotVal::Bool(s.starts_with(pat))));
            }
            "ends_with" => {
                let pat = args.first().and_then(RtVal::as_str).unwrap_or("");
                return Ok(RtVal::Data(HotVal::Bool(s.ends_with(pat))));
            }
            "strip_prefix" => {
                let pat = args.first().and_then(RtVal::as_str).unwrap_or("");
                return Ok(RtVal::Data(match s.strip_prefix(pat) {
                    Some(rest) => HotVal::some(HotVal::str(rest)),
                    None => HotVal::none(),
                }));
            }
            "strip_suffix" => {
                let pat = args.first().and_then(RtVal::as_str).unwrap_or("");
                return Ok(RtVal::Data(match s.strip_suffix(pat) {
                    Some(rest) => HotVal::some(HotVal::str(rest)),
                    None => HotVal::none(),
                }));
            }
            "replace" => {
                let from = args.first().and_then(RtVal::as_str).unwrap_or("");
                let to = args.get(1).and_then(RtVal::as_str).unwrap_or("");
                if to.len() > from.len() {
                    let hits = if from.is_empty() {
                        s.chars().count() + 1
                    } else {
                        s.matches(from).count()
                    };
                    let grown = (hits as u128) * ((to.len() - from.len()) as u128);
                    rt.check_str(s.len() as u128 + grown, span)?;
                }
                return Ok(RtVal::Data(HotVal::str(s.replace(from, to))));
            }
            "repeat" => {
                let n = args
                    .first()
                    .and_then(RtVal::as_hot)
                    .and_then(HotVal::as_int)
                    .ok_or_else(|| Flow::Err(rt.diag(span, "`.repeat()` expects a count", None)))?
                    .max(0);
                rt.check_str(s.len() as u128 * n as u128, span)?;
                return Ok(RtVal::Data(HotVal::str(s.repeat(n as usize))));
            }
            "split" => {
                let pat_owned = match args.first().and_then(RtVal::as_hot) {
                    Some(HotVal::Str(p)) => p.to_string(),
                    Some(HotVal::Char(c)) => c.to_string(),
                    _ => " ".to_string(),
                };
                let pat = pat_owned.as_str();
                let count = if pat.is_empty() {
                    s.chars().count() + 2
                } else {
                    s.matches(pat).count() + 1
                };
                rt.check_len(count as u128, span)?;
                let parts = s.split(pat).map(HotVal::str).collect();
                return Ok(RtVal::Data(HotVal::list(parts)));
            }
            "split_once" => {
                let pat = args
                    .first()
                    .and_then(RtVal::as_hot)
                    .map(|h| match h {
                        HotVal::Str(p) => p.to_string(),
                        HotVal::Char(c) => c.to_string(),
                        _ => String::new(),
                    })
                    .unwrap_or_default();
                return Ok(RtVal::Data(match s.split_once(pat.as_str()) {
                    Some((a, b)) => {
                        HotVal::some(HotVal::tuple(vec![HotVal::str(a), HotVal::str(b)]))
                    }
                    None => HotVal::none(),
                }));
            }
            "rsplit_once" => {
                let pat = args
                    .first()
                    .and_then(RtVal::as_hot)
                    .map(|h| match h {
                        HotVal::Str(p) => p.to_string(),
                        HotVal::Char(c) => c.to_string(),
                        _ => String::new(),
                    })
                    .unwrap_or_default();
                return Ok(RtVal::Data(match s.rsplit_once(pat.as_str()) {
                    Some((a, b)) => {
                        HotVal::some(HotVal::tuple(vec![HotVal::str(a), HotVal::str(b)]))
                    }
                    None => HotVal::none(),
                }));
            }
            "trim_end_matches" => {
                let out = match args.first().and_then(RtVal::as_hot) {
                    Some(HotVal::Char(c)) => s.trim_end_matches(*c),
                    Some(HotVal::Str(p)) => s.trim_end_matches(&**p),
                    _ => s.trim_end(),
                };
                return Ok(RtVal::Data(HotVal::str(out)));
            }
            "trim_start_matches" => {
                let out = match args.first().and_then(RtVal::as_hot) {
                    Some(HotVal::Char(c)) => s.trim_start_matches(*c),
                    Some(HotVal::Str(p)) => s.trim_start_matches(&**p),
                    _ => s.trim_start(),
                };
                return Ok(RtVal::Data(HotVal::str(out)));
            }
            "trim_matches" => {
                let out = match args.first().and_then(RtVal::as_hot) {
                    Some(HotVal::Char(c)) => s.trim_matches(*c),
                    Some(HotVal::Str(p)) => s.trim_start_matches(&**p).trim_end_matches(&**p),
                    _ => s.trim(),
                };
                return Ok(RtVal::Data(HotVal::str(out)));
            }
            "eq_ignore_ascii_case" => {
                let other = args.first().and_then(RtVal::as_str).unwrap_or("");
                return Ok(RtVal::Data(HotVal::Bool(s.eq_ignore_ascii_case(other))));
            }
            "lines" => {
                rt.check_len(s.lines().count() as u128, span)?;
                let parts = s.lines().map(HotVal::str).collect();
                return Ok(RtVal::Data(HotVal::list(parts)));
            }
            "split_whitespace" => {
                rt.check_len(s.split_whitespace().count() as u128, span)?;
                let parts = s.split_whitespace().map(HotVal::str).collect();
                return Ok(RtVal::Data(HotVal::list(parts)));
            }
            "chars" => {
                rt.check_len(s.chars().count() as u128, span)?;
                let parts = s.chars().map(HotVal::Char).collect();
                return Ok(RtVal::Data(HotVal::list(parts)));
            }
            _ => {}
        }
    }

    // Bool methods.
    if let HotVal::Bool(b) = val {
        if method == "then_some" {
            let v = args
                .into_iter()
                .next()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.then_some` expects 1 argument", None)))?;
            return Ok(if b {
                pack_opt(Some(v))
            } else {
                RtVal::Data(HotVal::none())
            });
        }
    }

    // Numeric methods.
    if let HotVal::Int(i) = val {
        match method {
            "abs" => return Ok(RtVal::Data(HotVal::Int(i.abs()))),
            "min" => {
                let o = args
                    .first()
                    .and_then(RtVal::as_hot)
                    .and_then(HotVal::as_int)
                    .unwrap_or(i);
                return Ok(RtVal::Data(HotVal::Int(i.min(o))));
            }
            "max" => {
                let o = args
                    .first()
                    .and_then(RtVal::as_hot)
                    .and_then(HotVal::as_int)
                    .unwrap_or(i);
                return Ok(RtVal::Data(HotVal::Int(i.max(o))));
            }
            "clamp" => {
                let lo = args
                    .first()
                    .and_then(RtVal::as_hot)
                    .and_then(HotVal::as_int)
                    .unwrap_or(i);
                let hi = args
                    .get(1)
                    .and_then(RtVal::as_hot)
                    .and_then(HotVal::as_int)
                    .unwrap_or(i);
                return Ok(RtVal::Data(HotVal::Int(i.clamp(lo, hi))));
            }
            "saturating_sub" => {
                let o = args
                    .first()
                    .and_then(RtVal::as_hot)
                    .and_then(HotVal::as_int)
                    .unwrap_or(0);
                return Ok(RtVal::Data(HotVal::Int((i - o).max(0))));
            }
            "saturating_add" => {
                let o = args
                    .first()
                    .and_then(RtVal::as_hot)
                    .and_then(HotVal::as_int)
                    .unwrap_or(0);
                return Ok(RtVal::Data(HotVal::Int(i.saturating_add(o))));
            }
            "wrapping_add" => {
                let o = args
                    .first()
                    .and_then(RtVal::as_hot)
                    .and_then(HotVal::as_int)
                    .unwrap_or(0);
                return Ok(RtVal::Data(HotVal::Int(i.wrapping_add(o))));
            }
            "wrapping_sub" => {
                let o = args
                    .first()
                    .and_then(RtVal::as_hot)
                    .and_then(HotVal::as_int)
                    .unwrap_or(0);
                return Ok(RtVal::Data(HotVal::Int(i.wrapping_sub(o))));
            }
            "wrapping_mul" => {
                let o = args
                    .first()
                    .and_then(RtVal::as_hot)
                    .and_then(HotVal::as_int)
                    .unwrap_or(0);
                return Ok(RtVal::Data(HotVal::Int(i.wrapping_mul(o))));
            }
            "checked_sub" => {
                let o = args
                    .first()
                    .and_then(RtVal::as_hot)
                    .and_then(HotVal::as_int)
                    .unwrap_or(0);
                return Ok(RtVal::Data(if i >= o {
                    HotVal::some(HotVal::Int(i - o))
                } else {
                    HotVal::none()
                }));
            }
            _ => {}
        }
    }
    if let HotVal::Float(f) = val {
        match method {
            "abs" => return Ok(RtVal::Data(HotVal::Float(f.abs()))),
            "round" => return Ok(RtVal::Data(HotVal::Float(f.round()))),
            "floor" => return Ok(RtVal::Data(HotVal::Float(f.floor()))),
            "ceil" => return Ok(RtVal::Data(HotVal::Float(f.ceil()))),
            "min" => {
                let o = args.first().and_then(RtVal::as_f64).unwrap_or(f);
                return Ok(RtVal::Data(HotVal::Float(f.min(o))));
            }
            "max" => {
                let o = args.first().and_then(RtVal::as_f64).unwrap_or(f);
                return Ok(RtVal::Data(HotVal::Float(f.max(o))));
            }
            "clamp" => {
                let lo = args.first().and_then(RtVal::as_f64).unwrap_or(f);
                let hi = args.get(1).and_then(RtVal::as_f64).unwrap_or(f);
                return Ok(RtVal::Data(HotVal::Float(f.clamp(lo, hi))));
            }
            _ => {}
        }
    }

    // Result (`Ok(v)` / `Err(e)`) methods.
    if let HotVal::Enum {
        ref ty,
        ref variant,
        ref fields,
    } = val
    {
        if (ty.is_empty() || &**ty == "Result") && matches!(&**variant, "Ok" | "Err") {
            let is_ok = &**variant == "Ok";
            let payload = match fields {
                EnumFields::Tuple(items) => items.first().cloned().unwrap_or(HotVal::Unit),
                _ => HotVal::Unit,
            };
            match method {
                "is_ok" => return Ok(RtVal::Data(HotVal::Bool(is_ok))),
                "is_err" => return Ok(RtVal::Data(HotVal::Bool(!is_ok))),
                "ok" => {
                    return Ok(RtVal::Data(if is_ok {
                        HotVal::some(payload)
                    } else {
                        HotVal::none()
                    }));
                }
                "err" => {
                    return Ok(RtVal::Data(if !is_ok {
                        HotVal::some(payload)
                    } else {
                        HotVal::none()
                    }));
                }
                "unwrap" => {
                    return if is_ok {
                        Ok(RtVal::Data(payload))
                    } else {
                        rt.err(
                            span,
                            format!("called `Result::unwrap()` on `Err({payload:?})`"),
                        )
                    };
                }
                "expect" => {
                    let msg = args
                        .first()
                        .and_then(RtVal::as_str)
                        .unwrap_or("called expect on Err")
                        .to_string();
                    return if is_ok {
                        Ok(RtVal::Data(payload))
                    } else {
                        rt.err(span, format!("{msg}: {payload:?}"))
                    };
                }
                "unwrap_or" => {
                    let def = args.into_iter().next().ok_or_else(|| {
                        Flow::Err(rt.diag(span, "`.unwrap_or` expects default", None))
                    })?;
                    return Ok(if is_ok { RtVal::Data(payload) } else { def });
                }
                "unwrap_or_else" => {
                    let cl = args.into_iter().next().ok_or_else(|| {
                        Flow::Err(rt.diag(span, "`.unwrap_or_else` expects closure", None))
                    })?;
                    return if is_ok {
                        Ok(RtVal::Data(payload))
                    } else {
                        rt.call_rt_closure(cl, vec![RtVal::Data(payload)], span)
                    };
                }
                "map" => {
                    let cl = args
                        .into_iter()
                        .next()
                        .ok_or_else(|| Flow::Err(rt.diag(span, "`.map` expects closure", None)))?;
                    return if is_ok {
                        let mapped = rt
                            .call_rt_closure(cl, vec![RtVal::Data(payload)], span)?
                            .into_hot()
                            .map_err(|o| {
                                Flow::Err(rt.diag(
                                    span,
                                    format!("`Result::map` expects data, got {}", o.kind_name()),
                                    None,
                                ))
                            })?;
                        Ok(RtVal::Data(HotVal::Enum {
                            ty: Rc::from("Result"),
                            variant: Rc::from("Ok"),
                            fields: EnumFields::Tuple(vec![mapped]),
                        }))
                    } else {
                        Ok(RtVal::Data(val))
                    };
                }
                "as_deref" => return Ok(RtVal::Data(val)),
                _ => {}
            }
        }
    }

    // Consumer-registered methods on opaque values, enums, and structs (e.g. AppIcon::icon).
    let backend = rt.backend();
    if let Some(host_meth) = backend.host().method_for(&val) {
        let mut ctx = rt.ctx();
        if let Some(res) = host_meth(&val, method, args, &mut ctx)
            .map_err(|m| Flow::Err(rt.diag(span, m, None)))?
        {
            return Ok(res);
        }
        return rt.err_hint(
            span,
            format!("unknown method `.{method}()` on {}", val.type_name()),
            rt.method_hint(method),
        );
    }

    // Backend value methods (e.g. Hsla::opacity, Pixels math, SharedString helpers).
    let backend = rt.backend();
    let mut ctx = rt.ctx();
    if let Some(res) = backend
        .value_method(&val, method, args, &mut ctx)
        .map_err(|m| Flow::Err(rt.diag(span, m, None)))?
    {
        return Ok(res);
    }
    rt.err_hint(
        span,
        format!("unknown method `.{method}()` on {}", val.type_name()),
        rt.method_hint(method),
    )
}

pub(crate) fn pack_list<B: UiBackend>(items: Vec<RtVal<B>>) -> RtVal<B> {
    if items.iter().all(RtVal::is_data) {
        RtVal::Data(HotVal::list(
            items
                .into_iter()
                .map(|i| i.into_hot().ok().unwrap())
                .collect(),
        ))
    } else {
        RtVal::List(items)
    }
}

pub(crate) fn pack_tuple<B: UiBackend>(items: Vec<RtVal<B>>) -> RtVal<B> {
    if items.iter().all(RtVal::is_data) {
        RtVal::Data(HotVal::tuple(
            items
                .into_iter()
                .map(|i| i.into_hot().ok().unwrap())
                .collect(),
        ))
    } else {
        RtVal::Tuple(items)
    }
}

pub(crate) fn pack_opt<B: UiBackend>(opt: Option<RtVal<B>>) -> RtVal<B> {
    match opt {
        None => RtVal::Data(HotVal::none()),
        Some(v) => match v.into_hot() {
            Ok(h) => RtVal::Data(HotVal::some(h)),
            Err(rt) => RtVal::Opt(Some(Box::new(rt))),
        },
    }
}

pub(crate) fn into_rt_vec<B: UiBackend>(v: RtVal<B>) -> Option<Vec<RtVal<B>>> {
    match v {
        RtVal::List(items) => Some(items),
        RtVal::Data(HotVal::List(items)) => Some(
            Rc::unwrap_or_clone(items)
                .into_iter()
                .map(RtVal::Data)
                .collect(),
        ),
        _ => None,
    }
}

pub(crate) fn into_rt_tuple<B: UiBackend>(v: RtVal<B>) -> Option<Vec<RtVal<B>>> {
    match v {
        RtVal::Tuple(items) => Some(items),
        RtVal::Data(HotVal::Tuple(items)) => Some(items.iter().cloned().map(RtVal::Data).collect()),
        _ => None,
    }
}

pub(crate) fn into_rt_opt<B: UiBackend>(v: RtVal<B>) -> Option<Option<RtVal<B>>> {
    match v {
        RtVal::Opt(o) => Some(o.map(|b| *b)),
        RtVal::Data(HotVal::Opt(o)) => Some(o.map(|b| RtVal::Data(*b))),
        _ => None,
    }
}

/// `op` on two integers, the fast path of [`apply_binop`]: comparisons and checked arithmetic.
/// `None` for the operators left to the general path.
#[inline]
pub(crate) fn int_binop(op: BinOp, a: i64, b: i64) -> Option<Result<HotVal, &'static str>> {
    let checked = |v: Option<i64>, msg: &'static str| Some(v.map(HotVal::Int).ok_or(msg));
    Some(Ok(match op {
        BinOp::Eq => HotVal::Bool(a == b),
        BinOp::Ne => HotVal::Bool(a != b),
        BinOp::Lt => HotVal::Bool(a < b),
        BinOp::Le => HotVal::Bool(a <= b),
        BinOp::Gt => HotVal::Bool(a > b),
        BinOp::Ge => HotVal::Bool(a >= b),
        BinOp::Add => return checked(a.checked_add(b), "attempt to add with overflow"),
        BinOp::Sub => return checked(a.checked_sub(b), "attempt to subtract with overflow"),
        BinOp::Mul => return checked(a.checked_mul(b), "attempt to multiply with overflow"),
        BinOp::Div if b == 0 => return Some(Err("division by zero")),
        BinOp::Div => return checked(a.checked_div(b), "attempt to divide with overflow"),
        BinOp::Rem if b == 0 => return Some(Err("remainder by zero")),
        BinOp::Rem => {
            return checked(
                a.checked_rem(b),
                "attempt to calculate the remainder with overflow",
            )
        }
        _ => return None,
    }))
}

pub(crate) fn apply_binop<B: UiBackend>(
    backend: &B,
    op: BinOp,
    lhs: RtVal<B>,
    rhs: RtVal<B>,
) -> Result<RtVal<B>, String> {
    let (Some(l), Some(r)) = (lhs.as_hot(), rhs.as_hot()) else {
        return Err(format!(
            "cannot apply `{op:?}` to {} and {}",
            lhs.kind_name(),
            rhs.kind_name()
        ));
    };
    if let (HotVal::Int(a), HotVal::Int(b)) = (l, r) {
        if let Some(res) = int_binop(op, *a, *b) {
            return res.map(RtVal::Data).map_err(String::from);
        }
    }
    if matches!(l, HotVal::Opaque(_)) || matches!(r, HotVal::Opaque(_)) {
        if let Some(val) = backend.binop(op, l, r)? {
            return Ok(RtVal::Data(val));
        }
    }
    let res = match op {
        BinOp::Eq => HotVal::Bool(l == r),
        BinOp::Ne => HotVal::Bool(l != r),
        BinOp::Lt => HotVal::Bool(l < r),
        BinOp::Le => HotVal::Bool(l <= r),
        BinOp::Gt => HotVal::Bool(l > r),
        BinOp::Ge => HotVal::Bool(l >= r),
        BinOp::Add => match (l, r) {
            (HotVal::Int(a), HotVal::Int(b)) => HotVal::Int(
                a.checked_add(*b)
                    .ok_or_else(|| "attempt to add with overflow".to_string())?,
            ),
            (HotVal::Str(a), HotVal::Str(b)) => HotVal::str(format!("{a}{b}")),
            _ => match (l.as_float(), r.as_float()) {
                (Some(a), Some(b)) => HotVal::Float(a + b),
                _ => {
                    return Err(format!(
                        "cannot add {} and {}",
                        l.type_name(),
                        r.type_name()
                    ))
                }
            },
        },
        BinOp::Sub => match (l, r) {
            (HotVal::Int(a), HotVal::Int(b)) => HotVal::Int(
                a.checked_sub(*b)
                    .ok_or_else(|| "attempt to subtract with overflow".to_string())?,
            ),
            _ => match (l.as_float(), r.as_float()) {
                (Some(a), Some(b)) => HotVal::Float(a - b),
                _ => {
                    return Err(format!(
                        "cannot subtract {} and {}",
                        l.type_name(),
                        r.type_name()
                    ))
                }
            },
        },
        BinOp::Mul => match (l, r) {
            (HotVal::Int(a), HotVal::Int(b)) => HotVal::Int(
                a.checked_mul(*b)
                    .ok_or_else(|| "attempt to multiply with overflow".to_string())?,
            ),
            _ => match (l.as_float(), r.as_float()) {
                (Some(a), Some(b)) => HotVal::Float(a * b),
                _ => {
                    return Err(format!(
                        "cannot multiply {} and {}",
                        l.type_name(),
                        r.type_name()
                    ))
                }
            },
        },
        BinOp::Div => match (l, r) {
            (HotVal::Int(a), HotVal::Int(b)) => {
                if *b == 0 {
                    return Err("division by zero".into());
                }
                HotVal::Int(
                    a.checked_div(*b)
                        .ok_or_else(|| "attempt to divide with overflow".to_string())?,
                )
            }
            _ => match (l.as_float(), r.as_float()) {
                (Some(a), Some(b)) => HotVal::Float(a / b),
                _ => {
                    return Err(format!(
                        "cannot divide {} and {}",
                        l.type_name(),
                        r.type_name()
                    ))
                }
            },
        },
        BinOp::Rem => match (l, r) {
            (HotVal::Int(a), HotVal::Int(b)) => {
                if *b == 0 {
                    return Err("remainder by zero".into());
                }
                HotVal::Int(a.checked_rem(*b).ok_or_else(|| {
                    "attempt to calculate the remainder with overflow".to_string()
                })?)
            }
            _ => match (l.as_float(), r.as_float()) {
                (Some(a), Some(b)) => HotVal::Float(a % b),
                _ => return Err("cannot take remainder".into()),
            },
        },
        BinOp::BitAnd => match (l, r) {
            (HotVal::Int(a), HotVal::Int(b)) => HotVal::Int(a & b),
            (HotVal::Bool(a), HotVal::Bool(b)) => HotVal::Bool(a & b),
            _ => return Err("invalid `&` operands".into()),
        },
        BinOp::BitOr => match (l, r) {
            (HotVal::Int(a), HotVal::Int(b)) => HotVal::Int(a | b),
            (HotVal::Bool(a), HotVal::Bool(b)) => HotVal::Bool(a | b),
            _ => return Err("invalid `|` operands".into()),
        },
        BinOp::BitXor => match (l, r) {
            (HotVal::Int(a), HotVal::Int(b)) => HotVal::Int(a ^ b),
            (HotVal::Bool(a), HotVal::Bool(b)) => HotVal::Bool(a ^ b),
            _ => return Err("invalid `^` operands".into()),
        },
        BinOp::Shl => match (l, r) {
            (HotVal::Int(a), HotVal::Int(b)) => HotVal::Int(
                u32::try_from(*b)
                    .ok()
                    .and_then(|s| a.checked_shl(s))
                    .ok_or_else(|| "attempt to shift left with overflow".to_string())?,
            ),
            _ => return Err("invalid `<<` operands".into()),
        },
        BinOp::Shr => match (l, r) {
            (HotVal::Int(a), HotVal::Int(b)) => HotVal::Int(
                u32::try_from(*b)
                    .ok()
                    .and_then(|s| a.checked_shr(s))
                    .ok_or_else(|| "attempt to shift right with overflow".to_string())?,
            ),
            _ => return Err("invalid `>>` operands".into()),
        },
        BinOp::And | BinOp::Or => unreachable!("short-circuited"),
    };
    Ok(RtVal::Data(res))
}

pub(crate) fn cast_val<B: UiBackend>(v: RtVal<B>, ty: &str) -> Result<RtVal<B>, String> {
    let Some(h) = v.as_hot() else {
        return Err(format!("cannot cast {} to `{ty}`", v.kind_name()));
    };
    match ty {
        "f32" | "f64" => h
            .as_float()
            .map(|f| RtVal::Data(HotVal::Float(f)))
            .ok_or_else(|| format!("cannot cast {} to `{ty}`", h.type_name())),
        "i8" | "i16" | "i32" | "i64" | "isize" | "u8" | "u16" | "u32" | "u64" | "usize" => {
            let i = match h {
                HotVal::Int(i) => *i,
                HotVal::Float(f) => {
                    // Float to integer saturates at the target's bounds, as in Rust.
                    let f = *f;
                    return Ok(RtVal::Data(HotVal::Int(match ty {
                        "i8" => f as i8 as i64,
                        "i16" => f as i16 as i64,
                        "i32" => f as i32 as i64,
                        "u8" => f as u8 as i64,
                        "u16" => f as u16 as i64,
                        "u32" => f as u32 as i64,
                        "u64" | "usize" => (f as u64).min(i64::MAX as u64) as i64,
                        _ => f as i64,
                    })));
                }
                HotVal::Bool(b) => i64::from(*b),
                HotVal::Char(c) => *c as i64,
                _ => return Err(format!("cannot cast {} to `{ty}`", h.type_name())),
            };
            // Integer to integer truncates to the target width, as in Rust. Values are 64-bit,
            // so a `u64` above `i64::MAX` cannot be represented and keeps its bits.
            Ok(RtVal::Data(HotVal::Int(match ty {
                "i8" => i as i8 as i64,
                "i16" => i as i16 as i64,
                "i32" => i as i32 as i64,
                "u8" => i as u8 as i64,
                "u16" => i as u16 as i64,
                "u32" => i as u32 as i64,
                _ => i,
            })))
        }
        _ => Ok(v),
    }
}

pub(crate) fn format_rt_val<B: UiBackend>(val: &RtVal<B>, spec: &FmtArg) -> String {
    let raw = match val {
        RtVal::Data(h) => {
            if spec.debug {
                format!("{h:?}")
            } else if let Some(prec) = spec.precision {
                match h.as_float() {
                    Some(f) => format!("{f:.prec$}"),
                    None => h.display(),
                }
            } else {
                h.display()
            }
        }
        other => format!("<{}>", other.kind_name()),
    };
    let Some(width) = spec.width else {
        return raw;
    };
    let len = raw.chars().count();
    if len >= width {
        return raw;
    }
    let pad_n = width - len;
    let pad_ch = if spec.zero_pad { '0' } else { ' ' };
    match spec.align {
        Some('<') => format!("{raw}{}", pad_ch.to_string().repeat(pad_n)),
        Some('^') => {
            let left = pad_n / 2;
            let right = pad_n - left;
            format!(
                "{}{raw}{}",
                pad_ch.to_string().repeat(left),
                pad_ch.to_string().repeat(right)
            )
        }
        _ => format!("{}{raw}", pad_ch.to_string().repeat(pad_n)),
    }
}

/// `!` (`neg` false) or unary `-` (`neg` true) on a value. Negating `i64::MIN` is an overflow
/// error, as in Rust's debug builds.
pub(crate) fn apply_unary<B: UiBackend>(neg: bool, v: &RtVal<B>) -> Result<RtVal<B>, String> {
    if neg {
        match v.as_hot() {
            Some(HotVal::Int(i)) => i
                .checked_neg()
                .map(|n| RtVal::Data(HotVal::Int(n)))
                .ok_or_else(|| "attempt to negate with overflow".to_string()),
            Some(HotVal::Float(f)) => Ok(RtVal::Data(HotVal::Float(-f))),
            _ => Err(format!("cannot negate {}", v.kind_name())),
        }
    } else {
        match v.as_hot() {
            Some(HotVal::Bool(b)) => Ok(RtVal::Data(HotVal::Bool(!b))),
            Some(HotVal::Int(i)) => Ok(RtVal::Data(HotVal::Int(!i))),
            _ => Err(format!("cannot apply `!` to {}", v.kind_name())),
        }
    }
}
