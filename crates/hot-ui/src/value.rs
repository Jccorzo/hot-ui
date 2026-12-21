//! The values an interpreted view sees: [`HotVal`], the traits that convert Rust values to and
//! from it ([`HotValue`], [`HotAction`]), and the opaque carrier for host values the interpreter
//! only passes along ([`OpaqueVal`]).

use std::any::Any;
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// How many options or enum payloads deep [`HotVal::same_as`] looks.
#[cfg(feature = "vm")]
const SAME_AS_DEPTH: u32 = 64;

/// Backing payload of [`HotVal::Struct`], shared behind an [`Rc`] so reading a struct or its
/// fields avoids deep-cloning nested lists and sub-structs.
///
/// A struct built from a type the engine knows also carries that type's [`StructShape`], so a
/// field read can go straight to its slot; a struct without one is read by field name.
#[derive(Clone, Debug)]
pub struct StructVal {
    /// The type's name, without its path.
    pub name: Rc<str>,
    /// Fields in declaration order.
    pub fields: Vec<(Rc<str>, HotVal)>,
    layout: Layout,
}

/// Where the field layout of a [`StructVal`] comes from.
#[derive(Clone, Debug)]
enum Layout {
    /// None known: fields are read by name.
    ByName,
    /// A struct type declared in interpreted code (registered with the type registry, so a
    /// value can be carried over when the declaration changes).
    Declared(Rc<StructShape>),
    /// A Rust type compiled into the app (`#[derive(HotValue)]`): its layout lasts as long as
    /// the binary, and the type registry knows nothing of it.
    Compiled(Rc<StructShape>),
}

impl PartialEq for StructVal {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.fields == other.fields
    }
}

impl StructVal {
    /// A struct value read by field name.
    pub fn new(name: impl Into<Rc<str>>, fields: Vec<(Rc<str>, HotVal)>) -> Self {
        StructVal {
            name: name.into(),
            fields,
            layout: Layout::ByName,
        }
    }

    /// A struct value of a declared type: `fields` must be in the order of `shape`.
    pub fn with_shape(shape: Rc<StructShape>, fields: Vec<HotVal>) -> Self {
        let fields = shape.names.iter().cloned().zip(fields).collect();
        StructVal {
            name: shape.type_name.clone(),
            fields,
            layout: Layout::Declared(shape),
        }
    }

    /// A struct value of a Rust type compiled into the app, with the shape made once for that
    /// type by [`StructShape::compiled`]: `fields` must be in the order of `shape`. Field reads
    /// go straight to their slot, as for a declared type; [`StructVal::shape`] is `None`, since
    /// no interpreted declaration describes it. Used by `#[derive(HotValue)]`.
    #[doc(hidden)]
    pub fn with_compiled_shape(shape: &Rc<StructShape>, fields: Vec<HotVal>) -> Self {
        let fields = shape.names.iter().cloned().zip(fields).collect();
        StructVal {
            name: shape.type_name.clone(),
            fields,
            layout: Layout::Compiled(shape.clone()),
        }
    }

    /// The shape of the declared type this value was built from, if any.
    pub fn shape(&self) -> Option<&Rc<StructShape>> {
        match &self.layout {
            Layout::Declared(shape) => Some(shape),
            Layout::ByName | Layout::Compiled(_) => None,
        }
    }

    /// The shape of the declared or compiled type this value was built from, if any: what an
    /// indexed field read is guarded by.
    pub(crate) fn layout(&self) -> Option<&Rc<StructShape>> {
        match &self.layout {
            Layout::Declared(shape) | Layout::Compiled(shape) => Some(shape),
            Layout::ByName => None,
        }
    }

    /// The field at `index` when this value has `shape` and that slot holds the field `name`
    /// expects: the guarded fast path of an indexed field read. `None` sends the reader to the
    /// by-name lookup, so a stale index never reads a wrong slot.
    pub fn field_at(&self, shape: &Rc<StructShape>, index: usize) -> Option<&HotVal> {
        let mine = self.layout()?;
        if !Rc::ptr_eq(mine, shape) {
            return None;
        }
        let (name, val) = self.fields.get(index)?;
        let expected = shape.names.get(index)?;
        (Rc::ptr_eq(name, expected) || name == expected).then_some(val)
    }
}

/// The layout of a struct type declared in interpreted code: its type id and its field names in
/// slot order. Two values share a shape exactly when they were built from the same version of
/// the same declaration.
#[derive(Debug)]
pub struct StructShape {
    /// The id of the declaration version (see `hot_ui::types::TypeId`).
    pub type_id: u32,
    /// The type's name, without its path.
    pub type_name: Rc<str>,
    /// Field names in slot order.
    pub names: Box<[Rc<str>]>,
}

impl StructShape {
    /// The slot of field `name`.
    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| &**n == name)
    }

    /// The shape of a Rust type compiled into the app, for [`StructVal::with_compiled_shape`]:
    /// made once per type (and thread) by `#[derive(HotValue)]`. Its `type_id` is `u32::MAX`,
    /// which names no declaration.
    #[doc(hidden)]
    pub fn compiled(type_name: &str, names: &[&str]) -> Rc<StructShape> {
        Rc::new(StructShape {
            type_id: u32::MAX,
            type_name: Rc::from(type_name),
            names: names.iter().map(|n| Rc::from(*n)).collect(),
        })
    }
}

