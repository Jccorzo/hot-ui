//! The methods that change a list or a string where it stands, past `push`, `pop`, `extend`,
//! `push_str`, `retain` and `sort_by_key`: `remove`, `insert`, `clear`, `truncate`, `swap`,
//! `drain`, `dedup`, `sort`, `sort_by` and `reverse` on a list; `clear`, `truncate`, `insert`,
//! `insert_str` and `remove` on a string. The receiver is a local, a field or element below one,
//! or a `&mut` parameter (see [`Vm::mut_method`]); what Rust panics on is a diagnostic.

use std::cmp::Ordering;
use std::rc::Rc;

use super::Vm;
use crate::backend::{RtVal, UiBackend};
use crate::deep;
use crate::diag::Span;
use crate::nest;
use crate::rt::{self, EResult, Flow, Runtime};
use crate::value::HotVal;

/// The in-place methods of this module.
pub(crate) const EDIT_METHODS: &[&str] = &[
    "remove",
    "insert",
    "clear",
    "truncate",
    "swap",
    "drain",
    "dedup",
    "sort",
    "sort_by",
    "reverse",
    "insert_str",
];

/// A change that does not look at the elements.
enum Edit {
    Clear,
    Truncate(usize),
    Remove(usize),
    Swap(usize, usize),
    Drain(usize, usize),
    Reverse,
}

/// Applies `e` to `v`; returns what it took out.
fn edit_vec<T>(v: &mut Vec<T>, e: &Edit) -> Result<Vec<T>, String> {
    let len = v.len();
    Ok(match *e {
        Edit::Clear => std::mem::take(v),
        Edit::Truncate(n) => {
            if n < len {
                v.split_off(n)
            } else {
                Vec::new()
            }
        }
        Edit::Remove(i) => {
            if i >= len {
                return Err(format!("removal index (is {i}) should be < len (is {len})"));
            }
            vec![v.remove(i)]
        }
        Edit::Swap(a, b) => {
            if a >= len || b >= len {
                return Err(format!(
                    "index out of bounds: the len is {len} but the index is {}",
                    a.max(b)
                ));
            }
            v.swap(a, b);
            Vec::new()
        }
        Edit::Drain(s, e) => {
            if s > e {
                return Err(format!("slice index starts at {s} but ends at {e}"));
            }
            if e > len {
                return Err(format!(
                    "range end index {e} out of range for slice of length {len}"
                ));
            }
            v.drain(s..e).collect()
        }
        Edit::Reverse => {
            v.reverse();
            Vec::new()
        }
    })
}

/// The elements a list edit moves (or drops) for one operation: `insert`, `remove`, `drain`,
/// `reverse`, `truncate` and `clear` cost in proportion to the elements they shift.
pub(crate) const ELEMS_PER_OP: usize = 16;

/// The order (indexes of `items`) a stable merge sort by `cmp` puts them in. It ends whatever
/// `cmp` answers (an inconsistent order gives some order, never a panic) and stops at `cmp`'s
/// first error. A list already in order, or in strictly reverse order, is found in one pass
/// (n - 1 comparisons).
pub(crate) fn sort_order<T, E>(
    items: &[T],
    cmp: &mut dyn FnMut(&T, &T) -> Result<Ordering, E>,
) -> Result<Vec<usize>, E> {
    let n = items.len();
    let (mut up, mut down) = (true, true);
    for i in 1..n {
        let o = cmp(&items[i], &items[i - 1])?;
        up &= o != Ordering::Less;
        down &= o == Ordering::Less;
        if !up && !down {
            break;
        }
    }
    if up {
        return Ok((0..n).collect());
    }
    if down {
        // No two equal: reversed is stable.
        return Ok((0..n).rev().collect());
    }
    let mut a: Vec<usize> = (0..n).collect();
    let mut b = vec![0usize; n];
    let mut width = 1usize;
    while width < n {
        let mut i = 0;
        while i < n {
            let mid = i.saturating_add(width).min(n);
            let end = i.saturating_add(width.saturating_mul(2)).min(n);
            let (mut l, mut r, mut k) = (i, mid, i);
            while l < mid && r < end {
                if cmp(&items[a[r]], &items[a[l]])? == Ordering::Less {
                    b[k] = a[r];
                    r += 1;
                } else {
                    b[k] = a[l];
                    l += 1;
                }
                k += 1;
            }
            b[k..k + (mid - l)].copy_from_slice(&a[l..mid]);
            k += mid - l;
            b[k..k + (end - r)].copy_from_slice(&a[r..end]);
            i = end;
        }
        std::mem::swap(&mut a, &mut b);
        width = width.saturating_mul(2);
    }
    Ok(a)
}

