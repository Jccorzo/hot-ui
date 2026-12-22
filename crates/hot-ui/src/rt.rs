//! The runtime library both engines share: methods on data, lists, options, strings and numbers,
//! slots, state, window and context; binary operators, casts and `format!` arguments.
//!
//! An engine provides a [`Runtime`] (its diagnostics, limit checks and closure calls) and gets the
//! same behaviour, the same messages and the same limits as the other.

use crate::backend::{HotClosure, RtVal, UiBackend};
use crate::diag::{closest_match, BinOp, HotDiagnostic, Span};
use crate::engine::OutsideItem;
use crate::fmtspec::FmtArg;
use crate::slots::HotSlots;
use crate::text::{self, Bounded, Sink, Stop};
use crate::value::{EnumFields, HotVal, LocalStateHandle};
use std::rc::Rc;

/// What an unknown method was called on, for its "did you mean" hint.
#[derive(Clone, Copy)]
pub(crate) enum HintOn<'a> {
    /// An element under construction (or a finished one).
    Element,
    /// A value of this type (see [`value_type_name`]).
    Value(&'a str),
    /// Something else (`window`, `cx`, an `Option`, a list): under an outside filter, only the
    /// engine's own method names are offered.
    Other,
}

/// The type name the outside filter is told for a value: an enum's or struct's name, an opaque
/// value's short type name, else the kind of value (`string`, `integer`).
pub(crate) fn value_type_name(v: &HotVal) -> &str {
    match v {
        HotVal::Enum { ty, .. } => ty,
        HotVal::Struct(s) => &s.name,
        HotVal::Opaque(o) if !v.is_int() => o.short_type_name(),
        _ => v.type_name(),
    }
}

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
    "for_each",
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
    "pow",
    "rem_euclid",
    "signum",
    "abs_diff",
    "powi",
    "powf",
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
    fn ctx(&mut self) -> crate::vm::nested::HostCtx<'_, B>;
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
    /// A text that becomes a string value: it stops before passing the string limit (or the
    /// heap the run has left), and its walks may visit as many values as the run has
    /// operations left.
    fn text_value(&self) -> Bounded;
    /// A text a diagnostic shows: cut at the string limit.
    fn text_preview(&self) -> Bounded;
    /// Charges the values `out`'s walks visited to the run's operations, and gives the text, or
    /// the diagnostic at `span` of the limit that stopped it (a preview that was cut ends with
    /// `…` instead).
    fn text_finish(
        &mut self,
        out: Bounded,
        stopped: Result<(), Stop>,
        span: Span,
    ) -> EResult<String>;
    /// Counts `bytes` against the run's heap budget.
    fn alloc_bytes(&mut self, bytes: usize, span: Span) -> EResult<()>;
    /// `a == b`, compared part by part, each value visited inside a compound counted as one of
    /// the run's operations; running out is the run's fuel diagnostic at `span`.
    fn eq_counted(&mut self, a: &HotVal, b: &HotVal, span: Span) -> EResult<bool>;
    /// Counts `ops` of the run's operations (work a builtin does in proportion to a
    /// collection); running out is the run's fuel diagnostic at `span`.
    fn charge(&mut self, ops: u64, span: Span) -> EResult<()>;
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

    /// Whether the running engine lets guest code reach `item` (see
    /// [`crate::HotEngine::set_outside_filter`]).
    fn outside_allows(&self, item: OutsideItem<'_>) -> bool;

    /// Whether the running engine has an outside filter.
    fn outside_filtered(&self) -> bool;

    /// Whether the running engine's context filter lets guest code call `method` of the window
    /// (`window`) or the app context (see [`crate::HotEngine::set_context_filter`]).
    fn context_allows(&self, window: bool, method: &str) -> bool;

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
        self.method_hint_on(typo, HintOn::Other)
    }

    /// A "did you mean" hint for an unknown method of `on`: under an outside filter, the
    /// backend's and the host's method names are offered only when it allows them there.
    fn method_hint_on(&self, typo: &str, on: HintOn<'_>) -> Option<String> {
        let backend = self.backend();
        let backend_methods = backend.known_methods();
        let host_methods = backend.host().method_names();
        let filtered = self.outside_filtered();
        // A backend name is an element method or a value method of the backend; a host name
        // is a method of a host type.
        let allowed = |m: &str, host_table: bool| {
            !filtered
                || match on {
                    HintOn::Element => self.outside_allows(OutsideItem::ElementMethod(m)),
                    HintOn::Value(type_name) if host_table => {
                        self.outside_allows(OutsideItem::HostMethod {
                            type_name,
                            method: m,
                        })
                    }
                    HintOn::Value(type_name) => self.outside_allows(OutsideItem::ValueMethod {
                        type_name,
                        method: m,
                    }),
                    HintOn::Other => false,
                }
        };
        let candidates = backend_methods
            .iter()
            .copied()
            .filter(|m| allowed(m, false))
            .chain(host_methods.iter().copied().filter(|m| allowed(m, true)))
            .chain(BUILTIN_METHODS.iter().copied());
        closest_match(typo, candidates).map(|s| format!("Did you mean '.{s}()'?"))
    }
}