/// A value of an interpreted view: plain data, or a host value carried through opaquely.
///
/// Structs and enums keep their type name and field names, so interpreted code can read
/// `props.title`, match `Mode::Hub`, and build `Action::Select(3)` for a callback.
///
/// Cloning shares a list, tuple, struct or string (one reference more) and copies an option's
/// or an enum value's payload; while it runs, the engine counts each option or enum value
/// copied inside another as one operation.
#[derive(Default)]
pub enum HotVal {
    /// `()`, also the value of a statement.
    #[default]
    Unit,
    /// A `bool`.
    Bool(bool),
    /// Any integer type, widened, from `i64::MIN` to `i64::MAX`. An unsigned value above
    /// `i64::MAX` (a `u64`, `usize` or `u128`) does not fit here: build it with
    /// [`HotVal::from_u64`] or [`HotVal::from_i128`], and read any integer with
    /// [`HotVal::as_i128`] or [`HotVal::as_u64`].
    Int(i64),
    /// `f32` or `f64`, widened.
    Float(f64),
    /// A `char`.
    Char(char),
    /// `String`, `&str`, `SharedString` and anything else read as text.
    Str(Rc<str>),
    /// A `Vec`, slice or array (`Rc`-backed for O(1) cloning and copy-on-write mutation).
    List(Rc<Vec<HotVal>>),
    /// A tuple (`Rc`-backed for O(1) cloning).
    Tuple(Rc<[HotVal]>),
    /// An `Option`.
    Opt(Option<Box<HotVal>>),
    /// A struct with named fields (a tuple struct names them `0`, `1`, ...).
    Struct(Rc<StructVal>),
    /// An enum value.
    Enum {
        /// The enum's name, without its path (may be empty when only the variant is known).
        ty: Rc<str>,
        /// The variant's name.
        variant: Rc<str>,
        /// The variant's payload.
        fields: EnumFields,
    },
    /// A host value the interpreter does not look into (a color, a length, an icon), passed
    /// back to the host when a host method or function needs it.
    Opaque(OpaqueVal),
}

impl Clone for HotVal {
    fn clone(&self) -> Self {
        match self {
            HotVal::Unit => HotVal::Unit,
            HotVal::Bool(b) => HotVal::Bool(*b),
            HotVal::Int(i) => HotVal::Int(*i),
            HotVal::Float(f) => HotVal::Float(*f),
            HotVal::Char(c) => HotVal::Char(*c),
            HotVal::Str(s) => HotVal::Str(s.clone()),
            HotVal::List(items) => HotVal::List(items.clone()),
            HotVal::Tuple(items) => HotVal::Tuple(items.clone()),
            HotVal::Opt(None) => HotVal::Opt(None),
            HotVal::Opt(Some(v)) => {
                #[cfg(feature = "vm")]
                crate::nest::count_copies(usize::from(v.is_inline_compound()));
                HotVal::Opt(Some(v.clone()))
            }
            HotVal::Struct(s) => HotVal::Struct(s.clone()),
            HotVal::Enum {
                ty,
                variant,
                fields,
            } => {
                #[cfg(feature = "vm")]
                crate::nest::count_copies(match fields {
                    EnumFields::Unit => 0,
                    EnumFields::Tuple(items) => {
                        items.iter().filter(|v| v.is_inline_compound()).count()
                    }
                    EnumFields::Named(items) => {
                        items.iter().filter(|(_, v)| v.is_inline_compound()).count()
                    }
                });
                HotVal::Enum {
                    ty: ty.clone(),
                    variant: variant.clone(),
                    fields: fields.clone(),
                }
            }
            HotVal::Opaque(o) => HotVal::Opaque(o.clone()),
        }
    }
}

impl HotVal {
    /// Whether cloning this copies parts of it (an option or an enum value with a payload),
    /// rather than sharing them: the copies the engine counts are of these, inside another.
    #[cfg(feature = "vm")]
    fn is_inline_compound(&self) -> bool {
        match self {
            HotVal::Opt(Some(_)) => true,
            HotVal::Enum { fields, .. } => match fields {
                EnumFields::Unit => false,
                EnumFields::Tuple(items) => !items.is_empty(),
                EnumFields::Named(items) => !items.is_empty(),
            },
            _ => false,
        }
    }
}

/// The payload of an enum variant.
#[derive(Clone, Default, PartialEq)]
pub enum EnumFields {
    /// `Variant`
    #[default]
    Unit,
    /// `Variant(a, b)`
    Tuple(Vec<HotVal>),
    /// `Variant { a, b }`
    Named(Vec<(Rc<str>, HotVal)>),
}

impl HotVal {
    /// A string value.
    pub fn str(s: impl AsRef<str>) -> Self {
        HotVal::Str(Rc::from(s.as_ref()))
    }

    /// An `Rc`-backed list value.
    pub fn list(items: Vec<HotVal>) -> Self {
        HotVal::List(Rc::new(items))
    }

    /// An `Rc`-backed tuple value.
    pub fn tuple(items: Vec<HotVal>) -> Self {
        HotVal::Tuple(Rc::from(items.into_boxed_slice()))
    }

    /// An `Rc`-backed struct value.
    pub fn new_struct(name: impl Into<Rc<str>>, fields: Vec<(Rc<str>, HotVal)>) -> Self {
        HotVal::Struct(Rc::new(StructVal::new(name, fields)))
    }

    /// `Some(v)`.
    pub fn some(v: HotVal) -> Self {
        HotVal::Opt(Some(Box::new(v)))
    }

    /// `None`.
    pub fn none() -> Self {
        HotVal::Opt(None)
    }

    /// A unit enum variant.
    pub fn unit_variant(ty: &str, variant: &str) -> Self {
        HotVal::Enum {
            ty: Rc::from(ty),
            variant: Rc::from(variant),
            fields: EnumFields::Unit,
        }
    }

    /// A range value: `start..end`, or `start..=end` when `inclusive`: what guest code's
    /// `a..b` and `a..=b` evaluate to, integer or float, as a struct named `Range` or
    /// `RangeInclusive` with the fields `start` and `end`. [`HotVal::as_range`] reads it. Guest
    /// code that iterates or collects an integer range, or hands it to a built-in method, gets
    /// its numbers there.
    pub fn range(start: HotVal, end: HotVal, inclusive: bool) -> Self {
        let name = if inclusive { "RangeInclusive" } else { "Range" };
        HotVal::Struct(Rc::new(StructVal::new(
            name,
            vec![(Rc::from("start"), start), (Rc::from("end"), end)],
        )))
    }

