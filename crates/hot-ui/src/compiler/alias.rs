//! `&mut` bindings, rewritten into the places they name before code generation.
//!
//! A `&mut` reference is not a value the engine holds: a name bound to one stands for the place
//! it borrows. Rust's borrow rules keep that place from being used any other way while the name
//! lives, so every use of the name can be the place itself:
//!
//! - `let r = &mut place;` (and `let r = s;` of a `&mut` parameter or another such name): `*r`,
//!   `r.f`, `r.push(..)`, `*r = ..` reach `place`; `r` handed to a call is `&mut place`. The
//!   indexes in `place` are evaluated once, where the reference is taken.
//! - A pattern over `&mut place`, over a name that is a `&mut` itself (a parameter, an alias, a
//!   loop variable over `iter_mut()`), or over `v.get_mut(i)` / `first_mut()` / `last_mut()` /
//!   `o.as_mut()`, binds each name to the part of the place it matched; so does `ref mut x` over
//!   any place.
//! - `v.get_mut(i).unwrap()` (or `.expect(..)`, and the other accessors) is the element.
//! - `std::mem::swap`, `replace` and `take` of places are assignments.
//!
//! What would only be a copy (a `&mut` stored in a tuple, a struct or an `Option`, a reference
//! assigned anew, an accessor's `Option` bound as it is) becomes [`ExprKind::Refused`], a
//! diagnostic where it stands.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use crate::diag::{BinOp, Span};
use crate::fmtspec::{FmtPiece, FmtRef};
use crate::ir::*;
use crate::value::SOME_PAYLOAD;

/// A name that is a `&mut`: the place it stands for, and whether handing the name to a call
/// hands over the place (`&mut place`); a `&mut` parameter is passed as it is already.
#[derive(Clone)]
struct Alias {
    place: ExprIr,
    wrap: bool,
    /// Not a `&mut`: a binding renamed (`place` is its new name) because it would shadow the
    /// variable an alias is rooted at.
    rename: bool,
}

/// The `&mut` alias `n` stands for, if it is one (not a renamed binding).
fn alias<'e>(env: &'e Env, n: &str) -> Option<&'e Alias> {
    env.get(n).filter(|a| !a.rename)
}

/// The variables `e` names.
fn names_in(e: &ExprIr, out: &mut BTreeSet<String>) {
    visit_expr(e, &mut |x| {
        if let ExprKind::Path(p) = &x.kind {
            if p.len() == 1 {
                out.insert(p[0].clone());
            }
        }
    });
}

/// `p` with the binding `from` named `to`.
fn rename_pat(p: &mut PatIr, from: &str, to: &str) {
    match p {
        PatIr::Ident { name, sub } => {
            if name == from {
                *name = to.to_string();
            }
            if let Some(s) = sub {
                rename_pat(s, from, to);
            }
        }
        PatIr::Tuple(ps) | PatIr::Or(ps) | PatIr::Slice(ps) => {
            ps.iter_mut().for_each(|p| rename_pat(p, from, to))
        }
        PatIr::TupleStruct { elems, .. } => elems.iter_mut().for_each(|p| rename_pat(p, from, to)),
        PatIr::Struct { fields, .. } => {
            for (field, p) in fields.iter_mut() {
                // `S { n }` is `S { n: n }`: the field keeps its name.
                if matches!(p, PatIr::Ident { name, sub: None } if name == from) && field == from {
                    *p = PatIr::Ident {
                        name: to.to_string(),
                        sub: None,
                    };
                } else {
                    rename_pat(p, from, to);
                }
            }
        }
        PatIr::Ref(inner) | PatIr::RefMut(inner) => rename_pat(inner, from, to),
        _ => {}
    }
}

type Env = HashMap<String, Alias>;

const ACCESSORS: &[&str] = &["get_mut", "first_mut", "last_mut", "as_mut"];

/// The body of a function whose parameters are `params`, its `&mut` bindings rewritten.
/// `declared` tells whether some interpreted type has a method of a name.
pub(crate) fn rewrite_fn(
    params: &[ParamIr],
    body: &BlockIr,
    declared: &dyn Fn(&str) -> bool,
) -> BlockIr {
    let mut env = Env::new();
    for p in params.iter().filter(|p| p.by_mut_ref && p.name != "_") {
        env.insert(
            p.name.clone(),
            Alias {
                place: var(&p.name, Span::default()),
                wrap: false,
                rename: false,
            },
        );
    }
    let mut bound = HashMap::new();
    for p in params {
        *bound.entry(p.name.clone()).or_default() += 1;
    }
    count_bindings(body, &mut bound);
    Rw {
        next: 0,
        declared,
        bound,
        known: Vec::new(),
    }
    .block(body, &env)
}

/// Where the parts a pattern binds are.
enum Base {
    /// In this place.
    Place(ExprIr),
    /// The value matched is an `Option` whose `Some` holds this place (`v.get_mut(i)`).
    Some(ExprIr),
}

/// The value a pattern is matched against.
enum Scrut {
    /// A value as any other: its bindings are copies.
    Plain(ExprIr),
    /// A place: the hoisted indexes, the value matched (the place read), where the bound parts
    /// are, and whether every binding is a `&mut` (else only `ref mut` ones).
    Place {
        hoists: Vec<StmtIr>,
        value: ExprIr,
        base: Base,
        all: bool,
    },
}

struct Rw<'d> {
    next: usize,
    declared: &'d dyn Fn(&str) -> bool,
    /// How many bindings of each name the function has.
    bound: HashMap<String, usize>,
    /// What the branch being rewritten knows of receivers whose method is a built-in's name some
    /// interpreted type declares too (see [`Rw::branch`]): whether the value is a built-in one.
    known: Vec<(Known, bool)>,
}

/// A receiver [`Rw::known`] tells the type of.
#[derive(PartialEq)]
enum Known {
    /// Of this call, by its address in the source being rewritten.
    Call(*const ExprIr),
    /// The place of this path (see [`place_path`]), rooted at a variable bound once.
    Path(String),
}

/// The intrinsic that tells whether the value at a path below a variable is plain data of a
/// built-in type (`__hot_is_builtin(rows, "\n[]\nsel")`), without moving or copying the variable.
pub(crate) const IS_BUILTIN: &str = "__hot_is_builtin";

/// The intrinsic that fails when a place is not there, where a `&mut` to it is taken.
pub(crate) const CHECK_PLACE: &str = "__hot_check_place";

/// How many receivers of unknown type one expression or block may have two versions for.
const MAX_BRANCHES: usize = 8;

/// Whether `s` is what [`Rw::filler`] does to an `Option`, or evaluates the value matched.
fn fills(s: &StmtIr) -> bool {
    matches!(s, StmtIr::Let { pat: PatIr::Ident { name, .. }, .. }
        if name.starts_with("__hot_filled") || name.starts_with("__hot_tmp"))
}

/// Counts the bindings of each name in `b`.
fn count_bindings(b: &BlockIr, out: &mut HashMap<String, usize>) {
    fn pat(p: &PatIr, out: &mut HashMap<String, usize>) {
        let mut names = BTreeSet::new();
        p.bound_names(&mut names);
        for n in names {
            *out.entry(n).or_default() += 1;
        }
    }
    fn stmts(b: &BlockIr, out: &mut HashMap<String, usize>) {
        for s in &b.stmts {
            if let StmtIr::Let { pat: p, .. } = s {
                pat(p, out);
            }
        }
    }
    let whole = mk(ExprKind::Block(b.clone()), Span::default());
    visit_expr(&whole, &mut |e| match &e.kind {
        ExprKind::Block(b) | ExprKind::Loop(b) => stmts(b, out),
        ExprKind::If { then: b, .. } | ExprKind::While { body: b, .. } => stmts(b, out),
        ExprKind::IfLet { pat: p, then, .. } => {
            pat(p, out);
            stmts(then, out);
        }
        ExprKind::IfChain { conds, then, .. } => {
            for c in conds {
                if let CondIr::Let { pat: p, .. } = c {
                    pat(p, out);
                }
            }
            stmts(then, out);
        }
        ExprKind::Match { arms, .. } => arms.iter().for_each(|a| pat(&a.pat, out)),
        ExprKind::For { pat: p, body, .. } => {
            pat(p, out);
            stmts(body, out);
        }
        ExprKind::Closure { params, .. } => params.iter().for_each(|p| pat(p, out)),
        _ => {}
    });
}

/// Whether `e` is a call this pass rewrites when its receiver is a list or an `Option`, by its
/// name and argument count.
fn is_rewritten(method: &str, argc: usize) -> bool {
    matches!(
        (method, argc),
        (
            "insert" | "get_or_insert" | "get_or_insert_with" | "get_mut",
            1
        ) | ("first_mut" | "last_mut" | "as_mut" | "iter_mut", 0)
    )
}

/// The calls [`is_rewritten`] names that `e` reaches a place through, innermost first.
fn reached_through<'e>(e: &'e ExprIr, out: &mut Vec<&'e ExprIr>) {
    match &e.kind {
        ExprKind::MethodCall {
            recv, method, args, ..
        } => {
            reached_through(recv, out);
            if is_rewritten(method, args.len()) {
                out.push(e);
            }
        }
        ExprKind::Field { base, .. } | ExprKind::Index { base, .. } => reached_through(base, out),
        ExprKind::RefMut(x)
        | ExprKind::Unary {
            op: UnOp::Deref,
            expr: x,
        } => reached_through(x, out),
        _ => {}
    }
}

/// The root and the path below it of place `p`, its indexes left out: `w`, and `rows`, `[]`,
/// `sel` for `w.rows[i].sel`, each after a newline (no name has one).
fn place_path(p: &ExprIr) -> Option<(String, String)> {
    match &strip_deref(p).kind {
        ExprKind::Path(p) if p.len() == 1 => Some((p[0].clone(), String::new())),
        ExprKind::Field { base, member } => {
            let (root, path) = place_path(base)?;
            Some((root, format!("{path}\n{member}")))
        }
        ExprKind::Index { base, .. } => {
            let (root, path) = place_path(base)?;
            Some((root, format!("{path}\n[]")))
        }
        _ => None,
    }
}

/// A path of more than one segment (`Vec::new`): a function, not a variable.
fn is_fn_path(e: &ExprIr) -> bool {
    matches!(&e.kind, ExprKind::Path(p) if p.len() > 1)
}

/// `|| f()` for the function `f` names.
fn closure_of(f: &ExprIr) -> ExprIr {
    let call = ExprKind::Call {
        func: Box::new(f.clone()),
        args: Vec::new(),
    };
    mk(
        ExprKind::Closure {
            params: Arc::new(Vec::new()),
            body: Arc::new(mk(call, f.span)),
            captures: Arc::new(Vec::new()),
            moves: false,
            by_ref: Arc::new(Vec::new()),
        },
        f.span,
    )
}

/// The methods that keep their arguments as data.
fn keeps_args(method: &str) -> bool {
    matches!(
        method,
        "push" | "insert" | "push_back" | "push_front" | "replace" | "get_or_insert"
    )
}

