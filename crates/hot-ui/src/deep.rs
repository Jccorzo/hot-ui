//! Equality and ordering of values, walked without recursing on the native stack and counted.
//!
//! A value with shared references can have far more parts than the memory it holds: two lists
//! of 2,048 references to lists of 2,048 references to strings hold a few hundred KiB, and
//! comparing them visits four million strings. [`eq`] and [`partial_cmp`] decide what
//! `HotVal`'s `PartialEq` and `PartialOrd` decide, with a frame per open compound value in a
//! `Vec` (so a value nested thousands deep does not overflow the stack), and count each value
//! they visit against a budget (the two compared values themselves included, and a string
//! one more per [`STR_BYTES_PER_OP`] bytes compared), stopping with [`OutOfOps`] when it is
//! spent: a sort of scalars costs at least one operation per comparison.
//! The engine passes the operations its run has left; the trait impls pass no limit.

use std::cmp::Ordering;
use std::rc::Rc;

use crate::value::{EnumFields, HotVal};

/// The walk visited as many values as its budget allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OutOfOps;

/// No budget: the trait impls.
pub(crate) const UNLIMITED: u64 = u64::MAX;

/// The bytes of two strings compared for one operation (past the first).
pub(crate) const STR_BYTES_PER_OP: usize = 64;

/// A named field of a struct or enum variant.
type Field = (Rc<str>, HotVal);

/// What one step of a comparison found.
enum Step<'v, T> {
    /// The answer, whatever the parts hold.
    Done(T),
    /// Decided by these items, pairwise, in order.
    Items(&'v [HotVal], &'v [HotVal]),
    /// Decided by these fields, pairwise (name, then value), in order.
    Fields(&'v [Field], &'v [Field]),
}

/// The pairs of a compound value that are left to compare.
enum Pending<'v> {
    Items {
        a: &'v [HotVal],
        b: &'v [HotVal],
        next: usize,
    },
    Fields {
        a: &'v [Field],
        b: &'v [Field],
        next: usize,
    },
}

/// One level of `HotVal`'s `PartialEq`.
fn eq_step<'v>(a: &'v HotVal, b: &'v HotVal) -> Step<'v, bool> {
    use HotVal::*;
    match (a, b) {
        (Unit, Unit) => Step::Done(true),
        (Bool(x), Bool(y)) => Step::Done(x == y),
        (Int(x), Int(y)) => Step::Done(x == y),
        (Float(x), Float(y)) => Step::Done(x == y),
        (Int(x), Float(y)) | (Float(y), Int(x)) => Step::Done((*x as f64) == *y),
        (Char(x), Char(y)) => Step::Done(x == y),
        (Str(x), Str(y)) => Step::Done(x == y),
        (List(x), List(y)) => items_eq(Rc::ptr_eq(x, y), x, y),
        (Tuple(x), Tuple(y)) => items_eq(Rc::ptr_eq(x, y), x, y),
        (Opt(x), Opt(y)) => match (x, y) {
            (None, None) => Step::Done(true),
            (Some(x), Some(y)) => {
                Step::Items(std::slice::from_ref(&**x), std::slice::from_ref(&**y))
            }
            _ => Step::Done(false),
        },
        (Struct(x), Struct(y)) => {
            if Rc::ptr_eq(x, y) {
                Step::Done(true)
            } else if x.name != y.name || x.fields.len() != y.fields.len() {
                Step::Done(false)
            } else {
                Step::Fields(&x.fields, &y.fields)
            }
        }
        (
            Enum {
                ty: t1,
                variant: v1,
                fields: f1,
            },
            Enum {
                ty: t2,
                variant: v2,
                fields: f2,
            },
        ) => {
            if !((t1.is_empty() || t2.is_empty() || t1 == t2) && v1 == v2) {
                return Step::Done(false);
            }
            match (f1, f2) {
                (EnumFields::Unit, EnumFields::Unit) => Step::Done(true),
                (EnumFields::Tuple(x), EnumFields::Tuple(y)) => items_eq(false, x, y),
                (EnumFields::Named(x), EnumFields::Named(y)) if x.len() == y.len() => {
                    Step::Fields(x, y)
                }
                _ => Step::Done(false),
            }
        }
        (Opaque(x), Opaque(y)) => match (a.wide_uint(), b.wide_uint()) {
            (Some(x), Some(y)) => Step::Done(x == y),
            _ => Step::Done(x.same(y)),
        },
        // An integer above `i64::MAX` against a float, as `Int` against a float.
        (Opaque(_), Float(_)) | (Float(_), Opaque(_)) => {
            Step::Done(matches!((a.as_float(), b.as_float()), (Some(x), Some(y)) if x == y))
        }
        _ => Step::Done(false),
    }
}