/// `items` in `order` (a permutation of their indexes).
pub(crate) fn permute<T>(items: Vec<T>, order: &[usize]) -> Vec<T> {
    let mut slots: Vec<Option<T>> = items.into_iter().map(Some).collect();
    order.iter().filter_map(|&i| slots[i].take()).collect()
}

/// The `Ordering` value guest code sees (`a.cmp(&b)`, `Ordering::Less`).
pub(crate) fn ordering_val(o: Ordering) -> HotVal {
    HotVal::unit_variant(
        "Ordering",
        match o {
            Ordering::Less => "Less",
            Ordering::Equal => "Equal",
            Ordering::Greater => "Greater",
        },
    )
}

/// The `Ordering` `v` is, if it is one.
pub(crate) fn as_ordering(v: &HotVal) -> Option<Ordering> {
    match v {
        HotVal::Enum { ty, variant, .. } if &**ty == "Ordering" => match &**variant {
            "Less" => Some(Ordering::Less),
            "Equal" => Some(Ordering::Equal),
            "Greater" => Some(Ordering::Greater),
            _ => None,
        },
        _ => None,
    }
}

/// `Ordering::Less`, `Equal` and `Greater` written as paths (also `cmp::Ordering::..`,
/// `std::cmp::Ordering::..`, `core::cmp::Ordering::..`).
pub(crate) fn ordering_const(segs: &[String]) -> Option<HotVal> {
    let [prefix @ .., ty, name] = segs else {
        return None;
    };
    let std_path = match prefix {
        [] => true,
        [b] => b == "cmp",
        [a, b] => (a == "std" || a == "core") && b == "cmp",
        _ => false,
    };
    if !std_path || ty != "Ordering" {
        return None;
    }
    Some(ordering_val(match name.as_str() {
        "Less" => Ordering::Less,
        "Equal" => Ordering::Equal,
        "Greater" => Ordering::Greater,
        _ => return None,
    }))
}

/// A method of an `Ordering` value: `reverse`, `then`, `is_lt`, `is_le`, `is_gt`, `is_ge`,
/// `is_eq`, `is_ne`.
pub(crate) fn ordering_method(o: Ordering, method: &str, args: &[HotVal]) -> Option<HotVal> {
    Some(match (method, args) {
        ("reverse", []) => ordering_val(o.reverse()),
        ("then", [other]) => ordering_val(o.then(as_ordering(other)?)),
        ("is_lt", []) => HotVal::Bool(o.is_lt()),
        ("is_le", []) => HotVal::Bool(o.is_le()),
        ("is_gt", []) => HotVal::Bool(o.is_gt()),
        ("is_ge", []) => HotVal::Bool(o.is_ge()),
        ("is_eq", []) => HotVal::Bool(o.is_eq()),
        ("is_ne", []) => HotVal::Bool(o.is_ne()),
        _ => return None,
    })
}

fn want(method: &str, args: usize, n: usize) -> Result<(), String> {
    if args == n {
        Ok(())
    } else {
        Err(format!(
            "`.{method}()` expects {n} argument{}",
            if n == 1 { "" } else { "s" }
        ))
    }
}