    /// The bounds of a range value ([`HotVal::range`]): `(start, end, inclusive)`, each bound an
    /// `Int` or a `Float`. `None` for anything else, a struct declared in guest code under the
    /// same name included.
    pub fn as_range(&self) -> Option<(&HotVal, &HotVal, bool)> {
        let HotVal::Struct(st) = self else {
            return None;
        };
        let inclusive = match &*st.name {
            "Range" => false,
            "RangeInclusive" => true,
            _ => return None,
        };
        if st.layout().is_some() {
            return None;
        }
        match st.fields.as_slice() {
            [(a, start), (b, end)] if &**a == "start" && &**b == "end" => {
                Some((start, end, inclusive))
            }
            _ => None,
        }
    }

    /// An opaque host value.
    pub fn opaque<T: Any + Clone>(v: T) -> Self {
        HotVal::Opaque(OpaqueVal::new(v))
    }

    /// An opaque host value that prints with its `Debug` (see [`OpaqueVal::with_debug`]).
    pub fn opaque_debug<T: Any + Clone + fmt::Debug>(v: T) -> Self {
        HotVal::Opaque(OpaqueVal::with_debug(v))
    }

    /// An opaque host value that prints with its `Debug` and `Display` (see
    /// [`OpaqueVal::with_display`]).
    pub fn opaque_display<T: Any + Clone + fmt::Debug + fmt::Display>(v: T) -> Self {
        HotVal::Opaque(OpaqueVal::with_display(v))
    }

    /// The integer `v`: an `Int` when it fits in `i64`, otherwise the engine's form for an
    /// unsigned value above `i64::MAX` (which [`HotVal::as_u64`] and [`HotVal::as_i128`] read,
    /// and which prints, compares and computes as that number).
    pub fn from_u64(v: u64) -> Self {
        match i64::try_from(v) {
            Ok(i) => HotVal::Int(i),
            Err(_) => HotVal::Opaque(OpaqueVal::new(WideUint(v))),
        }
    }

    /// The integer `v`, when it is one the engine holds (from `i64::MIN` to `u64::MAX`).
    pub fn from_i128(v: i128) -> Option<Self> {
        if let Ok(i) = i64::try_from(v) {
            return Some(HotVal::Int(i));
        }
        u64::try_from(v).ok().map(HotVal::from_u64)
    }

    /// The value of an integer (`Int`, or an unsigned integer above `i64::MAX`), or of a `Float`
    /// with no fraction that is in that range.
    pub fn as_i128(&self) -> Option<i128> {
        match self {
            HotVal::Int(i) => Some(i128::from(*i)),
            HotVal::Float(f) if f.fract() == 0.0 => {
                let v = *f as i128;
                (v >= i128::from(i64::MIN) && v <= i128::from(u64::MAX) && v as f64 == *f)
                    .then_some(v)
            }
            _ => self.wide_uint().map(i128::from),
        }
    }

    /// The value of a non-negative integer as a `u64` (see [`HotVal::as_i128`]).
    pub fn as_u64(&self) -> Option<u64> {
        self.as_i128().and_then(|v| u64::try_from(v).ok())
    }

    /// Whether `self` is `other` itself (the same shared list, struct, string or tuple), or an
    /// equal plain value: cheap, and `false` only means "may differ".
    #[cfg(feature = "vm")]
    pub(crate) fn same_as(&self, other: &HotVal) -> bool {
        self.same_within(other, SAME_AS_DEPTH)
    }

    /// [`HotVal::same_as`], looking at most `depth` options or enum payloads deep (past it the
    /// answer is "may differ"), so it neither recurses deep on the native stack nor walks far.
    #[cfg(feature = "vm")]
    fn same_within(&self, other: &HotVal, depth: u32) -> bool {
        let Some(depth) = depth.checked_sub(1) else {
            return false;
        };
        match (self, other) {
            (HotVal::List(a), HotVal::List(b)) => Rc::ptr_eq(a, b),
            (HotVal::Struct(a), HotVal::Struct(b)) => Rc::ptr_eq(a, b),
            (HotVal::Str(a), HotVal::Str(b)) => Rc::ptr_eq(a, b),
            (HotVal::Tuple(a), HotVal::Tuple(b)) => Rc::ptr_eq(a, b),
            (HotVal::Unit, HotVal::Unit) => true,
            (HotVal::Bool(a), HotVal::Bool(b)) => a == b,
            (HotVal::Int(a), HotVal::Int(b)) => a == b,
            (HotVal::Char(a), HotVal::Char(b)) => a == b,
            (HotVal::Float(a), HotVal::Float(b)) => a.to_bits() == b.to_bits(),
            (HotVal::Opt(a), HotVal::Opt(b)) => match (a, b) {
                (None, None) => true,
                (Some(a), Some(b)) => a.same_within(b, depth),
                _ => false,
            },
            (
                HotVal::Enum {
                    ty: ta,
                    variant: va,
                    fields: fa,
                },
                HotVal::Enum {
                    ty: tb,
                    variant: vb,
                    fields: fb,
                },
            ) => {
                ta == tb
                    && va == vb
                    && match (fa, fb) {
                        (EnumFields::Unit, EnumFields::Unit) => true,
                        (EnumFields::Tuple(a), EnumFields::Tuple(b)) => {
                            a.len() == b.len()
                                && a.iter().zip(b).all(|(x, y)| x.same_within(y, depth))
                        }
                        (EnumFields::Named(a), EnumFields::Named(b)) => {
                            a.len() == b.len()
                                && a.iter()
                                    .zip(b)
                                    .all(|((n, x), (m, y))| n == m && x.same_within(y, depth))
                        }
                        _ => false,
                    }
            }
            _ => false,
        }
    }

    pub(crate) fn int_value(&self) -> Option<i128> {
        match self {
            HotVal::Int(i) => Some(i128::from(*i)),
            _ => self.wide_uint().map(i128::from),
        }
    }

