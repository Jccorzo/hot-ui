//! How deep a value nests, known cheaply when it is wrapped, and the copies of values the engine
//! makes, counted.
//!
//! The compiler releases and copies a value by recursing once per level of it, on the native
//! stack: a value nested tens of thousands deep (`Some(Some(..))`, a list of a list of ..) makes
//! the process overflow its stack when it is dropped or cloned, which aborts it with nothing to
//! catch. Guest code could build one in a single run (each level costs one loop iteration). So
//! the engine refuses to build a value nested deeper than `EvalLimits::max_value_depth`, at the
//! expression that would build it, and every value it holds is at most that deep.
//!
//! To check a value when it is wrapped, its depth must be known without walking all of it each
//! time. Lists, tuples and structs live in shared allocations: [`depth`] remembers the depth of
//! each one it has walked, keyed by the allocation and held by a [`Weak`] reference, so a value
//! wrapped again is answered at once. The `Weak` keeps the allocation's address from being
//! reused while the entry exists, and the standard library never changes an allocation that a
//! `Weak` points to in place (`Rc::make_mut` moves the value to a new allocation, `Rc::get_mut`
//! refuses), so an entry is either right or names an allocation that is no longer alive, which
//! is a miss. Options and enum payloads are held inline and are walked; each part a walk visits
//! (other than the parts of a value just built) is one operation of the run.
//!
//! Copying an option or an enum value copies its payload, all of it: [`count_copies`] records
//! each part copied, wherever the copy is made, and the engine charges what was recorded to the
//! run's operations ([`take_copies`]), so copying a large value over and over is counted work.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use rustc_hash::FxHashMap;

use crate::backend::{RtVal, UiBackend};
use crate::value::{EnumFields, HotVal, StructVal};

/// Why a walk stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    /// The value is nested deeper than this limit.
    TooDeep(u32),
    /// The walk visited as many parts as its budget allowed.
    OutOfOps,
}

/// A shared allocation whose depth is remembered.
enum Held {
    List(Weak<Vec<HotVal>>),
    Tuple(Weak<[HotVal]>),
    Struct(Weak<StructVal>),
}

impl Held {
    fn alive(&self) -> bool {
        match self {
            Held::List(w) => w.strong_count() > 0,
            Held::Tuple(w) => w.strong_count() > 0,
            Held::Struct(w) => w.strong_count() > 0,
        }
    }
}

/// How many lists, tuples and options holding something that is not plain data (elements,
/// closures) may nest, whatever the limit: each level is walked on the native stack by frames
/// as large as the backend's element (a GPUI `Div` is over a kilobyte).
pub(crate) const RT_MAX_DEPTH: u32 = 16;

/// The remembered depths, by allocation address.
struct Depths {
    map: FxHashMap<usize, (Held, u32)>,
    /// The size at which entries of allocations no longer alive are dropped.
    purge_at: usize,
}

const MIN_PURGE: usize = 4096;

impl Depths {
    fn get(&mut self, key: usize) -> Option<u32> {
        let (held, d) = self.map.get(&key)?;
        if held.alive() {
            return Some(*d);
        }
        self.map.remove(&key);
        None
    }

    fn put(&mut self, key: usize, held: Held, depth: u32) {
        if self.map.len() >= self.purge_at {
            self.map.retain(|_, (h, _)| h.alive());
            self.purge_at = (self.map.len() * 2).max(MIN_PURGE);
        }
        self.map.insert(key, (held, depth));
    }
}

thread_local! {
    static DEPTHS: RefCell<Depths> = RefCell::new(Depths {
        map: FxHashMap::default(),
        purge_at: MIN_PURGE,
    });
    static COPIES: Cell<u64> = const { Cell::new(0) };
}

/// Records `n` parts of a value copied (see the module docs).
#[inline]
pub(crate) fn count_copies(n: usize) {
    let _ = COPIES.try_with(|c| c.set(c.get().saturating_add(n as u64)));
}

/// The parts copied since the last call, and starts counting again.
#[inline]
pub(crate) fn take_copies() -> u64 {
    COPIES.try_with(|c| c.replace(0)).unwrap_or(0)
}

/// The copies recorded before a run started are put back when it ends, so a run inside another
/// (a callback while a view renders) charges its own copies, and the enclosing run charges its
/// own.
pub(crate) struct CopyCount(u64);

impl CopyCount {
    /// Starts a run's count at zero until the guard is dropped.
    pub(crate) fn start() -> Self {
        CopyCount(take_copies())
    }
}

impl Drop for CopyCount {
    fn drop(&mut self) {
        let _ = COPIES.try_with(|c| c.set(self.0));
    }
}

