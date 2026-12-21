//! Text made from values, bounded before it is written.
//!
//! A value with shared references is small on the heap and can be huge as text: a list of 512
//! references to one list of 512 references to one 1 KiB string holds a few KiB and is 256 MiB
//! of text. Every route from a value to text goes through this module: [`write_display`] and
//! [`write_debug`] walk a value without recursing on the native stack (a frame per open
//! compound value, in a `Vec`), and write into a [`Sink`]. The engine writes into a [`Bounded`]
//! sink, which refuses a piece that would take the text past its limit *before* copying it, and
//! counts the values the walk visits against the operations the run has left. The public
//! `Debug` and [`HotVal::display`] write through the same walk, unbounded.

// Without the engine (`vm`), only the walk, the previews and the backend's conversion are used.
#![cfg_attr(not(feature = "vm"), allow(dead_code))]

use std::cell::Cell;
use std::fmt;
use std::rc::Rc;

use crate::value::{EnumFields, HotVal};

/// Why writing a text stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    /// The next piece would have taken the text past the limit: the text would have been at
    /// least `requested` bytes long.
    Long {
        /// The length the text would have reached with the refused piece.
        requested: u128,
    },
    /// The walk visited as many values as it was allowed to.
    Ops,
    /// A `fmt::Write` the text went to failed.
    Fmt,
}

/// Where a walk writes.
pub(crate) trait Sink {
    /// Writes `s`, or refuses it whole.
    fn put(&mut self, s: &str) -> Result<(), Stop>;
    /// Counts one value visited inside a compound value.
    fn visit(&mut self) -> Result<(), Stop>;
}

/// `fmt::Write` over a sink, keeping why it stopped (`fmt::Error` carries no reason).
struct Adapter<'s, S: Sink + ?Sized> {
    sink: &'s mut S,
    stop: Option<Stop>,
}

impl<S: Sink + ?Sized> fmt::Write for Adapter<'_, S> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.sink.put(s).map_err(|why| {
            self.stop = Some(why);
            fmt::Error
        })
    }
}

/// Writes `args` (a scalar's formatting) into `sink`, piece by piece as `fmt` produces them.
pub(crate) fn put_fmt<S: Sink + ?Sized>(
    sink: &mut S,
    args: fmt::Arguments<'_>,
) -> Result<(), Stop> {
    let mut a = Adapter { sink, stop: None };
    match fmt::write(&mut a, args) {
        Ok(()) => Ok(()),
        Err(_) => Err(a.stop.unwrap_or(Stop::Fmt)),
    }
}

/// The text `{}` prints for `v` (what [`HotVal::display`] returns).
pub(crate) fn write_display<S: Sink + ?Sized>(v: &HotVal, out: &mut S) -> Result<(), Stop> {
    match v {
        HotVal::Unit => out.put("()"),
        HotVal::Bool(b) => out.put(if *b { "true" } else { "false" }),
        HotVal::Int(i) => put_fmt(out, format_args!("{i}")),
        HotVal::Float(f) => {
            if f.fract() == 0.0 && f.is_finite() && f.abs() < 1e16 {
                put_fmt(out, format_args!("{f:.0}"))
            } else {
                put_fmt(out, format_args!("{f}"))
            }
        }
        HotVal::Char(c) => out.put(c.encode_utf8(&mut [0; 4])),
        HotVal::Str(s) => out.put(s),
        HotVal::Opaque(o) if o.has_debug() && v.wide_uint().is_none() => {
            put_fmt(out, format_args!("{}", crate::value::OpaqueText(o, true)))
        }
        other => match other.wide_uint() {
            Some(u) => put_fmt(out, format_args!("{u}")),
            None => write_debug(other, out),
        },
    }
}

/// A compound value being written: what is left of it.
enum Frame<'v> {
    /// The items of a list, a tuple, a tuple variant or a `Some`, then `close`.
    Items {
        items: &'v [HotVal],
        next: usize,
        close: &'static str,
    },
    /// The fields of a struct or of a variant with named fields, then ` }`.
    Fields {
        fields: &'v [(Rc<str>, HotVal)],
        next: usize,
    },
}