    /// Whether this is an integer of any width.
    pub(crate) fn is_int(&self) -> bool {
        matches!(self, HotVal::Int(_)) || self.wide_uint().is_some()
    }

    /// The value of an unsigned integer above `i64::MAX`.
    pub(crate) fn wide_uint(&self) -> Option<u64> {
        match self {
            HotVal::Opaque(o) => o.downcast_ref::<WideUint>().map(|w| w.0),
            _ => None,
        }
    }

    /// The text of a `Str`, `None` otherwise.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            HotVal::Str(s) => Some(s),
            _ => None,
        }
    }

    /// The value of a `Bool`.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            HotVal::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// The value of an `Int` (or a `Float` with no fraction). An integer above `i64::MAX` has
    /// no `i64` value: read it with [`HotVal::as_i128`] or [`HotVal::as_u64`].
    pub fn as_int(&self) -> Option<i64> {
        match self {
            HotVal::Int(i) => Some(*i),
            HotVal::Float(f) if f.fract() == 0.0 => Some(*f as i64),
            _ => None,
        }
    }

    /// The value of a `Float` or an `Int`.
    pub fn as_float(&self) -> Option<f64> {
        match self {
            HotVal::Float(f) => Some(*f),
            HotVal::Int(i) => Some(*i as f64),
            _ => self.wide_uint().map(|u| u as f64),
        }
    }

    /// A host value of type `T`, when this is one.
    pub fn downcast_opaque<T: Any>(&self) -> Option<&T> {
        match self {
            HotVal::Opaque(o) => o.downcast_ref::<T>(),
            _ => None,
        }
    }

    /// A field of a struct, or a named field of an enum variant.
    pub fn field(&self, name: &str) -> Option<&HotVal> {
        match self {
            HotVal::Struct(s) => s.fields.iter().find(|(n, _)| &**n == name).map(|(_, v)| v),
            HotVal::Enum {
                fields: EnumFields::Named(fields),
                ..
            } => fields.iter().find(|(n, _)| &**n == name).map(|(_, v)| v),
            HotVal::Tuple(items) => name.parse::<usize>().ok().and_then(|i| items.get(i)),
            HotVal::Enum {
                fields: EnumFields::Tuple(items),
                variant,
                ..
            } => tuple_index(variant, name).and_then(|i| items.get(i)),
            // The value in a `Some`, for the engine's own places (guest code cannot write this
            // name, so `opt.0` stays an error as in Rust).
            HotVal::Opt(Some(v)) if name == SOME_PAYLOAD => Some(v),
            _ => None,
        }
    }

    /// A mutable field of a struct (or tuple element), using copy-on-write for shared `Rc`s.
    pub fn field_mut(&mut self, name: &str) -> Option<&mut HotVal> {
        match self {
            HotVal::Struct(s) => Rc::make_mut(s)
                .fields
                .iter_mut()
                .find(|(n, _)| &**n == name)
                .map(|(_, v)| v),
            HotVal::Enum {
                fields: EnumFields::Named(fields),
                ..
            } => fields
                .iter_mut()
                .find(|(n, _)| &**n == name)
                .map(|(_, v)| v),
            HotVal::Tuple(items) => {
                let idx = name.parse::<usize>().ok()?;
                if idx >= items.len() {
                    return None;
                }
                if Rc::get_mut(items).is_none() {
                    *items = Rc::from(items.to_vec().into_boxed_slice());
                }
                Rc::get_mut(items).and_then(|slice| slice.get_mut(idx))
            }
            HotVal::Enum {
                fields: EnumFields::Tuple(items),
                variant,
                ..
            } => tuple_index(variant, name).and_then(|i| items.get_mut(i)),
            HotVal::Opt(Some(v)) if name == SOME_PAYLOAD => Some(v),
            _ => None,
        }
    }

    /// The name of the struct or enum type this value is of, when it is one (a tuple or unit
    /// struct is held as a variant of no enum, named after its type).
    #[cfg(feature = "vm")]
    pub(crate) fn type_name_declared(&self) -> Option<&str> {
        match self {
            HotVal::Struct(s) => Some(&s.name),
            HotVal::Enum { ty, .. } if !ty.is_empty() => Some(ty),
            HotVal::Enum { variant, .. } => Some(variant),
            _ => None,
        }
    }

    /// A short name of the value's kind, for messages.
    pub fn type_name(&self) -> &'static str {
        match self {
            HotVal::Unit => "()",
            HotVal::Bool(_) => "bool",
            HotVal::Int(_) => "integer",
            HotVal::Float(_) => "float",
            HotVal::Char(_) => "char",
            HotVal::Str(_) => "string",
            HotVal::List(_) => "list",
            HotVal::Tuple(_) => "tuple",
            HotVal::Opt(_) => "Option",
            HotVal::Struct { .. } => "struct",
            HotVal::Enum { .. } => "enum",
            HotVal::Opaque(_) if self.is_int() => "integer",
            HotVal::Opaque(_) => "host value",
        }
    }

    /// The text `{}` prints.
    ///
    /// Written without recursing on the native stack, so a deeply nested value does not
    /// overflow it; the text has no limit (the engine's own routes to text are bounded by
    /// `EvalLimits::max_string_bytes` and never call this).
    pub fn display(&self) -> String {
        let mut out = String::new();
        // Writing into a `String` cannot fail.
        let _ = crate::text::write_display(self, &mut crate::text::Unbounded(&mut out));
        out
    }

    /// The `{:#?}` text, with the standard library's builders (which indent nested values).
    fn fmt_pretty(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HotVal::List(items) => f.debug_list().entries(items.iter()).finish(),
            HotVal::Tuple(items) => {
                let mut t = f.debug_tuple("");
                for i in items.iter() {
                    t.field(i);
                }
                t.finish()
            }
            HotVal::Opt(Some(v)) => f.debug_tuple("Some").field(v).finish(),
            HotVal::Struct(_) if self.as_range().is_some() => {
                let (start, end, inclusive) = self.as_range().expect("checked above");
                let dots = if inclusive { "..=" } else { ".." };
                write!(f, "{start:#?}{dots}{end:#?}")
            }
            HotVal::Struct(st) => {
                let mut s = f.debug_struct(&st.name);
                for (n, v) in &st.fields {
                    s.field(n, v);
                }
                s.finish()
            }
            HotVal::Enum {
                variant,
                fields: EnumFields::Tuple(items),
                ..
            } => {
                let mut t = f.debug_tuple(variant);
                for i in items {
                    t.field(i);
                }
                t.finish()
            }
            HotVal::Enum {
                variant,
                fields: EnumFields::Named(named),
                ..
            } => {
                let mut s = f.debug_struct(variant);
                for (n, v) in named {
                    s.field(n, v);
                }
                s.finish()
            }
            scalar => crate::text::write_debug(scalar, &mut crate::text::Unbounded(f))
                .map_err(|_| fmt::Error),
        }
    }
}