/// The list in `v` to change in place: copied first when it is shared, which counts each item
/// copied (as [`count_copies`]).
pub(crate) fn list_mut(v: &mut Rc<Vec<HotVal>>) -> &mut Vec<HotVal> {
    if Rc::strong_count(v) > 1 {
        count_copies(v.len());
    }
    Rc::make_mut(v)
}

/// The items of a list, taken out of it: moved when nothing else holds the list, else copied,
/// each item copied counting as one operation.
pub(crate) fn list_items(v: Rc<Vec<HotVal>>) -> Vec<HotVal> {
    if Rc::strong_count(&v) > 1 {
        count_copies(v.len());
    }
    Rc::unwrap_or_clone(v)
}

/// The items of a tuple, copied (a tuple's items are never moved out), each counting as one
/// operation.
pub(crate) fn tuple_items(v: &[HotVal]) -> impl Iterator<Item = HotVal> + '_ {
    count_copies(v.len());
    v.iter().cloned()
}

/// The address of a shared allocation, and a weak reference to it, for a list, tuple or struct.
fn shared(v: &HotVal) -> Option<(usize, Held)> {
    match v {
        HotVal::List(rc) => Some((
            Rc::as_ptr(rc) as *const () as usize,
            Held::List(Rc::downgrade(rc)),
        )),
        HotVal::Tuple(rc) => Some((
            Rc::as_ptr(rc) as *const () as usize,
            Held::Tuple(Rc::downgrade(rc)),
        )),
        HotVal::Struct(rc) => Some((
            Rc::as_ptr(rc) as *const () as usize,
            Held::Struct(Rc::downgrade(rc)),
        )),
        _ => None,
    }
}

fn shared_key(v: &HotVal) -> Option<usize> {
    match v {
        HotVal::List(rc) => Some(Rc::as_ptr(rc) as *const () as usize),
        HotVal::Tuple(rc) => Some(Rc::as_ptr(rc) as *const () as usize),
        HotVal::Struct(rc) => Some(Rc::as_ptr(rc) as *const () as usize),
        _ => None,
    }
}

/// The `i`th part of `v`, if it has one.
fn part(v: &HotVal, i: usize) -> Option<&HotVal> {
    match v {
        HotVal::List(items) => items.get(i),
        HotVal::Tuple(items) => items.get(i),
        HotVal::Struct(s) => s.fields.get(i).map(|(_, v)| v),
        HotVal::Opt(Some(b)) if i == 0 => Some(b),
        HotVal::Enum {
            fields: EnumFields::Tuple(items),
            ..
        } => items.get(i),
        HotVal::Enum {
            fields: EnumFields::Named(items),
            ..
        } => items.get(i).map(|(_, v)| v),
        _ => None,
    }
}

/// What a walk does with a value it meets.
enum Meet {
    /// No parts: depth 0.
    Leaf,
    /// A shared allocation whose depth is remembered.
    Known(u32),
    /// Walk its parts.
    Open,
}

fn meet(v: &HotVal, depths: &mut Depths) -> Meet {
    match v {
        HotVal::Unit
        | HotVal::Bool(_)
        | HotVal::Int(_)
        | HotVal::Float(_)
        | HotVal::Char(_)
        | HotVal::Str(_)
        | HotVal::Opaque(_)
        | HotVal::Opt(None) => Meet::Leaf,
        HotVal::Enum { fields, .. } => match fields {
            EnumFields::Unit => Meet::Leaf,
            EnumFields::Tuple(items) if items.is_empty() => Meet::Leaf,
            EnumFields::Named(items) if items.is_empty() => Meet::Leaf,
            _ => Meet::Open,
        },
        HotVal::Opt(Some(_)) => Meet::Open,
        HotVal::List(_) | HotVal::Tuple(_) | HotVal::Struct(_) => {
            match shared_key(v).and_then(|k| depths.get(k)) {
                Some(d) => Meet::Known(d),
                None => Meet::Open,
            }
        }
    }
}

/// One value whose parts a walk is visiting.
struct Frame<'v> {
    v: &'v HotVal,
    next: usize,
    deepest: u32,
}

