//! One watched source file as the interpreter sees it: a [`FileScope`] snapshot built in one
//! pass when the file is reloaded and swapped into the registry as a whole, so a run never mixes
//! items of two versions of a file.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::ir::{BinOp, ExprIr, ExprKind, HotFnIr, LitIr, Span, UnOp};
use crate::resolve::Import;
use crate::rt;
use crate::types::{TypeDecl, TypeHint};
use crate::value::HotVal;

/// Why an item of a file cannot be interpreted, and where. Recorded when the file is reloaded;
/// reported only when a run actually uses the item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotLowerable {
    /// What the interpreter does not support (`` `unsafe` is not supported ``).
    pub reason: String,
    /// Where the unsupported code is.
    pub span: Span,
}

/// A function of a file scope: lowered, or recorded as not interpretable.
#[derive(Clone, Debug)]
pub enum ScopeFn {
    /// Lowered and ready to run.
    Ready(Arc<HotFnIr>),
    /// Uses syntax the interpreter does not support.
    NotLowerable(NotLowerable),
}

/// A `const` item of a file scope.
#[derive(Clone, Debug)]
pub enum ScopeConst {
    /// Its value: a literal when the initializer folds (literals and arithmetic over other
    /// consts), otherwise the initializer itself, evaluated where the const is used.
    Ready(ExprIr),
    /// Unsupported syntax, a cycle between consts, or an overflow in its arithmetic.
    NotLowerable(NotLowerable),
}

/// Everything the interpreter knows about one source file at one reload.
///
/// - entry functions: the `#[hot_ui]` functions that lowered;
/// - helper functions: the other free functions, lowered best-effort;
/// - associated functions without `self` from inherent `impl` blocks, keyed by
///   `(type, name)` and lowered best-effort (`Self` already resolved to the type);
/// - `const` items at the top level (`NAME`) and in inherent `impl` blocks (`Type::NAME`).
///
/// A helper, associated function or const that uses syntax the interpreter does not support is
/// kept as [`NotLowerable`]: the reload succeeds, and only a run that uses it reports it.
#[derive(Debug)]
pub struct FileScope {
    path: PathBuf,
    generation: u64,
    #[cfg_attr(not(feature = "dev"), allow(dead_code))]
    version: u64,
    entry_fns: HashMap<String, Arc<HotFnIr>>,
    helper_fns: HashMap<String, ScopeFn>,
    assoc_fns: HashMap<(String, String), ScopeFn>,
    /// The names of `assoc_fns` (without their type), so a call that names none of them is told
    /// apart without building its key.
    assoc_names: HashSet<String>,
    consts: HashMap<String, ScopeConst>,
    /// The last segment of every key of `consts`, so a path that names no const is told apart
    /// without building its key.
    const_names: HashSet<String>,
    types: Vec<TypeDecl>,
    aliases: Vec<(String, TypeHint)>,
    uses: HashMap<String, Vec<String>>,
    /// A watched file's `use`s (an embedded engine's module keeps them in `uses`/`imports`).
    file_uses: Vec<Import>,
    /// Every `use`, globs included, with its place (embedded engines only).
    imports: Vec<Import>,
    /// The names of the inline `mod name { .. }` blocks, whose items belong to the file.
    inline_mods: Vec<String>,
}