impl fmt::Debug for HotVal {
    /// `{:?}` is written without recursing on the native stack (a deeply nested value does not
    /// overflow it); `{:#?}` indents nested values with the standard library's builders, which
    /// recurse once per level: the engine builds values at most `EvalLimits::max_value_depth`
    /// deep (128 by default), and `{:#?}` of one that deep is safe, but a host that builds a
    /// value thousands of levels deep itself should write it with `{:?}`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if f.alternate() {
            return self.fmt_pretty(f);
        }
        crate::text::write_debug(self, &mut crate::text::Unbounded(f)).map_err(|_| fmt::Error)
    }
}

/// Compares lists, tuples, options, structs and enums part by part without recursing on the
/// native stack, so values nested thousands deep compare without overflowing it. Two references
/// to one list, tuple or struct are equal without comparing their parts.
impl PartialEq for HotVal {
    fn eq(&self, other: &Self) -> bool {
        let mut budget = crate::deep::UNLIMITED;
        crate::deep::eq(self, other, &mut budget).unwrap_or(false)
    }
}

/// Numbers compare by value, strings, chars and bools as Rust's do, lists and tuples
/// lexicographically and `None` before `Some`; anything else is unordered. Walked without
/// recursing on the native stack.
impl PartialOrd for HotVal {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        let mut budget = crate::deep::UNLIMITED;
        crate::deep::partial_cmp(self, other, &mut budget).unwrap_or(None)
    }
}

/// An unsigned integer above `i64::MAX`, which [`HotVal::Int`] cannot hold. It travels as
/// [`HotVal::Opaque`] (so `HotVal` keeps its variants); [`HotVal::from_u64`] builds it and every
/// integer operation of the engine reads it as its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WideUint(u64);

/// A host value carried through the interpreter without being looked into: an `Rc<dyn Any>`
/// with the value's type name for messages.
#[derive(Clone)]
pub struct OpaqueVal {
    value: Rc<dyn Any>,
    type_name: &'static str,
    clone_fn: fn(&dyn Any) -> Rc<dyn Any>,
    /// How the value writes itself for `{:?}` (`false`) and `{}` (`true`), when it can.
    fmt_fn: Option<FmtFn>,
}

type FmtFn = fn(&dyn Any, bool, &mut fmt::Formatter<'_>) -> fmt::Result;

/// An opaque value written with its own `Debug` (`{:?}`) or `Display` (`{}`).
pub(crate) struct OpaqueText<'a>(pub &'a OpaqueVal, pub bool);

impl fmt::Display for OpaqueText<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0.fmt_fn {
            Some(write) => write(&*self.0.value, self.1, f),
            None => write!(f, "<{}>", self.0.type_name),
        }
    }
}

impl OpaqueVal {
    /// Wraps a host value.
    pub fn new<T: Any + Clone>(v: T) -> Self {
        fn clone_it<T: Any + Clone>(v: &dyn Any) -> Rc<dyn Any> {
            Rc::new(
                v.downcast_ref::<T>()
                    .expect("an opaque value clones as its own type")
                    .clone(),
            )
        }
        OpaqueVal {
            value: Rc::new(v),
            type_name: std::any::type_name::<T>(),
            clone_fn: clone_it::<T>,
            fmt_fn: None,
        }
    }

    /// Wraps a host value that guest code prints with its `Debug`: `{:?}` (and `{}`, as for
    /// any compound value) writes what the compiled code writes, where an [`OpaqueVal::new`]
    /// value prints as `<type name>`.
    pub fn with_debug<T: Any + Clone + fmt::Debug>(v: T) -> Self {
        fn write<T: Any + fmt::Debug>(
            v: &dyn Any,
            _display: bool,
            f: &mut fmt::Formatter<'_>,
        ) -> fmt::Result {
            match v.downcast_ref::<T>() {
                Some(v) => fmt::Debug::fmt(v, f),
                None => Ok(()),
            }
        }
        OpaqueVal {
            fmt_fn: Some(write::<T>),
            ..OpaqueVal::new(v)
        }
    }

    /// Wraps a host value that guest code prints with its `Debug` (`{:?}`) and its `Display`
    /// (`{}`).
    pub fn with_display<T: Any + Clone + fmt::Debug + fmt::Display>(v: T) -> Self {
        fn write<T: Any + fmt::Debug + fmt::Display>(
            v: &dyn Any,
            display: bool,
            f: &mut fmt::Formatter<'_>,
        ) -> fmt::Result {
            match v.downcast_ref::<T>() {
                Some(v) if display => fmt::Display::fmt(v, f),
                Some(v) => fmt::Debug::fmt(v, f),
                None => Ok(()),
            }
        }
        OpaqueVal {
            fmt_fn: Some(write::<T>),
            ..OpaqueVal::new(v)
        }
    }