/// The text `{:?}` prints for `v`: what `HotVal`'s `Debug` writes without `#`, as the standard
/// library's `debug_list`, `debug_tuple` and `debug_struct` write it.
pub(crate) fn write_debug<'v, S: Sink + ?Sized>(v: &'v HotVal, out: &mut S) -> Result<(), Stop> {
    let mut stack: Vec<Frame<'v>> = Vec::new();
    open(v, out, &mut stack)?;
    loop {
        let next: &'v HotVal = match stack.last_mut() {
            None => return Ok(()),
            Some(Frame::Items { items, next, close }) => {
                let items: &'v [HotVal] = items;
                if *next == items.len() {
                    out.put(close)?;
                    stack.pop();
                    continue;
                }
                if *next > 0 {
                    out.put(", ")?;
                }
                *next += 1;
                &items[*next - 1]
            }
            Some(Frame::Fields { fields, next }) => {
                let fields: &'v [(Rc<str>, HotVal)] = fields;
                if *next == fields.len() {
                    out.put(" }")?;
                    stack.pop();
                    continue;
                }
                out.put(if *next == 0 { " { " } else { ", " })?;
                *next += 1;
                let (name, value) = &fields[*next - 1];
                out.put(name)?;
                out.put(": ")?;
                value
            }
        };
        out.visit()?;
        open(next, out, &mut stack)?;
    }
}

/// Writes the start of `v`, and pushes a frame for what is left of it when it is compound.
fn open<'v, S: Sink + ?Sized>(
    v: &'v HotVal,
    out: &mut S,
    stack: &mut Vec<Frame<'v>>,
) -> Result<(), Stop> {
    match v {
        HotVal::Unit => out.put("()"),
        HotVal::Bool(b) => out.put(if *b { "true" } else { "false" }),
        HotVal::Int(i) => put_fmt(out, format_args!("{i}")),
        HotVal::Float(x) => put_fmt(out, format_args!("{x:?}")),
        HotVal::Char(c) => put_fmt(out, format_args!("{c:?}")),
        HotVal::Str(s) => put_fmt(out, format_args!("{:?}", &**s)),
        HotVal::List(items) => {
            out.put("[")?;
            stack.push(Frame::Items {
                items,
                next: 0,
                close: "]",
            });
            Ok(())
        }
        HotVal::Tuple(items) => tuple(out, stack, "", items),
        HotVal::Opt(None) => out.put("None"),
        HotVal::Opt(Some(inner)) => tuple(out, stack, "Some", std::slice::from_ref(&**inner)),
        HotVal::Struct(st) => match v.as_range() {
            Some((start, end, inclusive)) => {
                open(start, out, stack)?;
                out.put(if inclusive { "..=" } else { ".." })?;
                open(end, out, stack)
            }
            None => named(out, stack, &st.name, &st.fields),
        },
        HotVal::Enum {
            variant, fields, ..
        } => match fields {
            EnumFields::Unit => out.put(variant),
            EnumFields::Tuple(items) => tuple(out, stack, variant, items),
            EnumFields::Named(fields) => named(out, stack, variant, fields),
        },
        HotVal::Opaque(o) => match v.wide_uint() {
            Some(u) => put_fmt(out, format_args!("{u}")),
            None if o.has_debug() => {
                put_fmt(out, format_args!("{}", crate::value::OpaqueText(o, false)))
            }
            None => {
                out.put("<")?;
                out.put(o.type_name())?;
                out.put(">")
            }
        },
    }
}

/// `debug_tuple(name)` with `items` as its fields: the name alone when there are none, and a
/// trailing comma after a single field of a tuple with no name (`(1,)`).
fn tuple<'v, S: Sink + ?Sized>(
    out: &mut S,
    stack: &mut Vec<Frame<'v>>,
    name: &str,
    items: &'v [HotVal],
) -> Result<(), Stop> {
    out.put(name)?;
    if items.is_empty() {
        return Ok(());
    }
    out.put("(")?;
    let close = if items.len() == 1 && name.is_empty() {
        ",)"
    } else {
        ")"
    };
    stack.push(Frame::Items {
        items,
        next: 0,
        close,
    });
    Ok(())
}