fn index_arg<B: UiBackend>(method: &str, v: &RtVal<B>) -> Result<usize, String> {
    v.as_hot()
        .and_then(HotVal::int_value)
        .and_then(|i| usize::try_from(i).ok())
        .ok_or_else(|| format!("`.{method}()` expects an index (a `usize`)"))
}

impl<'a, B: UiBackend> Vm<'a, B> {
    /// Whether the value in boxed local `at` is a list or a string, which the methods of
    /// [`EDIT_METHODS`] change in place.
    pub(super) fn editable(&self, at: usize) -> bool {
        matches!(
            self.stack[at].other(),
            Some(RtVal::Data(HotVal::List(_) | HotVal::Str(_)) | RtVal::List(_))
        )
    }

    /// `a.cmp(&b)` and `a.partial_cmp(&b)` of plain data, counted as a comparison is.
    pub(super) fn compare(
        &mut self,
        a: &HotVal,
        b: &HotVal,
        partial: bool,
        span: Span,
    ) -> EResult<HotVal> {
        let o = self.walk_counted(span, |budget| deep::partial_cmp(a, b, budget))?;
        Ok(match (o, partial) {
            (Some(o), false) => ordering_val(o),
            (Some(o), true) => HotVal::some(ordering_val(o)),
            (None, true) => HotVal::none(),
            (None, false) => {
                return self.fail(
                    span,
                    format!(
                        "`.cmp()` cannot order {} and {}",
                        a.type_name(),
                        b.type_name()
                    ),
                )
            }
        })
    }

    /// The default value of the type `h` is of, for `std::mem::take`: an empty list or string,
    /// `None`, zero, `false`, or a declared type's `Default`.
    pub(super) fn default_like(&mut self, h: &HotVal, span: Span) -> EResult<HotVal> {
        Ok(match h {
            HotVal::Unit => HotVal::Unit,
            HotVal::Bool(_) => HotVal::Bool(false),
            HotVal::Int(_) => HotVal::Int(0),
            HotVal::Float(_) => HotVal::Float(0.0),
            HotVal::Char(_) => HotVal::Char('\0'),
            HotVal::Str(_) => HotVal::str(""),
            HotVal::List(_) => HotVal::list(Vec::new()),
            HotVal::Opt(_) => HotVal::none(),
            HotVal::Tuple(items) => {
                let items: Vec<HotVal> = items.to_vec();
                let mut out = Vec::with_capacity(items.len());
                for i in &items {
                    out.push(self.default_like(i, span)?);
                }
                HotVal::tuple(out)
            }
            _ => {
                let name = h.type_name_declared().unwrap_or_default().to_string();
                let found = self.frames.last().and_then(|f| {
                    let shared = f.module.engine()?;
                    let types = shared.types.borrow();
                    let id = types.lookup_declared(&f.module.name, &name)?;
                    types.default_value(id)
                });
                match found {
                    Some(v) => v,
                    None => {
                        return self.fail(
                            span,
                            format!(
                                "`std::mem::take` of {} needs its `Default`, which the engine \
                                 does not know: use `std::mem::replace` with the value to leave",
                                h.type_name()
                            ),
                        )
                    }
                }
            }
        })
    }