    /// Whether the value prints with its own `Debug` ([`OpaqueVal::with_debug`]).
    pub fn has_debug(&self) -> bool {
        self.fmt_fn.is_some()
    }

    /// The value, when it is a `T`.
    pub fn downcast_ref<T: Any>(&self) -> Option<&T> {
        self.value.downcast_ref::<T>()
    }

    /// An owned copy of the value, when it is a `T`.
    pub fn downcast<T: Any + Clone>(&self) -> Option<T> {
        self.downcast_ref::<T>().cloned()
    }

    /// The `TypeId` of the value inside.
    pub fn value_type_id(&self) -> std::any::TypeId {
        (*self.value).type_id()
    }

    /// The full Rust type name of the value.
    pub fn type_name(&self) -> &'static str {
        self.type_name
    }

    /// The type name without its module path (`gpui::Hsla` is `Hsla`).
    pub fn short_type_name(&self) -> &'static str {
        let base = self.type_name.split('<').next().unwrap_or(self.type_name);
        base.rsplit("::").next().unwrap_or(base)
    }

    /// Whether two opaque values are the same allocation.
    pub fn same(&self, other: &OpaqueVal) -> bool {
        Rc::ptr_eq(&self.value, &other.value)
    }

    /// A deep copy (a new allocation holding a clone of the value).
    pub fn deep_clone(&self) -> OpaqueVal {
        OpaqueVal {
            value: (self.clone_fn)(&*self.value),
            type_name: self.type_name,
            clone_fn: self.clone_fn,
            fmt_fn: self.fmt_fn,
        }
    }
}

/// The member name the engine reads the value in a `Some` by (`HotVal::field`); not one
/// guest code can write.
pub(crate) const SOME_PAYLOAD: &str = "Some.0";

/// The element `name` reads of a tuple variant: a position, or [`SOME_PAYLOAD`] on a variant
/// named `Some` (a `Some(x)` pattern of the engine's reads it so, whatever enum it is of).
fn tuple_index(variant: &str, name: &str) -> Option<usize> {
    if name == SOME_PAYLOAD {
        return (variant == "Some").then_some(0);
    }
    name.parse().ok()
}

/// A Rust value an interpreted view can read: props structs, their fields, keyed state.
///
/// Implemented for the primitive types, strings, `Vec`, `Option`, tuples and smart pointers,
/// and by `#[derive(HotValue)]` for structs and enums. Fields whose type does not implement it
/// are carried as [`HotVal::Opaque`] by the derive (when they are `Clone`).
pub trait HotValue {
    /// The value as the interpreter sees it.
    fn to_hot(&self) -> HotVal;

    /// The Rust value back from an interpreted one (an action, keyed state read back).
    fn from_hot(v: &HotVal) -> Option<Self>
    where
        Self: Sized,
    {
        let _ = v;
        None
    }
}

/// An action enum a view emits through a [`crate::HotCallback`]: built by interpreted code as
/// `Action::Variant(..)` and converted back to the Rust enum. `#[derive(HotAction)]` writes it.
pub trait HotAction: Sized {
    /// The Rust action from an interpreted value; `None` when the variant or a field does not fit.
    fn from_hot_action(v: &HotVal) -> Option<Self>;

    /// The interpreted value of the action.
    fn to_hot_action(&self) -> HotVal;
}

macro_rules! int_value {
    ($($t:ty),*) => {$(
        impl HotValue for $t {
            fn to_hot(&self) -> HotVal {
                HotVal::Int(*self as i64)
            }
            fn from_hot(v: &HotVal) -> Option<Self> {
                v.as_int().and_then(|i| <$t>::try_from(i).ok())
            }
        }
    )*};
}
int_value!(i8, i16, i32, i64, isize, u8, u16, u32);

macro_rules! wide_int_value {
    ($($t:ty),*) => {$(
        impl HotValue for $t {
            fn to_hot(&self) -> HotVal {
                HotVal::from_i128(*self as i128)
                    .expect("a value of a type of at most 64 bits fits the engine's integers")
            }
            fn from_hot(v: &HotVal) -> Option<Self> {
                v.as_i128().and_then(|i| <$t>::try_from(i).ok())
            }
        }
    )*};
}
wide_int_value!(u64, usize);

impl HotValue for f32 {
    fn to_hot(&self) -> HotVal {
        HotVal::Float(*self as f64)
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        v.as_float().map(|f| f as f32)
    }
}

impl HotValue for f64 {
    fn to_hot(&self) -> HotVal {
        HotVal::Float(*self)
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        v.as_float()
    }
}

impl HotValue for bool {
    fn to_hot(&self) -> HotVal {
        HotVal::Bool(*self)
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        v.as_bool()
    }
}

impl HotValue for char {
    fn to_hot(&self) -> HotVal {
        HotVal::Char(*self)
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        match v {
            HotVal::Char(c) => Some(*c),
            _ => None,
        }
    }
}

impl HotValue for () {
    fn to_hot(&self) -> HotVal {
        HotVal::Unit
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        matches!(v, HotVal::Unit).then_some(())
    }
}

impl HotValue for String {
    fn to_hot(&self) -> HotVal {
        HotVal::str(self)
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        match v {
            HotVal::Str(s) => Some(s.to_string()),
            HotVal::Char(c) => Some(c.to_string()),
            _ => None,
        }
    }
}

impl HotValue for str {
    fn to_hot(&self) -> HotVal {
        HotVal::str(self)
    }
}

impl HotValue for Rc<str> {
    fn to_hot(&self) -> HotVal {
        HotVal::Str(self.clone())
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        match v {
            HotVal::Str(s) => Some(s.clone()),
            _ => None,
        }
    }
}

impl HotValue for Arc<str> {
    fn to_hot(&self) -> HotVal {
        HotVal::str(&**self)
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        v.as_str().map(Arc::from)
    }
}

impl HotValue for PathBuf {
    fn to_hot(&self) -> HotVal {
        HotVal::str(self.to_string_lossy())
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        v.as_str().map(PathBuf::from)
    }
}