/// How deep `v` nests: 0 for a value without parts (a number, a string, `None`, a unit variant),
/// else one more than its deepest part. Shared lists, tuples and structs whose depth is
/// remembered are not walked again; the ones walked are remembered. Each part visited costs one
/// of `budget`, except the parts of `v` itself when `fresh` (`v` was just built from them, so
/// visiting them is no more work than building it was) or when `v` is an option or an enum
/// value (not shared: see [`count_copies`]). Stops with [`Stop::TooDeep`] as soon
/// as the value is known to be deeper than `limit`, so it never walks further down than that.
pub(crate) fn depth(v: &HotVal, limit: u32, fresh: bool, budget: &mut u64) -> Result<u32, Stop> {
    DEPTHS
        .try_with(|d| match d.try_borrow_mut() {
            Ok(mut depths) => walk(v, limit, fresh, budget, &mut depths),
            // Not reachable (a walk calls nothing that walks); answer without the memory.
            Err(_) => walk(
                v,
                limit,
                fresh,
                budget,
                &mut Depths {
                    map: FxHashMap::default(),
                    purge_at: MIN_PURGE,
                },
            ),
        })
        .unwrap_or(Ok(0))
}

fn walk(
    v: &HotVal,
    limit: u32,
    fresh: bool,
    budget: &mut u64,
    depths: &mut Depths,
) -> Result<u32, Stop> {
    match meet(v, depths) {
        Meet::Leaf => return Ok(0),
        Meet::Known(d) if !fresh => {
            return if d > limit {
                Err(Stop::TooDeep(limit))
            } else {
                Ok(d)
            }
        }
        _ => {}
    }
    if limit == 0 {
        return Err(Stop::TooDeep(limit));
    }
    // An option or enum value is not shared, so its own parts are visited free, as a value just
    // built: copying it was counted ([`count_copies`]), and it has as many parts as its variant.
    let free = fresh || matches!(v, HotVal::Opt(_) | HotVal::Enum { .. });
    let mut frames: Vec<Frame<'_>> = vec![Frame {
        v,
        next: 0,
        deepest: 0,
    }];
    loop {
        // The level of the value on top: `v` is at level 1.
        let level = frames.len() as u32;
        let top = frames.last_mut().expect("a frame is open");
        match part(top.v, top.next) {
            Some(p) => {
                top.next += 1;
                if !(free && level == 1) {
                    if *budget == 0 {
                        return Err(Stop::OutOfOps);
                    }
                    *budget -= 1;
                }
                match meet(p, depths) {
                    Meet::Leaf => {}
                    Meet::Known(d) => {
                        if level + d > limit {
                            return Err(Stop::TooDeep(limit));
                        }
                        top.deepest = top.deepest.max(d);
                    }
                    Meet::Open => {
                        if level + 1 > limit {
                            return Err(Stop::TooDeep(limit));
                        }
                        frames.push(Frame {
                            v: p,
                            next: 0,
                            deepest: 0,
                        });
                    }
                }
            }
            None => {
                let done = frames.pop().expect("a frame is open");
                let d = done.deepest + 1;
                if let Some((key, held)) = shared(done.v) {
                    depths.put(key, held, d);
                }
                match frames.last_mut() {
                    Some(parent) => parent.deepest = parent.deepest.max(d),
                    None => return Ok(d),
                }
            }
        }
    }
}

/// Remembers that the shared list, tuple or struct `v` (just built) is `depth` deep.
pub(crate) fn remember(v: &HotVal, depth: u32) {
    if let Some((key, held)) = shared(v) {
        let _ = DEPTHS.try_with(|d| {
            if let Ok(mut depths) = d.try_borrow_mut() {
                depths.put(key, held, depth);
            }
        });
    }
}