/// `debug_struct(name)` with `fields`: the name alone when there are none.
fn named<'v, S: Sink + ?Sized>(
    out: &mut S,
    stack: &mut Vec<Frame<'v>>,
    name: &str,
    fields: &'v [(Rc<str>, HotVal)],
) -> Result<(), Stop> {
    out.put(name)?;
    if !fields.is_empty() {
        stack.push(Frame::Fields { fields, next: 0 });
    }
    Ok(())
}

/// `{:.prec$}` of `f`. Rust's formatter takes a precision of at most 65,535 (and panics past
/// it); past that the text is the exact digits (a finite `f64` has at most 1,074 of them after
/// the point, so 1,100 holds them all) followed by zeros, and infinities and NaN ignore the
/// precision, as they do in Rust.
pub(crate) fn write_float_precision<S: Sink + ?Sized>(
    out: &mut S,
    f: f64,
    prec: usize,
) -> Result<(), Stop> {
    if prec <= usize::from(u16::MAX) {
        return put_fmt(out, format_args!("{f:.prec$}"));
    }
    if !f.is_finite() {
        return put_fmt(out, format_args!("{f}"));
    }
    put_fmt(out, format_args!("{f:.1100}"))?;
    const ZEROS: &str = "0000000000000000000000000000000000000000000000000000000000000000";
    let mut left = prec - 1100;
    while left > 0 {
        let n = left.min(ZEROS.len());
        out.put(&ZEROS[..n])?;
        left -= n;
    }
    Ok(())
}

/// A text with a limit: a piece that would take it past `max` bytes is refused before it is
/// copied (or, for a preview, cut at the limit), and the buffer never holds more than `max`
/// bytes. It also counts the values a walk visits, refusing the visit past `ops`.
pub(crate) struct Bounded {
    buf: String,
    max: usize,
    ops: u64,
    spent: u64,
    /// Write what fits of the piece that does not, then stop (for text shown in a diagnostic).
    cut: bool,
}

impl Bounded {
    /// A text of at most `max` bytes, whose walks may visit `ops` values.
    pub(crate) fn new(max: usize, ops: u64) -> Self {
        Bounded {
            buf: String::new(),
            max,
            ops,
            spent: 0,
            cut: false,
        }
    }

    /// A text that keeps what fits of the piece that does not fit (a preview of a value in a
    /// diagnostic): stopped at `max` bytes, it holds exactly the first `max` bytes the full text
    /// would have, down to a character boundary.
    pub(crate) fn preview(max: usize, ops: u64) -> Self {
        Bounded {
            cut: true,
            ..Bounded::new(max, ops)
        }
    }

    /// Whether this text is a preview, cut at its limit rather than refused.
    pub(crate) fn is_preview(&self) -> bool {
        self.cut
    }

    /// The bytes written so far.
    pub(crate) fn len(&self) -> usize {
        self.buf.len()
    }

    /// The text so far.
    pub(crate) fn as_str(&self) -> &str {
        &self.buf
    }

    /// The values the walks into this text visited.
    pub(crate) fn spent(&self) -> u64 {
        self.spent
    }

    /// The text.
    pub(crate) fn into_string(self) -> String {
        self.buf
    }

    /// Makes room for `add` more bytes without the buffer's capacity passing `max`.
    fn reserve(&mut self, add: usize) {
        let need = self.buf.len() + add;
        if need > self.buf.capacity() {
            let target = need
                .max(self.buf.capacity().saturating_mul(2))
                .min(self.max);
            self.buf.reserve_exact(target.max(need) - self.buf.len());
        }
    }

    /// Inserts `n` copies of `ch` at byte `at` (padding to a width), or refuses them whole.
    pub(crate) fn pad(&mut self, at: usize, n: usize, ch: char) -> Result<(), Stop> {
        let bytes = (n as u128) * (ch.len_utf8() as u128);
        let requested = self.buf.len() as u128 + bytes;
        if requested > self.max as u128 {
            return Err(Stop::Long { requested });
        }
        self.reserve(bytes as usize);
        let tail = self.buf.split_off(at);
        self.buf.extend(std::iter::repeat_n(ch, n));
        self.buf.push_str(&tail);
        Ok(())
    }
}