impl HotValue for HotVal {
    fn to_hot(&self) -> HotVal {
        self.clone()
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        Some(v.clone())
    }
}

impl<T: HotValue + ?Sized> HotValue for &T {
    fn to_hot(&self) -> HotVal {
        (**self).to_hot()
    }
}

impl<T: HotValue + ?Sized> HotValue for &mut T {
    fn to_hot(&self) -> HotVal {
        (**self).to_hot()
    }
}

impl<T: HotValue> HotValue for Box<T> {
    fn to_hot(&self) -> HotVal {
        (**self).to_hot()
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        T::from_hot(v).map(Box::new)
    }
}

impl<T: HotValue> HotValue for Rc<T> {
    fn to_hot(&self) -> HotVal {
        (**self).to_hot()
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        T::from_hot(v).map(Rc::new)
    }
}

impl<T: HotValue> HotValue for Arc<T> {
    fn to_hot(&self) -> HotVal {
        (**self).to_hot()
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        T::from_hot(v).map(Arc::new)
    }
}

impl<T: HotValue> HotValue for Option<T> {
    fn to_hot(&self) -> HotVal {
        HotVal::Opt(self.as_ref().map(|v| Box::new(v.to_hot())))
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        match v {
            HotVal::Opt(None) => Some(None),
            HotVal::Opt(Some(inner)) => T::from_hot(inner).map(Some),
            _ => None,
        }
    }
}

impl<T: HotValue, E: HotValue> HotValue for Result<T, E> {
    fn to_hot(&self) -> HotVal {
        match self {
            Ok(v) => HotVal::Enum {
                ty: Rc::from("Result"),
                variant: Rc::from("Ok"),
                fields: EnumFields::Tuple(vec![v.to_hot()]),
            },
            Err(e) => HotVal::Enum {
                ty: Rc::from("Result"),
                variant: Rc::from("Err"),
                fields: EnumFields::Tuple(vec![e.to_hot()]),
            },
        }
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        match v {
            HotVal::Enum {
                variant,
                fields: EnumFields::Tuple(items),
                ..
            } if &**variant == "Ok" => Some(Ok(T::from_hot(items.first()?)?)),
            HotVal::Enum {
                variant,
                fields: EnumFields::Tuple(items),
                ..
            } if &**variant == "Err" => Some(Err(E::from_hot(items.first()?)?)),
            _ => None,
        }
    }
}

impl<T: HotValue> HotValue for Vec<T> {
    fn to_hot(&self) -> HotVal {
        HotVal::list(self.iter().map(HotValue::to_hot).collect())
    }
    fn from_hot(v: &HotVal) -> Option<Self> {
        match v {
            HotVal::List(items) => items.iter().map(T::from_hot).collect(),
            _ => None,
        }
    }
}

impl<T: HotValue> HotValue for [T] {
    fn to_hot(&self) -> HotVal {
        HotVal::list(self.iter().map(HotValue::to_hot).collect())
    }
}

impl<T: HotValue, const N: usize> HotValue for [T; N] {
    fn to_hot(&self) -> HotVal {
        HotVal::list(self.iter().map(HotValue::to_hot).collect())
    }
    /// A list of exactly `N` elements.
    fn from_hot(v: &HotVal) -> Option<Self> {
        match v {
            HotVal::List(items) if items.len() == N => {
                let items: Vec<T> = items.iter().map(T::from_hot).collect::<Option<_>>()?;
                items.try_into().ok()
            }
            _ => None,
        }
    }
}

macro_rules! tuple_value {
    ($($name:ident $idx:tt),+) => {
        impl<$($name: HotValue),+> HotValue for ($($name,)+) {
            fn to_hot(&self) -> HotVal {
                HotVal::tuple(vec![$(self.$idx.to_hot()),+])
            }
            fn from_hot(v: &HotVal) -> Option<Self> {
                match v {
                    HotVal::Tuple(items) if items.len() == [$($idx),+].len() => {
                        Some(($($name::from_hot(items.get($idx)?)?,)+))
                    }
                    _ => None,
                }
            }
        }
    };
}
tuple_value!(A 0);
tuple_value!(A 0, B 1);
tuple_value!(A 0, B 1, C 2);
tuple_value!(A 0, B 1, C 2, D 3);
tuple_value!(A 0, B 1, C 2, D 3, E 4);

/// Autoref-specialization helpers `#[derive(HotValue)]` and `#[derive(HotAction)]` expand to:
/// a field converts through [`HotValue`] when its type implements it, else through `AsRef<str>`
/// (so `SharedString` and other string types read as text with no dependency on their crate),
/// else as an [`OpaqueVal`] (any `Clone` type: colors, lengths, icons).
#[doc(hidden)]
pub mod spec {
    use super::*;
    use std::marker::PhantomData;