fn items_eq<'v>(same: bool, a: &'v [HotVal], b: &'v [HotVal]) -> Step<'v, bool> {
    if same {
        Step::Done(true)
    } else if a.len() != b.len() {
        Step::Done(false)
    } else {
        Step::Items(a, b)
    }
}

/// `a == b` as `HotVal`'s `PartialEq` decides it, each value visited inside a compound taking
/// one from `budget`.
pub(crate) fn eq(a: &HotVal, b: &HotVal, budget: &mut u64) -> Result<bool, OutOfOps> {
    let mut stack: Vec<Pending<'_>> = Vec::new();
    spend(a, b, budget)?;
    let mut step = eq_step(a, b);
    loop {
        match step {
            Step::Done(false) => return Ok(false),
            Step::Done(true) => {}
            Step::Items(a, b) => stack.push(Pending::Items { a, b, next: 0 }),
            Step::Fields(a, b) => stack.push(Pending::Fields { a, b, next: 0 }),
        }
        let (x, y) = loop {
            match stack.last_mut() {
                None => return Ok(true),
                Some(Pending::Items { a, b, next }) => {
                    let (a, b): (&[HotVal], &[HotVal]) = (a, b);
                    if *next == a.len() {
                        stack.pop();
                        continue;
                    }
                    *next += 1;
                    break (&a[*next - 1], &b[*next - 1]);
                }
                Some(Pending::Fields { a, b, next }) => {
                    let (a, b): (&[Field], &[Field]) = (a, b);
                    if *next == a.len() {
                        stack.pop();
                        continue;
                    }
                    *next += 1;
                    let ((n, x), (m, y)) = (&a[*next - 1], &b[*next - 1]);
                    if n != m {
                        return Ok(false);
                    }
                    break (x, y);
                }
            }
        };
        spend(x, y, budget)?;
        step = eq_step(x, y);
    }
}

/// One level of `HotVal`'s `PartialOrd`.
fn cmp_step<'v>(a: &'v HotVal, b: &'v HotVal) -> Step<'v, Option<Ordering>> {
    use HotVal::*;
    let floats = || match (a.as_float(), b.as_float()) {
        (Some(x), Some(y)) => x.partial_cmp(&y),
        _ => None,
    };
    match (a, b) {
        (Int(x), Int(y)) => Step::Done(x.partial_cmp(y)),
        (Float(_) | Int(_), Float(_) | Int(_)) => Step::Done(floats()),
        _ if a.is_int() && b.is_int() => Step::Done(match (a.int_value(), b.int_value()) {
            (Some(x), Some(y)) => x.partial_cmp(&y),
            _ => None,
        }),
        (Float(_) | Int(_) | Opaque(_), Float(_) | Int(_) | Opaque(_))
            if a.as_float().is_some() && b.as_float().is_some() =>
        {
            Step::Done(floats())
        }
        (Str(x), Str(y)) => Step::Done(x.partial_cmp(y)),
        (Char(x), Char(y)) => Step::Done(x.partial_cmp(y)),
        (Bool(x), Bool(y)) => Step::Done(x.partial_cmp(y)),
        (List(x), List(y)) => Step::Items(x, y),
        (Tuple(x), Tuple(y)) => Step::Items(x, y),
        (Opt(x), Opt(y)) => match (x, y) {
            (None, None) => Step::Done(Some(Ordering::Equal)),
            (None, Some(_)) => Step::Done(Some(Ordering::Less)),
            (Some(_), None) => Step::Done(Some(Ordering::Greater)),
            (Some(x), Some(y)) => {
                Step::Items(std::slice::from_ref(&**x), std::slice::from_ref(&**y))
            }
        },
        _ => Step::Done(None),
    }
}