/// The index in a list of element `k` of its part `from..to` (see
/// [`crate::compiler::alias::SLICE_AT`]), with Rust's checks and panic texts.
fn slice_element<'a, B: UiBackend, R: Runtime<'a, B> + ?Sized>(
    rt: &mut R,
    strict: bool,
    args: &[RtVal<B>],
    span: Span,
) -> EResult<RtVal<B>> {
    let int = |i: usize| {
        args.get(i)
            .and_then(RtVal::as_hot)
            .and_then(HotVal::int_value)
    };
    let inclusive = matches!(
        args.get(2).and_then(RtVal::as_hot),
        Some(HotVal::Bool(true))
    );
    let (Some(from), Some(to), Some(len), Some(k)) = (int(0), int(1), int(3), int(4)) else {
        return rt.err(span, "a part of a list is indexed by integers");
    };
    if from < 0 || to < 0 {
        return rt.err(span, "a range of indexes cannot be negative");
    }
    let end = to + i128::from(inclusive);
    if from > len && to == len && !inclusive {
        return rt.err(
            span,
            format!("range start index {from} out of range for slice of length {len}"),
        );
    }
    if from > end {
        return rt.err(
            span,
            format!("slice index starts at {from} but ends at {end}"),
        );
    }
    if end > len {
        return rt.err(
            span,
            format!("range end index {end} out of range for slice of length {len}"),
        );
    }
    let n = end - from;
    let k = if k == -1 && !strict { n - 1 } else { k };
    if k < 0 || k >= n {
        if strict {
            return rt.err(
                span,
                format!("index out of bounds: the len is {n} but the index is {k}"),
            );
        }
        return Ok(RtVal::Data(HotVal::Int(i64::MAX)));
    }
    Ok(RtVal::Data(int_val(from + k)))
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
    if segs.len() == 1
        && (last == crate::compiler::alias::SLICE_AT || last == crate::compiler::alias::SLICE_GET)
    {
        return slice_element(rt, last == crate::compiler::alias::SLICE_AT, &args, span).map(Ok);
    }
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
                    HotVal::Bool(b) => HotVal::Int(i64::from(*b)),
                    HotVal::Char(c) => HotVal::Int(i64::from(*c as u32)),
                    other if other.is_int() => other.clone(),
                    other => {
                        return rt.err(
                            span,
                            format!("cannot convert {} to {}", other.type_name(), segs[0]),
                        );
                    }
                };
                return Ok(Ok(RtVal::Data(i)));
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
    let allowed = rt.outside_allows(OutsideItem::Function {
        path: segs,
        host_table: false,
    });
    let backend = rt.backend();
    let mut ctx = rt.ctx();
    let out = if allowed {
        backend.call_fn(segs, args, &mut ctx)
    } else {
        Ok(None)
    };
    drop(ctx);
    match out {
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
    // Under an outside filter, only the functions it allows are offered.
    let filtered = rt.outside_filtered();
    let allowed = |path: &str, host_table: bool| {
        !filtered || {
            let segs: Vec<String> = path.split("::").map(str::to_string).collect();
            rt.outside_allows(OutsideItem::Function {
                path: &segs,
                host_table,
            })
        }
    };
    let candidates = backend_fns
        .iter()
        .copied()
        .filter(|p| allowed(p, false))
        .chain(
            host_fns
                .iter()
                .map(String::as_str)
                .filter(|p| allowed(p, true)),
        );
    closest_path(typo, candidates).map(|s| format!("Did you mean `{s}(...)`?"))
}

/// The candidate path nearest `typo`, comparing as many trailing segments as the shorter of the
/// two has: `egui::Color32::from_rgbx` is near `Color32::from_rgb`, and `Knob::neww` near
/// `kit::Knob::new`.
fn closest_path<'c>(typo: &str, candidates: impl IntoIterator<Item = &'c str>) -> Option<&'c str> {
    fn tail(p: &str, n: usize) -> &str {
        let mut at = p.len();
        for _ in 0..n {
            match p[..at].rfind("::") {
                Some(i) => at = i,
                None => return p,
            }
        }
        &p[at + 2..]
    }
    let typo_segs = typo.split("::").count();
    let mut best: Option<(&'c str, usize)> = None;
    for cand in candidates {
        let n = typo_segs.min(cand.split("::").count());
        let (t, c) = (tail(typo, n), tail(cand, n));
        if t == c {
            continue;
        }
        let max_dist = match t.len() {
            0..=2 => 1,
            3..=5 => 2,
            _ => 3,
        };
        let dist = crate::diag::levenshtein(t, c);
        if dist <= max_dist && best.is_none_or(|(_, d)| dist < d) {
            best = Some((cand, dist));
        }
    }
    best.map(|(s, _)| s)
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
                .and_then(saturating_int)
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
                .and_then(saturating_int)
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
            Some(other) => {
                let mut out = rt.text_value();
                let stopped = text::write_display(other, &mut out);
                rt.text_finish(out, stopped, span)?
            }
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
    let out = backend.window_method(method, args, &mut ctx);
    drop(ctx);
    match out {
        Ok(Some(v)) => Ok(v),
        Ok(None) => {
            let hint = context_hint(rt, method, true, backend.known_window_methods());
            rt.err_hint(
                span,
                format!(
                    "unknown method `.{method}()` on {}",
                    backend.window_type_name()
                ),
                hint,
            )
        }
        Err(m) => rt.err(span, m),
    }
}

