//! The instruction set: 32-bit words in three formats.
//!
//! ```text
//! ABC   [op:8][a:8][b:8][c:8]
//! ABx   [op:8][a:8][bx:16]
//! AsBx  [op:8][a:8][sbx:16]   (bx - 32767)
//! ```
//!
//! An operand wider than 16 bits is carried by an [`Op::Ext`] word in front of the instruction:
//! its `bx` becomes the high 16 bits of the next instruction's `bx`. Operands that cannot be
//! widened that way (an 8-bit argument count) are refused by the compiler with a diagnostic;
//! nothing is ever truncated.

use std::fmt::Write as _;

macro_rules! ops {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {
        /// One opcode.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub enum Op {
            $($(#[$doc])* $name),*
        }

        impl Op {
            /// Every opcode, by number.
            pub const ALL: &'static [Op] = &[$(Op::$name),*];

            /// The opcode's name as the disassembler prints it.
            pub fn name(self) -> &'static str {
                match self {
                    $(Op::$name => stringify!($name)),*
                }
            }
        }
    };
}

ops! {
    /// Does nothing.
    Nop,
    /// `bx` is the high 16 bits of the next instruction's `bx`.
    Ext,
    /// Push constant `bx`.
    Const,
    /// Push `()`.
    Unit,
    /// Push local slot `bx` (a clone, or the value itself when it can only move).
    LoadLocal,
    /// Pop into local slot `bx`.
    StoreLocal,
    /// Drop the top value.
    Pop,
    /// Keep the top value and drop the `bx` values under it.
    Squash,
    /// Jump to the target (`bx`, with `a >> 1` as bits 16..23; see [`jump_target`]).
    Jump,
    /// Pop a condition; jump to the target when false. `a & 1`: a non-bool counts as false.
    JumpIfFalse,
    /// `&&` (`a & 1` = 0) / `||` (`a & 1` = 1): when the top bool decides, jump to the target keeping it,
    /// otherwise pop it.
    ShortCircuit,
    /// The top value must be a bool (right side of `&&` (`a` = 0) / `||` (`a` = 1)).
    ExpectBool,
    /// Count one operation (function entry and loop back-edges).
    CheckFuel,
    /// Binary operator `a` (`b` = 1: the operands are on the stack right side first).
    Binary,
    /// `!`.
    Not,
    /// Unary `-`.
    Neg,
    /// The top value must be an integer; `a` names what it is for (range start, index, ..).
    ExpectInt,
    /// Push the value of path `bx` (consts, host consts, backend paths, unit variants).
    Path,
    /// Call the function named by call descriptor `bx` with `a` arguments.
    Call,
    /// Call the closure under `a` arguments.
    CallValue,
    /// Call method descriptor `bx` on the receiver under `a` arguments.
    CallMethod,
    /// Read field descriptor `bx` (with its inline cache) of the top value.
    GetField,
    /// Index: pops the base, then the index (the index is evaluated first).
    GetIndex,
    /// Slice with range flags `a` (1 start, 2 end, 4 inclusive).
    Slice,
    /// Build a tuple of the top `bx` values.
    MakeTuple,
    /// Build a list of the top `bx` values.
    MakeList,
    /// `[value; count]`.
    MakeRepeat,
    /// Build the struct of struct descriptor `bx`.
    MakeStruct,
    /// Build a range value with flags `a` (1 start, 2 end, 4 inclusive).
    MakeRange,
    /// `as` cast to the type named by string `bx`.
    Cast,
    /// Format with format descriptor `bx`.
    Format,
    /// `dbg!`.
    Dbg,
    /// `?`: unwrap `Some`/`Ok`, or return `None`/`Err` from the function. With `a == 1` it
    /// does not return: it pushes the value to go on with or to return, then whether to go
    /// on (the code after puts the elements of `&mut` loops back before it returns).
    Try,
    /// Make a closure of child prototype `bx`, capturing from the current frame.
    MakeClosure,
    /// Pop a value and match pattern `bx`, binding its slots; push whether it matched.
    Match,
    /// Match pattern `bx` against the top value, leaving it in place (a `match` arm).
    MatchProbe,
    /// Begin a `for` loop over the popped list (`a` = 0) or the popped integer range
    /// (`a` = 1 exclusive, 2 inclusive).
    IterStart,
    /// Push the next item of the innermost loop and count an operation, or jump to the target.
    IterNext,
    /// End the innermost `for` loop.
    IterEnd,
    /// Pop a value into field descriptor `bx` of a local struct.
    StoreField,
    /// Return the top value from the function.
    Return,
    /// Fail with message string `bx`.
    Fail,
    /// On an element on top of the stack, apply style run `bx` in one backend call when the
    /// backend folds it, then jump past the calls it applied; else go on with the calls.
    StyleRun,
    /// `.await` the popped future: run an interpreted one here, or suspend the task on a host
    /// one; push its output.
    Await,
    /// Move the value at place `bx` (a local and the fields and list elements below it) into
    /// the place's holding slot, for a method that changes it; `a` = 1: copy it there, for a
    /// `&mut` argument.
    TakePlace,
    /// Move the value in place `bx`'s holding slot back to the place.
    PutPlace,
    /// Pop into local `bx`, a local shared with closures (its cell): an assignment.
    StoreCell,
    /// Give local `bx` a new cell holding its value: the local is declared (bound) here and
    /// closures share it.
    MakeCell,
    /// Move the value of shared local `bx` out of its cell into the slot for the next
    /// instruction, which changes it where it stands.
    CellOut,
    /// Move the value of shared local `bx` back into its cell (after [`Op::CellOut`]).
    CellIn,
    /// The `a` arguments on top of the stack are about to be passed to a call: those that
    /// argument set `bx` names (`&mut place`) are handed over as places, which a host callee
    /// writes through ([`crate::RtVal::MutRef`]).
    MutWrap,
    /// Write what host calls wrote through the places this frame handed over into those places.
    Flush,
    /// The next instruction (a [`Op::Fail`]) runs only when local `bx` is a place on this call
    /// (an untyped closure parameter given one, or a capture of one); otherwise it is skipped.
    FailIfPlace,
    /// Push whether the value at probe `bx` (a local and a path below it) is one of a built-in
    /// type, not of a declared type or of the host.
    IsBuiltin,
    /// Fail when place `bx` is not there (an index out of bounds, the payload of `None`), without
    /// reading it: what `&mut place` checks where it is written.
    CheckPlace,
    /// Write into local `bx` whether the value on top of the stack is of a built-in type (so its
    /// `.len()` is a `usize`).
    NoteBuiltin,
    /// Fail when the number on top of the stack is negative and local `bx` says it is a `usize`:
    /// what a subtraction from a length gives.
    CheckUsize,
}