/// `e` where a place is wanted, what must run before it (the `let`s of temporaries a rewrite
/// put in a block around the place) moved to `out`: `{ let ix = i; v[ix] }.n` is `v[ix].n`.
fn lift(e: ExprIr, out: &mut Vec<StmtIr>) -> ExprIr {
    let span = e.span;
    let own = |b: &BlockIr| {
        b.tail.as_deref().is_some_and(|t| {
            is_place(t)
                || matches!(&t.kind, ExprKind::MethodCall { method, .. } if method == "iter_mut")
        }) && b.stmts.iter().all(|s| {
            matches!(s, StmtIr::Let { pat: PatIr::Ident { name, sub: None }, .. }
                    if name.starts_with("__hot_"))
        })
    };
    match e.kind {
        ExprKind::Block(b) if own(&b) => {
            out.extend(b.stmts);
            *b.tail.expect("checked above")
        }
        ExprKind::Unary {
            op: UnOp::Deref,
            expr,
        } => {
            let n = out.len();
            let inner = lift(*expr, out);
            if out.len() > n {
                return at(inner, span);
            }
            deref(inner)
        }
        ExprKind::RefMut(inner) => mk(ExprKind::RefMut(Box::new(lift(*inner, out))), span),
        ExprKind::Field { base, member } => mk(
            ExprKind::Field {
                base: Box::new(lift(*base, out)),
                member,
            },
            span,
        ),
        ExprKind::Index { base, index } => mk(
            ExprKind::Index {
                base: Box::new(lift(*base, out)),
                index,
            },
            span,
        ),
        kind => mk(kind, span),
    }
}

fn mk(kind: ExprKind, span: Span) -> ExprIr {
    ExprIr { kind, span }
}

fn var(name: &str, span: Span) -> ExprIr {
    mk(ExprKind::Path(vec![name.to_string()]), span)
}

fn refused(msg: impl Into<String>, span: Span) -> ExprIr {
    mk(ExprKind::Refused(msg.into()), span)
}

fn field(base: ExprIr, member: impl Into<String>) -> ExprIr {
    let span = base.span;
    mk(
        ExprKind::Field {
            base: Box::new(base),
            member: member.into(),
        },
        span,
    )
}

fn index_of(base: ExprIr, ix: ExprIr, span: Span) -> ExprIr {
    let mut e = index(base, ix);
    e.span = span;
    e
}

fn index(base: ExprIr, ix: ExprIr) -> ExprIr {
    let span = base.span;
    mk(
        ExprKind::Index {
            base: Box::new(base),
            index: Box::new(ix),
        },
        span,
    )
}

/// The intrinsic that checks `list[from..to]` as Rust slices it and gives the index in `list`
/// of element `k` of the slice (`__hot_slice_at`: out of the slice panics, as `[k]` does) or
/// of the slice's element `k` if it has one, else an index no list has (`__hot_slice_get`, for
/// `.get_mut(k)`; `k` of -1 is its last element).
pub(crate) const SLICE_AT: &str = "__hot_slice_at";
pub(crate) const SLICE_GET: &str = "__hot_slice_get";

/// `list[from..to]`: its parts, when `e` is a part of a list.
fn slice_parts(e: &ExprIr) -> Option<(&ExprIr, Option<&ExprIr>, Option<&ExprIr>, bool)> {
    match &strip_deref(e).kind {
        ExprKind::Index { base, index } => match &index.kind {
            ExprKind::Range {
                from,
                to,
                inclusive,
            } => Some((base, from.as_deref(), to.as_deref(), *inclusive)),
            _ => None,
        },
        _ => None,
    }
}

/// The index in `list` of element `k` of `list[from..to]` (see [`SLICE_AT`]).
fn slice_index(
    intrinsic: &str,
    list: &ExprIr,
    from: Option<&ExprIr>,
    to: Option<&ExprIr>,
    inclusive: bool,
    k: ExprIr,
) -> ExprIr {
    let span = k.span;
    let len = call_method(list.clone(), "len", Vec::new());
    mk(
        ExprKind::Call {
            func: Box::new(mk(ExprKind::Path(vec![intrinsic.to_string()]), span)),
            args: vec![
                from.cloned().unwrap_or_else(|| int(0, span)),
                to.cloned().unwrap_or_else(|| len.clone()),
                mk(ExprKind::Lit(LitIr::Bool(inclusive && to.is_some())), span),
                len,
                k,
            ],
        },
        span,
    )
}

fn int(n: i64, span: Span) -> ExprIr {
    mk(ExprKind::Lit(LitIr::Int(n)), span)
}

fn call_method(recv: ExprIr, method: &str, args: Vec<ExprIr>) -> ExprIr {
    let span = recv.span;
    mk(
        ExprKind::MethodCall {
            recv: Box::new(recv),
            method: method.to_string(),
            args,
            turbofish: None,
        },
        span,
    )
}

fn let_stmt(name: &str, init: ExprIr) -> StmtIr {
    StmtIr::Let {
        pat: PatIr::Ident {
            name: name.to_string(),
            sub: None,
        },
        init: Some(init),
        diverge: None,
    }
}

/// `*e`.
fn deref(e: ExprIr) -> ExprIr {
    let span = e.span;
    mk(
        ExprKind::Unary {
            op: UnOp::Deref,
            expr: Box::new(e),
        },
        span,
    )
}

fn at(mut e: ExprIr, span: Span) -> ExprIr {
    e.span = span;
    e
}

fn strip_deref(mut e: &ExprIr) -> &ExprIr {
    while let ExprKind::Unary {
        op: UnOp::Deref,
        expr,
    } = &e.kind
    {
        e = expr;
    }
    e
}

/// Whether place `p` goes through a list element or the payload of an `Option`.
fn can_be_missing(p: &ExprIr) -> bool {
    match &p.kind {
        ExprKind::Index { .. } => true,
        ExprKind::Field { base, member } => member == SOME_PAYLOAD || can_be_missing(base),
        ExprKind::Unary { expr, .. } => can_be_missing(expr),
        _ => false,
    }
}

/// Whether `e` names a place: a variable, or a field or element below one.
fn is_place(e: &ExprIr) -> bool {
    match &strip_deref(e).kind {
        ExprKind::Path(p) => p.len() == 1,
        ExprKind::Field { base, .. } => is_place(base),
        ExprKind::Index { base, index } => match &index.kind {
            ExprKind::Range { from, to, .. } => from.is_none() && to.is_none() && is_place(base),
            _ => is_place(base),
        },
        _ => false,
    }
}

/// A part of a slice (`&mut v[1..]`), which no place can stand for.
fn is_partial_slice(e: &ExprIr) -> bool {
    matches!(&strip_deref(e).kind, ExprKind::Index { index, .. }
        if matches!(&index.kind, ExprKind::Range { from, to, .. } if from.is_some() || to.is_some()))
}

/// The text of a place, to compare where two patterns put one name.
fn key(e: &ExprIr) -> String {
    match &e.kind {
        ExprKind::Path(p) => p.join("::"),
        ExprKind::Field { base, member } => format!("{}.{member}", key(base)),
        ExprKind::Index { base, index } => format!("{}[{}]", key(base), key(index)),
        ExprKind::Lit(LitIr::Int(n)) => n.to_string(),
        ExprKind::MethodCall { recv, method, .. } => format!("{}.{method}()", key(recv)),
        ExprKind::Binary { lhs, rhs, .. } => format!("({}-{})", key(lhs), key(rhs)),
        _ => "?".to_string(),
    }
}

fn whole_option(name: &str) -> String {
    format!(
        "`{name}` binds the whole `Option` a `&mut` accessor returns, which would be a copy: \
         match `Some({name})` instead"
    )
}

/// `p` with `ref mut x` as a plain `x`.
fn strip_ref_mut(p: &PatIr) -> PatIr {
    match p {
        PatIr::RefMut(inner) => strip_ref_mut(inner),
        PatIr::Ident { name, sub } => PatIr::Ident {
            name: name.clone(),
            sub: sub.as_ref().map(|s| Box::new(strip_ref_mut(s))),
        },
        PatIr::Tuple(ps) => PatIr::Tuple(ps.iter().map(strip_ref_mut).collect()),
        PatIr::Or(ps) => PatIr::Or(ps.iter().map(strip_ref_mut).collect()),
        PatIr::Slice(ps) => PatIr::Slice(ps.iter().map(strip_ref_mut).collect()),
        PatIr::TupleStruct { path, elems } => PatIr::TupleStruct {
            path: path.clone(),
            elems: elems.iter().map(strip_ref_mut).collect(),
        },
        PatIr::Struct { path, fields } => PatIr::Struct {
            path: path.clone(),
            fields: fields
                .iter()
                .map(|(n, p)| (n.clone(), strip_ref_mut(p)))
                .collect(),
        },
        PatIr::Ref(inner) => PatIr::Ref(Box::new(strip_ref_mut(inner))),
        other => other.clone(),
    }
}

fn has_ref_mut(p: &PatIr) -> bool {
    match p {
        PatIr::RefMut(_) => true,
        PatIr::Ident { sub, .. } => sub.as_deref().is_some_and(has_ref_mut),
        PatIr::Tuple(ps) | PatIr::Or(ps) | PatIr::Slice(ps) => ps.iter().any(has_ref_mut),
        PatIr::TupleStruct { elems, .. } => elems.iter().any(has_ref_mut),
        PatIr::Struct { fields, .. } => fields.iter().any(|(_, p)| has_ref_mut(p)),
        PatIr::Ref(inner) => has_ref_mut(inner),
        _ => false,
    }
}

/// A name a pattern binds (not a constant or unit variant, which Rust writes capitalized).
fn is_binding(name: &str) -> bool {
    name != "_" && !name.starts_with(|c: char| c.is_uppercase())
}

type Binds = Vec<(String, ExprIr)>;

/// Binds the names of `pat` to the parts of `base` they match: every name when `all` (the
/// scrutinee is a `&mut`), else only `ref mut` ones. Returns `pat` with those bindings left out.
fn split(pat: &PatIr, base: &ExprIr, all: bool, binds: &mut Binds) -> Result<PatIr, String> {
    Ok(match pat {
        PatIr::Ident { name, sub } if all && is_binding(name) => {
            binds.push((name.clone(), base.clone()));
            match sub {
                Some(s) => split(s, base, all, binds)?,
                None => PatIr::Wild,
            }
        }
        PatIr::RefMut(inner) => match &**inner {
            PatIr::Ident { name, sub } => {
                binds.push((name.clone(), base.clone()));
                match sub {
                    Some(s) => split(s, base, all, binds)?,
                    None => PatIr::Wild,
                }
            }
            other => split(other, base, all, binds)?,
        },
        PatIr::Tuple(ps) => PatIr::Tuple(split_seq(ps, base, all, binds, field_step)?),
        PatIr::TupleStruct { path, elems } => PatIr::TupleStruct {
            path: path.clone(),
            elems: if is_some_path(path) && elems.len() == 1 {
                vec![split(
                    &elems[0],
                    &field(base.clone(), SOME_PAYLOAD),
                    all,
                    binds,
                )?]
            } else {
                split_seq(elems, base, all, binds, field_step)?
            },
        },
        PatIr::Struct { path, fields } => PatIr::Struct {
            path: path.clone(),
            fields: fields
                .iter()
                .map(|(n, p)| Ok((n.clone(), split(p, &field(base.clone(), n), all, binds)?)))
                .collect::<Result<_, String>>()?,
        },
        PatIr::Slice(ps) => {
            let rest = ps.iter().position(|p| matches!(p, PatIr::Rest));
            let mut out = Vec::with_capacity(ps.len());
            for (i, p) in ps.iter().enumerate() {
                if matches!(p, PatIr::Rest) {
                    out.push(PatIr::Rest);
                    continue;
                }
                if matches!(p, PatIr::Ident { sub: Some(s), .. } if matches!(**s, PatIr::Rest)) {
                    if all {
                        return Err("a `&mut` binding of the rest of a slice (`rest @ ..`) is \
                                    not supported in a hot view"
                            .to_string());
                    }
                    out.push(p.clone());
                    continue;
                }
                let ix = match rest {
                    Some(r) if i > r => {
                        let from_end = (ps.len() - i) as i64;
                        // (Added, not subtracted: the pattern may not match.)
                        mk(
                            ExprKind::Binary {
                                op: BinOp::Add,
                                lhs: Box::new(call_method(base.clone(), "len", Vec::new())),
                                rhs: Box::new(int(-from_end, base.span)),
                            },
                            base.span,
                        )
                    }
                    _ => int(i as i64, base.span),
                };
                out.push(split(p, &index(base.clone(), ix), all, binds)?);
            }
            PatIr::Slice(out)
        }
        PatIr::Or(alts) => {
            let mut first: Option<Binds> = None;
            let mut out = Vec::with_capacity(alts.len());
            for a in alts {
                let mut b = Binds::new();
                out.push(split(a, base, all, &mut b)?);
                b.sort_by(|x, y| x.0.cmp(&y.0));
                match &first {
                    None => first = Some(b),
                    Some(f) => {
                        let same = f.len() == b.len()
                            && f.iter()
                                .zip(&b)
                                .all(|(x, y)| x.0 == y.0 && key(&x.1) == key(&y.1));
                        if !same {
                            return Err("the alternatives of this pattern bind a name to \
                                        different parts of a `&mut` value, which is not \
                                        supported in a hot view: match them in separate arms"
                                .to_string());
                        }
                    }
                }
            }
            binds.extend(first.unwrap_or_default());
            PatIr::Or(out)
        }
        // `&pat` and `&mut pat` read through the reference: what they bind is a copy.
        PatIr::Ref(inner) => PatIr::Ref(Box::new(split(inner, base, false, binds)?)),
        other => other.clone(),
    })
}

