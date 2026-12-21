//! The values on the VM's stack.
//!
//! A backend's elements can be large (a GPUI `Div` is well over a kilobyte), and every value of
//! [`RtVal`] is as large as its largest variant, so a stack of `RtVal`s copies a whole element
//! each time any value is pushed, popped or stored. A [`Slot`] keeps plain data inline and
//! boxes everything else: moving a slot copies a few words, and an element stays in its box
//! while its methods change it in place.

use crate::backend::{RtVal, UiBackend};
use crate::value::HotVal;

/// One value on the VM's stack (an operand or a local).
pub(crate) enum Slot<B: UiBackend> {
    /// Plain data.
    Data(HotVal),
    /// An element under construction.
    Node(Box<B::Node>),
    /// Any other value that is not plain data (closures, elements, lists of elements, ...).
    Other(Box<RtVal<B>>),
    /// A value moved out of its local.
    Moved,
    /// A local shared with the closures that capture it (see [`Cell`]): only ever in a local's
    /// own slot, never an operand.
    Cell(Cell<B>),
}

/// The storage of a local that a closure without `move` captures and that is changed (by the
/// closure or by its function): the function and its closures hold the same cell, so a change
/// by one is seen by the others, as in Rust. The compiler decides which locals need one; every
/// other local keeps its value in its slot. (It holds an `RtVal`, not a `Slot`: a `Slot` that
/// held `Slot`s would be a recursive type, whose drop the compiler cannot inline.)
pub(crate) type Cell<B> = std::rc::Rc<std::cell::RefCell<RtVal<B>>>;

/// What the local in cell `c` holds, as a read takes it: a copy, or the value itself when it can
/// only move (the cell is then left moved).
#[inline(never)]
fn read_cell<B: UiBackend>(c: &Cell<B>) -> RtVal<B> {
    let mut inner = c.borrow_mut();
    match inner.try_clone() {
        Some(v) => v,
        None => std::mem::replace(&mut *inner, RtVal::Moved),
    }
}

/// [`read_cell`] for a handle the caller gives up.
#[inline(never)]
fn cell_into_rt<B: UiBackend>(c: Cell<B>) -> RtVal<B> {
    read_cell(&c)
}

impl<B: UiBackend> Slot<B> {
    /// The slot holding `v`.
    #[inline]
    pub(crate) fn from_rt(v: RtVal<B>) -> Self {
        match v {
            RtVal::Data(h) => Slot::Data(h),
            RtVal::Node(n) => Slot::Node(Box::new(n)),
            RtVal::Moved => Slot::Moved,
            other => Slot::Other(Box::new(other)),
        }
    }

    /// The value the slot holds.
    #[inline]
    pub(crate) fn into_rt(self) -> RtVal<B> {
        match self {
            Slot::Data(h) => RtVal::Data(h),
            Slot::Node(n) => RtVal::Node(*n),
            Slot::Other(b) => *b,
            Slot::Moved => RtVal::Moved,
            Slot::Cell(c) => cell_into_rt(c),
        }
    }

    /// A copy when the value can be copied (anything but elements). A cell is copied as a new
    /// handle to the same cell.
    pub(crate) fn try_clone(&self) -> Option<Self> {
        match self {
            Slot::Data(h) => Some(Slot::Data(h.clone())),
            Slot::Other(b) => b.try_clone().map(|v| Slot::Other(Box::new(v))),
            Slot::Cell(c) => Some(Slot::Cell(c.clone())),
            Slot::Node(_) | Slot::Moved => None,
        }
    }

    /// What the local in cell `c` holds, as a read takes it: a copy, or the value itself when it
    /// can only move (the cell is then left moved).
    pub(crate) fn read(c: &Cell<B>) -> Slot<B> {
        Slot::from_rt(read_cell(c))
    }

    /// A local's slot holding a new cell with `v` in it.
    pub(crate) fn new_cell(v: Slot<B>) -> Slot<B> {
        Slot::Cell(std::rc::Rc::new(std::cell::RefCell::new(v.into_rt())))
    }

    /// The value of the local whose slot this is: through its cell when it has one, taken out
    /// (the slot or cell is left moved).
    pub(crate) fn take_value(&mut self) -> Slot<B> {
        match self {
            Slot::Cell(c) => Slot::from_rt(std::mem::replace(&mut *c.borrow_mut(), RtVal::Moved)),
            other => std::mem::replace(other, Slot::Moved),
        }
    }

    /// Stores `v` as the value of the local whose slot this is: in its cell when it has one.
    pub(crate) fn store_value(&mut self, v: Slot<B>) {
        match self {
            Slot::Cell(c) => *c.borrow_mut() = v.into_rt(),
            other => *other = v,
        }
    }

    /// The boolean the slot holds.
    pub(crate) fn as_bool(&self) -> Option<bool> {
        match self {
            Slot::Data(h) => h.as_bool(),
            Slot::Other(b) => b.as_bool(),
            Slot::Cell(c) => c.borrow().as_bool(),
            _ => None,
        }
    }

    /// What kind of value the slot holds, for messages.
    pub(crate) fn kind_name(&self) -> &'static str {
        match self {
            Slot::Data(h) => h.type_name(),
            Slot::Node(_) => "element builder",
            Slot::Other(b) => b.kind_name(),
            Slot::Moved => "moved value",
            Slot::Cell(c) => c.borrow().kind_name(),
        }
    }

    /// The value as an `RtVal` that can be changed where it stands (plain data and elements
    /// are boxed the first time; the slot keeps that form).
    pub(crate) fn rt_mut(&mut self) -> &mut RtVal<B> {
        if !matches!(self, Slot::Other(_)) {
            let v = std::mem::replace(self, Slot::Moved).into_rt();
            *self = Slot::Other(Box::new(v));
        }
        match self {
            Slot::Other(b) => b,
            _ => unreachable!("boxed above"),
        }
    }

    /// Puts plain data and elements back in their unboxed forms after [`Slot::rt_mut`].
    pub(crate) fn normalize(&mut self) {
        if matches!(self, Slot::Other(b) if matches!(**b, RtVal::Data(_) | RtVal::Node(_) | RtVal::Moved))
        {
            let v = std::mem::replace(self, Slot::Moved).into_rt();
            *self = Slot::from_rt(v);
        }
    }

    /// The value as an `RtVal`, when the slot holds a boxed one.
    pub(crate) fn other(&self) -> Option<&RtVal<B>> {
        match self {
            Slot::Other(b) => Some(b),
            _ => None,
        }
    }
}