impl Sink for Bounded {
    fn put(&mut self, s: &str) -> Result<(), Stop> {
        let requested = self.buf.len() as u128 + s.len() as u128;
        if requested > self.max as u128 {
            if self.cut {
                let mut end = self.max - self.buf.len();
                while !s.is_char_boundary(end) {
                    end -= 1;
                }
                self.reserve(end);
                self.buf.push_str(&s[..end]);
            }
            return Err(Stop::Long { requested });
        }
        self.reserve(s.len());
        self.buf.push_str(s);
        Ok(())
    }

    fn visit(&mut self) -> Result<(), Stop> {
        if self.spent >= self.ops {
            return Err(Stop::Ops);
        }
        self.spent += 1;
        Ok(())
    }
}

impl fmt::Write for Bounded {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.put(s).map_err(|_| fmt::Error)
    }
}

/// A sink with no limit: what the public `Debug` and [`HotVal::display`] write into.
pub(crate) struct Unbounded<W>(pub W);

impl<W: fmt::Write> Sink for Unbounded<W> {
    fn put(&mut self, s: &str) -> Result<(), Stop> {
        self.0.write_str(s).map_err(|_| Stop::Fmt)
    }

    fn visit(&mut self) -> Result<(), Stop> {
        Ok(())
    }
}

/// The default of `EvalLimits::max_string_bytes`, the cap of a preview outside any run.
pub(crate) const DEFAULT_PREVIEW: usize = 262_144;

thread_local! {
    /// The string limit of the run going on on this thread, for code that shows a value and is
    /// not handed the limits (the backend's conversions, `HotCallback`'s messages, migration
    /// messages).
    static PREVIEW: Cell<usize> = const { Cell::new(DEFAULT_PREVIEW) };
}

/// Sets the string limit [`preview_limit`] answers while it lives, and puts the previous one
/// back when dropped.
pub(crate) struct PreviewLimit(usize);

impl PreviewLimit {
    /// `max` until the guard is dropped.
    pub(crate) fn set(max: usize) -> Self {
        PreviewLimit(PREVIEW.with(|p| p.replace(max)))
    }
}

impl Drop for PreviewLimit {
    fn drop(&mut self) {
        let _ = PREVIEW.try_with(|p| p.set(self.0));
    }
}

/// The string limit of the run going on on this thread (the default outside any run).
pub(crate) fn preview_limit() -> usize {
    PREVIEW.try_with(Cell::get).unwrap_or(DEFAULT_PREVIEW)
}

thread_local! {
    /// The bytes of text the run going on on this thread may still hand to the host as
    /// elements ([`display_within_limit`]), and the budget it started with. Unbounded outside
    /// any run.
    static HOST_TEXT: Cell<(u64, u64)> = const { Cell::new((u64::MAX, u64::MAX)) };
}

/// Gives the run that holds it a budget of text to hand to the host, within what the run around
/// it (a callback run while a view renders) has left; when dropped, charges what it handed over
/// to that run and puts its budget back.
pub(crate) struct HostTextBudget {
    outer: (u64, u64),
    start: u64,
}

impl HostTextBudget {
    /// `bytes` of text until the guard is dropped (fewer when the run around it has less left).
    pub(crate) fn set(bytes: u64) -> Self {
        let outer = HOST_TEXT.with(Cell::get);
        let start = bytes.min(outer.0);
        HOST_TEXT.with(|b| b.set((start, bytes)));
        HostTextBudget { outer, start }
    }
}

impl Drop for HostTextBudget {
    fn drop(&mut self) {
        let _ = HOST_TEXT.try_with(|b| {
            let spent = self.start.saturating_sub(b.get().0);
            b.set((self.outer.0.saturating_sub(spent), self.outer.1));
        });
    }
}

/// What a diagnostic shows of `v` (`{:?}`): its text when it fits in `max` bytes, else its
/// first `max` bytes followed by `…`. A walk visits at most `max` + 1 values to write `max`
/// bytes, so this costs time and memory in proportion to `max`.
pub(crate) fn preview_debug(v: &HotVal, max: usize) -> String {
    cut(max, |out| write_debug(v, out))
}

/// [`preview_debug`] with the string limit of the run going on on this thread.
pub(crate) fn preview(v: &HotVal) -> String {
    preview_debug(v, preview_limit())
}