/// `Some` or `Option::Some`: its payload is in an `Option`, not a variant's fields.
fn is_some_path(path: &[String]) -> bool {
    matches!(path, [s] if s == "Some") || matches!(path, [o, s] if o == "Option" && s == "Some")
}

fn field_step(base: &ExprIr, i: usize) -> ExprIr {
    field(base.clone(), i.to_string())
}

/// The elements of a tuple or tuple-variant pattern, each at its position.
fn split_seq(
    ps: &[PatIr],
    base: &ExprIr,
    all: bool,
    binds: &mut Binds,
    step: fn(&ExprIr, usize) -> ExprIr,
) -> Result<Vec<PatIr>, String> {
    let rest = ps.iter().position(|p| matches!(p, PatIr::Rest));
    let mut out = Vec::with_capacity(ps.len());
    for (i, p) in ps.iter().enumerate() {
        match rest {
            Some(r) if i > r => {
                let mut b = Binds::new();
                split(p, base, all, &mut b)?;
                if !b.is_empty() {
                    return Err("a `&mut` binding after `..` in a tuple pattern is not \
                                supported in a hot view: name the elements before it"
                        .to_string());
                }
                out.push(strip_ref_mut(p));
            }
            _ if matches!(p, PatIr::Rest) => out.push(PatIr::Rest),
            _ => out.push(split(p, &step(base, i), all, binds)?),
        }
    }
    Ok(out)
}

/// Binds `pat` matched against an `Option` whose `Some` holds `payload`.
fn split_some(pat: &PatIr, payload: &ExprIr, binds: &mut Binds) -> Result<PatIr, String> {
    Ok(match pat {
        PatIr::TupleStruct { path, elems }
            if path.last().is_some_and(|l| l == "Some") && elems.len() == 1 =>
        {
            PatIr::TupleStruct {
                path: path.clone(),
                elems: vec![split(&elems[0], payload, true, binds)?],
            }
        }
        PatIr::Or(alts) => {
            let mut out = Vec::with_capacity(alts.len());
            for a in alts {
                out.push(split_some(a, payload, binds)?);
            }
            binds.sort_by(|x, y| x.0.cmp(&y.0));
            binds.dedup_by(|x, y| x.0 == y.0 && key(&x.1) == key(&y.1));
            PatIr::Or(out)
        }
        PatIr::Ident { name, .. } if is_binding(name) => return Err(whole_option(name)),
        PatIr::RefMut(inner) => match &**inner {
            PatIr::Ident { name, .. } => return Err(whole_option(name)),
            other => split_some(other, payload, binds)?,
        },
        other => strip_ref_mut(other),
    })
}

/// `msg` with each binding the pass renamed (`__hot_v_3`, see [`Rw::temp`]) named as the user
/// wrote it (`v`).
pub(crate) fn user_names(msg: &str) -> std::borrow::Cow<'_, str> {
    const MARK: &str = "__hot_";
    if !msg.contains(MARK) {
        return msg.into();
    }
    let mut out = String::with_capacity(msg.len());
    let mut rest = msg;
    while let Some(at) = rest.find(MARK) {
        out.push_str(&rest[..at]);
        let tail = &rest[at + MARK.len()..];
        let end = tail
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(tail.len());
        let word = &tail[..end];
        // A renamed binding is `{name}_{n}`; any other temporary stays as it is.
        match word.rsplit_once('_') {
            Some((name, n))
                if !name.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) =>
            {
                out.push_str(name)
            }
            _ => {
                out.push_str(MARK);
                out.push_str(word);
            }
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out.into()
}

/// A `&mut` loop run over the indexes of its list (see [`Rw::index_loop`]).
struct IndexLoop {
    /// The temporaries evaluated before the loop.
    lets: Vec<StmtIr>,
    /// The list (its indexes temporaries).
    list: ExprIr,
    /// The first index of a range of the list (a temporary).
    from: Option<ExprIr>,
    /// How many elements (a temporary).
    len: ExprIr,
}