/// A "did you mean" hint for an unknown method of the window (`window`) or the app context:
/// among `known` (or the methods hints are made of, without a list), only the ones the context
/// filter allows, as a refused method reads as absent.
fn context_hint<'a, B: UiBackend, R: Runtime<'a, B> + ?Sized>(
    rt: &R,
    typo: &str,
    window: bool,
    known: Option<Vec<&'static str>>,
) -> Option<String> {
    let hint = |s: &str| format!("Did you mean '.{s}()'?");
    match known {
        Some(names) => closest_match(
            typo,
            names.into_iter().filter(|m| rt.context_allows(window, m)),
        )
        .map(hint),
        None => {
            let h = rt.method_hint(typo)?;
            let name = h
                .strip_prefix("Did you mean '.")
                .and_then(|r| r.strip_suffix("()'?"))?;
            rt.context_allows(window, name).then_some(h)
        }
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
    let out = backend.cx_method(method, args, &mut ctx);
    drop(ctx);
    match out {
        Ok(Some(v)) => Ok(v),
        Ok(None) => {
            let hint = context_hint(rt, method, false, backend.known_cx_methods());
            rt.err_hint(
                span,
                format!("unknown method `.{method}()` on {}", backend.cx_type_name()),
                hint,
            )
        }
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
    // The work of a method that walks or moves the list, in proportion to its length.
    if !matches!(method, "len" | "count" | "is_empty") {
        rt.charge((items.len() / crate::vm::ELEMS_PER_OP) as u64, span)?;
    }
    match method {
        "len" | "count" => Ok(RtVal::Data(HotVal::Int(items.len() as i64))),
        "is_empty" => Ok(RtVal::Data(HotVal::Bool(items.is_empty()))),
        "iter" | "into_iter" | "cloned" | "copied" | "clone" | "as_slice" => Ok(pack_list(items)),
        "collect" => {
            if turbofish == Some("String") {
                join_text(rt, items.iter().filter_map(RtVal::as_hot), "", span)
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
                .and_then(saturating_int)
                .unwrap_or(0)
                .max(0) as usize;
            Ok(pack_list(items.into_iter().take(n).collect()))
        }
        "skip" => {
            let n = args
                .first()
                .and_then(RtVal::as_hot)
                .and_then(saturating_int)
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
                .and_then(saturating_int)
                .unwrap_or(-1);
            if ix >= 0 && (ix as usize) < items.len() {
                Ok(pack_opt(Some(items.into_iter().nth(ix as usize).unwrap())))
            } else {
                Ok(RtVal::Data(HotVal::none()))
            }
        }
        "contains" => {
            let needle = args.first().and_then(RtVal::as_hot);
            let found = match needle {
                Some(n) => contains_counted(rt, items.iter().filter_map(RtVal::as_hot), n, span)?,
                None => false,
            };
            Ok(RtVal::Data(HotVal::Bool(found)))
        }
        "join" => {
            let sep = args.first().and_then(RtVal::as_str).unwrap_or("");
            join_text(rt, items.iter().filter_map(RtVal::as_hot), sep, span)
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
        "for_each" => {
            let cl = args
                .pop()
                .ok_or_else(|| Flow::Err(rt.diag(span, "`.for_each` expects closure", None)))?;
            for item in items {
                let c = cl.try_clone().ok_or_else(|| {
                    Flow::Err(rt.diag(
                        span,
                        "`.for_each` closure must be callable repeatedly",
                        None,
                    ))
                })?;
                rt.call_rt_closure(c, vec![item], span)?;
            }
            Ok(RtVal::Data(HotVal::Unit))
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
                        out.extend(crate::nest::list_items(sub).into_iter().map(RtVal::Data));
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
            let mut int_sum = HotVal::Int(0);
            let mut float_sum = 0.0f64;
            let mut is_float = false;
            for item in items {
                match item.as_hot() {
                    Some(HotVal::Float(f)) => {
                        is_float = true;
                        float_sum += f;
                    }
                    Some(h) => {
                        if let Some(i) = h.int_value() {
                            float_sum += i as f64;
                            if !is_float {
                                let total = int_sum.int_value().unwrap_or_default();
                                int_sum = int_op(BinOp::Add, total, i)
                                    .map_err(|m| Flow::Err(rt.diag(span, m, None)))?;
                            }
                        }
                    }
                    None => {}
                }
            }
            Ok(RtVal::Data(if is_float {
                HotVal::Float(float_sum)
            } else {
                int_sum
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
                        .and_then(saturating_int)
                        .unwrap_or(-1);
                    return Ok(RtVal::Data(if ix >= 0 && (ix as usize) < items.len() {
                        HotVal::some(items[ix as usize].clone())
                    } else {
                        HotVal::none()
                    }));
                }
                "contains" => {
                    let found = match args.first().and_then(RtVal::as_hot) {
                        Some(n) => contains_counted(rt, items.iter(), n, span)?,
                        None => false,
                    };
                    return Ok(RtVal::Data(HotVal::Bool(found)));
                }
                "iter" | "into_iter" | "cloned" | "copied" | "clone" | "as_slice" => {
                    return Ok(RtVal::Data(HotVal::List(items)));
                }
                // Text from the items where they are, without a copy of the list.
                "join" => {
                    let sep = args.first().and_then(RtVal::as_str).unwrap_or("");
                    return join_text(rt, items.iter(), sep, span);
                }
                "collect" if turbofish == Some("String") => {
                    return join_text(rt, items.iter(), "", span);
                }
                _ => {}
            }
            let rt_items = crate::nest::list_items(items)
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
            if !matches!(val, HotVal::Opaque(_)) || val.is_int() {
                let mut out = rt.text_value();
                let stopped = text::write_display(&val, &mut out);
                let s = rt.text_finish(out, stopped, span)?;
                rt.alloc_bytes(s.len(), span)?;
                return Ok(RtVal::Data(HotVal::str(s)));
            }
        }
        _ => {}
    }

    // String methods.
    if let HotVal::Str(ref s) = val {
        // Each reads the string and the strings it is given (and writes a result about as
        // long): one operation per `STR_BYTES_PER_OP` bytes. `repeat` writes its result.
        if !matches!(method, "len" | "is_empty" | "as_str") {
            let mut bytes = s.len() as u64;
            for a in &args {
                if let Some(HotVal::Str(t)) = a.as_hot() {
                    bytes += t.len() as u64;
                }
            }
            if method == "repeat" {
                let n = args
                    .first()
                    .and_then(RtVal::as_hot)
                    .and_then(HotVal::int_value)
                    .unwrap_or(0)
                    .clamp(0, i128::from(u32::MAX)) as u64;
                let total = u128::from(s.len() as u64) * u128::from(n);
                rt.check_str(total, span)?;
                bytes = bytes.saturating_add(total as u64);
            }
            rt.charge(bytes / crate::deep::STR_BYTES_PER_OP as u64, span)?;
        }
        match method {
            "len" => return Ok(RtVal::Data(HotVal::Int(s.len() as i64))),
            "is_empty" => return Ok(RtVal::Data(HotVal::Bool(s.is_empty()))),
            "as_str" => return Ok(RtVal::Data(val)),
            "trim" => return Ok(RtVal::Data(HotVal::str(s.trim()))),
            "trim_start" => return Ok(RtVal::Data(HotVal::str(s.trim_start()))),
            "trim_end" => return Ok(RtVal::Data(HotVal::str(s.trim_end()))),
            "to_lowercase" | "to_uppercase" => {
                // Case mapping can grow a string (`ß` is `SS`): its length is known before it
                // is built (a final `Σ` is `ς` or `σ`, two bytes either way).
                let lower = method == "to_lowercase";
                let len: usize = s
                    .chars()
                    .map(|c| {
                        if lower {
                            c.to_lowercase().map(char::len_utf8).sum::<usize>()
                        } else {
                            c.to_uppercase().map(char::len_utf8).sum::<usize>()
                        }
                    })
                    .sum();
                rt.check_str(len as u128, span)?;
                rt.alloc_bytes(len, span)?;
                let mapped = if lower {
                    s.to_lowercase()
                } else {
                    s.to_uppercase()
                };
                return Ok(RtVal::Data(HotVal::str(mapped)));
            }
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
                    .and_then(saturating_int)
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
    if let Some(i) = val.int_value() {
        if let Some(out) = int_method(i, method, &args, turbofish) {
            return out
                .map(RtVal::Data)
                .map_err(|m| Flow::Err(rt.diag(span, m, None)));
        }
    }
    if let HotVal::Float(f) = val {
        match method {
            "abs" => return Ok(RtVal::Data(HotVal::Float(f.abs()))),
            "is_nan" if args.is_empty() => return Ok(RtVal::Data(HotVal::Bool(f.is_nan()))),
            "is_finite" if args.is_empty() => return Ok(RtVal::Data(HotVal::Bool(f.is_finite()))),
            "is_infinite" if args.is_empty() => {
                return Ok(RtVal::Data(HotVal::Bool(f.is_infinite())))
            }
            "signum" if args.is_empty() => return Ok(RtVal::Data(HotVal::Float(f.signum()))),
            "powi" | "powf" | "rem_euclid" => {
                let Some(o) = args.first().and_then(RtVal::as_f64) else {
                    return Err(Flow::Err(rt.diag(
                        span,
                        format!("`.{method}()` expects a number"),
                        None,
                    )));
                };
                let out = match method {
                    "powi" => f.powi(o as i32),
                    "powf" => f.powf(o),
                    _ => f.rem_euclid(o),
                };
                return Ok(RtVal::Data(HotVal::Float(out)));
            }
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
                // `f64::clamp` panics unless `lo <= hi`, both numbers.
                if lo.is_nan() || hi.is_nan() || lo > hi {
                    return Err(Flow::Err(rt.diag(
                        span,
                        format!("`.clamp({lo}, {hi})`: the minimum must be at most the maximum, and neither NaN"),
                        None,
                    )));
                }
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
                        let shown = preview_of(rt, &payload, span)?;
                        rt.err(span, format!("called `Result::unwrap()` on `Err({shown})`"))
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
                        let shown = preview_of(rt, &payload, span)?;
                        rt.err(span, format!("{msg}: {shown}"))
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
    // A method the outside filter refuses is one the type does not have.
    let type_name = value_type_name(&val);
    let backend = rt.backend();
    if let Some(host_meth) = backend.host().method_for(&val) {
        if rt.outside_allows(OutsideItem::HostMethod { type_name, method }) {
            let mut ctx = rt.ctx();
            let out = host_meth(&val, method, args, &mut ctx);
            drop(ctx);
            if let Some(res) = out.map_err(|m| Flow::Err(rt.diag(span, m, None)))? {
                return Ok(res);
            }
        }
        return rt.err_hint(
            span,
            format!("unknown method `.{method}()` on {}", val.type_name()),
            rt.method_hint_on(method, HintOn::Value(value_type_name(&val))),
        );
    }

    // Backend value methods (e.g. Hsla::opacity, Pixels math, SharedString helpers).
    if rt.outside_allows(OutsideItem::ValueMethod { type_name, method }) {
        let backend = rt.backend();
        let mut ctx = rt.ctx();
        let out = backend.value_method(&val, method, args, &mut ctx);
        drop(ctx);
        if let Some(res) = out.map_err(|m| Flow::Err(rt.diag(span, m, None)))? {
            return Ok(res);
        }
    }
    rt.err_hint(
        span,
        format!("unknown method `.{method}()` on {}", val.type_name()),
        rt.method_hint_on(method, HintOn::Value(value_type_name(&val))),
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
            crate::nest::list_items(items)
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
        RtVal::Data(HotVal::Tuple(items)) => {
            Some(crate::nest::tuple_items(&items).map(RtVal::Data).collect())
        }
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

/// A built-in method of the integers, on one of the engine's integers: `None` when `method` is
/// not one of them. Two operands that fit in `i64` keep the behaviour of the earlier releases;
/// an operand above `i64::MAX` is unsigned, as in [`int_op`].
///
/// `ty` is the signed type the source gives the operands of a subtraction, when it does.
fn int_method<B: UiBackend>(
    i: i128,
    method: &str,
    args: &[RtVal<B>],
    ty: Option<&str>,
) -> Option<Result<HotVal, String>> {
    let arg = |k: usize| {
        args.get(k)
            .and_then(RtVal::as_hot)
            .and_then(HotVal::int_value)
            .ok_or_else(|| format!("`.{method}()` expects an integer argument"))
    };
    let wide = |o: i128| i > i128::from(i64::MAX) || o > i128::from(i64::MAX);
    // A negative operand is of a signed type. Two that are not negative can be of either, and
    // subtract as unsigned ones (`len.checked_sub(1)`).
    let signed = |o: i128| (i < 0 || o < 0) && !wide(o);
    // The bounds of the type, when it is known.
    let range = ty.filter(|_| crate::lower::SIGNED_SUBS.contains(&method));
    let range = range.and_then(|ty| match ty {
        "i8" => Some((i8::MIN.into(), i8::MAX.into())),
        "i16" => Some((i16::MIN.into(), i16::MAX.into())),
        "i32" => Some((i32::MIN.into(), i32::MAX.into())),
        "i64" | "isize" => Some((i64::MIN.into(), i64::MAX.into())),
        // As far as the engine's integers go.
        "i128" => Some((i64::MIN.into(), u64::MAX.into())),
        _ => None,
    });
    let run = || -> Result<HotVal, String> {
        Ok(match method {
            "abs" if i < 0 => int_neg(i)?,
            "abs" => int_val(i),
            "min" => int_val(i.min(arg(0)?)),
            "max" => int_val(i.max(arg(0)?)),
            "clamp" => {
                let (lo, hi) = (arg(0)?, arg(1)?);
                if lo > hi {
                    return Err(format!(
                        "`.clamp({lo}, {hi})`: the minimum is above the maximum"
                    ));
                }
                int_val(i.clamp(lo, hi))
            }
            "saturating_sub" | "checked_sub" if range.is_some() => {
                let ((lo, hi), d) = (range.unwrap_or_default(), i - arg(0)?);
                match method {
                    "saturating_sub" => int_val(d.clamp(lo, hi)),
                    _ if (lo..=hi).contains(&d) => HotVal::some(int_val(d)),
                    _ => HotVal::none(),
                }
            }
            "pow" => {
                let n =
                    u32::try_from(arg(0)?).map_err(|_| "`.pow(n)` expects a `u32`".to_string())?;
                let out = match i64::try_from(i) {
                    Ok(i) => i.checked_pow(n).map(HotVal::Int),
                    Err(_) => (i as u64).checked_pow(n).map(HotVal::from_u64),
                };
                out.ok_or(overflow_msg(BinOp::Mul))?
            }
            "rem_euclid" => match arg(0)? {
                0 => return Err("attempt to calculate the remainder with a divisor of zero".into()),
                -1 if i == i128::from(i64::MIN) => return Err(overflow_msg(BinOp::Rem).into()),
                o => int_val(i.rem_euclid(o)),
            },
            "signum" => int_val(i.signum()),
            "abs_diff" => int_val((i - arg(0)?).abs()),
            "saturating_sub" => {
                let o = arg(0)?;
                if signed(o) {
                    HotVal::Int((i as i64).saturating_sub(o as i64))
                } else {
                    int_val((i - o).max(0))
                }
            }
            "saturating_add" => {
                let o = arg(0)?;
                if wide(o) {
                    int_val((i + o).clamp(0, i128::from(u64::MAX)))
                } else {
                    HotVal::Int((i as i64).saturating_add(o as i64))
                }
            }
            "wrapping_add" | "wrapping_sub" | "wrapping_mul" => {
                let o = arg(0)?;
                let f: fn(u64, u64) -> u64 = match method {
                    "wrapping_add" => u64::wrapping_add,
                    "wrapping_sub" => u64::wrapping_sub,
                    _ => u64::wrapping_mul,
                };
                // Two's complement: the same bits for `i64` and `u64`, read back as the type.
                let bits = f(i as u64, o as u64);
                if wide(o) {
                    HotVal::from_u64(bits)
                } else {
                    HotVal::Int(bits as i64)
                }
            }
            "checked_sub" => {
                let o = arg(0)?;
                if signed(o) {
                    (i as i64)
                        .checked_sub(o as i64)
                        .map_or_else(HotVal::none, |v| HotVal::some(HotVal::Int(v)))
                } else if i >= o {
                    HotVal::some(int_val(i - o))
                } else {
                    HotVal::none()
                }
            }
            "checked_add" | "checked_mul" | "checked_div" | "checked_rem" => {
                let op = match method {
                    "checked_add" => BinOp::Add,
                    "checked_mul" => BinOp::Mul,
                    "checked_div" => BinOp::Div,
                    _ => BinOp::Rem,
                };
                match int_op(op, i, arg(0)?) {
                    Ok(v) => HotVal::some(v),
                    Err(_) => HotVal::none(),
                }
            }
            _ => return Err(format!("unknown method `.{method}()` on an integer")),
        })
    };
    matches!(
        method,
        "abs"
            | "min"
            | "max"
            | "clamp"
            | "saturating_sub"
            | "saturating_add"
            | "wrapping_add"
            | "wrapping_sub"
            | "wrapping_mul"
            | "checked_sub"
            | "checked_add"
            | "checked_mul"
            | "checked_div"
            | "checked_rem"
            | "pow"
            | "rem_euclid"
            | "signum"
            | "abs_diff"
    )
    .then(run)
}

/// An integer as an `i64`, saturating a value above `i64::MAX` (a count, an index or a bound,
/// where such a value is out of range anyway); a `Float` with no fraction counts too.
pub(crate) fn saturating_int(h: &HotVal) -> Option<i64> {
    h.as_i128()
        .map(|v| v.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64)
}

/// The message for an integer the engine cannot hold.
pub(crate) fn wide_int_error(what: &str) -> String {
    format!("`{what}` does not fit the engine's integers (64 bits: from `i64::MIN` to `u64::MAX`)")
}

fn overflow_msg(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "attempt to add with overflow",
        BinOp::Sub => "attempt to subtract with overflow",
        BinOp::Mul => "attempt to multiply with overflow",
        BinOp::Div => "attempt to divide with overflow",
        BinOp::Rem => "attempt to calculate the remainder with overflow",
        BinOp::Shl => "attempt to shift left with overflow",
        BinOp::Shr => "attempt to shift right with overflow",
        _ => "integer overflow",
    }
}

/// `op` on two of the engine's integers (`i64::MIN` to `u64::MAX`): the one definition of
/// integer arithmetic, shared by the VM, const folding and the built-in methods.
///
/// The engine does not track integer types. Two values that fit in `i64` compute as `i64`
/// (checked for overflow, bitwise operators on their bits). A value above `i64::MAX` can only be
/// of an unsigned type, so an operation with one computes as `u64`: checked for overflow (a
/// negative operand is one), bitwise operators on the two's complement bits.
pub(crate) fn int_op(op: BinOp, a: i128, b: i128) -> Result<HotVal, &'static str> {
    if let (Ok(x), Ok(y)) = (i64::try_from(a), i64::try_from(b)) {
        if let Some(res) = int_binop(op, x, y) {
            return res;
        }
        let shift = |f: fn(i64, u32) -> Option<i64>| {
            u32::try_from(y)
                .ok()
                .and_then(|s| f(x, s))
                .map(HotVal::Int)
                .ok_or(overflow_msg(op))
        };
        return match op {
            BinOp::BitAnd => Ok(HotVal::Int(x & y)),
            BinOp::BitOr => Ok(HotVal::Int(x | y)),
            BinOp::BitXor => Ok(HotVal::Int(x ^ y)),
            BinOp::Shl => shift(i64::checked_shl),
            BinOp::Shr => shift(i64::checked_shr),
            _ => Err("invalid integer operator"),
        };
    }
    let msg = overflow_msg(op);
    let u = |v: i128| u64::try_from(v).map_err(|_| msg);
    // The low 64 bits, as `as u64` reads them.
    let bits = |v: i128| v as u64;
    let shift = |v: i128| u32::try_from(v).ok().filter(|s| *s < u64::BITS).ok_or(msg);
    let r = match op {
        BinOp::Eq => return Ok(HotVal::Bool(a == b)),
        BinOp::Ne => return Ok(HotVal::Bool(a != b)),
        BinOp::Lt => return Ok(HotVal::Bool(a < b)),
        BinOp::Le => return Ok(HotVal::Bool(a <= b)),
        BinOp::Gt => return Ok(HotVal::Bool(a > b)),
        BinOp::Ge => return Ok(HotVal::Bool(a >= b)),
        BinOp::Add => u(a)?.checked_add(u(b)?).ok_or(msg)?,
        BinOp::Sub => u(a)?.checked_sub(u(b)?).ok_or(msg)?,
        BinOp::Mul => u(a)?.checked_mul(u(b)?).ok_or(msg)?,
        BinOp::Div if b == 0 => return Err("division by zero"),
        BinOp::Div => u(a)? / u(b)?,
        BinOp::Rem if b == 0 => return Err("remainder by zero"),
        BinOp::Rem => u(a)? % u(b)?,
        BinOp::BitAnd => bits(a) & bits(b),
        BinOp::BitOr => bits(a) | bits(b),
        BinOp::BitXor => bits(a) ^ bits(b),
        BinOp::Shl => u(a)? << shift(b)?,
        BinOp::Shr => u(a)? >> shift(b)?,
        BinOp::And | BinOp::Or => return Err("invalid integer operator"),
    };
    Ok(HotVal::from_u64(r))
}

/// Unary `-` on one of the engine's integers: a value above `i64::MAX` is unsigned, and
/// negating `i64::MIN` overflows, as in Rust.
pub(crate) fn int_neg(v: i128) -> Result<HotVal, &'static str> {
    i64::try_from(v)
        .ok()
        .and_then(i64::checked_neg)
        .map(HotVal::Int)
        .ok_or("attempt to negate with overflow")
}

/// `!` on one of the engine's integers (on its bits; a value above `i64::MAX` is a `u64`).
pub(crate) fn int_not(v: i128) -> HotVal {
    match i64::try_from(v) {
        Ok(i) => HotVal::Int(!i),
        Err(_) => HotVal::from_u64(!(v as u64)),
    }
}

/// The integer `v` (in the engine's range by construction).
pub(crate) fn int_val(v: i128) -> HotVal {
    HotVal::from_i128(v).unwrap_or(HotVal::Int(v as i64))
}

/// Whether `name` is a primitive integer type.
pub(crate) fn is_int_type(name: &str) -> bool {
    matches!(
        name,
        "i8" | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
    )
}

/// `MIN`, `MAX` and `BITS` of a primitive integer type (`u64::MAX`, `std::i32::MIN`), when
/// `segs` names one: its value, or why the engine cannot hold it.
pub(crate) fn int_type_const(segs: &[String]) -> Option<Result<HotVal, String>> {
    let [prefix @ .., ty, name] = segs else {
        return None;
    };
    if !is_int_type(ty) || !matches!(prefix, [] | [_]) {
        return None;
    }
    if let [p] = prefix {
        if p != "std" && p != "core" {
            return None;
        }
    }
    let (min, max, bits): (i128, u128, i64) = match ty.as_str() {
        "i8" => (i8::MIN.into(), i8::MAX as u128, 8),
        "i16" => (i16::MIN.into(), i16::MAX as u128, 16),
        "i32" => (i32::MIN.into(), i32::MAX as u128, 32),
        "i64" | "isize" => (i64::MIN.into(), i64::MAX as u128, 64),
        "i128" => (i128::MIN, i128::MAX as u128, 128),
        "u8" => (0, u8::MAX.into(), 8),
        "u16" => (0, u16::MAX.into(), 16),
        "u32" => (0, u32::MAX.into(), 32),
        "u64" | "usize" => (0, u64::MAX.into(), 64),
        _ => (0, u128::MAX, 128),
    };
    let what = format!("{ty}::{name}");
    Some(match name.as_str() {
        "MIN" => HotVal::from_i128(min).ok_or_else(|| wide_int_error(&what)),
        "MAX" => i128::try_from(max)
            .ok()
            .and_then(HotVal::from_i128)
            .ok_or_else(|| wide_int_error(&what)),
        "BITS" => Ok(HotVal::Int(bits)),
        n if is_const_name(n) => Err(format!("`{what}` is not a constant the engine knows")),
        _ => return None,
    })
}

/// Whether `name` is written as a constant is (`MAX`, `FRAC_PI_2`), not a function (`from`).
fn is_const_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// The constants of `f32` and `f64` (`f64::NAN`, `f32::MAX`, `std::f64::consts::PI`) and of
/// `char`, when `segs` names one of those types: the value, or that there is no such constant
/// (it is not left to name an enum variant).
pub(crate) fn float_type_const(segs: &[String]) -> Option<Result<HotVal, String>> {
    let segs: Vec<&str> = segs.iter().map(String::as_str).collect();
    let rest = match segs.as_slice() {
        ["std" | "core", rest @ ..] => rest,
        rest => rest,
    };
    let (ty, consts, name) = match rest {
        [ty @ ("f32" | "f64" | "char"), name] => (*ty, false, *name),
        [ty @ ("f32" | "f64"), "consts", name] => (*ty, true, *name),
        _ => return None,
    };
    if !is_const_name(name) {
        return None;
    }
    let unknown = || {
        Err(format!(
            "`{}` is not a constant the engine knows",
            segs.join("::")
        ))
    };
    if ty == "char" {
        return Some(match name {
            "MAX" => Ok(HotVal::Char(char::MAX)),
            "REPLACEMENT_CHARACTER" => Ok(HotVal::Char(char::REPLACEMENT_CHARACTER)),
            _ => unknown(),
        });
    }
    macro_rules! table {
        ($t:ident) => {{
            use std::$t::consts as c;
            // The `f64` that prints as Rust prints the constant (`f32::EPSILON` is
            // 0.00000011920929, not its widened digits) and narrows back to it.
            let f = |x: $t| {
                Some(HotVal::Float(
                    x.to_string().parse::<f64>().unwrap_or(f64::from(x)),
                ))
            };
            let i = |x: i64| Some(HotVal::Int(x));
            if consts {
                match name {
                    "PI" => f(c::PI),
                    "TAU" => f(c::TAU),
                    "E" => f(c::E),
                    "SQRT_2" => f(c::SQRT_2),
                    "FRAC_1_SQRT_2" => f(c::FRAC_1_SQRT_2),
                    "FRAC_2_SQRT_PI" => f(c::FRAC_2_SQRT_PI),
                    "FRAC_1_PI" => f(c::FRAC_1_PI),
                    "FRAC_2_PI" => f(c::FRAC_2_PI),
                    "FRAC_PI_2" => f(c::FRAC_PI_2),
                    "FRAC_PI_3" => f(c::FRAC_PI_3),
                    "FRAC_PI_4" => f(c::FRAC_PI_4),
                    "FRAC_PI_6" => f(c::FRAC_PI_6),
                    "FRAC_PI_8" => f(c::FRAC_PI_8),
                    "LN_2" => f(c::LN_2),
                    "LN_10" => f(c::LN_10),
                    "LOG2_E" => f(c::LOG2_E),
                    "LOG10_E" => f(c::LOG10_E),
                    "LOG2_10" => f(c::LOG2_10),
                    "LOG10_2" => f(c::LOG10_2),
                    _ => None,
                }
            } else {
                match name {
                    "NAN" => f($t::NAN),
                    "INFINITY" => f($t::INFINITY),
                    "NEG_INFINITY" => f($t::NEG_INFINITY),
                    "MAX" => f($t::MAX),
                    "MIN" => f($t::MIN),
                    "MIN_POSITIVE" => f($t::MIN_POSITIVE),
                    "EPSILON" => f($t::EPSILON),
                    "RADIX" => i($t::RADIX.into()),
                    "DIGITS" => i($t::DIGITS.into()),
                    "MANTISSA_DIGITS" => i($t::MANTISSA_DIGITS.into()),
                    "MIN_EXP" => i($t::MIN_EXP.into()),
                    "MAX_EXP" => i($t::MAX_EXP.into()),
                    "MIN_10_EXP" => i($t::MIN_10_EXP.into()),
                    "MAX_10_EXP" => i($t::MAX_10_EXP.into()),
                    _ => None,
                }
            }
        }};
    }
    let v = if ty == "f32" {
        table!(f32)
    } else {
        table!(f64)
    };
    Some(v.map_or_else(unknown, Ok))
}

/// An `as` cast of plain data to type `ty`, as Rust does it: integer to integer truncates to
/// the target width (or extends it), float to integer saturates. `Ok(None)` when `ty` is not a
/// number type (the value is kept as it is).
pub(crate) fn cast_hot(h: &HotVal, ty: &str) -> Result<Option<HotVal>, String> {
    let cannot = || format!("cannot cast {} to `{ty}`", h.type_name());
    if matches!(ty, "f32" | "f64") {
        return h
            .as_float()
            .map(|f| Some(HotVal::Float(f)))
            .ok_or_else(cannot);
    }
    // Only a `u8` is cast to `char` in Rust (`98u8 as char`), and a `char` itself.
    if ty == "char" {
        return match h {
            HotVal::Char(_) => Ok(None),
            h => match h.int_value().and_then(|v| u8::try_from(v).ok()) {
                Some(b) => Ok(Some(HotVal::Char(char::from(b)))),
                None => Err(cannot()),
            },
        };
    }
    if !is_int_type(ty) {
        return Ok(None);
    }
    let v: i128 = match h {
        HotVal::Float(f) => {
            let f = *f;
            let out = match ty {
                "i8" => HotVal::Int(i64::from(f as i8)),
                "i16" => HotVal::Int(i64::from(f as i16)),
                "i32" => HotVal::Int(i64::from(f as i32)),
                "i64" | "isize" => HotVal::Int(f as i64),
                "u8" => HotVal::Int(i64::from(f as u8)),
                "u16" => HotVal::Int(i64::from(f as u16)),
                "u32" => HotVal::Int(i64::from(f as u32)),
                "u64" | "usize" => HotVal::from_u64(f as u64),
                "i128" => HotVal::from_i128(f as i128)
                    .ok_or_else(|| wide_int_error(&format!("{f} as {ty}")))?,
                _ => i128::try_from(f as u128)
                    .ok()
                    .and_then(HotVal::from_i128)
                    .ok_or_else(|| wide_int_error(&format!("{f} as {ty}")))?,
            };
            return Ok(Some(out));
        }
        HotVal::Bool(b) => i128::from(*b),
        HotVal::Char(c) => i128::from(u32::from(*c)),
        other => other.int_value().ok_or_else(cannot)?,
    };
    // The low 64 bits, as `as` reads them.
    let bits = v as u64;
    Ok(Some(match ty {
        "i8" => HotVal::Int(i64::from(bits as i8)),
        "i16" => HotVal::Int(i64::from(bits as i16)),
        "i32" => HotVal::Int(i64::from(bits as i32)),
        "i64" | "isize" => HotVal::Int(bits as i64),
        "u8" => HotVal::Int(i64::from(bits as u8)),
        "u16" => HotVal::Int(i64::from(bits as u16)),
        "u32" => HotVal::Int(i64::from(bits as u32)),
        "u64" | "usize" => HotVal::from_u64(bits),
        "i128" => int_val(v),
        _ if v < 0 => return Err(wide_int_error(&format!("{v} as {ty}"))),
        _ => int_val(v),
    }))
}

/// `allow` says whether the backend may be asked (see [`OutsideItem::BinOp`]); it is asked only
/// when an operand is an opaque host value.
pub(crate) fn apply_binop<B: UiBackend>(
    backend: &B,
    op: BinOp,
    lhs: RtVal<B>,
    rhs: RtVal<B>,
    allow: impl FnOnce(OutsideItem<'_>) -> bool,
) -> Result<RtVal<B>, String> {
    let (Some(l), Some(r)) = (lhs.as_hot(), rhs.as_hot()) else {
        return Err(format!(
            "cannot apply `{op:?}` to {} and {}",
            lhs.kind_name(),
            rhs.kind_name()
        ));
    };
    if !matches!(op, BinOp::And | BinOp::Or) {
        if let (Some(a), Some(b)) = (l.int_value(), r.int_value()) {
            return int_op(op, a, b).map(RtVal::Data).map_err(String::from);
        }
    }
    if (matches!(l, HotVal::Opaque(_)) || matches!(r, HotVal::Opaque(_)))
        && allow(OutsideItem::BinOp {
            op,
            lhs: value_type_name(l),
            rhs: value_type_name(r),
        })
    {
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
    match cast_hot(h, ty)? {
        Some(out) => Ok(RtVal::Data(out)),
        None => Ok(v),
    }
}

/// Whether one of `values` equals `needle`, each comparison counted (see
/// [`Runtime::eq_counted`]).
fn contains_counted<'a, 'h, B: UiBackend, R: Runtime<'a, B> + ?Sized>(
    rt: &mut R,
    values: impl Iterator<Item = &'h HotVal>,
    needle: &HotVal,
    span: Span,
) -> EResult<bool> {
    for v in values {
        if rt.eq_counted(v, needle, span)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `.join(sep)` of `values` (and `.collect::<String>()`, with no separator): the `{}` text of
/// each, written into one bounded text that stops before the string limit, each value counted
/// as one operation besides what its own text visits.
fn join_text<'a, 'h, B: UiBackend, R: Runtime<'a, B> + ?Sized>(
    rt: &mut R,
    values: impl Iterator<Item = &'h HotVal>,
    sep: &str,
    span: Span,
) -> EResult<RtVal<B>> {
    let mut out = rt.text_value();
    let mut stopped = Ok(());
    for (i, h) in values.enumerate() {
        stopped = out
            .visit()
            .and_then(|()| if i > 0 { out.put(sep) } else { Ok(()) })
            .and_then(|()| text::write_display(h, &mut out));
        if stopped.is_err() {
            break;
        }
    }
    let s = rt.text_finish(out, stopped, span)?;
    rt.alloc_bytes(s.len(), span)?;
    Ok(RtVal::Data(HotVal::str(s)))
}

/// What a diagnostic shows of `v` (`{:?}`), cut at the string limit, its walk charged to the
/// run's operations.
pub(crate) fn preview_of<'a, B: UiBackend, R: Runtime<'a, B> + ?Sized>(
    rt: &mut R,
    v: &HotVal,
    span: Span,
) -> EResult<String> {
    let mut out = rt.text_preview();
    let stopped = text::write_debug(v, &mut out);
    rt.text_finish(out, stopped, span)
}

/// Writes `val` into `out` as the placeholder `spec` asks: `{:?}` or `{}`, a precision for a
/// number, then padding to a width. Every piece goes through `out`, which refuses what would
/// take the text past its limit before it is written, so no step builds more than the limit.
pub(crate) fn write_fmt_arg<B: UiBackend>(
    out: &mut Bounded,
    val: &RtVal<B>,
    spec: &FmtArg,
) -> Result<(), Stop> {
    let start = out.len();
    match val {
        RtVal::Data(h) => {
            if spec.debug {
                text::write_debug(h, out)?;
            } else if let Some(prec) = spec.precision {
                match h.as_float() {
                    Some(f) => text::write_float_precision(out, f, prec)?,
                    None => text::write_display(h, out)?,
                }
            } else {
                text::write_display(h, out)?;
            }
        }
        other => {
            out.put("<")?;
            out.put(other.kind_name())?;
            out.put(">")?;
        }
    }
    let Some(width) = spec.width else {
        return Ok(());
    };
    let len = out.as_str()[start..].chars().count();
    if len >= width {
        return Ok(());
    }
    let pad_n = width - len;
    let pad_ch = if spec.zero_pad { '0' } else { ' ' };
    match spec.align {
        Some('<') => out.pad(out.len(), pad_n, pad_ch),
        Some('^') => {
            let left = pad_n / 2;
            out.pad(start, left, pad_ch)?;
            out.pad(out.len(), pad_n - left, pad_ch)
        }
        _ => out.pad(start, pad_n, pad_ch),
    }
}

/// `!` (`neg` false) or unary `-` (`neg` true) on a value. Negating `i64::MIN` is an overflow
/// error, as in Rust's debug builds.
pub(crate) fn apply_unary<B: UiBackend>(neg: bool, v: &RtVal<B>) -> Result<RtVal<B>, String> {
    let int = v.as_hot().and_then(HotVal::int_value);
    if neg {
        match (v.as_hot(), int) {
            (_, Some(i)) => int_neg(i).map(RtVal::Data).map_err(String::from),
            (Some(HotVal::Float(f)), _) => Ok(RtVal::Data(HotVal::Float(-f))),
            _ => Err(format!("cannot negate {}", v.kind_name())),
        }
    } else {
        match (v.as_hot(), int) {
            (Some(HotVal::Bool(b)), _) => Ok(RtVal::Data(HotVal::Bool(!b))),
            (_, Some(i)) => Ok(RtVal::Data(int_not(i))),
            _ => Err(format!("cannot apply `!` to {}", v.kind_name())),
        }
    }
}