/// [`depth`] of a runtime value: plain data as [`depth`] says; a list, tuple or option holding
/// something that is not plain data has one level more than its deepest part; a closure is as
/// deep as it was when it was made (one more than its deepest captured value); elements,
/// states, callbacks and the context parameters have no parts the engine sees. The parts of
/// a list, tuple or option that is not plain data are visited free (the value is not shared, so
/// a copy of it was counted when it was made: [`count_copies`]).
pub(crate) fn rt_depth<B: UiBackend>(
    v: &RtVal<B>,
    limit: u32,
    fresh: bool,
    budget: &mut u64,
) -> Result<u32, Stop> {
    // (value, level, index of the next part, deepest part so far)
    let mut frames: Vec<(&RtVal<B>, u32, usize, u32)> = Vec::new();
    let leaf = |v: &RtVal<B>, level: u32, budget: &mut u64| -> Result<Option<u32>, Stop> {
        Ok(Some(match v {
            RtVal::Data(h) => {
                let room = limit.saturating_sub(level.saturating_sub(1));
                depth(h, room, fresh && level == 1, budget).map_err(|e| match e {
                    Stop::TooDeep(_) => Stop::TooDeep(limit),
                    other => other,
                })?
            }
            RtVal::Closure(c) => c.inner.depth(),
            RtVal::List(_) | RtVal::Tuple(_) | RtVal::Opt(Some(_)) => return Ok(None),
            _ => 0,
        }))
    };
    match leaf(v, 1, budget)? {
        Some(d) => {
            return if d > limit {
                Err(Stop::TooDeep(limit))
            } else {
                Ok(d)
            }
        }
        None if limit == 0 => return Err(Stop::TooDeep(limit)),
        None => frames.push((v, 1, 0, 0)),
    }
    loop {
        let (cur, level, next, _) = *frames.last().expect("a frame is open");
        let p = match cur {
            RtVal::List(items) | RtVal::Tuple(items) => items.get(next),
            RtVal::Opt(Some(b)) if next == 0 => Some(&**b),
            _ => None,
        };
        match p {
            Some(p) => {
                frames.last_mut().expect("a frame is open").2 += 1;
                match leaf(p, level + 1, budget)? {
                    Some(d) => {
                        if level + d > limit {
                            return Err(Stop::TooDeep(limit));
                        }
                        let top = frames.last_mut().expect("a frame is open");
                        top.3 = top.3.max(d);
                    }
                    None => {
                        if level + 1 > limit {
                            return Err(Stop::TooDeep(limit));
                        }
                        if frames.len() as u32 + 1 > RT_MAX_DEPTH {
                            return Err(Stop::TooDeep(RT_MAX_DEPTH.min(limit)));
                        }
                        frames.push((p, level + 1, 0, 0));
                    }
                }
            }
            None => {
                let (_, _, _, deepest) = frames.pop().expect("a frame is open");
                let d = deepest + 1;
                match frames.last_mut() {
                    Some(parent) => parent.3 = parent.3.max(d),
                    None => return Ok(d),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(n: usize, wrap: impl Fn(HotVal) -> HotVal) -> HotVal {
        let mut v = HotVal::Int(0);
        for _ in 0..n {
            v = wrap(v);
        }
        v
    }

    #[test]
    fn depth_counts_levels_of_parts() {
        let mut b = u64::MAX;
        assert_eq!(depth(&HotVal::Int(1), 10, false, &mut b), Ok(0));
        assert_eq!(depth(&HotVal::none(), 10, false, &mut b), Ok(0));
        assert_eq!(depth(&HotVal::list(vec![]), 10, false, &mut b), Ok(1));
        assert_eq!(depth(&chain(5, HotVal::some), 10, false, &mut b), Ok(5));
        let l = chain(7, |v| HotVal::list(vec![v]));
        assert_eq!(depth(&l, 10, false, &mut b), Ok(7));
        assert_eq!(depth(&l, 6, false, &mut b), Err(Stop::TooDeep(6)));
        assert_eq!(depth(&l, 7, false, &mut b), Ok(7));
    }

    #[test]
    fn a_walked_list_is_remembered_and_not_walked_again() {
        let inner = HotVal::list((0..1000).map(HotVal::Int).collect());
        let mut b = 10_000u64;
        assert_eq!(depth(&inner, 10, false, &mut b), Ok(1));
        assert_eq!(b, 9_000, "a list not seen before costs its parts");
        let outer = HotVal::list(vec![inner.clone(), inner.clone(), inner]);
        assert_eq!(depth(&outer, 10, true, &mut b), Ok(2));
        assert_eq!(
            b, 9_000,
            "a list just built costs nothing, and its parts are known"
        );
        assert_eq!(depth(&outer, 10, false, &mut b), Ok(2));
        assert_eq!(b, 9_000);
    }

    #[test]
    fn a_list_changed_in_place_is_walked_again() {
        let mut l = HotVal::list(vec![HotVal::Int(1)]);
        let mut b = u64::MAX;
        assert_eq!(depth(&l, 10, false, &mut b), Ok(1));
        if let HotVal::List(items) = &mut l {
            Rc::make_mut(items).push(HotVal::list(vec![HotVal::list(vec![])]));
        }
        assert_eq!(depth(&l, 10, false, &mut b), Ok(3));
    }

    #[test]
    fn a_deep_value_is_refused_without_walking_past_the_limit() {
        let v = chain(100_000, HotVal::some);
        let mut b = u64::MAX;
        assert_eq!(depth(&v, 64, false, &mut b), Err(Stop::TooDeep(64)));
        assert!(u64::MAX - b <= 64, "visited {}", u64::MAX - b);
        let mut v = v;
        // Taken apart without recursing, so the test itself does not overflow.
        while let HotVal::Opt(Some(b)) = v {
            v = *b;
        }
    }
}