impl Op {
    /// The opcode numbered `n`.
    pub fn from_u8(n: u8) -> Option<Op> {
        Op::ALL.get(n as usize).copied()
    }
}

/// Encodes an ABx instruction.
#[inline]
pub fn abx(op: Op, a: u8, bx: u16) -> u32 {
    (op as u32) | ((a as u32) << 8) | ((bx as u32) << 16)
}

/// The opcode byte of a word.
#[inline(always)]
pub fn op_of(w: u32) -> u8 {
    w as u8
}

/// The `a` operand of a word.
#[inline(always)]
pub fn a_of(w: u32) -> u8 {
    (w >> 8) as u8
}

/// The `b` operand of an ABC word.
#[inline(always)]
pub fn b_of(w: u32) -> u8 {
    (w >> 16) as u8
}

/// The `bx` operand of a word.
#[inline(always)]
pub fn bx_of(w: u32) -> u32 {
    w >> 16
}

/// Whether `op` jumps: its target is `bx`, plus `a >> 1` as bits 16..23 (or an `Ext` word), and
/// its flag is `a & 1`.
pub fn is_jump(op: Op) -> bool {
    matches!(
        op,
        Op::Jump | Op::JumpIfFalse | Op::ShortCircuit | Op::IterNext
    )
}

/// The target of jump word `w` (`ext` holds the bits of a preceding `Ext` word).
#[inline]
pub fn jump_target(w: u32, ext: u32) -> usize {
    (bx_of(w) | ext | (u32::from(a_of(w) >> 1) << 16)) as usize
}

/// Disassembles `code` one instruction per line: `pc  line:col  OP  a  bx` (`a  -> target` for jumps), with the extension
/// words folded into the operand they widen.
pub fn disassemble(code: &[u32], line_at: &dyn Fn(usize) -> (u32, u32)) -> String {
    let mut out = String::new();
    let mut ext: u32 = 0;
    for (pc, &w) in code.iter().enumerate() {
        let op = Op::from_u8(op_of(w));
        match op {
            Some(Op::Ext) => {
                ext = bx_of(w) << 16;
                continue;
            }
            Some(op) => {
                let (line, col) = line_at(pc);
                let bx = bx_of(w) | ext;
                if is_jump(op) {
                    let _ = writeln!(
                        out,
                        "{pc:04} {:>4}:{:<3} {:<12} a={:<3} -> {:04}",
                        line,
                        col,
                        op.name(),
                        a_of(w) & 1,
                        jump_target(w, ext)
                    );
                    ext = 0;
                    continue;
                }
                ext = 0;
                let _ = writeln!(
                    out,
                    "{pc:04} {:>4}:{:<3} {:<12} a={:<3} bx={}",
                    line,
                    col,
                    op.name(),
                    a_of(w),
                    bx
                );
            }
            None => {
                let _ = writeln!(out, "{pc:04} ?? {w:#010x}");
            }
        }
    }
    out
}