    /// Wraps a field reference for the conversion.
    pub struct HotWrap<'a, T: ?Sized>(pub &'a T);

    /// First choice: the type implements [`HotValue`].
    pub trait ViaHotValue {
        /// The interpreted value.
        fn __hot_to(&self) -> HotVal;
    }
    impl<T: HotValue + ?Sized> ViaHotValue for &&HotWrap<'_, T> {
        fn __hot_to(&self) -> HotVal {
            self.0.to_hot()
        }
    }

    /// Second choice: the type reads as text.
    pub trait ViaAsRefStr {
        /// The interpreted value.
        fn __hot_to(&self) -> HotVal;
    }
    impl<T: AsRef<str> + ?Sized> ViaAsRefStr for &HotWrap<'_, T> {
        fn __hot_to(&self) -> HotVal {
            HotVal::str(self.0.as_ref())
        }
    }

    /// Last choice: an opaque host value.
    pub trait ViaOpaque {
        /// The interpreted value.
        fn __hot_to(&self) -> HotVal;
    }
    impl<T: Any + Clone> ViaOpaque for HotWrap<'_, T> {
        fn __hot_to(&self) -> HotVal {
            HotVal::opaque(self.0.clone())
        }
    }

    /// `{}` of `v` for a backend that turns data into text (a child element made from a value):
    /// the text, or the string-limit message when it would be longer than the string limit of
    /// the run going on on this thread (`EvalLimits::max_string_bytes`; its default outside a
    /// run), or than what is left of the text that run may hand to the host in all (its
    /// `EvalLimits::max_heap_bytes`; unbounded outside a run). The text is refused before it
    /// is built, so a value with shared references cannot make it huge, and a run cannot hand
    /// over one string once per operation. Used by the code `bind_gpui!` generates.
    pub fn display_within_limit(v: &HotVal) -> Result<String, String> {
        crate::text::display_within_limit(v)
    }

    /// Names a field type for the conversion back from [`HotVal`].
    pub struct HotTy<T>(pub PhantomData<T>);

    impl<T> HotTy<T> {
        /// The marker for `T`.
        pub fn new() -> Self {
            HotTy(PhantomData)
        }
    }

    impl<T> Default for HotTy<T> {
        fn default() -> Self {
            Self::new()
        }
    }

    /// First choice back: the type implements [`HotValue`].
    pub trait FromViaHotValue<T> {
        /// The Rust value.
        fn __hot_from(&self, v: &HotVal) -> Option<T>;
    }
    impl<T: HotValue> FromViaHotValue<T> for &&HotTy<T> {
        fn __hot_from(&self, v: &HotVal) -> Option<T> {
            T::from_hot(v)
        }
    }

    /// Second choice back: the type is built from text.
    pub trait FromViaStr<T> {
        /// The Rust value.
        fn __hot_from(&self, v: &HotVal) -> Option<T>;
    }
    impl<T: From<String>> FromViaStr<T> for &HotTy<T> {
        fn __hot_from(&self, v: &HotVal) -> Option<T> {
            v.as_str().map(|s| T::from(s.to_string()))
        }
    }

    /// Last choice back: the value is an opaque host value of the type.
    pub trait FromViaOpaque<T> {
        /// The Rust value.
        fn __hot_from(&self, v: &HotVal) -> Option<T>;
    }
    impl<T: Any + Clone> FromViaOpaque<T> for HotTy<T> {
        fn __hot_from(&self, v: &HotVal) -> Option<T> {
            v.downcast_opaque::<T>().cloned()
        }
    }
}

/// The key of a piece of keyed local state an interpreted view keeps across frames and reloads
/// (`window.use_keyed_state("clicks", cx, |_, _| 0)`), as a backend stores it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LocalStateHandle {
    /// The key the view gave.
    pub key: Rc<str>,
}

impl LocalStateHandle {
    /// The handle for `key`.
    pub fn new(key: &str) -> Self {
        LocalStateHandle { key: Rc::from(key) }
    }

    /// The key a backend stores the state under: prefixed so interpreted state never shares a
    /// slot (and a type) with the compiled function's own keyed state.
    pub fn storage_key(&self) -> String {
        format!("hot-ui:{}", self.key)
    }
}

#[cfg(test)]
mod tests {
    use super::spec::*;
    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    struct Color(u32);

    struct Shared(String);
    impl AsRef<str> for Shared {
        fn as_ref(&self) -> &str {
            &self.0
        }
    }

    #[test]
    fn primitives_round_trip() {
        assert_eq!(i32::from_hot(&5i32.to_hot()), Some(5));
        assert_eq!(f32::from_hot(&1.5f32.to_hot()), Some(1.5));
        assert_eq!(
            Option::<String>::from_hot(&Some("a".to_string()).to_hot()),
            Some(Some("a".to_string()))
        );
        assert_eq!(
            Vec::<u8>::from_hot(&vec![1u8, 2].to_hot()),
            Some(vec![1, 2])
        );
        assert_eq!(
            <(bool, i64)>::from_hot(&(true, 3i64).to_hot()),
            Some((true, 3))
        );
        assert_eq!(u8::from_hot(&HotVal::Int(300)), None);
    }

    #[test]
    #[allow(clippy::needless_borrow)]
    fn autoref_specialization_picks_the_best_conversion() {
        let n = 4i32;
        assert_eq!((&&&HotWrap(&n)).__hot_to(), HotVal::Int(4));
        let s = Shared("hi".into());
        assert_eq!((&&&HotWrap(&s)).__hot_to(), HotVal::str("hi"));
        let c = Color(7);
        let v = (&&&HotWrap(&c)).__hot_to();
        assert_eq!(v.downcast_opaque::<Color>(), Some(&Color(7)));
        assert!(v.type_name() == "host value");
        let back: Option<Color> = (&&&HotTy::<Color>::new()).__hot_from(&v);
        assert_eq!(back, Some(Color(7)));
        let back: Option<i32> = (&&&HotTy::<i32>::new()).__hot_from(&HotVal::Int(2));
        assert_eq!(back, Some(2));
    }

    #[test]
    fn fields_and_display() {
        let mut v = HotVal::new_struct(
            "P",
            vec![
                ("title".into(), HotVal::str("x")),
                ("n".into(), HotVal::Int(2)),
            ],
        );
        let shared = v.clone();
        assert_eq!(v.field("title"), Some(&HotVal::str("x")));
        // Copy-on-write mutation does not affect the shared clone.
        *v.field_mut("n").unwrap() = HotVal::Int(9);
        assert_eq!(v.field("n"), Some(&HotVal::Int(9)));
        assert_eq!(shared.field("n"), Some(&HotVal::Int(2)));
        assert_eq!(HotVal::Float(2.0).display(), "2");
        assert_eq!(HotVal::Float(2.5).display(), "2.5");
        assert_eq!(format!("{:?}", HotVal::some(HotVal::Int(1))), "Some(1)");
        assert_eq!(
            HotVal::unit_variant("Mode", "Hub"),
            HotVal::unit_variant("", "Hub")
        );
    }
}
