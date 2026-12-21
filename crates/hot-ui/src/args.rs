//! The arguments of a host call, borrowed where they stand: [`Args`]; what a builder method
//! applied through [`UiBackend::node_call`] did: [`NodeCall`]; and a run of constant style calls
//! applied as one: [`StyleBatch`].
//!
//! A value of [`RtVal`] is as large as its largest variant (an element under construction), so
//! collecting a call's arguments into a `Vec<RtVal<B>>` copies a whole element per argument. The
//! VM keeps its values in smaller slots; [`Args`] reads them where they are and moves out only
//! what the backend takes.

use std::rc::Rc;

use crate::backend::{HotClosure, HotPlace, RtVal, UiBackend};
use crate::value::HotVal;
use crate::vm::slot::Slot;

/// The arguments of one host call, borrowed from the caller.
///
/// Read plain data with [`Args::hot`] (or [`Args::str`], [`Args::f64`], ...), take an element
/// under construction with [`Args::take_node`] and anything else with [`Args::take`]. A backend
/// that declines a call ([`NodeCall::Declined`], or `Ok(None)` from a function) must leave the
/// arguments as it found them: read, but take nothing.
pub struct Args<'a, B: UiBackend> {
    repr: Repr<'a, B>,
}

enum Repr<'a, B: UiBackend> {
    Slots(&'a mut [Slot<B>]),
    Vals(&'a mut [RtVal<B>]),
}

impl<'a, B: UiBackend> Args<'a, B> {
    /// The VM's operand slots `slots`.
    pub(crate) fn slots(slots: &'a mut [Slot<B>]) -> Self {
        Args {
            repr: Repr::Slots(slots),
        }
    }

    /// Arguments held as runtime values (what the `Vec<RtVal<B>>` methods of [`UiBackend`]
    /// receive), so a backend can serve both interfaces with one implementation.
    pub fn from_vals(vals: &'a mut [RtVal<B>]) -> Self {
        Args {
            repr: Repr::Vals(vals),
        }
    }

    /// How many arguments there are.
    pub fn len(&self) -> usize {
        match &self.repr {
            Repr::Slots(s) => s.len(),
            Repr::Vals(v) => v.len(),
        }
    }

    /// Whether there are no arguments.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Argument `i` as plain data.
    pub fn hot(&self, i: usize) -> Option<&HotVal> {
        match &self.repr {
            Repr::Slots(s) => match s.get(i)? {
                Slot::Data(h) => Some(h),
                Slot::Other(b) => b.as_hot(),
                Slot::Node(_) | Slot::Moved | Slot::Cell(_) => None,
            },
            Repr::Vals(v) => v.get(i)?.as_hot(),
        }
    }

    /// Argument `i` as a string.
    pub fn str(&self, i: usize) -> Option<&str> {
        self.hot(i).and_then(HotVal::as_str)
    }

    /// Argument `i` as a float (`4.`, `4`).
    pub fn f64(&self, i: usize) -> Option<f64> {
        self.hot(i).and_then(HotVal::as_float)
    }

    /// Argument `i` as an integer.
    pub fn i64(&self, i: usize) -> Option<i64> {
        self.hot(i).and_then(HotVal::as_int)
    }

    /// Argument `i` as a `usize` (`None` for a negative integer).
    pub fn usize(&self, i: usize) -> Option<usize> {
        self.i64(i).and_then(|n| usize::try_from(n).ok())
    }

    /// Argument `i` as a bool.
    pub fn bool(&self, i: usize) -> Option<bool> {
        self.hot(i).and_then(HotVal::as_bool)
    }

    /// Argument `i` when it is a `&mut` place of guest code (`&mut state.on`): read and write it
    /// through the [`HotPlace`].
    pub fn place(&self, i: usize) -> Option<&HotPlace> {
        self.rt(i).and_then(RtVal::as_place)
    }

    /// Argument `i` when it is an interpreted closure (a new handle to it: the argument stays).
    pub fn closure(&self, i: usize) -> Option<Rc<HotClosure<B>>> {
        match self.rt(i)? {
            RtVal::Closure(c) => Some(c.clone()),
            _ => None,
        }
    }

    /// Argument `i` when it is held as a runtime value: anything but plain data (read with
    /// [`Args::hot`]) and elements under construction (taken with [`Args::take_node`]).
    pub fn rt(&self, i: usize) -> Option<&RtVal<B>> {
        match &self.repr {
            Repr::Slots(s) => match s.get(i)? {
                Slot::Other(b) if !matches!(**b, RtVal::Data(_) | RtVal::Node(_)) => Some(b),
                _ => None,
            },
            Repr::Vals(v) => v
                .get(i)
                .filter(|v| !matches!(v, RtVal::Data(_) | RtVal::Node(_) | RtVal::Moved)),
        }
    }

    /// Whether argument `i` is an element under construction.
    pub fn is_node(&self, i: usize) -> bool {
        match &self.repr {
            Repr::Slots(s) => match s.get(i) {
                Some(Slot::Node(_)) => true,
                Some(Slot::Other(b)) => matches!(**b, RtVal::Node(_)),
                _ => false,
            },
            Repr::Vals(v) => matches!(v.get(i), Some(RtVal::Node(_))),
        }
    }

    /// What kind of value argument `i` is, for messages (`None` past the last argument).
    pub fn kind_name(&self, i: usize) -> Option<&'static str> {
        match &self.repr {
            Repr::Slots(s) => s.get(i).map(Slot::kind_name),
            Repr::Vals(v) => v.get(i).map(RtVal::kind_name),
        }
    }

    /// Takes argument `i` when it is an element under construction (it is left moved).
    pub fn take_node(&mut self, i: usize) -> Option<B::Node> {
        match &mut self.repr {
            // Straight out of its box: an element is large, and every intermediate value
            // would copy it.
            Repr::Slots(s) => {
                let slot = s.get_mut(i)?;
                let boxed = match slot {
                    Slot::Node(_) => true,
                    Slot::Other(b) if matches!(**b, RtVal::Node(_)) => false,
                    _ => return None,
                };
                match (boxed, std::mem::replace(slot, Slot::Moved)) {
                    (true, Slot::Node(n)) => Some(*n),
                    (false, Slot::Other(b)) => match *b {
                        RtVal::Node(n) => Some(n),
                        _ => unreachable!("checked above"),
                    },
                    _ => unreachable!("checked above"),
                }
            }
            Repr::Vals(v) => {
                let val = v.get_mut(i)?;
                if !matches!(val, RtVal::Node(_)) {
                    return None;
                }
                match std::mem::replace(val, RtVal::Moved) {
                    RtVal::Node(n) => Some(n),
                    _ => unreachable!("checked above"),
                }
            }
        }
    }

    /// Takes argument `i` (it is left moved; `None` past the last argument).
    pub fn take(&mut self, i: usize) -> Option<RtVal<B>> {
        match &mut self.repr {
            Repr::Slots(s) => Some(std::mem::replace(s.get_mut(i)?, Slot::Moved).into_rt()),
            Repr::Vals(v) => Some(std::mem::replace(v.get_mut(i)?, RtVal::Moved)),
        }
    }

    /// Takes every argument, in order, for a method of the `Vec<RtVal<B>>` interface. Put them
    /// back with [`Args::restore`] when that method declines the call.
    pub fn take_vec(&mut self) -> Vec<RtVal<B>> {
        let n = self.len();
        (0..n).filter_map(|i| self.take(i)).collect()
    }

    /// Puts back the arguments [`Args::take_vec`] took (the vector as the declining method left
    /// it: same length, same order).
    pub fn restore(&mut self, vals: Vec<RtVal<B>>) {
        for (i, v) in vals.into_iter().enumerate() {
            match &mut self.repr {
                Repr::Slots(s) => {
                    if let Some(slot) = s.get_mut(i) {
                        *slot = Slot::from_rt(v);
                    }
                }
                Repr::Vals(vs) => {
                    if let Some(slot) = vs.get_mut(i) {
                        *slot = v;
                    }
                }
            }
        }
    }
}