/// The next version in this process's order of scopes (see [`FileScope::version`]).
pub(crate) fn next_scope_version() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl FileScope {
    /// An empty scope for `path` (a file nothing was loaded from).
    pub fn empty(path: &Path) -> FileScope {
        FileScope {
            path: path.to_path_buf(),
            generation: 0,
            version: next_scope_version(),
            entry_fns: HashMap::new(),
            helper_fns: HashMap::new(),
            assoc_fns: HashMap::new(),
            assoc_names: HashSet::new(),
            consts: HashMap::new(),
            const_names: HashSet::new(),
            types: Vec::new(),
            aliases: Vec::new(),
            uses: HashMap::new(),
            file_uses: Vec::new(),
            imports: Vec::new(),
            inline_mods: Vec::new(),
        }
    }

    /// The structs and enums the file declares.
    pub fn types(&self) -> &[TypeDecl] {
        &self.types
    }

    /// The `type Name = ..;` aliases the file declares.
    pub fn aliases(&self) -> &[(String, TypeHint)] {
        &self.aliases
    }

    /// The `use` imports: local name to full path.
    pub fn uses(&self) -> &HashMap<String, Vec<String>> {
        &self.uses
    }

    /// A watched file's `use`s (globs included), which pick the file a cross-file call reaches.
    #[cfg_attr(not(feature = "dev"), allow(dead_code))]
    pub(crate) fn file_uses(&self) -> &[Import] {
        &self.file_uses
    }

    /// Every `use` (globs included) with its place, in source order.
    pub(crate) fn imports(&self) -> &[Import] {
        &self.imports
    }

    /// The names of the inline `mod name { .. }` blocks.
    pub(crate) fn inline_mods(&self) -> &[String] {
        &self.inline_mods
    }

    /// The names of the free functions (entry and helper).
    pub(crate) fn fn_names(&self) -> impl Iterator<Item = &str> {
        self.entry_fns
            .keys()
            .chain(self.helper_fns.keys())
            .map(String::as_str)
    }

    /// The names of the top-level consts.
    pub(crate) fn const_names_top(&self) -> impl Iterator<Item = &str> {
        self.consts
            .keys()
            .filter(|k| !k.contains("::"))
            .map(String::as_str)
    }

    /// The names of the associated functions.
    pub(crate) fn assoc_names(&self) -> impl Iterator<Item = &str> {
        self.assoc_names.iter().map(String::as_str)
    }

    /// The source file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Orders the scopes built in this process: a scope built later has a higher version.
    #[cfg_attr(not(feature = "dev"), allow(dead_code))]
    pub(crate) fn version(&self) -> u64 {
        self.version
    }

    /// The registry generation this scope was installed at.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Orders this scope by when its source was read (a version from
    /// [`next_scope_version`] taken before reading), so the newest read wins over a slower
    /// reload of older text.
    #[cfg_attr(not(feature = "dev"), allow(dead_code))]
    pub(crate) fn set_version(&mut self, version: u64) {
        self.version = version;
    }

    #[cfg_attr(not(feature = "dev"), allow(dead_code))]
    pub(crate) fn set_generation(&mut self, generation: u64) {
        self.generation = generation;
    }

    /// The `#[hot_ui]` function `name`, if it lowered.
    pub fn entry_fn(&self, name: &str) -> Option<&Arc<HotFnIr>> {
        self.entry_fns.get(name)
    }

    /// Names of the `#[hot_ui]` functions that lowered.
    pub fn entry_names(&self) -> impl Iterator<Item = &str> {
        self.entry_fns.keys().map(String::as_str)
    }

    /// How many `#[hot_ui]` functions lowered.
    pub fn entry_count(&self) -> usize {
        self.entry_fns.len()
    }

    /// The unannotated free function `name`.
    pub fn helper_fn(&self, name: &str) -> Option<&ScopeFn> {
        self.helper_fns.get(name)
    }

    /// The associated function `ty::name` of an inherent `impl` block.
    pub fn assoc_fn(&self, ty: &str, name: &str) -> Option<&ScopeFn> {
        if !self.assoc_names.contains(name) {
            return None;
        }
        self.assoc_fns.get(&(ty.to_string(), name.to_string()))
    }

    /// The const `key`: `NAME` at the top level, `Type::NAME` in an `impl` block.
    pub fn const_item(&self, key: &str) -> Option<&ScopeConst> {
        self.consts.get(key)
    }

    /// Every function of the scope (entry, helper and associated, `Type::name` for the last),
    /// lowered or not.
    pub(crate) fn all_fns(
        &self,
    ) -> impl Iterator<Item = (String, Result<&Arc<HotFnIr>, &NotLowerable>)> {
        fn ready(f: &ScopeFn) -> Result<&Arc<HotFnIr>, &NotLowerable> {
            match f {
                ScopeFn::Ready(ir) => Ok(ir),
                ScopeFn::NotLowerable(n) => Err(n),
            }
        }
        self.entry_fns
            .iter()
            .map(|(n, ir)| (n.clone(), Ok(ir)))
            .chain(self.helper_fns.iter().map(|(n, f)| (n.clone(), ready(f))))
            .chain(
                self.assoc_fns
                    .iter()
                    .map(|((t, n), f)| (format!("{t}::{n}"), ready(f))),
            )
    }

    /// The function a call path names in this file: `name` / `self::name` (an entry function,
    /// then a helper) or `Type::name` (an associated function). `Err` when it is not lowerable.
    pub fn resolve_fn(&self, segs: &[String]) -> Option<Result<&Arc<HotFnIr>, &NotLowerable>> {
        let local = match segs {
            [name] => Some(name),
            [first, name] if first == "self" => Some(name),
            _ => None,
        };
        let found = match (local, segs) {
            (Some(name), _) => {
                if let Some(ir) = self.entry_fns.get(name) {
                    return Some(Ok(ir));
                }
                self.helper_fns.get(name)
            }
            (None, [.., ty, name]) if self.assoc_names.contains(name) => {
                self.assoc_fns.get(&(ty.clone(), name.clone()))
            }
            (None, _) => None,
        }?;
        Some(match found {
            ScopeFn::Ready(ir) => Ok(ir),
            ScopeFn::NotLowerable(n) => Err(n),
        })
    }

    /// The function a path names in this file when it is written as a local path: `name`,
    /// `self::name`, `Type::name` or `self::Type::name`. Longer paths go through name
    /// resolution ([`crate::resolve`]).
    pub(crate) fn resolve_fn_local(
        &self,
        segs: &[String],
    ) -> Option<Result<&Arc<HotFnIr>, &NotLowerable>> {
        match segs {
            [_] | [_, _] => self.resolve_fn(segs),
            [first, rest @ ..] if first == "self" && rest.len() == 2 => self.resolve_fn(rest),
            _ => None,
        }
    }

    /// The const a path names in this file when it is written as a local path (`NAME`,
    /// `self::NAME`, `Type::NAME`, `self::Type::NAME`).
    pub(crate) fn resolve_const_local(&self, segs: &[String]) -> Option<(String, &ScopeConst)> {
        match segs {
            [_] | [_, _] => self.resolve_const(segs),
            [first, rest @ ..] if first == "self" && rest.len() == 2 => self.resolve_const(rest),
            _ => None,
        }
    }

    /// Whether an inherent `impl` block of this file declares a function named `name`.
    pub(crate) fn has_assoc_named(&self, name: &str) -> bool {
        self.assoc_names.contains(name)
    }

    /// The const a path names in this file (`NAME`, `self::NAME`, `Type::NAME`), with its key.
    pub fn resolve_const(&self, segs: &[String]) -> Option<(String, &ScopeConst)> {
        if !self.const_names.contains(segs.last()?) {
            return None;
        }
        let key = const_key(segs)?;
        let item = self.consts.get(&key)?;
        Some((key, item))
    }
}