/// `a.partial_cmp(b)` as `HotVal`'s `PartialOrd` decides it (lists and tuples compare
/// lexicographically, as slices do), each value visited inside a compound taking one from
/// `budget`.
pub(crate) fn partial_cmp(
    a: &HotVal,
    b: &HotVal,
    budget: &mut u64,
) -> Result<Option<Ordering>, OutOfOps> {
    let mut stack: Vec<(&[HotVal], &[HotVal], usize)> = Vec::new();
    spend(a, b, budget)?;
    let mut step = cmp_step(a, b);
    loop {
        match step {
            Step::Done(Some(Ordering::Equal)) => {}
            // A part that is not equal decides every value it is in.
            Step::Done(other) => return Ok(other),
            Step::Items(a, b) => stack.push((a, b, 0)),
            Step::Fields(..) => unreachable!("ordering compares no fields"),
        }
        let (x, y) = loop {
            let Some((a, b, next)) = stack.last_mut() else {
                return Ok(Some(Ordering::Equal));
            };
            let (a, b): (&[HotVal], &[HotVal]) = (a, b);
            if *next == a.len().min(b.len()) {
                match a.len().cmp(&b.len()) {
                    Ordering::Equal => {
                        stack.pop();
                        continue;
                    }
                    other => return Ok(Some(other)),
                }
            }
            *next += 1;
            break (&a[*next - 1], &b[*next - 1]);
        };
        spend(x, y, budget)?;
        step = cmp_step(x, y);
    }
}