/// What [`UiBackend::node_call`] did with a builder method.
#[non_exhaustive]
pub enum NodeCall<B: UiBackend> {
    /// The method changed the element where it stands; the call's value is the element.
    Applied,
    /// The call's value is this; the element was used up (moved into the value, or dropped), and
    /// what is left where it stood is not read again.
    Value(RtVal<B>),
    /// The backend does not apply this method here: the element and the arguments are as they
    /// were, and the call goes to [`UiBackend::node_method`].
    Declined,
}

/// A run of consecutive builder calls with constant arguments that the backend declared
/// foldable ([`UiBackend::style_op`]), applied in one call ([`UiBackend::apply_style_batch`]).
pub struct StyleBatch {
    ops: Box<[StyleOp]>,
}

impl StyleBatch {
    pub(crate) fn new(ops: Vec<StyleOp>) -> Self {
        StyleBatch {
            ops: ops.into_boxed_slice(),
        }
    }

    /// The calls, in source order.
    pub fn ops(&self) -> &[StyleOp] {
        &self.ops
    }
}

/// One call of a [`StyleBatch`].
pub struct StyleOp {
    id: u32,
    name: Rc<str>,
    args: Box<[HotVal]>,
}

impl StyleOp {
    pub(crate) fn new(id: u32, name: Rc<str>, args: Box<[HotVal]>) -> Self {
        StyleOp { id, name, args }
    }

    /// The id [`UiBackend::style_op`] gave the call.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// The method's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The constant arguments.
    pub fn args(&self) -> &[HotVal] {
        &self.args
    }
}