impl Rw<'_> {
    /// The loop over the indexes that a `&mut` loop (`for x in place.iter_mut()`,
    /// `.enumerate()`, `&mut place`, `&mut place[a..b]`, a `&mut` parameter `xs`) is, its element `x` standing for the
    /// list's own place `place[i]` (`place[a + i]`), not a copy put back: a place the body
    /// hands out (to a widget kept past the loop, a `move` closure) stays the element's. The
    /// index and range expressions in `place` are evaluated once, into temporaries, before the
    /// loop, as Rust evaluates the iterator once. `None` when the list is not a place rooted at
    /// a variable (the loop then runs over values).
    fn index_loop(&mut self, iter: &ExprIr, pat: &PatIr, span: Span) -> Option<IndexLoop> {
        let (mut place, enumerate) = match &iter.kind {
            ExprKind::RefMut(inner) => (&**inner, false),
            ExprKind::MethodCall {
                recv, method, args, ..
            } if method == "iter_mut" && args.is_empty() => (&**recv, false),
            ExprKind::MethodCall {
                recv, method, args, ..
            } if method == "enumerate" && args.is_empty() => match &recv.kind {
                ExprKind::MethodCall {
                    recv, method, args, ..
                } if method == "iter_mut" && args.is_empty() => (&**recv, true),
                _ => return None,
            },
            // `for x in xs` over a `&mut` parameter.
            ExprKind::Path(p) if p.len() == 1 => (iter, false),
            _ => return None,
        };
        if enumerate && !matches!(pat, PatIr::Tuple(ps) if ps.len() == 2) {
            return None;
        }
        while let ExprKind::Unary {
            op: UnOp::Deref,
            expr,
        } = &place.kind
        {
            place = expr;
        }
        // `place[a..b]`: the elements of `place` from `a`.
        let (list, range) = match &place.kind {
            ExprKind::Index { base, index } => match &index.kind {
                ExprKind::Range {
                    from,
                    to,
                    inclusive,
                } => (&**base, Some((from.clone(), to.clone(), *inclusive))),
                _ => (place, None),
            },
            _ => (place, None),
        };
        // Rooted at a variable through fields and indexes.
        let mut root = list;
        loop {
            match &root.kind {
                ExprKind::Field { base, .. } | ExprKind::Index { base, .. } => root = base,
                ExprKind::Unary {
                    op: UnOp::Deref,
                    expr,
                } => root = expr,
                ExprKind::Path(p) if p.len() == 1 => break,
                _ => return None,
            }
        }
        let mut lets = Vec::new();
        let list = self.hoist_place(list, &mut lets);
        let mut hoist = |this: &mut Self, e: ExprIr, what: &str| {
            let t = this.temp(what);
            lets.push(StmtIr::Let {
                pat: PatIr::Ident {
                    name: t.clone(),
                    sub: None,
                },
                init: Some(e),
                diverge: None,
            });
            var(&t, span)
        };
        let zero = || mk(ExprKind::Lit(LitIr::Int(0)), span);
        let len_of = |e: ExprIr| {
            mk(
                ExprKind::MethodCall {
                    recv: Box::new(e),
                    method: "len".to_string(),
                    args: Vec::new(),
                    turbofish: None,
                },
                span,
            )
        };
        let (from, len) = match range {
            None => (None, len_of(list.clone())),
            Some((lo, hi, inclusive)) => {
                let lo = hoist(self, lo.map_or_else(zero, |e| *e), "from");
                let hi = hi.map(|e| Box::new(hoist(self, *e, "to")));
                // `place[a..b].len()` checks the range as Rust does.
                let sub = mk(
                    ExprKind::Index {
                        base: Box::new(list.clone()),
                        index: Box::new(mk(
                            ExprKind::Range {
                                from: Some(Box::new(lo.clone())),
                                to: hi,
                                inclusive,
                            },
                            span,
                        )),
                    },
                    span,
                );
                (Some(lo), len_of(sub))
            }
        };
        let len = hoist(self, len, "len");
        Some(IndexLoop {
            lets,
            list,
            from,
            len,
        })
    }

    /// `p` with each index that is more than a literal or a temporary evaluated into a
    /// temporary (pushed to `lets`).
    fn hoist_place(&mut self, p: &ExprIr, lets: &mut Vec<StmtIr>) -> ExprIr {
        let span = p.span;
        match &p.kind {
            ExprKind::Field { base, member } => mk(
                ExprKind::Field {
                    base: Box::new(self.hoist_place(base, lets)),
                    member: member.clone(),
                },
                span,
            ),
            ExprKind::Unary {
                op: UnOp::Deref,
                expr,
            } => self.hoist_place(expr, lets),
            ExprKind::Index { base, index } => {
                let base = self.hoist_place(base, lets);
                let index = match &index.kind {
                    ExprKind::Lit(_) => (**index).clone(),
                    ExprKind::Path(v) if v.len() == 1 && v[0].starts_with("__hot_") => {
                        (**index).clone()
                    }
                    _ => {
                        let t = self.temp("ix");
                        lets.push(StmtIr::Let {
                            pat: PatIr::Ident {
                                name: t.clone(),
                                sub: None,
                            },
                            init: Some((**index).clone()),
                            diverge: None,
                        });
                        var(&t, span)
                    }
                };
                mk(
                    ExprKind::Index {
                        base: Box::new(base),
                        index: Box::new(index),
                    },
                    span,
                )
            }
            _ => p.clone(),
        }
    }

    fn temp(&mut self, what: &str) -> String {
        self.next += 1;
        format!("__hot_{what}{}", self.next)
    }

    /// Whether the receiver of call `x` ([`is_rewritten`]) is a list or an `Option`, not a value
    /// of a type with a method of its own by that name; `None` when only running it tells.
    fn builtin(&mut self, x: &ExprIr, env: &Env) -> Option<bool> {
        let ExprKind::MethodCall { recv, method, .. } = &x.kind else {
            return Some(false);
        };
        if !(self.declared)(method) {
            return Some(true);
        }
        let call = Known::Call(x);
        if let Some((_, b)) = self.known.iter().rev().find(|(k, _)| *k == call) {
            return Some(*b);
        }
        let path = Known::Path(self.receiver_path(recv, env)?.2?);
        let found = self.known.iter().rev().find(|(k, _)| *k == path);
        found.map(|(_, b)| *b)
    }

    /// The place `recv` is: its root and path, and its key when that stands for one place type
    /// in the whole function.
    fn receiver_path(
        &mut self,
        recv: &ExprIr,
        env: &Env,
    ) -> Option<(String, String, Option<String>)> {
        let p = lift(self.expr(recv, env), &mut Vec::new());
        let (root, path) = place_path(&p)?;
        let once = root.starts_with("__hot_") || self.bound.get(&root).is_none_or(|n| *n <= 1);
        let key = once.then(|| format!("{root}{path}"));
        Some((root, path, key))
    }

    /// The first of `calls` whose receiver's type is not known.
    fn unknown<'e>(&mut self, calls: &[&'e ExprIr], env: &Env) -> Option<&'e ExprIr> {
        calls
            .iter()
            .copied()
            .find(|x| self.builtin(x, env).is_none())
    }

    /// `make` where the receiver of `x`, a call of a method a built-in type and an interpreted
    /// one both have, is of either: a version for each, chosen by the value when it runs.
    fn branch(
        &mut self,
        x: &ExprIr,
        env: &Env,
        span: Span,
        make: &mut dyn FnMut(&mut Self) -> ExprIr,
    ) -> ExprIr {
        let ExprKind::MethodCall { recv, method, .. } = &x.kind else {
            return make(self);
        };
        let n = self.known.len();
        let place = self.receiver_path(recv, env);
        let Some((root, path, key)) = place else {
            // Not a place: nothing to rewrite.
            self.known.push((Known::Call(x), false));
            let out = make(self);
            self.known.truncate(n);
            return out;
        };
        if n >= MAX_BRANCHES {
            return refused(
                format!(
                    "too many calls of `.{method}()` whose receivers may be a built-in value or \
                     one of a type that declares `{method}`: split this into smaller functions"
                ),
                span,
            );
        }
        let mut version = |this: &mut Self, builtin: bool| {
            this.known.push(match &key {
                Some(k) => (Known::Path(k.clone()), builtin),
                None => (Known::Call(x), builtin),
            });
            let out = make(this);
            this.known.truncate(n);
            out
        };
        let then = version(self, true);
        let els = version(self, false);
        let cond = ExprKind::Call {
            func: Box::new(var(IS_BUILTIN, span)),
            args: vec![var(&root, span), mk(ExprKind::Lit(LitIr::Str(path)), span)],
        };
        mk(
            ExprKind::If {
                cond: Box::new(mk(cond, span)),
                then: BlockIr {
                    stmts: Vec::new(),
                    tail: Some(Box::new(then)),
                },
                els: Some(Box::new(els)),
            },
            span,
        )
    }

    /// The calls whose results `e` uses as places (or keeps `&mut` arguments of): `e` is
    /// rewritten by what their receivers are.
    fn place_calls<'e>(&self, e: &'e ExprIr, env: &Env, out: &mut Vec<&'e ExprIr>) {
        match &e.kind {
            ExprKind::MethodCall {
                recv, method, args, ..
            } => {
                // A method that only reads works on a copy as well.
                let m = method.as_str();
                let reads = crate::rt::BUILTIN_METHODS.contains(&m)
                    && !super::codegen::MUT_METHODS.contains(&m)
                    && !super::codegen::is_option_edit(m, args.len())
                    && !(self.declared)(m);
                if ACCESSORS.contains(&m) {
                    reached_through(e, out);
                } else if !reads || matches!(m, "unwrap" | "expect") {
                    reached_through(recv, out);
                }
                args.iter().for_each(|a| reached_through(a, out));
                let place = |a: &ExprIr| {
                    matches!(a.kind, ExprKind::RefMut(_))
                        || a.as_var().is_some_and(|n| alias(env, n).is_some())
                };
                if keeps_args(m) && args.iter().any(place) {
                    out.push(e);
                }
            }
            ExprKind::Call { args, .. } => args.iter().for_each(|a| reached_through(a, out)),
            ExprKind::RefMut(_) => reached_through(e, out),
            ExprKind::IfLet { expr, .. } | ExprKind::Match { expr, .. } => {
                reached_through(expr, out)
            }
            ExprKind::IfChain { conds, .. } => {
                if let Some(CondIr::Let { expr, .. }) = conds.first() {
                    reached_through(expr, out);
                }
            }
            ExprKind::For { iter, .. } => reached_through(iter, out),
            _ => {}
        }
    }

    fn block(&mut self, b: &BlockIr, env: &Env) -> BlockIr {
        self.block_from(b, 0, env)
    }

    /// The statements of `b` from `at` on, with its value.
    fn block_from(&mut self, b: &BlockIr, at: usize, env: &Env) -> BlockIr {
        let mut env = env.clone();
        let mut stmts = Vec::with_capacity(b.stmts.len());
        for (k, s) in b.stmts.iter().enumerate().skip(at) {
            // `let r = x.insert(v)`: what `r` is, and so what the rest of the block does with
            // it, goes by what `x` is.
            if let StmtIr::Let { init: Some(i), .. } = s {
                let mut calls = Vec::new();
                reached_through(i, &mut calls);
                if let Some(x) = self.unknown(&calls, &env) {
                    let rest = self.branch(x, &env, i.span, &mut |this| {
                        mk(ExprKind::Block(this.block_from(b, k, &env)), i.span)
                    });
                    return BlockIr {
                        stmts,
                        tail: Some(Box::new(rest)),
                    };
                }
            }
            match s {
                StmtIr::Expr(e) => stmts.push(StmtIr::Expr(self.expr(e, &env))),
                StmtIr::Let { pat, init, diverge } => {
                    self.let_stmt(pat, init.as_ref(), diverge.as_deref(), &mut env, &mut stmts)
                }
            }
        }
        BlockIr {
            stmts,
            tail: b
                .tail
                .as_ref()
                .map(|t| Box::new(self.value(t, &env, "the value of a block"))),
        }
    }

    fn let_stmt(
        &mut self,
        pat: &PatIr,
        init: Option<&ExprIr>,
        diverge: Option<&ExprIr>,
        env: &mut Env,
        out: &mut Vec<StmtIr>,
    ) {
        let diverge = diverge.map(|d| Box::new(self.expr(d, env)));
        let mut names = BTreeSet::new();
        pat.bound_names(&mut names);
        let Some(init) = init else {
            names.iter().for_each(|n| drop(env.remove(n)));
            let mut p = strip_ref_mut(pat);
            self.shield(env, &mut p);
            out.push(StmtIr::Let {
                pat: p,
                init: None,
                diverge,
            });
            return;
        };
        // `let r = &mut place;`, `let r = s;` of a `&mut`, `let r = v.get_mut(i).unwrap();`.
        let simple = match pat {
            PatIr::Ident { name, sub: None } if is_binding(name) => Some(name),
            _ => None,
        };
        if let Some(name) = simple {
            if let Some((place, check)) = self.alias_init(init, env, out) {
                if let Some(c) = check {
                    out.push(StmtIr::Expr(c));
                }
                env.insert(
                    name.clone(),
                    Alias {
                        place,
                        wrap: true,
                        rename: false,
                    },
                );
                return;
            }
        }
        let refused_init = match &strip_deref(init).kind {
            ExprKind::RefMut(inner) if is_partial_slice(inner) => Some(
                "a `&mut` reference to part of a list (`&mut v[a..b]`) is not supported in a \
                 hot view: index the list itself",
            ),
            _ => None,
        };
        if let Some(msg) = refused_init {
            names.iter().for_each(|n| drop(env.remove(n)));
            out.push(StmtIr::Let {
                pat: strip_ref_mut(pat),
                init: Some(refused(msg, init.span)),
                diverge,
            });
            return;
        }
        if simple.is_none() {
            let scrut = self.scrut(init, has_ref_mut(pat), env);
            if let Scrut::Place {
                hoists,
                value,
                base,
                all,
            } = scrut
            {
                out.extend(hoists);
                let mut binds = Binds::new();
                let made = bind(pat, &base, all, &mut binds);
                names.iter().for_each(|n| drop(env.remove(n)));
                for (n, place) in binds {
                    env.insert(
                        n,
                        Alias {
                            place,
                            wrap: true,
                            rename: false,
                        },
                    );
                }
                match made {
                    Ok(mut p) => {
                        self.shield(env, &mut p);
                        out.push(StmtIr::Let {
                            pat: p,
                            init: Some(value),
                            diverge,
                        })
                    }
                    Err(msg) => out.push(StmtIr::Expr(refused(msg, init.span))),
                }
                return;
            }
            let Scrut::Plain(value) = scrut else {
                unreachable!("handled above")
            };
            names.iter().for_each(|n| drop(env.remove(n)));
            let mut p = strip_ref_mut(pat);
            self.shield(env, &mut p);
            out.push(StmtIr::Let {
                pat: p,
                init: Some(value),
                diverge,
            });
            return;
        }
        let value = self.value(init, env, "a variable");
        names.iter().for_each(|n| drop(env.remove(n)));
        let mut p = pat.clone();
        self.shield(env, &mut p);
        out.push(StmtIr::Let {
            pat: p,
            init: Some(value),
            diverge,
        });
    }

    /// What `let r = init` makes `r` stand for, when `init` is a `&mut` of a place: the place,
    /// and a check to run where the `let` is (an accessor's `.unwrap()`). Indexes are evaluated
    /// into `out` now.
    fn alias_init(
        &mut self,
        init: &ExprIr,
        env: &Env,
        out: &mut Vec<StmtIr>,
    ) -> Option<(ExprIr, Option<ExprIr>)> {
        match &init.kind {
            ExprKind::RefMut(inner) if !is_partial_slice(inner) => {
                let mut lifted = Vec::new();
                let p = lift(self.expr(inner, env), &mut lifted);
                is_place(&p).then(|| {
                    out.extend(lifted);
                    let p = self.hoist(&p, out);
                    let check = can_be_missing(&p).then(|| {
                        let func = Box::new(var(CHECK_PLACE, init.span));
                        let args = vec![p.clone()];
                        mk(ExprKind::Call { func, args }, init.span)
                    });
                    (p, check)
                })
            }
            ExprKind::Path(p) if p.len() == 1 => alias(env, &p[0]).map(|a| (a.place.clone(), None)),
            ExprKind::MethodCall {
                recv, method, args, ..
            } if matches!(method.as_str(), "unwrap" | "expect") => {
                let (hoists, value, base) = self.accessor(recv, env)?;
                out.extend(hoists);
                let check = call_method(
                    value,
                    method,
                    args.iter().map(|a| self.expr(a, env)).collect(),
                );
                Some((base, Some(at(check, init.span))))
            }
            ExprKind::MethodCall { .. } => {
                let (hoists, payload) = self.filler(init, env)?;
                out.extend(hoists);
                Some((payload, None))
            }
            _ => None,
        }
    }

    /// `o.insert(v)`, `o.get_or_insert(v)`, `o.get_or_insert_with(f)` on an `Option` in a place:
    /// what fills it, and the place of its payload, which these give a `&mut` to.
    fn filler(&mut self, e: &ExprIr, env: &Env) -> Option<(Vec<StmtIr>, ExprIr)> {
        let ExprKind::MethodCall {
            recv, method, args, ..
        } = &e.kind
        else {
            return None;
        };
        let [arg] = args.as_slice() else {
            return None;
        };
        if !matches!(
            method.as_str(),
            "insert" | "get_or_insert" | "get_or_insert_with"
        ) || self.builtin(e, env) != Some(true)
        {
            return None;
        }
        let span = e.span;
        let mut out = Vec::new();
        let p = lift(self.expr(recv, env), &mut out);
        if !is_place(&p) {
            return None;
        }
        let p = self.hoist(&p, &mut out);
        let fill = |v: ExprIr| at(call_method(p.clone(), "insert", vec![v]), span);
        let done = if method == "insert" {
            fill(self.value(arg, env, "the value of an enum"))
        } else {
            let v = if method == "get_or_insert" {
                // Evaluated whether it is used or not.
                let t = self.temp("new");
                let v = self.value(arg, env, "the value of an enum");
                out.push(let_stmt(&t, v));
                var(&t, arg.span)
            } else {
                let func = match &arg.kind {
                    // `String::new`, or a closure in a variable.
                    ExprKind::Path(_) | ExprKind::Closure { .. } => self.expr(arg, env),
                    _ => {
                        let t = self.temp("f");
                        let f = self.expr(arg, env);
                        out.push(let_stmt(&t, f));
                        var(&t, arg.span)
                    }
                };
                mk(
                    ExprKind::Call {
                        func: Box::new(func),
                        args: Vec::new(),
                    },
                    arg.span,
                )
            };
            mk(
                ExprKind::If {
                    cond: Box::new(at(call_method(p.clone(), "is_none", Vec::new()), span)),
                    then: BlockIr {
                        stmts: vec![StmtIr::Expr(fill(v))],
                        tail: None,
                    },
                    els: None,
                },
                span,
            )
        };
        let t = self.temp("filled");
        out.push(let_stmt(&t, done));
        Some((out, at(field(p, SOME_PAYLOAD), span)))
    }

    /// The place `e` gives a `&mut` to, when `e` is a method call that returns one
    /// (`v.get_mut(i).unwrap()`, `o.get_or_insert(0)`), and what runs before it.
    fn returned_place(&mut self, e: &ExprIr, env: &Env) -> Option<(Vec<StmtIr>, ExprIr)> {
        let ExprKind::MethodCall { recv, method, .. } = &e.kind else {
            return None;
        };
        if matches!(method.as_str(), "unwrap" | "expect") {
            let (hoists, _, place) = self.accessor(recv, env)?;
            return Some((hoists, at(place, e.span)));
        }
        self.filler(e, env)
    }

    /// Evaluates what `e` does into temporaries (pushed to `out`), before something that has to
    /// come after it: a place keeps its indexes, any other value goes whole.
    fn settle(&mut self, e: ExprIr, out: &mut Vec<StmtIr>) -> ExprIr {
        let span = e.span;
        match &e.kind {
            ExprKind::Lit(_) | ExprKind::Path(_) | ExprKind::Closure { .. } => e,
            ExprKind::RefMut(p) if is_place(p) => {
                mk(ExprKind::RefMut(Box::new(self.hoist(p, out))), span)
            }
            ExprKind::Ref(p) if is_place(p) => {
                mk(ExprKind::Ref(Box::new(self.hoist(p, out))), span)
            }
            _ if is_place(&e) => self.hoist(&e, out),
            _ => {
                let t = self.temp("arg");
                out.push(let_stmt(&t, e));
                var(&t, span)
            }
        }
    }

    /// The operands of a call, in order, with what [`lift`] takes out of them moved to `out`;
    /// the operands before one it takes something from are settled first.
    fn operands(&mut self, items: Vec<ExprIr>, out: &mut Vec<StmtIr>) -> Vec<ExprIr> {
        let mut done: Vec<ExprIr> = Vec::with_capacity(items.len());
        for e in items {
            let mut lifted = Vec::new();
            let e = lift(e, &mut lifted);
            if !lifted.is_empty() {
                done = done.into_iter().map(|d| self.settle(d, out)).collect();
                out.append(&mut lifted);
            }
            done.push(e);
        }
        done
    }

    /// `recv.get_mut(i)` (`first_mut`, `last_mut`, `as_mut`) on a place: the hoisted index, the
    /// `Option` to match (`v.get(i)`, ..), and the place its `Some` holds.
    fn accessor(&mut self, e: &ExprIr, env: &Env) -> Option<(Vec<StmtIr>, ExprIr, ExprIr)> {
        let ExprKind::MethodCall {
            recv, method, args, ..
        } = &e.kind
        else {
            return None;
        };
        if !ACCESSORS.contains(&method.as_str()) || self.builtin(e, env) != Some(true) {
            return None;
        }
        let mut hoists = Vec::new();
        let r = lift(self.expr(recv, env), &mut hoists);
        // `v[a..b].get_mut(k)`, `.first_mut()`, `.last_mut()`: the element of `v` there.
        if let Some((list, from, to, inclusive)) = slice_parts(&r) {
            if !is_place(list) {
                return None;
            }
            let span = e.span;
            let k = match (method.as_str(), args.as_slice()) {
                ("get_mut", [i]) => self.expr(i, env),
                ("first_mut", []) => int(0, span),
                ("last_mut", []) => int(-1, span),
                _ => return None,
            };
            let list = self.hoist(list, &mut hoists);
            let ix = self.temp("ix");
            hoists.push(let_stmt(
                &ix,
                slice_index(SLICE_GET, &list, from, to, inclusive, k),
            ));
            return Some((
                hoists,
                at(call_method(list.clone(), "get", vec![var(&ix, span)]), span),
                index(list, var(&ix, span)),
            ));
        }
        if !is_place(&r) {
            return None;
        }
        let r = self.hoist(&r, &mut hoists);
        let span = e.span;
        let (value, payload) = match (method.as_str(), args.as_slice()) {
            ("get_mut", [i]) => {
                let ix = self.temp("ix");
                hoists.push(let_stmt(&ix, self.expr(i, env)));
                (
                    call_method(r.clone(), "get", vec![var(&ix, span)]),
                    index(r, var(&ix, span)),
                )
            }
            ("first_mut", []) => (
                call_method(r.clone(), "first", Vec::new()),
                index(r, int(0, span)),
            ),
            ("last_mut", []) => {
                let last = mk(
                    ExprKind::Binary {
                        op: BinOp::Add,
                        lhs: Box::new(call_method(r.clone(), "len", Vec::new())),
                        rhs: Box::new(int(-1, span)),
                    },
                    span,
                );
                (call_method(r.clone(), "last", Vec::new()), index(r, last))
            }
            ("as_mut", []) => (r.clone(), field(r, SOME_PAYLOAD)),
            _ => return None,
        };
        Some((hoists, at(value, span), payload))
    }

    /// Evaluates the indexes of place `p` into fresh locals (pushed to `out`): the place with
    /// them in their stead, as Rust takes the reference once.
    fn hoist(&mut self, p: &ExprIr, out: &mut Vec<StmtIr>) -> ExprIr {
        let p = strip_deref(p);
        match &p.kind {
            ExprKind::Field { base, member } => at(field(self.hoist(base, out), member), p.span),
            ExprKind::Index { base, index: ix } => {
                if matches!(ix.kind, ExprKind::Range { .. }) {
                    return self.hoist(base, out);
                }
                let b = self.hoist(base, out);
                let i = match &ix.kind {
                    ExprKind::Lit(_) => (**ix).clone(),
                    ExprKind::Path(n) if n.len() == 1 && n[0].starts_with("__hot_") => {
                        (**ix).clone()
                    }
                    _ => {
                        let t = self.temp("ix");
                        out.push(let_stmt(&t, (**ix).clone()));
                        var(&t, ix.span)
                    }
                };
                at(index(b, i), p.span)
            }
            _ => p.clone(),
        }
    }

    /// The value a pattern is matched against, `has_ref_mut` when the pattern has `ref mut`
    /// bindings.
    fn scrut(&mut self, e: &ExprIr, has_ref_mut: bool, env: &Env) -> Scrut {
        match &e.kind {
            ExprKind::RefMut(inner) if !is_partial_slice(inner) => {
                let mut hoists = Vec::new();
                let p = lift(self.expr(inner, env), &mut hoists);
                if is_place(&p) {
                    let p = self.hoist(&p, &mut hoists);
                    return Scrut::Place {
                        hoists,
                        value: at(p.clone(), e.span),
                        base: Base::Place(p),
                        all: true,
                    };
                }
                let p = mk(ExprKind::RefMut(Box::new(p)), e.span);
                return Scrut::Plain(wrap_hoists(hoists, p, e.span));
            }
            ExprKind::Path(p) if p.len() == 1 => {
                if let Some(a) = alias(env, &p[0]) {
                    return Scrut::Place {
                        hoists: Vec::new(),
                        value: at(a.place.clone(), e.span),
                        base: Base::Place(a.place.clone()),
                        all: true,
                    };
                }
            }
            ExprKind::MethodCall { method, .. } if ACCESSORS.contains(&method.as_str()) => {
                if let Some((hoists, value, payload)) = self.accessor(e, env) {
                    return Scrut::Place {
                        hoists,
                        value,
                        base: Base::Some(payload),
                        all: true,
                    };
                }
            }
            _ => {}
        }
        // A call that gives a `&mut` (`match o.get_or_insert(s) { S { n, .. } => .. }`).
        if let Some((hoists, p)) = self.returned_place(e, env) {
            return Scrut::Place {
                hoists,
                value: p.clone(),
                base: Base::Place(p),
                all: true,
            };
        }
        let v = self.expr(e, env);
        if has_ref_mut && is_place(&v) {
            let mut hoists = Vec::new();
            let p = self.hoist(&v, &mut hoists);
            return Scrut::Place {
                hoists,
                value: at(p.clone(), e.span),
                base: Base::Place(p),
                all: false,
            };
        }
        // `let (ref mut p, q) = f();`: into a temporary of its own.
        if has_ref_mut && !matches!(v.kind, ExprKind::Refused(_)) {
            let t = self.temp("tmp");
            let p = var(&t, e.span);
            return Scrut::Place {
                hoists: vec![let_stmt(&t, v)],
                value: p.clone(),
                base: Base::Place(p),
                all: false,
            };
        }
        Scrut::Plain(v)
    }

    /// `env` for the scope of `pat` (written `orig`, compiled as `out`): its names, as `binds`
    /// makes them; a binding of `out` that would shadow the root of an alias is renamed.
    fn scope(&mut self, env: &Env, orig: &PatIr, mut out: PatIr, binds: Binds) -> (Env, PatIr) {
        let mut env = env.clone();
        let mut names = BTreeSet::new();
        orig.bound_names(&mut names);
        names.iter().for_each(|n| drop(env.remove(n)));
        for (n, place) in binds {
            env.insert(
                n,
                Alias {
                    place,
                    wrap: true,
                    rename: false,
                },
            );
        }
        self.shield(&mut env, &mut out);
        (env, out)
    }

    /// Renames the bindings of `pat` that would shadow a variable an alias in `env` is rooted
    /// at (`let r = &mut v[0]; let v = ..;`): the alias keeps the variable it borrowed, the new
    /// binding gets a name of its own that its uses are rewritten to.
    fn shield(&mut self, env: &mut Env, pat: &mut PatIr) {
        let mut roots = BTreeSet::new();
        for a in env.values().filter(|a| !a.rename) {
            names_in(&a.place, &mut roots);
        }
        let mut bound = BTreeSet::new();
        pat.bound_names(&mut bound);
        for n in bound.into_iter().filter(|n| roots.contains(n)) {
            let fresh = self.temp(&format!("{n}_"));
            rename_pat(pat, &n, &fresh);
            env.insert(
                n,
                Alias {
                    place: var(&fresh, Span::default()),
                    wrap: false,
                    rename: true,
                },
            );
        }
    }

    /// `e` where it is a value kept or stored (`what`): a `&mut` there would be a copy.
    fn value(&mut self, e: &ExprIr, env: &Env, what: &str) -> ExprIr {
        if matches!(e.kind, ExprKind::MethodCall { .. }) {
            let mut calls = Vec::new();
            reached_through(e, &mut calls);
            if let Some(x) = self.unknown(&calls, env) {
                return self.branch(x, env, e.span, &mut |this| this.value(e, env, what));
            }
        }
        // A `&mut` name kept in data would be a copy of what it points to.
        if let Some(n) = e.as_var().filter(|n| alias(env, n).is_some()) {
            return refused(
                format!(
                    "`{n}` is a `&mut` reference, which cannot be kept as {what} in a hot view: \
                     change the value through `{n}` where it is, or keep an index instead"
                ),
                e.span,
            );
        }
        if let ExprKind::RefMut(inner) = &e.kind {
            if !is_place(&self.expr(inner, env)) {
                return self.expr(e, env);
            }
            return refused(
                format!(
                    "a `&mut` reference cannot be kept as {what} in a hot view: bind it with \
                     `let r = &mut ..`, or pass it to the call that changes it"
                ),
                e.span,
            );
        }
        if self.returned_place(e, env).is_some() {
            return refused(
                format!(
                    "this gives a `&mut` reference, which cannot be kept as {what} in a hot \
                     view: bind it with `let r = ..`, pass it to the call that changes it, or \
                     copy the value (`*..`, `.clone()`)"
                ),
                e.span,
            );
        }
        self.expr(e, env)
    }

    /// `e` as the argument of a call: a `&mut` name is handed over as its place.
    fn arg(&mut self, e: &ExprIr, env: &Env) -> ExprIr {
        if let ExprKind::Path(p) = &e.kind {
            if let Some(a) = p.first().filter(|_| p.len() == 1).and_then(|n| env.get(n)) {
                if a.wrap {
                    return mk(
                        ExprKind::RefMut(Box::new(at(a.place.clone(), e.span))),
                        e.span,
                    );
                }
            }
        }
        // `f(*x)`: a copy of what `x` points to, never `x`'s place (which a bare name would be).
        if let ExprKind::Unary {
            op: UnOp::Deref, ..
        } = &e.kind
        {
            let v = self.expr(e, env);
            return if v.as_var().is_some() { deref(v) } else { v };
        }
        if let Some((hoists, p)) = self.returned_place(e, env) {
            let p = wrap_hoists(hoists, p, e.span);
            return mk(ExprKind::RefMut(Box::new(p)), e.span);
        }
        self.expr(e, env)
    }

    fn arm_block(&mut self, b: &BlockIr, env: &Env) -> BlockIr {
        self.block(b, env)
    }

    fn expr(&mut self, e: &ExprIr, env: &Env) -> ExprIr {
        let span = e.span;
        let mut calls = Vec::new();
        self.place_calls(e, env, &mut calls);
        if let Some(x) = self.unknown(&calls, env) {
            return self.branch(x, env, span, &mut |this| this.expr(e, env));
        }
        let kind = match &e.kind {
            ExprKind::Path(p) if p.len() == 1 => match env.get(&p[0]) {
                Some(a) => return at(a.place.clone(), span),
                None => e.kind.clone(),
            },
            ExprKind::Unary {
                op: UnOp::Deref,
                expr,
            } => {
                let inner = strip_deref(expr);
                if let ExprKind::Path(p) = &inner.kind {
                    if p.len() == 1 {
                        if let Some(a) = env.get(&p[0]) {
                            return at(a.place.clone(), span);
                        }
                    }
                }
                ExprKind::Unary {
                    op: UnOp::Deref,
                    expr: Box::new(self.expr(expr, env)),
                }
            }
            ExprKind::Unary { op, expr } => ExprKind::Unary {
                op: *op,
                expr: Box::new(self.expr(expr, env)),
            },
            ExprKind::Call { func, args } => {
                if let ExprKind::Path(p) = &func.kind {
                    if p.len() == 1 && p[0] == crate::ir::INT_TYPE {
                        let name = args[0].as_var().and_then(|n| env.get(n));
                        return match name.map(|a| &a.place) {
                            None => e.clone(),
                            Some(p) if p.as_var().is_some() => {
                                let (func, args) = (func.clone(), vec![p.clone(), args[1].clone()]);
                                mk(ExprKind::Call { func, args }, span)
                            }
                            Some(_) => mk(ExprKind::Tuple(Vec::new()), span),
                        };
                    }
                    if let Some(which) = mem_fn(p) {
                        return self.mem_call(which, args, env, span);
                    }
                    if matches!(p.last().map(String::as_str), Some("Some" | "Ok" | "Err"))
                        && p.len() <= 2
                    {
                        return mk(
                            ExprKind::Call {
                                func: func.clone(),
                                args: args
                                    .iter()
                                    .map(|a| self.value(a, env, "the value of an enum"))
                                    .collect(),
                            },
                            span,
                        );
                    }
                }
                let func = Box::new(self.expr(func, env));
                let args = args.iter().map(|a| self.arg(a, env)).collect();
                let mut hoists = Vec::new();
                let args = self.operands(args, &mut hoists);
                return wrap_hoists(hoists, mk(ExprKind::Call { func, args }, span), span);
            }
            ExprKind::MethodCall {
                recv,
                method,
                args,
                turbofish,
            } => {
                if ACCESSORS.contains(&method.as_str()) && self.builtin(e, env) != Some(false) {
                    return refused(
                        format!(
                            "`.{method}()` reaches into a value only when its result is matched \
                             (`if let Some(x) = v.{method}(..)`) or unwrapped \
                             (`v.{method}(..).unwrap()`) in a hot view; kept as an `Option` it \
                             would be a copy"
                        ),
                        span,
                    );
                }
                if let Some((hoists, place)) = self.returned_place(e, env) {
                    return wrap_hoists(hoists, place, span);
                }
                // What these keep is data: a `&mut` handed to one would be a copy.
                let keeps = keeps_args(method) && self.builtin(e, env) != Some(false);
                let mut items = vec![self.expr(recv, env)];
                for a in args {
                    items.push(if method == "get_or_insert_with" && is_fn_path(a) {
                        closure_of(a)
                    } else if keeps {
                        self.value(a, env, "an element of a list")
                    } else {
                        self.arg(a, env)
                    });
                }
                let mut hoists = Vec::new();
                let mut items = self.operands(items, &mut hoists).into_iter();
                let call = ExprKind::MethodCall {
                    recv: Box::new(items.next().expect("the receiver")),
                    method: method.clone(),
                    args: items.collect(),
                    turbofish: turbofish.clone(),
                };
                return wrap_hoists(hoists, mk(call, span), span);
            }
            ExprKind::Field { base, member } => ExprKind::Field {
                base: Box::new(self.expr(base, env)),
                member: member.clone(),
            },
            ExprKind::Index { base, index } => {
                let base = self.expr(base, env);
                let index = self.expr(index, env);
                // An element of a part of a list is the list's element: `v[a..b][k]` is
                // `v[a + k]`, after Rust's checks of the range and of `k`.
                if !matches!(index.kind, ExprKind::Range { .. }) {
                    if let Some((list, from, to, inclusive)) = slice_parts(&base) {
                        let ix = slice_index(SLICE_AT, list, from, to, inclusive, index.clone());
                        return index_of(list.clone(), ix, span);
                    }
                }
                ExprKind::Index {
                    base: Box::new(base),
                    index: Box::new(index),
                }
            }
            ExprKind::Ref(inner) => ExprKind::Ref(Box::new(self.expr(inner, env))),
            ExprKind::RefMut(inner) => ExprKind::RefMut(Box::new(self.expr(inner, env))),
            ExprKind::Binary { op, lhs, rhs } => ExprKind::Binary {
                op: *op,
                lhs: Box::new(self.expr(lhs, env)),
                rhs: Box::new(self.expr(rhs, env)),
            },
            ExprKind::Assign { target, value } | ExprKind::AssignOp { target, value, .. } => {
                if let Some(n) = target.as_var().filter(|n| alias(env, n).is_some()) {
                    return refused(
                        format!(
                            "`{n}` is a `&mut` reference: assign through it (`*{n} = ..`); \
                             to reassign a reference to another place is not supported in a \
                             hot view"
                        ),
                        span,
                    );
                }
                // Written through: a `&mut` of a built-in method (an interpreted function gives
                // none).
                let mut calls = Vec::new();
                reached_through(target, &mut calls);
                let known = self.known.len();
                self.known
                    .extend(calls.into_iter().map(|x| (Known::Call(x), true)));
                let mut lifted = Vec::new();
                let target = Box::new(lift(self.expr(target, env), &mut lifted));
                self.known.truncate(known);
                let mut value = Box::new(match &e.kind {
                    ExprKind::AssignOp { .. } if value.as_var().is_none() => self.expr(value, env),
                    _ => self.value(value, env, "an assigned value"),
                });
                let mut hoists = Vec::new();
                if !lifted.is_empty() {
                    // Rust evaluates the value first, then the place it goes to.
                    value = Box::new(self.settle(*value, &mut hoists));
                    hoists.append(&mut lifted);
                }
                let kind = match &e.kind {
                    ExprKind::AssignOp { op, .. } => ExprKind::AssignOp {
                        op: *op,
                        target,
                        value,
                    },
                    _ => ExprKind::Assign { target, value },
                };
                return wrap_hoists(hoists, mk(kind, span), span);
            }
            ExprKind::If { cond, then, els } => ExprKind::If {
                cond: Box::new(self.expr(cond, env)),
                then: self.block(then, env),
                els: els.as_ref().map(|x| Box::new(self.expr(x, env))),
            },
            ExprKind::IfLet {
                pat,
                expr,
                then,
                els,
            } => {
                let els = els.as_ref().map(|x| Box::new(self.expr(x, env)));
                let (hoists, value, pat2, inner) = match self.scrut(expr, has_ref_mut(pat), env) {
                    Scrut::Plain(v) => {
                        let (inner, p) = self.scope(env, pat, strip_ref_mut(pat), Vec::new());
                        (Vec::new(), v, p, inner)
                    }
                    Scrut::Place {
                        hoists,
                        value,
                        base,
                        all,
                    } => {
                        let mut binds = Binds::new();
                        match bind(pat, &base, all, &mut binds) {
                            Ok(p) => {
                                let (inner, p) = self.scope(env, pat, p, binds);
                                (hoists, value, p, inner)
                            }
                            Err(msg) => {
                                return wrap_hoists(hoists, refused(msg, span), span);
                            }
                        }
                    }
                };
                let out = mk(
                    ExprKind::IfLet {
                        pat: pat2,
                        expr: Box::new(value),
                        then: self.arm_block(then, &inner),
                        els,
                    },
                    span,
                );
                return wrap_hoists(hoists, out, span);
            }
            ExprKind::IfChain { conds, then, els } => {
                let els = els.as_ref().map(|x| Box::new(self.expr(x, env)));
                let mut cur = env.clone();
                let mut hoists = Vec::new();
                let mut out = Vec::with_capacity(conds.len());
                for c in conds {
                    match c {
                        CondIr::Bool(b) => out.push(CondIr::Bool(self.expr(b, &cur))),
                        CondIr::Let { pat, expr } => {
                            match self.scrut(expr, has_ref_mut(pat), &cur) {
                                Scrut::Plain(v) => {
                                    let (next, p) =
                                        self.scope(&cur, pat, strip_ref_mut(pat), Vec::new());
                                    out.push(CondIr::Let {
                                        pat: p,
                                        expr: Box::new(v),
                                    });
                                    cur = next;
                                }
                                Scrut::Place {
                                    hoists: h,
                                    value,
                                    base,
                                    all,
                                } => {
                                    if !out.is_empty() && h.iter().any(fills) {
                                        return refused(
                                            "an `Option` filled, or a `ref mut` binding of a call's \
                                             result, in a later condition of an \
                                             `if` chain is not supported in a hot view: nest \
                                             the `if`s",
                                            span,
                                        );
                                    }
                                    hoists.extend(h);
                                    let mut binds = Binds::new();
                                    match bind(pat, &base, all, &mut binds) {
                                        Ok(p) => {
                                            let (next, p) = self.scope(&cur, pat, p, binds);
                                            out.push(CondIr::Let {
                                                pat: p,
                                                expr: Box::new(value),
                                            });
                                            cur = next;
                                        }
                                        Err(msg) => {
                                            return wrap_hoists(hoists, refused(msg, span), span)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let out = mk(
                    ExprKind::IfChain {
                        conds: out,
                        then: self.block(then, &cur),
                        els,
                    },
                    span,
                );
                return wrap_hoists(hoists, out, span);
            }
            ExprKind::Match { expr, arms } => {
                let any_ref_mut = arms.iter().any(|a| has_ref_mut(&a.pat));
                let scrut = self.scrut(expr, any_ref_mut, env);
                let (hoists, value, place) = match scrut {
                    Scrut::Plain(v) => (Vec::new(), v, None),
                    Scrut::Place {
                        hoists,
                        value,
                        base,
                        all,
                    } => (hoists, value, Some((base, all))),
                };
                let arms = arms
                    .iter()
                    .map(|a| {
                        let (pat, inner) = match &place {
                            None => {
                                let (inner, p) =
                                    self.scope(env, &a.pat, strip_ref_mut(&a.pat), Vec::new());
                                (p, inner)
                            }
                            Some((base, all)) => {
                                let mut binds = Binds::new();
                                match bind(&a.pat, base, *all, &mut binds) {
                                    Ok(p) => {
                                        let (inner, p) = self.scope(env, &a.pat, p, binds);
                                        (p, inner)
                                    }
                                    Err(msg) => {
                                        return ArmIr {
                                            pat: strip_ref_mut(&a.pat),
                                            guard: None,
                                            body: refused(msg, a.body.span),
                                        }
                                    }
                                }
                            }
                        };
                        ArmIr {
                            pat,
                            guard: a.guard.as_ref().map(|g| self.expr(g, &inner)),
                            body: self.value(&a.body, &inner, "the value of a `match`"),
                        }
                    })
                    .collect();
                let out = mk(
                    ExprKind::Match {
                        expr: Box::new(value),
                        arms,
                    },
                    span,
                );
                return wrap_hoists(hoists, out, span);
            }
            ExprKind::Block(b) => ExprKind::Block(self.block(b, env)),
            ExprKind::Loop(b) => ExprKind::Loop(self.block(b, env)),
            ExprKind::Closure {
                params: orig_params,
                body,
                captures,
                moves,
                ..
            } => {
                let params = orig_params;
                let mut inner = env.clone();
                let mut names = BTreeSet::new();
                for p in params.iter() {
                    p.bound_names(&mut names);
                }
                names.iter().for_each(|n| drop(inner.remove(n)));
                let mut params: Vec<PatIr> = params
                    .iter()
                    .map(|p| match p {
                        PatIr::RefMut(i) if matches!(**i, PatIr::Ident { sub: None, .. }) => {
                            p.clone()
                        }
                        other => strip_ref_mut(other),
                    })
                    .collect();
                for p in params.iter_mut() {
                    self.shield(&mut inner, p);
                }
                // A parameter `x: &mut T` stays marked: a caller's place is written back.
                for (orig, p) in orig_params.iter().zip(&params) {
                    if let (PatIr::RefMut(i), PatIr::RefMut(o)) = (orig, p) {
                        if let (PatIr::Ident { name, sub: None }, PatIr::Ident { name: now, .. }) =
                            (&**i, &**o)
                        {
                            inner.insert(
                                name.clone(),
                                Alias {
                                    place: var(now, span),
                                    wrap: true,
                                    rename: false,
                                },
                            );
                        }
                    }
                }
                // A `move` closure that keeps `r = &mut s.xs` and uses `s` itself too: in Rust it
                // captures `r` and copies of the parts of `s` it uses (disjoint captures). Here
                // its uses of `s` read a copy of `s` taken where the closure is made, and the
                // writes through `r` go to `s`, shared.
                let mut copies = Vec::new();
                if *moves {
                    let mut roots = BTreeSet::new();
                    for c in captures.iter() {
                        if let Some(a) = alias(env, c).filter(|a| a.wrap) {
                            names_in(&a.place, &mut roots);
                            roots.remove(c.as_str());
                        }
                    }
                    for root in roots {
                        if captures.contains(&root)
                            && !names.contains(&root)
                            && !env.contains_key(&root)
                        {
                            let copy = self.temp(&format!("{root}_"));
                            inner.insert(
                                root.clone(),
                                Alias {
                                    place: var(&copy, span),
                                    wrap: false,
                                    rename: true,
                                },
                            );
                            copies.push(StmtIr::Let {
                                pat: PatIr::Ident {
                                    name: copy,
                                    sub: None,
                                },
                                init: Some(mk(
                                    ExprKind::MethodCall {
                                        recv: Box::new(var(&root, span)),
                                        method: "clone".to_string(),
                                        args: Vec::new(),
                                        turbofish: None,
                                    },
                                    span,
                                )),
                                diverge: None,
                            });
                        }
                    }
                }
                let body = self.value(body, &inner, "the value of a closure");
                // A `move` closure moves a `&mut` it captures, not what it points to: the
                // variable the place is in stays shared with the function; the closure's other
                // captures are its own copies.
                let mut by_ref = BTreeSet::new();
                for c in captures.iter() {
                    if let Some(a) = alias(&inner, c).filter(|a| a.wrap) {
                        names_in(&a.place, &mut by_ref);
                    }
                }
                let captures = free_variables(&params, &body);
                let closure = ExprKind::Closure {
                    params: Arc::new(params),
                    body: Arc::new(body),
                    captures: Arc::new(captures),
                    moves: *moves,
                    by_ref: Arc::new(by_ref.into_iter().collect()),
                };
                if copies.is_empty() {
                    closure
                } else {
                    ExprKind::Block(BlockIr {
                        stmts: copies,
                        tail: Some(Box::new(mk(closure, span))),
                    })
                }
            }
            ExprKind::Async { body, captures } => {
                if let Some(c) = captures
                    .iter()
                    .find(|c| env.get(*c).is_some_and(|a| a.wrap))
                {
                    return refused(
                        format!(
                            "`{c}` is a `&mut` reference, which an `async` block cannot keep in \
                             a hot view: copy what it needs into the block"
                        ),
                        span,
                    );
                }
                let body = self.expr(body, env);
                let captures = free_variables(&[], &body);
                ExprKind::Async {
                    body: Arc::new(body),
                    captures: Arc::new(captures),
                }
            }
            ExprKind::Await(x) => ExprKind::Await(Box::new(self.expr(x, env))),
            ExprKind::Tuple(items) => ExprKind::Tuple(
                items
                    .iter()
                    .map(|x| self.value(x, env, "an element of a tuple"))
                    .collect(),
            ),
            ExprKind::Array(items) => ExprKind::Array(
                items
                    .iter()
                    .map(|x| self.value(x, env, "an element of a list"))
                    .collect(),
            ),
            ExprKind::Repeat { expr, len } => ExprKind::Repeat {
                expr: Box::new(self.value(expr, env, "an element of a list")),
                len: Box::new(self.expr(len, env)),
            },
            ExprKind::Struct { path, fields, rest } => ExprKind::Struct {
                path: path.clone(),
                fields: fields
                    .iter()
                    .map(|(n, x)| (n.clone(), self.value(x, env, "a field")))
                    .collect(),
                rest: rest.as_ref().map(|x| Box::new(self.expr(x, env))),
            },
            ExprKind::Range {
                from,
                to,
                inclusive,
            } => ExprKind::Range {
                from: from.as_ref().map(|x| Box::new(self.expr(x, env))),
                to: to.as_ref().map(|x| Box::new(self.expr(x, env))),
                inclusive: *inclusive,
            },
            ExprKind::Cast { expr, ty } => ExprKind::Cast {
                expr: Box::new(self.expr(expr, env)),
                ty: ty.clone(),
            },
            ExprKind::For { pat, iter, body } => {
                let mut pre = Vec::new();
                let returned = self.returned_place(iter, env);
                let mut calls = Vec::new();
                reached_through(iter, &mut calls);
                let own = calls.iter().any(|x| {
                    matches!(&x.kind, ExprKind::MethodCall { recv, method, .. }
                        if method == "iter_mut" && self.receiver_path(recv, env).is_some())
                        && self.builtin(x, env) == Some(false)
                });
                let by_mut = !own && (returned.is_some() || is_mut_iter(iter, env));
                let iter = match (&iter.kind, returned) {
                    // `for x in o.as_mut().unwrap()`.
                    (_, Some((hoists, p))) => {
                        pre = hoists;
                        mk(ExprKind::RefMut(Box::new(p)), iter.span)
                    }
                    (ExprKind::Path(p), _) if p.len() == 1 && alias(env, &p[0]).is_some() => {
                        self.arg(iter, env)
                    }
                    _ => lift(self.expr(iter, env), &mut pre),
                };
                // A method of a declared type: its result, not a loop over a place.
                let iter = match own {
                    true => {
                        let (span, tail) = (iter.span, Some(Box::new(iter)));
                        let stmts = Vec::new();
                        mk(ExprKind::Block(BlockIr { stmts, tail }), span)
                    }
                    false => iter,
                };
                let (mut inner, out_pat) = self.scope(env, pat, strip_ref_mut(pat), Vec::new());
                if by_mut {
                    // `(i, x)` of `.enumerate()`, or the element's own pattern.
                    let counted = matches!(&iter.kind, ExprKind::MethodCall { method, .. }
                        if method == "enumerate");
                    let (count, item) = match pat {
                        PatIr::Tuple(ps) if counted && ps.len() == 2 => (Some(&ps[0]), &ps[1]),
                        _ => (None, pat),
                    };
                    let mut names = BTreeSet::new();
                    item.bound_names(&mut names);
                    let name = match item {
                        PatIr::Ident { name, sub: None } => Some(name),
                        _ => None,
                    };
                    if names.iter().any(|n| is_binding(n)) {
                        // The element is the list's own place, `list[i]`: whatever the body
                        // hands out of it (a widget added later, a kept `move` closure) is
                        // the element's, at any depth of nested loops.
                        if let Some(lp) = self.index_loop(&iter, pat, span) {
                            let i = self.temp("i");
                            let mut stmts = Vec::new();
                            if let (Some(_), PatIr::Tuple(ps)) = (count, &out_pat) {
                                stmts.push(StmtIr::Let {
                                    pat: ps[0].clone(),
                                    init: Some(var(&i, span)),
                                    diverge: None,
                                });
                            }
                            let at = match &lp.from {
                                None => var(&i, span),
                                Some(f) => mk(
                                    ExprKind::Binary {
                                        op: BinOp::Add,
                                        lhs: Box::new(f.clone()),
                                        rhs: Box::new(var(&i, span)),
                                    },
                                    span,
                                ),
                            };
                            let element = index(lp.list.clone(), at);
                            // Each name of the pattern stands for its part of the element.
                            let mut binds = Binds::new();
                            let rest = match split(item, &element, true, &mut binds) {
                                Ok(p) => p,
                                Err(msg) => return refused(msg, span),
                            };
                            for (n, place) in binds {
                                inner.insert(
                                    n,
                                    Alias {
                                        place,
                                        wrap: true,
                                        rename: false,
                                    },
                                );
                            }
                            // What it copies out (`&mut (a, b)`).
                            let mut copied = BTreeSet::new();
                            rest.bound_names(&mut copied);
                            if !copied.is_empty() {
                                let mut pat = strip_ref_mut(&rest);
                                self.shield(&mut inner, &mut pat);
                                stmts.push(StmtIr::Let {
                                    pat,
                                    init: Some(element),
                                    diverge: None,
                                });
                            }
                            let body = self.block(body, &inner);
                            stmts.push(StmtIr::Expr(mk(ExprKind::Block(body), span)));
                            let lp_for = mk(
                                ExprKind::For {
                                    pat: PatIr::Ident { name: i, sub: None },
                                    iter: Box::new(mk(
                                        ExprKind::Range {
                                            from: Some(Box::new(mk(
                                                ExprKind::Lit(LitIr::Int(0)),
                                                span,
                                            ))),
                                            to: Some(Box::new(lp.len)),
                                            inclusive: false,
                                        },
                                        span,
                                    )),
                                    body: BlockIr { stmts, tail: None },
                                },
                                span,
                            );
                            // The temporaries before the loop; a label stays on the loop
                            // (see the `Labeled` arm).
                            pre.extend(lp.lets);
                            return mk(
                                ExprKind::Block(BlockIr {
                                    stmts: pre,
                                    tail: Some(Box::new(lp_for)),
                                }),
                                span,
                            );
                        }
                        if let Some(n) = name {
                            let place = inner
                                .get(n)
                                .map_or_else(|| var(n, span), |a| a.place.clone());
                            inner.insert(
                                n.clone(),
                                Alias {
                                    place,
                                    wrap: true,
                                    rename: false,
                                },
                            );
                        }
                    }
                }
                let kind = ExprKind::For {
                    pat: out_pat,
                    iter: Box::new(iter),
                    body: self.block(body, &inner),
                };
                return wrap_hoists(pre, mk(kind, span), span);
            }
            ExprKind::While { cond, body } => ExprKind::While {
                cond: Box::new(self.expr(cond, env)),
                body: self.block(body, env),
            },
            ExprKind::Break(v) => ExprKind::Break(
                v.as_ref()
                    .map(|x| Box::new(self.value(x, env, "the value of a `loop`"))),
            ),
            ExprKind::Return(v) => ExprKind::Return(
                v.as_ref()
                    .map(|x| Box::new(self.value(x, env, "a returned value"))),
            ),
            ExprKind::Labeled { label, body } => {
                let was_for = matches!(body.kind, ExprKind::For { .. });
                let body = self.expr(body, env);
                // A `&mut` loop run over its indexes: the label names the loop, not the block
                // of temporaries around it.
                if let ExprKind::Block(BlockIr {
                    stmts,
                    tail: Some(l),
                }) = body.kind
                {
                    if was_for && matches!(l.kind, ExprKind::For { .. }) {
                        let l = mk(
                            ExprKind::Labeled {
                                label: label.clone(),
                                body: l,
                            },
                            span,
                        );
                        return mk(
                            ExprKind::Block(BlockIr {
                                stmts,
                                tail: Some(Box::new(l)),
                            }),
                            span,
                        );
                    }
                    ExprKind::Labeled {
                        label: label.clone(),
                        body: Box::new(mk(
                            ExprKind::Block(BlockIr {
                                stmts,
                                tail: Some(l),
                            }),
                            body.span,
                        )),
                    }
                } else {
                    ExprKind::Labeled {
                        label: label.clone(),
                        body: Box::new(body),
                    }
                }
            }
            ExprKind::BreakTo { label, value } => ExprKind::BreakTo {
                label: label.clone(),
                value: value
                    .as_ref()
                    .map(|x| Box::new(self.value(x, env, "the value of a `loop`"))),
            },
            ExprKind::Try(x) => ExprKind::Try(Box::new(self.expr(x, env))),
            ExprKind::Format { mac, fmt } => {
                let mut fmt = FormatIr {
                    pieces: fmt.pieces.clone(),
                    args: fmt.args.iter().map(|a| self.expr(a, env)).collect(),
                    named: fmt
                        .named
                        .iter()
                        .map(|(n, a)| (n.clone(), self.expr(a, env)))
                        .collect(),
                };
                for piece in &fmt.pieces {
                    if let FmtPiece::Arg(FmtArg {
                        arg: FmtRef::Name(n),
                        ..
                    }) = piece
                    {
                        if let Some(a) = env.get(n) {
                            if !fmt.named.iter().any(|(k, _)| k == n) {
                                fmt.named.push((n.clone(), at(a.place.clone(), span)));
                            }
                        }
                    }
                }
                ExprKind::Format {
                    mac: mac.clone(),
                    fmt,
                }
            }
            ExprKind::Dbg(x) => ExprKind::Dbg(Box::new(self.expr(x, env))),
            other => other.clone(),
        };
        mk(kind, span)
    }

    /// The place a `std::mem` function changes: `&mut place`, or a name that is a `&mut`.
    fn mem_place(&mut self, e: &ExprIr, env: &Env, out: &mut Vec<StmtIr>) -> Option<ExprIr> {
        let p = match &e.kind {
            ExprKind::RefMut(inner) if !is_partial_slice(inner) => self.expr(inner, env),
            ExprKind::Path(p) if p.len() == 1 => match env.get(&p[0]) {
                Some(a) if !a.rename => a.place.clone(),
                // A `&mut` that is no alias: an untyped closure parameter (Rust gives
                // `std::mem` nothing else by name), a place when its call gave one, which
                // `*r = ..` writes (and diagnoses when it holds a copy).
                None => return Some(deref(var(&p[0], e.span))),
                Some(a) => return Some(deref(at(a.place.clone(), e.span))),
            },
            _ => {
                let (hoists, p) = self.returned_place(e, env)?;
                out.extend(hoists);
                p
            }
        };
        let p = lift(p, out);
        is_place(&p).then(|| self.hoist(&p, out))
    }

    /// `std::mem::swap(a, b)`, `replace(dest, v)` and `take(dest)` on places.
    fn mem_call(&mut self, which: &str, args: &[ExprIr], env: &Env, span: Span) -> ExprIr {
        let mut stmts = Vec::new();
        let want = if which == "take" { 1 } else { 2 };
        if args.len() != want {
            return refused(
                format!("`std::mem::{which}` expects {want} argument(s)"),
                span,
            );
        }
        let Some(a) = self.mem_place(&args[0], env, &mut stmts) else {
            return refused(
                format!(
                    "`std::mem::{which}` changes a place: pass `&mut` of a variable, field or \
                     list element"
                ),
                args[0].span,
            );
        };
        let assign = |target: ExprIr, value: ExprIr| {
            StmtIr::Expr(mk(
                ExprKind::Assign {
                    target: Box::new(target),
                    value: Box::new(value),
                },
                span,
            ))
        };
        let t = self.temp("old");
        let tail = match which {
            "swap" => {
                let Some(b) = self.mem_place(&args[1], env, &mut stmts) else {
                    return refused(
                        "`std::mem::swap` changes two places: pass `&mut` of a variable, \
                         field or list element",
                        args[1].span,
                    );
                };
                stmts.push(let_stmt(&t, a.clone()));
                stmts.push(assign(a, b.clone()));
                stmts.push(assign(b, var(&t, span)));
                mk(ExprKind::Tuple(Vec::new()), span)
            }
            "replace" => {
                let v = self.temp("new");
                stmts.push(let_stmt(&v, self.value(&args[1], env, "a replacing value")));
                stmts.push(let_stmt(&t, a.clone()));
                stmts.push(assign(a, var(&v, span)));
                var(&t, span)
            }
            _ => {
                stmts.push(let_stmt(&t, a.clone()));
                stmts.push(assign(
                    a,
                    call_method(var(&t, span), "__hot_default", Vec::new()),
                ));
                var(&t, span)
            }
        };
        mk(
            ExprKind::Block(BlockIr {
                stmts,
                tail: Some(Box::new(tail)),
            }),
            span,
        )
    }
}

fn wrap_hoists(hoists: Vec<StmtIr>, e: ExprIr, span: Span) -> ExprIr {
    if hoists.is_empty() {
        return e;
    }
    mk(
        ExprKind::Block(BlockIr {
            stmts: hoists,
            tail: Some(Box::new(e)),
        }),
        span,
    )
}

/// Binds `pat` against `base` (see [`split`] and [`split_some`]).
fn bind(pat: &PatIr, base: &Base, all: bool, binds: &mut Binds) -> Result<PatIr, String> {
    match base {
        Base::Place(p) => split(pat, p, all, binds),
        Base::Some(payload) => split_some(pat, payload, binds),
    }
}

/// `std::mem::swap`, `replace`, `take` (also `mem::..` and `core::mem::..`).
fn mem_fn(p: &[String]) -> Option<&'static str> {
    let (prefix, last) = p.split_last().map(|(l, r)| (r, l))?;
    let ok = match prefix {
        [m] => m == "mem",
        [s, m] => (s == "std" || s == "core") && m == "mem",
        _ => false,
    };
    if !ok {
        return None;
    }
    match last.as_str() {
        "swap" => Some("swap"),
        "replace" => Some("replace"),
        "take" => Some("take"),
        _ => None,
    }
}

/// Whether a `for` loop over `iter` goes through `&mut` elements.
fn is_mut_iter(iter: &ExprIr, env: &Env) -> bool {
    match &iter.kind {
        ExprKind::RefMut(_) => true,
        ExprKind::Path(p) => p.len() == 1 && alias(env, &p[0]).is_some(),
        ExprKind::MethodCall { recv, method, .. } => match method.as_str() {
            "iter_mut" => true,
            "enumerate" => {
                matches!(&recv.kind, ExprKind::MethodCall { method, .. } if method == "iter_mut")
            }
            _ => false,
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mem_paths() {
        let p = |s: &str| s.split("::").map(str::to_string).collect::<Vec<_>>();
        assert_eq!(mem_fn(&p("std::mem::swap")), Some("swap"));
        assert_eq!(mem_fn(&p("mem::take")), Some("take"));
        assert_eq!(mem_fn(&p("take")), None);
    }
}