    /// Method `method` of [`EDIT_METHODS`] on the list or string in boxed local `at`.
    pub(super) fn edit_method(
        &mut self,
        at: usize,
        method: &str,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<RtVal<B>> {
        if matches!(self.stack[at].other(), Some(RtVal::Data(HotVal::Str(_)))) {
            return self.edit_str(at, method, args, span);
        }
        let n = args.len();
        let edit = match method {
            "clear" => want(method, n, 0).map(|()| Edit::Clear),
            "reverse" => want(method, n, 0).map(|()| Edit::Reverse),
            "truncate" => {
                want(method, n, 1).and_then(|()| index_arg(method, &args[0]).map(Edit::Truncate))
            }
            "remove" => {
                want(method, n, 1).and_then(|()| index_arg(method, &args[0]).map(Edit::Remove))
            }
            "swap" => want(method, n, 2).and_then(|()| {
                Ok(Edit::Swap(
                    index_arg(method, &args[0])?,
                    index_arg(method, &args[1])?,
                ))
            }),
            "drain" => want(method, n, 1).and_then(|()| self.drain_bounds(at, &args[0])),
            "insert" => {
                let i = want(method, n, 2).and_then(|()| index_arg(method, &args[0]));
                return match i {
                    Ok(i) => {
                        let item = args.into_iter().nth(1).expect("two arguments");
                        self.insert_item(at, i, item, span)
                    }
                    Err(m) => self.fail(span, m),
                };
            }
            "dedup" | "sort" => {
                return match want(method, n, 0) {
                    Ok(()) if method == "dedup" => self.dedup(at, span),
                    Ok(()) => self.sort_list(at, None, span),
                    Err(m) => self.fail(span, m),
                }
            }
            "sort_by" => {
                return match want(method, n, 1) {
                    Ok(()) => {
                        let cl = args.into_iter().next().expect("one argument");
                        self.sort_list(at, Some(cl), span)
                    }
                    Err(m) => self.fail(span, m),
                }
            }
            _ => Err(format!("`.{method}()` is not a method of a list")),
        };
        let edit = match edit {
            Ok(e) => e,
            Err(m) => return self.fail(span, m),
        };
        // The elements the edit moves or drops, counted.
        let len = self.list_len(at);
        let moved = match edit {
            Edit::Clear => len,
            Edit::Reverse => len,
            Edit::Truncate(n) | Edit::Remove(n) | Edit::Drain(n, _) => len.saturating_sub(n),
            Edit::Swap(..) => 0,
        };
        self.spend((moved / ELEMS_PER_OP) as u64, span)?;
        let kept = self.nest_receiver(at, &[], span)?;
        let out = match self.stack[at].rt_mut() {
            RtVal::Data(HotVal::List(v)) => {
                edit_vec(nest::list_mut(v), &edit).map(|t| t.into_iter().map(RtVal::Data).collect())
            }
            RtVal::List(v) => edit_vec(v, &edit),
            other => Err(format!(
                "`.{method}()` expects a list, got {}",
                other.kind_name()
            )),
        };
        let taken: Vec<RtVal<B>> = match out {
            Ok(t) => t,
            Err(m) => return self.fail(span, m),
        };
        self.remember_receiver(at, kept);
        Ok(match edit {
            Edit::Remove(_) => taken.into_iter().next().expect("one removed"),
            Edit::Drain(..) => rt::pack_list(taken),
            _ => RtVal::Data(HotVal::Unit),
        })
    }

    fn list_len(&self, at: usize) -> usize {
        match self.stack[at].other() {
            Some(RtVal::Data(HotVal::List(v))) => v.len(),
            Some(RtVal::List(v)) => v.len(),
            _ => 0,
        }
    }

    /// The bounds of `drain(range)` on the list in `at`: `a..b` or `a..=b`; or a start alone,
    /// which is how the codegen passes `drain(a..)` and `drain(..)`.
    fn drain_bounds(&self, at: usize, arg: &RtVal<B>) -> Result<Edit, String> {
        let bad = || "`.drain()` expects a range of indexes (`a..b`, `a..`, `..`)".to_string();
        let to_usize = |v: &HotVal| {
            v.int_value()
                .and_then(|i| usize::try_from(i).ok())
                .ok_or_else(bad)
        };
        let h = arg.as_hot().ok_or_else(bad)?;
        if let Some((s, e, inclusive)) = h.as_range() {
            let e = to_usize(e)?;
            let e = e.checked_add(usize::from(inclusive)).ok_or_else(|| {
                "range end index overflows: `..=usize::MAX` is not a range of indexes".to_string()
            })?;
            return Ok(Edit::Drain(to_usize(s)?, e));
        }
        Ok(Edit::Drain(to_usize(h)?, self.list_len(at)))
    }

    fn insert_item(
        &mut self,
        at: usize,
        i: usize,
        item: RtVal<B>,
        span: Span,
    ) -> EResult<RtVal<B>> {
        let len = self.list_len(at);
        if i > len {
            return self.fail(
                span,
                format!("insertion index (is {i}) should be <= len (is {len})"),
            );
        }
        self.vm_check_len(len as u128 + 1, span)?;
        self.spend(((len - i) / ELEMS_PER_OP) as u64, span)?;
        self.alloc(16, span)?;
        let kept = self.nest_receiver(at, std::slice::from_ref(&item), span)?;
        let slot = self.stack[at].rt_mut();
        match slot {
            RtVal::Data(HotVal::List(v)) => match item.into_hot() {
                Ok(h) => nest::list_mut(v).insert(i, h),
                Err(r) => {
                    let mut mixed: Vec<RtVal<B>> = nest::list_items(std::mem::take(v))
                        .into_iter()
                        .map(RtVal::Data)
                        .collect();
                    mixed.insert(i, r);
                    *slot = RtVal::List(mixed);
                }
            },
            RtVal::List(v) => v.insert(i, item),
            _ => unreachable!("an editable list"),
        }
        self.remember_receiver(at, kept);
        Ok(RtVal::Data(HotVal::Unit))
    }

    /// Takes the list in `at` out as data (every element data), or fails naming `method`.
    fn take_data_list(&mut self, at: usize, method: &str, span: Span) -> EResult<Vec<HotVal>> {
        let items = match self.stack[at].rt_mut() {
            RtVal::Data(HotVal::List(v)) => Ok(nest::list_items(std::mem::take(v))),
            RtVal::List(v) if v.iter().all(RtVal::is_data) => Ok(std::mem::take(v)
                .into_iter()
                .filter_map(|x| x.into_hot().ok())
                .collect()),
            _ => Err(()),
        };
        match items {
            Ok(items) => Ok(items),
            Err(()) => self.fail(
                span,
                format!("`.{method}()` compares elements, which must be data"),
            ),
        }
    }

    fn dedup(&mut self, at: usize, span: Span) -> EResult<RtVal<B>> {
        let items = self.take_data_list(at, "dedup", span)?;
        let mut kept: Vec<HotVal> = Vec::with_capacity(items.len());
        let mut rest = items.into_iter();
        let res = self.walk_counted(span, |budget| {
            for item in rest.by_ref() {
                if let Some(last) = kept.last() {
                    if deep::eq(last, &item, budget)? {
                        continue;
                    }
                }
                kept.push(item);
            }
            Ok(())
        });
        // Whatever happens, the list goes back (the rest unexamined when the run ran out).
        kept.extend(rest);
        *self.stack[at].rt_mut() = RtVal::Data(HotVal::list(kept));
        res.map(|()| RtVal::Data(HotVal::Unit))
    }

    /// The order that sorts `keys` by their own order (`sort`, `sort_by_key`), each comparison
    /// counted: as Rust, which wants `Ord`, floats are refused, and values with no order
    /// between them are a diagnostic.
    pub(super) fn order_of(
        &mut self,
        keys: &[HotVal],
        method: &str,
        span: Span,
    ) -> EResult<Vec<usize>> {
        if keys.iter().any(|k| matches!(k, HotVal::Float(_))) {
            return self.fail(
                span,
                format!(
                    "`.{method}()` needs a total order, which floats do not have: use \
                     `.sort_by(|a, b| a.total_cmp(b))`"
                ),
            );
        }
        let mut budget = u64::from(self.fuel);
        let res = sort_order(keys, &mut |a: &HotVal, b: &HotVal| match deep::partial_cmp(
            a,
            b,
            &mut budget,
        ) {
            Ok(Some(o)) => Ok(o),
            Ok(None) => Err(Some(format!(
                "`.{method}()` cannot order {} and {}: they have no order between them",
                a.type_name(),
                b.type_name()
            ))),
            Err(deep::OutOfOps) => Err(None),
        });
        let res = self.walk_counted(span, |b| {
            *b = budget;
            match res {
                Err(None) => Err(deep::OutOfOps),
                other => Ok(other),
            }
        })?;
        match res {
            Ok(order) => Ok(order),
            Err(m) => self.fail(span, m.unwrap_or_default()),
        }
    }

    /// `sort` (by the elements' order) or `sort_by` with the closure `by` (which returns an
    /// `Ordering`); stable, as Rust's. Whatever the closure answers the sort ends; it stops at
    /// the closure's first error, the list as it was.
    fn sort_list(&mut self, at: usize, by: Option<RtVal<B>>, span: Span) -> EResult<RtVal<B>> {
        let method = if by.is_some() { "sort_by" } else { "sort" };
        let items = self.take_data_list(at, method, span)?;
        let order = match by {
            None => self.order_of(&items, method, span),
            Some(cl) => sort_order(&items, &mut |a: &HotVal, b: &HotVal| {
                let Some(c) = cl.try_clone() else {
                    return Err(Flow::Err(self.mk_diag(
                        span,
                        "`.sort_by()` closure must be callable repeatedly".to_string(),
                        None,
                    )));
                };
                let args = vec![RtVal::Data(a.clone()), RtVal::Data(b.clone())];
                let r = self.call_rt_closure(c, args, span)?;
                match r.as_hot().and_then(as_ordering) {
                    Some(o) => Ok(o),
                    None => Err(Flow::Err(self.mk_diag(
                        span,
                        format!(
                            "`.sort_by()` closure must return an `Ordering`, got {}",
                            r.kind_name()
                        ),
                        None,
                    ))),
                }
            }),
        };
        match order {
            Ok(order) => {
                *self.stack[at].rt_mut() = RtVal::Data(HotVal::list(permute(items, &order)));
                Ok(RtVal::Data(HotVal::Unit))
            }
            Err(f) => {
                // The list goes back as it was.
                *self.stack[at].rt_mut() = RtVal::Data(HotVal::list(items));
                Err(f)
            }
        }
    }

    fn edit_str(
        &mut self,
        at: usize,
        method: &str,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<RtVal<B>> {
        let cur: Rc<str> = match self.stack[at].other() {
            Some(RtVal::Data(HotVal::Str(s))) => s.clone(),
            _ => unreachable!("checked by the caller"),
        };
        // An edit writes the string anew: its bytes and those it is given, counted.
        let mut bytes = cur.len();
        for a in &args {
            if let Some(HotVal::Str(t)) = a.as_hot() {
                bytes += t.len();
            }
        }
        self.spend((bytes / deep::STR_BYTES_PER_OP) as u64, span)?;
        let boundary = |v: usize| -> Result<usize, String> {
            if v > cur.len() || !cur.is_char_boundary(v) {
                return Err(format!(
                    "byte index {v} is not a char boundary of a string of {} bytes",
                    cur.len()
                ));
            }
            Ok(v)
        };
        let n = args.len();
        let res: Result<(String, Option<HotVal>), String> = match method {
            "clear" => want(method, n, 0).map(|()| (String::new(), None)),
            "truncate" => want(method, n, 1)
                .and_then(|()| index_arg(method, &args[0]))
                .and_then(|n| {
                    if n >= cur.len() {
                        Ok((cur.to_string(), None))
                    } else {
                        boundary(n).map(|n| (cur[..n].to_string(), None))
                    }
                }),
            "insert" | "insert_str" => want(method, n, 2)
                .and_then(|()| index_arg(method, &args[0]))
                .and_then(boundary)
                .and_then(|i| {
                    let text = match (method, args[1].as_hot()) {
                        ("insert", Some(HotVal::Char(c))) => c.to_string(),
                        ("insert_str", Some(HotVal::Str(t))) => t.to_string(),
                        _ => {
                            return Err(format!(
                                "`.{method}()` expects an index and {}",
                                if method == "insert" {
                                    "a char"
                                } else {
                                    "a `&str`"
                                }
                            ))
                        }
                    };
                    let mut next = String::with_capacity(cur.len() + text.len());
                    next.push_str(&cur[..i]);
                    next.push_str(&text);
                    next.push_str(&cur[i..]);
                    Ok((next, None))
                }),
            "remove" => want(method, n, 1)
                .and_then(|()| index_arg(method, &args[0]))
                .and_then(boundary)
                .and_then(|i| match cur[i..].chars().next() {
                    Some(c) => {
                        let mut next = cur.to_string();
                        next.remove(i);
                        Ok((next, Some(HotVal::Char(c))))
                    }
                    None => Err("cannot remove a char at the end of a string".to_string()),
                }),
            _ => Err(format!("`.{method}()` is not a method of a string")),
        };
        let (next, out) = match res {
            Ok(r) => r,
            Err(m) => return self.fail(span, m),
        };
        let grown = next.len().saturating_sub(cur.len());
        if grown > 0 {
            self.vm_check_str(next.len() as u128, span)?;
            self.alloc(grown, span)?;
        }
        *self.stack[at].rt_mut() = RtVal::Data(HotVal::Str(Rc::from(next)));
        Ok(RtVal::Data(out.unwrap_or(HotVal::Unit)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small deterministic generator (no dependency).
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }
    }

    fn check<T: Ord + Clone + std::fmt::Debug>(items: Vec<T>) {
        // Tagged with the index, the key alone compared: stability shows in the tags.
        let tagged: Vec<(T, usize)> = items.into_iter().zip(0..).collect();
        let mut cmps = 0usize;
        let order = sort_order::<_, ()>(&tagged, &mut |a, b| {
            cmps += 1;
            Ok(a.0.cmp(&b.0))
        })
        .unwrap();
        let got = permute(tagged.clone(), &order);
        let mut want = tagged.clone();
        want.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(got, want);
        let n = tagged.len();
        let log = usize::BITS - n.leading_zeros();
        assert!(cmps <= n * (log as usize + 2), "{cmps} comparisons for {n}");
    }

    #[test]
    fn sort_order_matches_slice_sort_by() {
        let mut r = Lcg(7);
        for n in [0usize, 1, 2, 3, 5, 8, 17, 100, 257, 1000] {
            for dups in [2u64, 10, 1_000_000] {
                let ints: Vec<i64> = (0..n).map(|_| (r.next() % dups) as i64 - 3).collect();
                let strs: Vec<String> = ints.iter().map(|i| format!("s{}", i * 7)).collect();
                check(ints.clone());
                check(strs.clone());
                let mut sorted = ints.clone();
                sorted.sort();
                check(sorted.clone());
                sorted.reverse();
                check(sorted);
                let mut s = strs;
                s.sort();
                s.reverse();
                check(s);
            }
        }
    }

    #[test]
    fn a_sorted_or_reversed_list_takes_one_pass() {
        for items in [(0..1000).collect::<Vec<i64>>(), (0..1000).rev().collect()] {
            let mut cmps = 0;
            let order = sort_order::<_, ()>(&items, &mut |a, b| {
                cmps += 1;
                Ok(a.cmp(b))
            })
            .unwrap();
            assert_eq!(cmps, 999);
            let got = permute(items, &order);
            assert!(got.windows(2).all(|w| w[0] <= w[1]));
        }
    }
}