fn const_key(segs: &[String]) -> Option<String> {
    match segs {
        [name] => Some(name.clone()),
        [first, name] if first == "self" => Some(name.clone()),
        [.., ty, name] => Some(format!("{ty}::{name}")),
        [] => None,
    }
}

/// Collects the items of one file in source order, then builds the [`FileScope`].
#[derive(Default, Clone)]
pub(crate) struct ScopeBuilder {
    pub(crate) entries: Vec<HotFnIr>,
    pub(crate) failed_entries: Vec<(String, NotLowerable)>,
    pub(crate) helpers: Vec<(String, ScopeFn)>,
    pub(crate) assoc: Vec<((String, String), ScopeFn)>,
    /// `(key, initializer or why it did not lower, where the const is declared)`.
    pub(crate) consts: Vec<(String, Result<ExprIr, NotLowerable>, Span)>,
    pub(crate) types: Vec<TypeDecl>,
    pub(crate) aliases: Vec<(String, TypeHint)>,
    pub(crate) uses: HashMap<String, Vec<String>>,
    pub(crate) imports: Vec<Import>,
    pub(crate) inline_mods: Vec<String>,
    /// A watched file's top-level `use`s: what tells its cross-file calls apart.
    pub(crate) file_uses: Vec<Import>,
}