/// [`preview`] of the `{}` text.
pub(crate) fn display_preview(v: &HotVal) -> String {
    cut(preview_limit(), |out| write_display(v, out))
}

/// What `write` writes, cut at `max` bytes and marked with `…` when cut.
pub(crate) fn cut(max: usize, write: impl FnOnce(&mut Bounded) -> Result<(), Stop>) -> String {
    let mut out = Bounded::preview(max, u64::MAX);
    let whole = write(&mut out).is_ok();
    let mut s = out.into_string();
    if !whole {
        s.push('…');
    }
    s
}

/// The message of a text refused at the string limit, as `HotEvalError::StringLimitExceeded`
/// words it.
pub(crate) fn too_long(requested: u128, max: usize) -> String {
    format!("limit exceeded: string length ({requested} bytes requested, at most {max})")
}

/// `{}` of `v` for a backend that turns a value into text (a child element made from data):
/// the text, or the string-limit message when it would be longer than the string limit of the
/// run going on on this thread, or than what is left of the text the run may hand to the host
/// in all ([`HostTextBudget`]). The text made is charged to that budget.
pub(crate) fn display_within_limit(v: &HotVal) -> Result<String, String> {
    let max = preview_limit();
    let (left, budget) = HOST_TEXT
        .try_with(Cell::get)
        .unwrap_or((u64::MAX, u64::MAX));
    let by_budget = left < max as u64;
    let cap = if by_budget { left as usize } else { max };
    let mut out = Bounded::new(cap, u64::MAX);
    match write_display(v, &mut out) {
        Ok(()) => {
            let _ = HOST_TEXT.try_with(|b| {
                let (left, budget) = b.get();
                b.set((left.saturating_sub(out.len() as u64), budget));
            });
            Ok(out.into_string())
        }
        Err(Stop::Long { requested }) if by_budget => Err(format!(
            "limit exceeded: string length (text shown by one run: {} bytes requested, at most \
             {budget}, the run's heap limit)",
            u128::from(budget - left) + requested
        )),
        Err(Stop::Long { requested }) => Err(too_long(requested, max)),
        Err(_) => Err("a value could not be written as text".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::StructVal;

    /// The `Debug` 0.2.4 wrote, with the standard library's builders: the oracle.
    struct Old<'a>(&'a HotVal);

    impl fmt::Debug for Old<'_> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self.0 {
                HotVal::Unit => write!(f, "()"),
                HotVal::Bool(b) => write!(f, "{b}"),
                HotVal::Int(i) => write!(f, "{i}"),
                HotVal::Float(x) => write!(f, "{x:?}"),
                HotVal::Char(c) => write!(f, "{c:?}"),
                HotVal::Str(s) => write!(f, "{:?}", &**s),
                HotVal::List(items) => f.debug_list().entries(items.iter().map(Old)).finish(),
                HotVal::Tuple(items) => {
                    let mut t = f.debug_tuple("");
                    for i in items.iter() {
                        t.field(&Old(i));
                    }
                    t.finish()
                }
                HotVal::Opt(None) => write!(f, "None"),
                HotVal::Opt(Some(v)) => f.debug_tuple("Some").field(&Old(v)).finish(),
                HotVal::Struct(st) => {
                    let mut s = f.debug_struct(&st.name);
                    for (n, v) in &st.fields {
                        s.field(n, &Old(v));
                    }
                    s.finish()
                }
                HotVal::Enum {
                    variant, fields, ..
                } => match fields {
                    EnumFields::Unit => write!(f, "{variant}"),
                    EnumFields::Tuple(items) => {
                        let mut t = f.debug_tuple(variant);
                        for i in items {
                            t.field(&Old(i));
                        }
                        t.finish()
                    }
                    EnumFields::Named(named) => {
                        let mut s = f.debug_struct(variant);
                        for (n, v) in named {
                            s.field(n, &Old(v));
                        }
                        s.finish()
                    }
                },
                HotVal::Opaque(o) => match self.0.wide_uint() {
                    Some(u) => write!(f, "{u}"),
                    None => write!(f, "<{}>", o.type_name()),
                },
            }
        }
    }

    fn samples() -> Vec<HotVal> {
        let s = HotVal::str("a \"q\"\n\u{7}é");
        let st = HotVal::new_struct(
            "P",
            vec![("x".into(), HotVal::Int(1)), ("s".into(), s.clone())],
        );
        let variant = |name: &str, fields| HotVal::Enum {
            ty: Rc::from("E"),
            variant: Rc::from(name),
            fields,
        };
        let mut out = vec![
            HotVal::Unit,
            HotVal::Bool(true),
            HotVal::Int(-3),
            HotVal::from_u64(u64::MAX),
            HotVal::Float(2.0),
            HotVal::Float(-0.0),
            HotVal::Float(1e20),
            HotVal::Float(f64::NAN),
            HotVal::Float(0.1 + 0.2),
            HotVal::Char('\''),
            s.clone(),
            HotVal::list(vec![]),
            HotVal::tuple(vec![]),
            HotVal::tuple(vec![HotVal::Int(1)]),
            HotVal::tuple(vec![HotVal::Int(1), s.clone()]),
            HotVal::none(),
            HotVal::some(HotVal::some(HotVal::Unit)),
            st.clone(),
            HotVal::new_struct("Empty", vec![]),
            HotVal::Struct(Rc::new(StructVal::new(
                "",
                vec![("a".into(), HotVal::Int(1))],
            ))),
            variant("U", EnumFields::Unit),
            variant("T", EnumFields::Tuple(vec![])),
            variant("T", EnumFields::Tuple(vec![HotVal::Int(1), HotVal::Int(2)])),
            variant("", EnumFields::Tuple(vec![HotVal::Int(1)])),
            variant("N", EnumFields::Named(vec![])),
            variant("N", EnumFields::Named(vec![("a".into(), st.clone())])),
            HotVal::opaque(5u8),
        ];
        out.push(HotVal::list(out.clone()));
        out.push(HotVal::tuple(out.clone()));
        out
    }

    #[test]
    fn the_walk_writes_what_the_standard_builders_wrote() {
        for v in samples() {
            let mut new = String::new();
            write_debug(&v, &mut Unbounded(&mut new)).unwrap();
            assert_eq!(new, format!("{:?}", Old(&v)));
            assert_eq!(format!("{v:?}"), new);
            let mut display = String::new();
            write_display(&v, &mut Unbounded(&mut display)).unwrap();
            assert_eq!(display, v.display());
        }
    }

    #[test]
    fn a_bounded_text_stops_before_the_piece_that_does_not_fit() {
        let big = HotVal::list(vec![HotVal::str("x".repeat(10)); 100]);
        let mut out = Bounded::new(25, u64::MAX);
        assert_eq!(
            write_debug(&big, &mut out),
            Err(Stop::Long { requested: 26 })
        );
        assert_eq!(out.as_str(), "[\"xxxxxxxxxx\", \"");
        assert!(out.buf.capacity() <= 25);

        let mut out = Bounded::new(1_000, 10);
        assert_eq!(write_debug(&big, &mut out), Err(Stop::Ops));
        assert_eq!(out.spent(), 10);
    }

    #[test]
    fn a_preview_keeps_the_first_bytes_and_marks_the_cut() {
        let big = HotVal::list(vec![HotVal::str("é".repeat(10)); 100]);
        let shown = preview_debug(&big, 6);
        assert_eq!(shown, "[\"éé…");
        let small = HotVal::list(vec![HotVal::Int(1)]);
        assert_eq!(preview_debug(&small, 3), "[1]");
    }

    #[test]
    fn a_precision_past_rusts_own_is_the_exact_digits_then_zeros() {
        for x in [0.1, 1.5, 5e-324, 1e300, -2.5e-10, 0.0] {
            let mut out = String::new();
            write_float_precision(&mut Unbounded(&mut out), x, 2_000).unwrap();
            assert_eq!(out, format!("{x:.2000}"));
            let mut out = String::new();
            write_float_precision(&mut Unbounded(&mut out), x, 70_000).unwrap();
            assert_eq!(out, format!("{x:.1100}{}", "0".repeat(70_000 - 1100)));
        }
        for x in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            let mut out = String::new();
            write_float_precision(&mut Unbounded(&mut out), x, 70_000).unwrap();
            assert_eq!(out, format!("{x:.3}"));
        }
    }
}