/// One operation for comparing `a` and `b`, more for long strings.
fn spend(a: &HotVal, b: &HotVal, budget: &mut u64) -> Result<(), OutOfOps> {
    let cost = match (a, b) {
        (HotVal::Str(x), HotVal::Str(y)) => 1 + (x.len().min(y.len()) / STR_BYTES_PER_OP) as u64,
        _ => 1,
    };
    if *budget < cost {
        *budget = 0;
        return Err(OutOfOps);
    }
    *budget -= cost;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::StructVal;

    /// `PartialEq` and `PartialOrd` as 0.2.4 wrote them, recursively: the oracle.
    fn old_eq(a: &HotVal, b: &HotVal) -> bool {
        use HotVal::*;
        let all = |x: &[HotVal], y: &[HotVal]| {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| old_eq(p, q))
        };
        let named = |x: &[(Rc<str>, HotVal)], y: &[(Rc<str>, HotVal)]| {
            x.len() == y.len()
                && x.iter()
                    .zip(y)
                    .all(|((n, p), (m, q))| n == m && old_eq(p, q))
        };
        match (a, b) {
            (List(x), List(y)) => Rc::ptr_eq(x, y) || all(x, y),
            (Tuple(x), Tuple(y)) => Rc::ptr_eq(x, y) || all(x, y),
            (Opt(Some(x)), Opt(Some(y))) => old_eq(x, y),
            (Struct(x), Struct(y)) => {
                Rc::ptr_eq(x, y) || (x.name == y.name && named(&x.fields, &y.fields))
            }
            (
                Enum {
                    ty: t1,
                    variant: v1,
                    fields: f1,
                },
                Enum {
                    ty: t2,
                    variant: v2,
                    fields: f2,
                },
            ) => {
                (t1.is_empty() || t2.is_empty() || t1 == t2)
                    && v1 == v2
                    && match (f1, f2) {
                        (EnumFields::Unit, EnumFields::Unit) => true,
                        (EnumFields::Tuple(x), EnumFields::Tuple(y)) => all(x, y),
                        (EnumFields::Named(x), EnumFields::Named(y)) => named(x, y),
                        _ => false,
                    }
            }
            _ => matches!(eq_step(a, b), Step::Done(true)),
        }
    }

    fn old_cmp(a: &HotVal, b: &HotVal) -> Option<Ordering> {
        use HotVal::*;
        let lex = |x: &[HotVal], y: &[HotVal]| {
            for (p, q) in x.iter().zip(y) {
                match old_cmp(p, q) {
                    Some(Ordering::Equal) => {}
                    other => return other,
                }
            }
            x.len().partial_cmp(&y.len())
        };
        match (a, b) {
            (List(x), List(y)) => lex(x, y),
            (Tuple(x), Tuple(y)) => lex(x, y),
            (Opt(Some(x)), Opt(Some(y))) => old_cmp(x, y),
            _ => match cmp_step(a, b) {
                Step::Done(o) => o,
                _ => unreachable!(),
            },
        }
    }

    fn samples() -> Vec<HotVal> {
        let s = HotVal::str("s");
        let shared = HotVal::list(vec![HotVal::Int(1), HotVal::Float(f64::NAN)]);
        let variant = |ty: &str, name: &str, fields| HotVal::Enum {
            ty: Rc::from(ty),
            variant: Rc::from(name),
            fields,
        };
        let mut out = vec![
            HotVal::Unit,
            HotVal::Bool(false),
            HotVal::Int(1),
            HotVal::Int(2),
            HotVal::Float(1.0),
            HotVal::Float(f64::NAN),
            HotVal::from_u64(u64::MAX),
            HotVal::Char('a'),
            s.clone(),
            HotVal::str("t"),
            HotVal::list(vec![]),
            HotVal::list(vec![HotVal::Int(1)]),
            HotVal::list(vec![HotVal::Int(1), HotVal::Int(2)]),
            HotVal::list(vec![HotVal::Float(1.0), HotVal::Int(3)]),
            shared.clone(),
            shared.clone(),
            HotVal::list(vec![HotVal::Int(1), HotVal::Float(f64::NAN)]),
            HotVal::tuple(vec![HotVal::Int(1), s.clone()]),
            HotVal::none(),
            HotVal::some(HotVal::Int(1)),
            HotVal::some(HotVal::Float(f64::NAN)),
            HotVal::new_struct("P", vec![("x".into(), HotVal::Int(1))]),
            HotVal::new_struct("P", vec![("y".into(), HotVal::Int(1))]),
            HotVal::Struct(Rc::new(StructVal::new(
                "Q",
                vec![("x".into(), HotVal::Int(1))],
            ))),
            variant("E", "A", EnumFields::Unit),
            variant("", "A", EnumFields::Unit),
            variant("F", "A", EnumFields::Unit),
            variant("E", "T", EnumFields::Tuple(vec![HotVal::Int(1)])),
            variant("E", "T", EnumFields::Tuple(vec![HotVal::Float(1.0)])),
            variant("E", "N", EnumFields::Named(vec![("a".into(), s.clone())])),
            HotVal::opaque(1u8),
        ];
        let nested: Vec<HotVal> = out.iter().map(|v| HotVal::list(vec![v.clone()])).collect();
        out.extend(nested);
        out
    }

    #[test]
    fn the_walk_decides_what_the_recursive_impls_decided() {
        let values = samples();
        for a in &values {
            for b in &values {
                let mut budget = UNLIMITED;
                assert_eq!(eq(a, b, &mut budget), Ok(old_eq(a, b)), "{a:?} == {b:?}");
                assert_eq!(
                    partial_cmp(a, b, &mut budget),
                    Ok(old_cmp(a, b)),
                    "{a:?} < {b:?}"
                );
                assert_eq!(a == b, old_eq(a, b));
                assert_eq!(a.partial_cmp(b), old_cmp(a, b));
            }
        }
    }

    #[test]
    fn the_walk_stops_when_the_budget_is_spent() {
        let a = HotVal::list(vec![HotVal::str("x"); 100]);
        let b = HotVal::list(vec![HotVal::str("x"); 100]);
        // The two lists, and each pair of their items.
        let mut budget = 101;
        assert_eq!(eq(&a, &b, &mut budget), Ok(true));
        assert_eq!(budget, 0);
        let mut budget = 100;
        assert_eq!(eq(&a, &b, &mut budget), Err(OutOfOps));
        let mut budget = 100;
        assert_eq!(partial_cmp(&a, &b, &mut budget), Err(OutOfOps));
        let mut budget = 101;
        assert_eq!(partial_cmp(&a, &b, &mut budget), Ok(Some(Ordering::Equal)));
        // Scalars cost one; long strings one more per 64 bytes.
        let mut budget = 1;
        assert_eq!(eq(&HotVal::Int(1), &HotVal::Int(1), &mut budget), Ok(true));
        let long = HotVal::str("x".repeat(640));
        let mut budget = 10;
        assert_eq!(partial_cmp(&long, &long, &mut budget), Err(OutOfOps));
        let mut budget = 11;
        assert_eq!(
            partial_cmp(&long, &long, &mut budget),
            Ok(Some(Ordering::Equal))
        );
    }
}