impl ScopeBuilder {
    /// Adds what was collected from later items, as if they had been collected into `self`.
    pub(crate) fn extend(&mut self, more: ScopeBuilder) {
        self.entries.extend(more.entries);
        self.failed_entries.extend(more.failed_entries);
        self.helpers.extend(more.helpers);
        self.assoc.extend(more.assoc);
        self.consts.extend(more.consts);
        for decl in more.types {
            self.types.retain(|d| d.name != decl.name);
            self.types.push(decl);
        }
        for (name, hint) in more.aliases {
            self.aliases.retain(|(n, _)| *n != name);
            self.aliases.push((name, hint));
        }
        self.uses.extend(more.uses);
        self.imports.extend(more.imports);
        self.inline_mods.extend(more.inline_mods);
        self.file_uses.extend(more.file_uses);
    }

    pub(crate) fn build(self, path: &Path) -> FileScope {
        let mut scope = FileScope::empty(path);
        // A `#[hot_ui]` function that did not lower still names a function of this file: a call
        // to it is reported with its reason rather than resolved elsewhere.
        for (name, why) in self.failed_entries {
            scope.helper_fns.insert(name, ScopeFn::NotLowerable(why));
        }
        for (name, f) in self.helpers {
            scope.helper_fns.insert(name, f);
        }
        for ir in self.entries {
            scope.helper_fns.remove(&ir.name);
            scope.entry_fns.insert(ir.name.clone(), Arc::new(ir));
        }
        for (key, f) in self.assoc {
            scope.assoc_names.insert(key.1.clone());
            scope.assoc_fns.insert(key, f);
        }
        scope.consts = fold_consts(self.consts);
        scope.const_names = scope
            .consts
            .keys()
            .map(|k| k.rsplit("::").next().unwrap_or(k).to_string())
            .collect();
        scope.types = self.types;
        scope.aliases = self.aliases;
        scope.uses = self.uses;
        scope.imports = self.imports;
        scope.inline_mods = self.inline_mods;
        scope.file_uses = self.file_uses;
        scope
    }
}

/// Folds const initializers to literals where they are literals or arithmetic over other consts,
/// and marks every const on a reference cycle as not lowerable.
fn fold_consts(
    raw: Vec<(String, Result<ExprIr, NotLowerable>, Span)>,
) -> HashMap<String, ScopeConst> {
    let mut exprs: HashMap<String, (Result<ExprIr, NotLowerable>, Span)> = HashMap::new();
    for (key, init, span) in raw {
        exprs.insert(key, (init, span));
    }
    let keys: HashSet<String> = exprs.keys().cloned().collect();
    let deps: HashMap<String, Vec<String>> = exprs
        .iter()
        .map(|(k, (init, _))| {
            let refs = match init {
                Ok(e) => const_refs(e, &keys),
                Err(_) => Vec::new(),
            };
            (k.clone(), refs)
        })
        .collect();

    let mut out = HashMap::new();
    let mut folded: HashMap<String, Result<Option<LitIr>, String>> = HashMap::new();
    let mut names: Vec<&String> = exprs.keys().collect();
    names.sort();
    for key in names {
        let (init, decl_span) = &exprs[key];
        let item = match init {
            Err(why) => ScopeConst::NotLowerable(why.clone()),
            Ok(expr) => {
                if let Some(cycle) = find_cycle(key, &deps) {
                    ScopeConst::NotLowerable(NotLowerable {
                        reason: format!("it depends on itself ({})", cycle.join(" -> ")),
                        span: *decl_span,
                    })
                } else {
                    match fold_key(key, &exprs, &deps, &mut folded) {
                        Ok(Some(lit)) => ScopeConst::Ready(ExprIr {
                            kind: ExprKind::Lit(lit),
                            span: expr.span,
                        }),
                        Ok(None) => ScopeConst::Ready(expr.clone()),
                        Err(reason) => ScopeConst::NotLowerable(NotLowerable {
                            reason,
                            span: expr.span,
                        }),
                    }
                }
            }
        };
        out.insert(key.clone(), item);
    }
    out
}

/// The const keys `expr` reads.
fn const_refs(expr: &ExprIr, keys: &HashSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    crate::ir::visit_expr(expr, &mut |e| match &e.kind {
        ExprKind::Path(segs) => {
            if let Some(k) = const_key(segs) {
                if keys.contains(&k) && !out.contains(&k) {
                    out.push(k);
                }
            }
        }
        ExprKind::Format { fmt, .. } => {
            for piece in &fmt.pieces {
                if let crate::ir::FmtPiece::Arg(crate::ir::FmtArg {
                    arg: crate::ir::FmtRef::Name(n),
                    ..
                }) = piece
                {
                    if keys.contains(n) && !out.contains(n) {
                        out.push(n.clone());
                    }
                }
            }
        }
        _ => {}
    });
    out
}

/// The shortest path from `start` back to itself, if there is one (`["A", "B", "A"]`).
fn find_cycle(start: &str, deps: &HashMap<String, Vec<String>>) -> Option<Vec<String>> {
    let mut parent: HashMap<&str, &str> = HashMap::new();
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(start);
    while let Some(cur) = queue.pop_front() {
        for next in deps.get(cur).into_iter().flatten() {
            if next == start {
                let mut path = vec![start.to_string()];
                let mut at = cur;
                let mut rev = Vec::new();
                while at != start {
                    rev.push(at.to_string());
                    at = parent[at];
                }
                rev.reverse();
                path.extend(rev);
                path.push(start.to_string());
                return Some(path);
            }
            if next != start && !parent.contains_key(next.as_str()) {
                parent.insert(next, cur);
                queue.push_back(next);
            }
        }
    }
    None
}

type Folded = HashMap<String, Result<Option<LitIr>, String>>;

/// Folds the const `key` (whose dependencies are acyclic) to a literal, or `None` when its
/// initializer is not a literal expression.
fn fold_key(
    key: &str,
    exprs: &HashMap<String, (Result<ExprIr, NotLowerable>, Span)>,
    deps: &HashMap<String, Vec<String>>,
    folded: &mut Folded,
) -> Result<Option<LitIr>, String> {
    if let Some(done) = folded.get(key) {
        return done.clone();
    }
    let res = match exprs.get(key) {
        Some((Ok(expr), _)) => {
            if deps
                .get(key)
                .is_some_and(|d| d.iter().any(|k| find_cycle(k, deps).is_some()))
            {
                // Reads a const on a cycle: left to evaluate where used (which reports it).
                Ok(None)
            } else {
                fold_expr(expr, &mut |k| fold_key(k, exprs, deps, folded))
            }
        }
        Some((Err(_), _)) | None => Ok(None),
    };
    folded.insert(key.to_string(), res.clone());
    res
}

fn fold_expr(
    e: &ExprIr,
    lookup: &mut dyn FnMut(&str) -> Result<Option<LitIr>, String>,
) -> Result<Option<LitIr>, String> {
    Ok(match &e.kind {
        ExprKind::Lit(l) => Some(l.clone()),
        ExprKind::Path(segs) => match const_key(segs) {
            Some(k) => lookup(&k)?,
            None => None,
        },
        ExprKind::Unary { op, expr } => match fold_expr(expr, lookup)? {
            Some(l) => fold_unary(*op, &l)?,
            None => None,
        },
        ExprKind::Binary { op, lhs, rhs } => {
            let (Some(l), Some(r)) = (fold_expr(lhs, lookup)?, fold_expr(rhs, lookup)?) else {
                return Ok(None);
            };
            fold_binop(*op, &l, &r)?
        }
        ExprKind::Cast { expr, ty } => match fold_expr(expr, lookup)? {
            Some(v) => fold_cast(v, ty),
            None => None,
        },
        _ => None,
    })
}

const CONST_OVERFLOW: &str = "overflow in const arithmetic";

/// Unary `-` and `!` on a folded literal, as the VM computes them.
fn fold_unary(op: UnOp, l: &LitIr) -> Result<Option<LitIr>, String> {
    let v = l.value();
    Ok(match (op, &v) {
        (UnOp::Neg, HotVal::Float(f)) => Some(LitIr::Float(-f)),
        (UnOp::Not, HotVal::Bool(b)) => Some(LitIr::Bool(!b)),
        (UnOp::Neg, _) => match v.int_value() {
            Some(i) => LitIr::of_value(&rt::int_neg(i).map_err(|_| CONST_OVERFLOW.to_string())?),
            None => None,
        },
        (UnOp::Not, _) => v.int_value().and_then(|i| LitIr::of_value(&rt::int_not(i))),
        _ => None,
    })
}

/// An `as` cast of a folded literal, as the VM computes it. A cast the VM refuses is left to
/// run where the const is used, which reports it there.
fn fold_cast(v: LitIr, ty: &str) -> Option<LitIr> {
    match rt::cast_hot(&v.value(), ty) {
        Ok(Some(out)) => LitIr::of_value(&out),
        Ok(None) | Err(_) => None,
    }
}

/// A binary operator on two folded literals, as the VM computes it.
fn fold_binop(op: BinOp, l: &LitIr, r: &LitIr) -> Result<Option<LitIr>, String> {
    let (lv, rv) = (l.value(), r.value());
    if let (Some(a), Some(b)) = (lv.int_value(), rv.int_value()) {
        if matches!(op, BinOp::And | BinOp::Or) {
            return Ok(None);
        }
        return match rt::int_op(op, a, b) {
            Ok(v) => Ok(LitIr::of_value(&v)),
            Err(m) if m.ends_with("by zero") => Err("division by zero in const arithmetic".into()),
            Err(_) => Err(CONST_OVERFLOW.into()),
        };
    }
    Ok(Some(match (&lv, &rv) {
        (HotVal::Bool(a), HotVal::Bool(b)) => LitIr::Bool(match op {
            BinOp::And | BinOp::BitAnd => *a && *b,
            BinOp::Or | BinOp::BitOr => *a || *b,
            BinOp::BitXor | BinOp::Ne => a != b,
            BinOp::Eq => a == b,
            _ => return Ok(None),
        }),
        _ => {
            let (Some(a), Some(b)) = (lv.as_float(), rv.as_float()) else {
                return Ok(None);
            };
            if !matches!(lv, HotVal::Float(_)) && !matches!(rv, HotVal::Float(_)) {
                return Ok(None);
            }
            match op {
                BinOp::Add => LitIr::Float(a + b),
                BinOp::Sub => LitIr::Float(a - b),
                BinOp::Mul => LitIr::Float(a * b),
                BinOp::Div => LitIr::Float(a / b),
                BinOp::Rem => LitIr::Float(a % b),
                BinOp::Eq => LitIr::Bool(a == b),
                BinOp::Ne => LitIr::Bool(a != b),
                BinOp::Lt => LitIr::Bool(a < b),
                BinOp::Le => LitIr::Bool(a <= b),
                BinOp::Gt => LitIr::Bool(a > b),
                BinOp::Ge => LitIr::Bool(a >= b),
                _ => return Ok(None),
            }
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(v: i64) -> Result<ExprIr, NotLowerable> {
        Ok(ExprIr {
            kind: ExprKind::Lit(LitIr::Int(v)),
            span: Span::default(),
        })
    }

    fn path(name: &str) -> ExprIr {
        ExprIr {
            kind: ExprKind::Path(vec![name.to_string()]),
            span: Span::default(),
        }
    }

    fn add(l: ExprIr, r: i64) -> Result<ExprIr, NotLowerable> {
        Ok(ExprIr {
            kind: ExprKind::Binary {
                op: BinOp::Add,
                lhs: Box::new(l),
                rhs: Box::new(lit(r).unwrap()),
            },
            span: Span::default(),
        })
    }

    #[test]
    fn folds_chains_and_reports_cycles() {
        let consts = fold_consts(vec![
            ("A".into(), add(path("B"), 1), Span::default()),
            ("B".into(), lit(2), Span::default()),
            ("C".into(), add(path("D"), 1), Span::default()),
            ("D".into(), add(path("C"), 1), Span::default()),
            ("E".into(), add(path("C"), 1), Span::default()),
        ]);
        match &consts["A"] {
            ScopeConst::Ready(ExprIr {
                kind: ExprKind::Lit(LitIr::Int(3)),
                ..
            }) => {}
            other => panic!("{other:?}"),
        }
        match &consts["C"] {
            ScopeConst::NotLowerable(n) => assert!(n.reason.contains("C -> D -> C"), "{n:?}"),
            other => panic!("{other:?}"),
        }
        // E reads a const on a cycle without being on it: kept, reported where it is used.
        assert!(matches!(&consts["E"], ScopeConst::Ready(_)));
    }

    #[test]
    fn overflow_is_not_lowerable() {
        let consts = fold_consts(vec![
            ("M".into(), add(path("N"), 1), Span::default()),
            ("N".into(), lit(i64::MAX), Span::default()),
        ]);
        assert!(
            matches!(&consts["M"], ScopeConst::NotLowerable(n) if n.reason.contains("overflow"))
        );
    }
}
