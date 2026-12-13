//! The wire codec (`wire` feature): values of types declared in interpreted code to and from
//! [postcard](https://docs.rs/postcard) bytes and JSON, driven by the declarations in a
//! [`TypeRegistry`].
//!
//! The output is what a compiled `#[derive(Serialize, Deserialize)]` type of the same
//! declaration produces, byte for byte: a server written in compiled Rust and a module running
//! on the VM can exchange values without either side knowing the other is not compiled. The
//! encoding follows each field's declared type exactly (`u8` is one raw byte, `u16` a varint,
//! `i32` a zig-zag varint, `f32` four little-endian bytes, `char` a UTF-8 string, tuples and
//! arrays carry no length, enum variants are their index as a `u32` varint, and so on).
//!
//! How values look on the interpreted side:
//!
//! | Declared type | [`HotVal`] |
//! | --- | --- |
//! | integers of any width | `Int`; a `u64`, `usize` or `u128` above `i64::MAX` is the integer [`HotVal::from_u64`] builds (read it with [`HotVal::as_u64`]) |
//! | `f32`, `f64` | `Float` |
//! | `String`, `&str`, `Rc<str>` .. | `Str` |
//! | `Vec<T>`, `[T; N]` | `List` |
//! | `HashMap<K, V>`, `BTreeMap<K, V>` | `List` of `(key, value)` tuples (a `BTreeMap` in key order) |
//! | `Option<T>` | `Opt` |
//! | `Box<T>`, `Rc<T>`, `Arc<T>` | the value itself |
//! | `Result<T, E>` | `Enum` `Ok(..)` / `Err(..)` |
//! | a struct with named fields | `Struct` |
//! | a tuple struct, a unit struct, an enum | `Enum` (as the VM builds them) |
//!
//! Interpreted integers run from `i64::MIN` to `u64::MAX`: a `u128` or `i128` value outside that
//! range in the input is an error, not a wrapped value.
//!
//! Decoding reads untrusted input: every failure is a [`WireError`], never a panic, and
//! [`WireLimits`] bounds the input size, the nesting depth, each collection's length and the
//! number of values built, each checked before anything is allocated for it.
//!
//! `#[serde(..)]` attributes on the declarations are honoured where they can be reproduced
//! exactly (see [`crate::types::SerdeAttrs`]); a type carrying any other `serde` attribute
//! cannot be encoded or decoded, and [`declaration_diagnostics`] reports each such attribute
//! with its place in the source as soon as the module is declared.
//!
//! ```
//! use hot_ui::wire::{decode_postcard, encode_json, encode_postcard, WireLimits};
//! use hot_ui::{EvalLimits, HotEngine};
//!
//! let mut engine = HotEngine::new(EvalLimits::DEFAULT);
//! engine
//!     .upsert_module("orders", "pub struct Line { pub sku: String, pub qty: u16 }")
//!     .unwrap();
//! engine.with_types(|reg| {
//!     let id = reg.lookup("orders", "Line").unwrap();
//!     // What postcard writes for `Line { sku: "abc".into(), qty: 300 }`.
//!     let bytes = [3, b'a', b'b', b'c', 0xAC, 0x02];
//!     let line = decode_postcard(reg, id, &bytes, &WireLimits::default()).unwrap();
//!     assert_eq!(line.field("qty").and_then(|q| q.as_int()), Some(300));
//!     assert_eq!(encode_postcard(reg, id, &line).unwrap(), bytes);
//!     assert_eq!(encode_json(reg, id, &line).unwrap(), r#"{"sku":"abc","qty":300}"#);
//! });
//! ```

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;

use serde::de::{self, DeserializeSeed, Deserializer, EnumAccess, MapAccess, SeqAccess};
use serde::de::{VariantAccess, Visitor};
use serde::ser::{self, Serialize, SerializeMap, SerializeSeq, SerializeTuple, Serializer};

use crate::diag::HotDiagnostic;
use crate::serde_attrs::{RenameRule, SerdeField};
use crate::types::{
    FieldDef, FieldsDef, TypeDef, TypeHint, TypeId, TypeKind, TypeRef, TypeRegistry,
};
use crate::value::{EnumFields, HotVal, StructVal};

/// Bounds on what one decode may read and build. Decoding checks each before it allocates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct WireLimits {
    /// Bytes of input (postcard bytes or JSON text). Default: 16 MiB.
    pub max_bytes: usize,
    /// Nesting of lists, maps, tuples, options, structs and enum payloads. Default: 64.
    pub max_depth: u32,
    /// Items of one list or entries of one map, checked against the length prefix before any
    /// item is read. Default: 65,536.
    pub max_collection_len: usize,
    /// Values built in all (every item, entry, field and payload counts one), so items that
    /// take no bytes (`Vec<()>`) cannot build more than this. Default: 1,048,576.
    pub max_values: usize,
}

impl WireLimits {
    /// The defaults: 16 MiB of input, depth 64, 65,536 items per collection, 1,048,576 values.
    pub const DEFAULT: WireLimits = WireLimits {
        max_bytes: 16 * 1024 * 1024,
        max_depth: 64,
        max_collection_len: 65_536,
        max_values: 1 << 20,
    };

    /// These limits with `max_bytes` set.
    pub const fn with_max_bytes(mut self, n: usize) -> Self {
        self.max_bytes = n;
        self
    }

    /// These limits with `max_depth` set.
    pub const fn with_max_depth(mut self, n: u32) -> Self {
        self.max_depth = n;
        self
    }

    /// These limits with `max_collection_len` set.
    pub const fn with_max_collection_len(mut self, n: usize) -> Self {
        self.max_collection_len = n;
        self
    }

    /// These limits with `max_values` set.
    pub const fn with_max_values(mut self, n: usize) -> Self {
        self.max_values = n;
        self
    }
}

impl Default for WireLimits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Why a value could not be encoded or decoded.
///
/// `path` fields say where in the value it happened (`Order.lines[2].qty`).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WireError {
    /// The value does not have the shape its declared type asks for.
    Mismatch {
        /// Where.
        path: String,
        /// What the declaration asks for.
        expected: String,
        /// What was there.
        found: String,
    },
    /// An integer does not fit its declared type (or, for `u128`/`i128`, the 64 bits
    /// interpreted integers hold).
    OutOfRange {
        /// Where.
        path: String,
        /// The declared type.
        ty: String,
        /// The value.
        value: String,
    },
    /// A type the codec cannot encode: not declared in the module, a generic parameter, or a
    /// host type.
    UnknownType {
        /// Where.
        path: String,
        /// The type as written.
        ty: String,
    },
    /// The type carries a `#[serde(..)]` attribute the codec does not reproduce.
    UnsupportedAttribute {
        /// The type.
        ty: String,
        /// The attribute as written.
        attr: String,
        /// Why it is not supported.
        reason: String,
        /// The source file of the declaring module.
        file: PathBuf,
        /// 1-based line.
        line: u32,
        /// 1-based column.
        col: u32,
    },
    /// The input is not a valid encoding of the type (truncated, a bad tag, bad UTF-8, an
    /// unknown variant, a missing field ...).
    Malformed {
        /// Where.
        path: String,
        /// What was wrong.
        message: String,
    },
    /// Input left over after the value.
    TrailingBytes {
        /// How many bytes.
        count: usize,
    },
    /// A [`WireLimits`] bound was reached.
    LimitExceeded {
        /// Where.
        path: String,
        /// Which limit (`max_bytes`, `max_depth`, `max_collection_len`, `max_values`).
        limit: &'static str,
        /// Its value.
        max: usize,
        /// What the input asked for, when known.
        requested: Option<u128>,
    },
}

impl WireError {
    fn set_path(&mut self, p: String) {
        match self {
            WireError::Mismatch { path, .. }
            | WireError::OutOfRange { path, .. }
            | WireError::UnknownType { path, .. }
            | WireError::Malformed { path, .. }
            | WireError::LimitExceeded { path, .. } => *path = p,
            WireError::UnsupportedAttribute { .. } | WireError::TrailingBytes { .. } => {}
        }
    }

    /// The error as a diagnostic (with the attribute's place for
    /// [`WireError::UnsupportedAttribute`]; at `module.rs:1:1` otherwise).
    pub fn to_diagnostic(&self, module: &str) -> HotDiagnostic {
        match self {
            WireError::UnsupportedAttribute {
                file, line, col, ..
            } => HotDiagnostic {
                file: file.clone(),
                line: *line,
                col: *col,
                message: self.to_string(),
                hint: None,
            },
            _ => HotDiagnostic {
                file: module_file(module),
                line: 1,
                col: 1,
                message: self.to_string(),
                hint: None,
            },
        }
    }
}

fn at(path: &str) -> String {
    if path.is_empty() {
        String::new()
    } else {
        format!("at `{path}`: ")
    }
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WireError::Mismatch {
                path,
                expected,
                found,
            } => write!(f, "{}expected {expected}, found {found}", at(path)),
            WireError::OutOfRange { path, ty, value } => {
                write!(f, "{}{value} does not fit `{ty}`", at(path))?;
                if ty == "u128" || ty == "i128" {
                    write!(
                        f,
                        " in the 64 bits interpreted integers hold (from `i64::MIN` to `u64::MAX`)"
                    )?;
                }
                Ok(())
            }
            WireError::UnknownType { path, ty } => write!(
                f,
                "{}`{ty}` is not a type the wire codec can encode (declare it in the module; \
                 generic parameters and host types are not supported)",
                at(path)
            ),
            WireError::UnsupportedAttribute {
                ty,
                attr,
                reason,
                file,
                line,
                col,
            } => write!(
                f,
                "{}:{line}:{col}: `{attr}` on `{ty}` is not supported by the wire codec ({reason})",
                file.display()
            ),
            WireError::Malformed { path, message } => write!(f, "{}{message}", at(path)),
            WireError::TrailingBytes { count } => {
                write!(f, "{count} bytes left over after the value")
            }
            WireError::LimitExceeded {
                path,
                limit,
                max,
                requested,
            } => {
                write!(f, "{}`{limit}` ({max}) exceeded", at(path))?;
                if let Some(r) = requested {
                    write!(f, ": the input asks for {r}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for WireError {}

/// The type a value is encoded as: a declared struct or enum, or any type as written in a
/// module (`Vec<Order>`, `Option<u8>`).
#[derive(Clone, Copy, Debug)]
pub enum WireType<'a> {
    /// A struct or enum version of the registry.
    Declared(TypeId),
    /// A type as written, with its names resolved in `module`.
    Hint {
        /// The module whose declarations and aliases the names refer to.
        module: &'a str,
        /// The type.
        hint: &'a TypeHint,
    },
}

impl From<TypeId> for WireType<'_> {
    fn from(id: TypeId) -> Self {
        WireType::Declared(id)
    }
}

/// Encodes `value` as postcard bytes for type `ty`.
pub fn encode_postcard<'a>(
    reg: &TypeRegistry,
    ty: impl Into<WireType<'a>>,
    value: &HotVal,
) -> Result<Vec<u8>, WireError> {
    let cx = Cx::new(reg, Format::Postcard, WireLimits::DEFAULT);
    let node = cx.root(ty.into())?;
    let enc = Enc {
        cx: &cx,
        node,
        val: value,
        depth: 0,
    };
    postcard::to_allocvec(&enc).map_err(|e| cx.error(e.to_string()))
}

/// Encodes `value` as JSON text for type `ty`: the text `serde_json::to_string` gives for the
/// compiled type.
pub fn encode_json<'a>(
    reg: &TypeRegistry,
    ty: impl Into<WireType<'a>>,
    value: &HotVal,
) -> Result<String, WireError> {
    let cx = Cx::new(reg, Format::Json, WireLimits::DEFAULT);
    let node = cx.root(ty.into())?;
    let enc = Enc {
        cx: &cx,
        node,
        val: value,
        depth: 0,
    };
    serde_json::to_string(&enc).map_err(|e| cx.error(e.to_string()))
}

/// Decodes postcard `bytes` as a value of type `ty`. The whole input must be one value.
pub fn decode_postcard<'a>(
    reg: &TypeRegistry,
    ty: impl Into<WireType<'a>>,
    bytes: &[u8],
    limits: &WireLimits,
) -> Result<HotVal, WireError> {
    check_size(bytes.len(), limits)?;
    let cx = Cx::new(reg, Format::Postcard, *limits);
    let node = cx.root(ty.into())?;
    let mut de = postcard::Deserializer::from_bytes(bytes);
    let v = Dec {
        cx: &cx,
        node,
        depth: 0,
    }
    .deserialize(&mut de)
    .map_err(|e| cx.error(e.to_string()))?;
    let rest = de.finalize().map_err(|e| cx.error(e.to_string()))?;
    if !rest.is_empty() {
        return Err(WireError::TrailingBytes { count: rest.len() });
    }
    Ok(v)
}

/// Decodes JSON `text` as a value of type `ty`, accepting what `serde_json` accepts for the
/// compiled type (fields in any order, unknown fields skipped unless `deny_unknown_fields`, a
/// missing `Option` field as `None`).
pub fn decode_json<'a>(
    reg: &TypeRegistry,
    ty: impl Into<WireType<'a>>,
    text: &str,
    limits: &WireLimits,
) -> Result<HotVal, WireError> {
    check_size(text.len(), limits)?;
    let cx = Cx::new(reg, Format::Json, *limits);
    let node = cx.root(ty.into())?;
    let mut de = serde_json::Deserializer::from_str(text);
    let v = Dec {
        cx: &cx,
        node,
        depth: 0,
    }
    .deserialize(&mut de)
    .map_err(|e| cx.error(e.to_string()))?;
    de.end().map_err(|e| WireError::Malformed {
        path: String::new(),
        message: e.to_string(),
    })?;
    Ok(v)
}

/// The `#[serde(..)]` attributes of the types `module` declares now that the codec does not
/// reproduce, one diagnostic each, at the attribute. Empty when every type of the module can
/// be encoded as declared.
pub fn declaration_diagnostics(reg: &TypeRegistry, module: &str) -> Vec<HotDiagnostic> {
    let mut names = reg.names_in(module);
    names.sort();
    names
        .iter()
        .filter_map(|n| reg.lookup(module, n))
        .filter_map(|id| reg.get(id))
        .flat_map(|def| unsupported_errors(def).into_iter())
        .map(|e| e.to_diagnostic(module))
        .collect()
}

fn check_size(len: usize, limits: &WireLimits) -> Result<(), WireError> {
    if len > limits.max_bytes {
        return Err(WireError::LimitExceeded {
            path: String::new(),
            limit: "max_bytes",
            max: limits.max_bytes,
            requested: Some(len as u128),
        });
    }
    Ok(())
}

/// The source file of `module`: the module name for a watched file, `<name>.rs` for a module
/// of an embedded engine.
fn module_file(module: &str) -> PathBuf {
    if module.ends_with(".rs") {
        PathBuf::from(module)
    } else {
        PathBuf::from(format!("{module}.rs"))
    }
}

fn unsupported_errors(def: &TypeDef) -> Vec<WireError> {
    def.serde
        .unsupported()
        .iter()
        .map(|u| WireError::UnsupportedAttribute {
            ty: def.name.to_string(),
            attr: u.attr.clone(),
            reason: u.reason.clone(),
            file: module_file(&def.module),
            line: u.span.line,
            col: u.span.col,
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Postcard,
    Json,
}

/// The state of one encode or decode: the first error with its path, and the value count.
struct Cx<'a> {
    reg: &'a TypeRegistry,
    fmt: Format,
    limits: WireLimits,
    err: RefCell<Option<WireError>>,
    /// Path segments, innermost first, pushed while an error unwinds.
    path: RefCell<Vec<String>>,
    values: Cell<usize>,
}

impl<'a> Cx<'a> {
    fn new(reg: &'a TypeRegistry, fmt: Format, limits: WireLimits) -> Self {
        Cx {
            reg,
            fmt,
            limits,
            err: RefCell::new(None),
            path: RefCell::new(Vec::new()),
            values: Cell::new(0),
        }
    }

    fn root(&self, ty: WireType<'a>) -> Result<Node<'a>, WireError> {
        match ty {
            WireType::Declared(id) => {
                let def = self.reg.get(id).ok_or_else(|| WireError::UnknownType {
                    path: String::new(),
                    ty: format!("type #{}", id.0),
                })?;
                match unsupported_errors(def).into_iter().next() {
                    Some(e) => Err(e),
                    None => Ok(Node::Def(def)),
                }
            }
            WireType::Hint { module, hint } => Ok(Node::Hint {
                module,
                hint,
                self_def: None,
            }),
        }
    }

    fn path_string(&self) -> String {
        let out: String = self
            .path
            .borrow()
            .iter()
            .rev()
            .map(String::as_str)
            .collect();
        out.strip_prefix('.').map(str::to_string).unwrap_or(out)
    }

    /// The error of the run: the one recorded by the codec, else the format's own `message`.
    fn error(&self, message: String) -> WireError {
        let path = self.path_string();
        let mut e = self
            .err
            .borrow_mut()
            .take()
            .unwrap_or(WireError::Malformed {
                path: String::new(),
                message,
            });
        e.set_path(path);
        e
    }

    /// Records `e` (the first one wins) and returns the format's error for it.
    fn fail<E: CustomError>(&self, e: WireError) -> E {
        let text = e.to_string();
        let mut slot = self.err.borrow_mut();
        if slot.is_none() {
            *slot = Some(e);
        }
        E::custom_msg(text)
    }

    /// Notes path segment `seg` when `r` is an error unwinding through it.
    fn seg<T, E>(&self, r: Result<T, E>, seg: impl FnOnce() -> String) -> Result<T, E> {
        if r.is_err() {
            self.path.borrow_mut().push(seg());
        }
        r
    }

    fn deeper<E: CustomError>(&self, depth: u32) -> Result<u32, E> {
        if depth >= self.limits.max_depth {
            return Err(self.fail(WireError::LimitExceeded {
                path: String::new(),
                limit: "max_depth",
                max: self.limits.max_depth as usize,
                requested: None,
            }));
        }
        Ok(depth + 1)
    }

    fn count<E: CustomError>(&self) -> Result<(), E> {
        let n = self.values.get() + 1;
        if n > self.limits.max_values {
            return Err(self.fail(WireError::LimitExceeded {
                path: String::new(),
                limit: "max_values",
                max: self.limits.max_values,
                requested: None,
            }));
        }
        self.values.set(n);
        Ok(())
    }

    fn check_len<E: CustomError>(&self, n: usize) -> Result<(), E> {
        if n > self.limits.max_collection_len {
            return Err(self.fail(WireError::LimitExceeded {
                path: String::new(),
                limit: "max_collection_len",
                max: self.limits.max_collection_len,
                requested: Some(n as u128),
            }));
        }
        Ok(())
    }

    fn mismatch<E: CustomError>(&self, expected: impl Into<String>, found: &HotVal) -> E {
        self.fail(WireError::Mismatch {
            path: String::new(),
            expected: expected.into(),
            found: describe(found),
        })
    }

    fn malformed<E: CustomError>(&self, message: impl Into<String>) -> E {
        self.fail(WireError::Malformed {
            path: String::new(),
            message: message.into(),
        })
    }

    /// Resolves `Box`, `Rc`, aliases and names to what is encoded. A name is resolved in
    /// `module` as the engine resolves it (declared, imported with `use`, or a path); an
    /// alias's target in the module that declares the alias.
    fn resolve<E: CustomError>(
        &self,
        mut module: &'a str,
        mut hint: &'a TypeHint,
        self_def: Option<&'a TypeDef>,
    ) -> Result<Resolved<'a>, E> {
        for _ in 0..32 {
            match hint {
                TypeHint::Box(inner) => hint = inner,
                TypeHint::Named(segs) => {
                    let Some(name) = segs.last() else {
                        return Err(self.unknown(hint));
                    };
                    if name == "Self" && segs.len() == 1 {
                        if let Some(d) = self_def {
                            return self.def(d).map(Resolved::Def);
                        }
                    }
                    match self.reg.resolve_type(module, segs) {
                        Some(TypeRef::Def(id)) => match self.reg.get(id) {
                            Some(def) => return self.def(def).map(Resolved::Def),
                            None => return Err(self.unknown(hint)),
                        },
                        Some(TypeRef::Alias(m, target)) => {
                            module = m;
                            hint = target;
                        }
                        None => return Err(self.unknown(hint)),
                    }
                }
                TypeHint::Other(_) => return Err(self.unknown(hint)),
                other => {
                    return Ok(Resolved::Plain {
                        module,
                        hint: other,
                        self_def,
                    })
                }
            }
        }
        Err(self.unknown(hint))
    }

    fn def<E: CustomError>(&self, d: &'a TypeDef) -> Result<&'a TypeDef, E> {
        if let Some(e) = unsupported_errors(d).into_iter().next() {
            return Err(self.fail(e));
        }
        Ok(d)
    }

    fn unknown<E: CustomError>(&self, hint: &TypeHint) -> E {
        self.fail(WireError::UnknownType {
            path: String::new(),
            ty: hint.display(),
        })
    }
}

/// The error types of serde's two sides, for [`Cx::fail`].
trait CustomError {
    fn custom_msg(msg: String) -> Self;
}

/// What a value is encoded as.
#[derive(Clone, Copy)]
enum Node<'a> {
    /// A type as written in `module`; `Self` is `self_def`.
    Hint {
        module: &'a str,
        hint: &'a TypeHint,
        self_def: Option<&'a TypeDef>,
    },
    /// A declared struct or enum.
    Def(&'a TypeDef),
    /// The payload of variant `.1` of enum `.0` (JSON's `{"Variant": payload}`).
    Payload(&'a TypeDef, usize),
}

enum Resolved<'a> {
    Plain {
        module: &'a str,
        hint: &'a TypeHint,
        self_def: Option<&'a TypeDef>,
    },
    Def(&'a TypeDef),
}

fn describe(v: &HotVal) -> String {
    match v {
        HotVal::Struct(s) => format!("struct `{}`", s.name),
        HotVal::Enum { ty, variant, .. } if ty.is_empty() => format!("`{variant}`"),
        HotVal::Enum { ty, variant, .. } => format!("`{ty}::{variant}`"),
        HotVal::Int(i) => format!("integer {i}"),
        other if other.is_int() => format!("integer {}", other.display()),
        HotVal::Str(s) => format!("string {:?}", &**s),
        other => other.type_name().to_string(),
    }
}

fn unraw(name: &str) -> &str {
    name.strip_prefix("r#").unwrap_or(name)
}

/// The fields of a struct or variant, with their attributes.
fn fields_of(def: &TypeDef, variant: Option<usize>) -> (&FieldsDef, Vec<SerdeField>) {
    let fields = match (&def.kind, variant) {
        (TypeKind::Struct { fields }, _) => fields,
        (TypeKind::Enum { variants, .. }, Some(i)) => &variants[i].fields,
        (TypeKind::Enum { .. }, None) => &FieldsDef::Unit,
    };
    let attrs = (0..fields.list().len())
        .map(|i| match variant {
            None => def.serde.field(i),
            Some(v) => def
                .serde
                .variant(v)
                .fields
                .get(i)
                .cloned()
                .unwrap_or_default(),
        })
        .collect();
    (fields, attrs)
}

/// The rename rules (serialize, deserialize) for the fields of a struct or variant.
fn field_rules(def: &TypeDef, variant: Option<usize>) -> (Option<RenameRule>, Option<RenameRule>) {
    match variant {
        None => (def.serde.rename_all.ser, def.serde.rename_all.de),
        Some(v) => {
            let va = def.serde.variant(v);
            (
                va.rename_all.ser.or(def.serde.rename_all_fields.ser),
                va.rename_all.de.or(def.serde.rename_all_fields.de),
            )
        }
    }
}

fn field_ser_name(rule: Option<RenameRule>, f: &FieldDef, a: &SerdeField) -> String {
    match (&a.rename.ser, rule) {
        (Some(n), _) => n.clone(),
        (None, Some(r)) => r.field(unraw(&f.name)),
        (None, None) => unraw(&f.name).to_string(),
    }
}

fn field_de_names(rule: Option<RenameRule>, f: &FieldDef, a: &SerdeField) -> Vec<String> {
    let main = match (&a.rename.de, rule) {
        (Some(n), _) => n.clone(),
        (None, Some(r)) => r.field(unraw(&f.name)),
        (None, None) => unraw(&f.name).to_string(),
    };
    std::iter::once(main)
        .chain(a.aliases.iter().cloned())
        .collect()
}

fn variant_ser_name(def: &TypeDef, i: usize, name: &str) -> String {
    let va = def.serde.variant(i);
    match (va.rename.ser, def.serde.rename_all.ser) {
        (Some(n), _) => n,
        (None, Some(r)) => r.variant(unraw(name)),
        (None, None) => unraw(name).to_string(),
    }
}

fn variant_de_names(def: &TypeDef, i: usize, name: &str) -> Vec<String> {
    let va = def.serde.variant(i);
    let main = match (va.rename.de, def.serde.rename_all.de) {
        (Some(n), _) => n,
        (None, Some(r)) => r.variant(unraw(name)),
        (None, None) => unraw(name).to_string(),
    };
    std::iter::once(main).chain(va.aliases).collect()
}

/// Whether the struct (or variant) is a newtype: one field, written as a tuple.
fn is_newtype(fields: &FieldsDef) -> bool {
    matches!(fields, FieldsDef::Tuple(f) if f.len() == 1)
}

// ---------------------------------------------------------------------------------------------
// Encoding
// ---------------------------------------------------------------------------------------------

impl CustomError for postcard::Error {
    fn custom_msg(msg: String) -> Self {
        <postcard::Error as ser::Error>::custom(msg)
    }
}

impl CustomError for serde_json::Error {
    fn custom_msg(msg: String) -> Self {
        <serde_json::Error as ser::Error>::custom(msg)
    }
}

/// A value to encode as `node`.
struct Enc<'a> {
    cx: &'a Cx<'a>,
    node: Node<'a>,
    val: &'a HotVal,
    depth: u32,
}

/// A serializer error as a [`CustomError`].
struct SerErr<E>(E);

impl<E: ser::Error> CustomError for SerErr<E> {
    fn custom_msg(msg: String) -> Self {
        SerErr(E::custom(msg))
    }
}

/// A deserializer error as a [`CustomError`].
struct DeErr<E>(E);

impl<E: de::Error> CustomError for DeErr<E> {
    fn custom_msg(msg: String) -> Self {
        DeErr(E::custom(msg))
    }
}

impl Serialize for Enc<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.encode(s)
    }
}

impl<'a> Enc<'a> {
    fn child(&self, node: Node<'a>, val: &'a HotVal, depth: u32) -> Enc<'a> {
        Enc {
            cx: self.cx,
            node,
            val,
            depth,
        }
    }

    fn fail<S: Serializer>(&self, e: WireError) -> S::Error {
        self.cx.fail::<SerErr<S::Error>>(e).0
    }

    fn mismatch<S: Serializer>(&self, expected: impl Into<String>) -> S::Error {
        self.cx.mismatch::<SerErr<S::Error>>(expected, self.val).0
    }

    fn deeper<S: Serializer>(&self) -> Result<u32, S::Error> {
        self.cx
            .deeper::<SerErr<S::Error>>(self.depth)
            .map_err(|e| e.0)
    }

    fn encode<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.node {
            Node::Hint {
                module,
                hint,
                self_def,
            } => {
                match self
                    .cx
                    .resolve::<SerErr<S::Error>>(module, hint, self_def)
                    .map_err(|e| e.0)?
                {
                    Resolved::Def(def) => {
                        self.child(Node::Def(def), self.val, self.depth).encode(s)
                    }
                    Resolved::Plain {
                        module,
                        hint,
                        self_def,
                    } => self.plain(s, module, hint, self_def),
                }
            }
            Node::Def(def) => self.def(s, def),
            Node::Payload(def, vi) => self.payload(s, def, vi),
        }
    }

    fn plain<S: Serializer>(
        &self,
        s: S,
        module: &'a str,
        hint: &'a TypeHint,
        self_def: Option<&'a TypeDef>,
    ) -> Result<S::Ok, S::Error> {
        let sub = |h: &'a TypeHint| Node::Hint {
            module,
            hint: h,
            self_def,
        };
        let v = self.val;
        match hint {
            TypeHint::Unit => match v {
                HotVal::Unit => s.serialize_unit(),
                _ => Err(self.mismatch::<S>("`()`")),
            },
            TypeHint::Bool => match v {
                HotVal::Bool(b) => s.serialize_bool(*b),
                _ => Err(self.mismatch::<S>("`bool`")),
            },
            TypeHint::Char => match v {
                HotVal::Char(c) => s.serialize_char(*c),
                _ => Err(self.mismatch::<S>("`char`")),
            },
            TypeHint::Str => match v {
                HotVal::Str(t) => s.serialize_str(t),
                _ => Err(self.mismatch::<S>("a string")),
            },
            TypeHint::Float { bits } => match v.as_float() {
                Some(f) if *bits == 32 => s.serialize_f32(f as f32),
                Some(f) => s.serialize_f64(f),
                None => Err(self.mismatch::<S>(format!("`{}`", hint.display()))),
            },
            TypeHint::Int { bits } => {
                let Some(i) = v.as_i128() else {
                    return Err(self.mismatch::<S>(format!("`{}`", hint.display())));
                };
                let range = || {
                    self.fail::<S>(WireError::OutOfRange {
                        path: String::new(),
                        ty: hint.display(),
                        value: i.to_string(),
                    })
                };
                match bits {
                    8 => s.serialize_i8(i8::try_from(i).map_err(|_| range())?),
                    16 => s.serialize_i16(i16::try_from(i).map_err(|_| range())?),
                    32 => s.serialize_i32(i32::try_from(i).map_err(|_| range())?),
                    128 => s.serialize_i128(i),
                    _ => s.serialize_i64(i64::try_from(i).map_err(|_| range())?),
                }
            }
            TypeHint::UInt { bits } => {
                let Some(i) = v.as_i128() else {
                    return Err(self.mismatch::<S>(format!("`{}`", hint.display())));
                };
                let range = || {
                    self.fail::<S>(WireError::OutOfRange {
                        path: String::new(),
                        ty: hint.display(),
                        value: i.to_string(),
                    })
                };
                match bits {
                    8 => s.serialize_u8(u8::try_from(i).map_err(|_| range())?),
                    16 => s.serialize_u16(u16::try_from(i).map_err(|_| range())?),
                    32 => s.serialize_u32(u32::try_from(i).map_err(|_| range())?),
                    128 => s.serialize_u128(u128::try_from(i).map_err(|_| range())?),
                    _ => s.serialize_u64(u64::try_from(i).map_err(|_| range())?),
                }
            }
            TypeHint::Vec(item) => {
                let HotVal::List(items) = v else {
                    return Err(self.mismatch::<S>(format!("`{}`", hint.display())));
                };
                let depth = self.deeper::<S>()?;
                let mut seq = s.serialize_seq(Some(items.len()))?;
                for (i, x) in items.iter().enumerate() {
                    let r = seq.serialize_element(&self.child(sub(item), x, depth));
                    self.cx.seg(r, || format!("[{i}]"))?;
                }
                seq.end()
            }
            TypeHint::Array(item, n) => {
                let HotVal::List(items) = v else {
                    return Err(self.mismatch::<S>(format!("`{}`", hint.display())));
                };
                if items.len() != *n {
                    return Err(self.mismatch::<S>(format!(
                        "`{}` ({n} items, found {})",
                        hint.display(),
                        items.len()
                    )));
                }
                let depth = self.deeper::<S>()?;
                let mut t = s.serialize_tuple(*n)?;
                for (i, x) in items.iter().enumerate() {
                    let r = t.serialize_element(&self.child(sub(item), x, depth));
                    self.cx.seg(r, || format!("[{i}]"))?;
                }
                t.end()
            }
            TypeHint::Tuple(hints) => {
                let HotVal::Tuple(items) = v else {
                    return Err(self.mismatch::<S>(format!("`{}`", hint.display())));
                };
                if items.len() != hints.len() {
                    return Err(self.mismatch::<S>(format!("`{}`", hint.display())));
                }
                let depth = self.deeper::<S>()?;
                let mut t = s.serialize_tuple(hints.len())?;
                for (i, (h, x)) in hints.iter().zip(items.iter()).enumerate() {
                    let r = t.serialize_element(&self.child(sub(h), x, depth));
                    self.cx.seg(r, || format!(".{i}"))?;
                }
                t.end()
            }
            TypeHint::Option(inner) => match v {
                HotVal::Opt(None) => s.serialize_none(),
                HotVal::Opt(Some(x)) => {
                    let depth = self.deeper::<S>()?;
                    s.serialize_some(&self.child(sub(inner), x, depth))
                }
                _ => Err(self.mismatch::<S>(format!("`{}`", hint.display()))),
            },
            TypeHint::Result(ok, err) => {
                let (idx, name, h, x) = match v {
                    HotVal::Enum {
                        variant,
                        fields: EnumFields::Tuple(items),
                        ..
                    } if items.len() == 1 && (&**variant == "Ok" || &**variant == "Err") => {
                        if &**variant == "Ok" {
                            (0u32, "Ok", &**ok, &items[0])
                        } else {
                            (1u32, "Err", &**err, &items[0])
                        }
                    }
                    _ => return Err(self.mismatch::<S>(format!("`{}`", hint.display()))),
                };
                let depth = self.deeper::<S>()?;
                let inner = self.child(sub(h), x, depth);
                let r = match self.cx.fmt {
                    Format::Postcard => {
                        let mut t = s.serialize_tuple(2)?;
                        t.serialize_element(&idx)?;
                        t.serialize_element(&inner)?;
                        t.end()
                    }
                    Format::Json => {
                        let mut m = s.serialize_map(Some(1))?;
                        m.serialize_entry(name, &inner)?;
                        m.end()
                    }
                };
                self.cx.seg(r, || format!(".{name}"))
            }
            TypeHint::HashMap(k, val) | TypeHint::BTreeMap(k, val) => {
                let sorted = matches!(hint, TypeHint::BTreeMap(..));
                let HotVal::List(items) = v else {
                    return Err(self.mismatch::<S>(format!("`{}`", hint.display())));
                };
                let mut entries = Vec::with_capacity(items.len());
                for x in items.iter() {
                    match x {
                        HotVal::Tuple(kv) if kv.len() == 2 => entries.push((&kv[0], &kv[1])),
                        _ => {
                            return Err(self
                                .cx
                                .mismatch::<SerErr<S::Error>>("a `(key, value)` tuple", x)
                                .0)
                        }
                    }
                }
                // A map never holds a key twice; a `BTreeMap` lists its keys in order.
                let mut seen = BTreeMap::new();
                for (key, _) in &entries {
                    let bytes =
                        key_bytes(self.cx.reg, sub(k), key).map_err(|e| self.fail::<S>(e))?;
                    if seen.insert(bytes, ()).is_some() {
                        return Err(self.fail::<S>(WireError::Mismatch {
                            path: String::new(),
                            expected: format!("`{}` with distinct keys", hint.display()),
                            found: format!("key {key:?} twice"),
                        }));
                    }
                }
                if sorted && orderable(self.cx.reg, module, k) {
                    entries.sort_by(|a, b| cmp_keys(self.cx.reg, module, k, a.0, b.0));
                }
                let depth = self.deeper::<S>()?;
                let mut m = s.serialize_map(Some(entries.len()))?;
                for (i, (key, x)) in entries.into_iter().enumerate() {
                    let r = m.serialize_entry(
                        &self.child(sub(k), key, depth),
                        &self.child(sub(val), x, depth),
                    );
                    self.cx.seg(r, || format!("[{i}]"))?;
                }
                m.end()
            }
            TypeHint::Box(_) | TypeHint::Named(_) | TypeHint::Other(_) => {
                Err(self.cx.unknown::<SerErr<S::Error>>(hint).0)
            }
        }
    }

    fn def<S: Serializer>(&self, s: S, def: &'a TypeDef) -> Result<S::Ok, S::Error> {
        let v = self.val;
        match &def.kind {
            TypeKind::Struct { fields } => {
                let values = struct_values(def, fields, v)
                    .ok_or_else(|| self.mismatch::<S>(format!("`{}`", def.name)))?;
                let depth = self.deeper::<S>()?;
                let r = self.fields(s, def, None, fields, &values, depth);
                self.root_seg(r, def, None)
            }
            TypeKind::Enum { variants, .. } => {
                let HotVal::Enum {
                    ty,
                    variant,
                    fields,
                    ..
                } = v
                else {
                    return Err(self.mismatch::<S>(format!("an enum `{}`", def.name)));
                };
                if !ty.is_empty() && **ty != *def.name {
                    return Err(self.mismatch::<S>(format!("an enum `{}`", def.name)));
                }
                let Some(vi) = variants.iter().position(|x| *x.name == **variant) else {
                    return Err(self.mismatch::<S>(format!("a variant of `{}`", def.name)));
                };
                let vdef = &variants[vi];
                if variant_values(&vdef.fields, fields).is_none() {
                    return Err(self.mismatch::<S>(format!(
                        "`{}::{}` with its declared fields",
                        def.name, vdef.name
                    )));
                }
                let depth = self.deeper::<S>()?;
                let r = match self.cx.fmt {
                    Format::Postcard => {
                        if matches!(vdef.fields, FieldsDef::Unit) {
                            s.serialize_u32(vi as u32)
                        } else {
                            // The variant index, then the fields: postcard frames neither.
                            let mut t = s.serialize_tuple(2)?;
                            t.serialize_element(&(vi as u32))?;
                            t.serialize_element(&self.child(Node::Payload(def, vi), v, depth))?;
                            t.end()
                        }
                    }
                    Format::Json => {
                        let name = variant_ser_name(def, vi, &vdef.name);
                        if matches!(vdef.fields, FieldsDef::Unit) {
                            s.serialize_str(&name)
                        } else {
                            let mut m = s.serialize_map(Some(1))?;
                            m.serialize_entry(
                                &name,
                                &self.child(Node::Payload(def, vi), v, depth),
                            )?;
                            m.end()
                        }
                    }
                };
                self.root_seg(r, def, Some(&vdef.name))
            }
        }
    }

    /// Names the type at the start of an error's path, for the outermost value.
    fn root_seg<T, E>(
        &self,
        r: Result<T, E>,
        def: &TypeDef,
        variant: Option<&str>,
    ) -> Result<T, E> {
        if self.depth > 0 {
            return r;
        }
        self.cx.seg(r, || match variant {
            Some(v) => format!("{}::{v}", def.name),
            None => def.name.to_string(),
        })
    }

    fn payload<S: Serializer>(&self, s: S, def: &'a TypeDef, vi: usize) -> Result<S::Ok, S::Error> {
        let TypeKind::Enum { variants, .. } = &def.kind else {
            return Err(self.mismatch::<S>("an enum"));
        };
        let vdef = &variants[vi];
        let HotVal::Enum { fields, .. } = self.val else {
            return Err(self.mismatch::<S>("an enum"));
        };
        let values = variant_values(&vdef.fields, fields)
            .ok_or_else(|| self.mismatch::<S>(format!("`{}::{}`", def.name, vdef.name)))?;
        self.fields(s, def, Some(vi), &vdef.fields, &values, self.depth)
    }

    /// The fields of a struct or variant, with the framing of its kind.
    fn fields<S: Serializer>(
        &self,
        s: S,
        def: &'a TypeDef,
        variant: Option<usize>,
        fields: &'a FieldsDef,
        values: &[Option<&'a HotVal>],
        depth: u32,
    ) -> Result<S::Ok, S::Error> {
        let (_, attrs) = fields_of(def, variant);
        let (rule, _) = field_rules(def, variant);
        let list = fields.list();
        let kept: Vec<usize> = (0..list.len()).filter(|&i| !attrs[i].skip_ser).collect();
        let node = |i: usize| Node::Hint {
            module: &def.module,
            hint: &list[i].hint,
            self_def: Some(def),
        };
        let value = |i: usize| -> Result<&'a HotVal, S::Error> {
            values[i].ok_or_else(|| {
                self.fail::<S>(WireError::Mismatch {
                    path: String::new(),
                    expected: format!("field `{}` of `{}`", list[i].name, def.name),
                    found: "no such field".into(),
                })
            })
        };
        if variant.is_none() && def.serde.transparent {
            let i = kept[0];
            let r = self.child(node(i), value(i)?, depth).encode(s);
            return self.cx.seg(r, || format!(".{}", list[i].name));
        }
        match fields {
            // A unit struct is `null` in JSON and nothing in postcard (a unit variant's payload
            // is never asked for).
            FieldsDef::Unit => s.serialize_unit(),
            FieldsDef::Tuple(_) if is_newtype(fields) && kept.len() == 1 => {
                let r = self.child(node(0), value(0)?, depth).encode(s);
                self.cx.seg(r, || ".0".into())
            }
            FieldsDef::Tuple(_) => {
                let mut t = s.serialize_tuple(kept.len())?;
                for &i in &kept {
                    let r = t.serialize_element(&self.child(node(i), value(i)?, depth));
                    self.cx.seg(r, || format!(".{i}"))?;
                }
                t.end()
            }
            FieldsDef::Named(_) => match self.cx.fmt {
                Format::Postcard => {
                    let mut t = s.serialize_tuple(kept.len())?;
                    for &i in &kept {
                        let r = t.serialize_element(&self.child(node(i), value(i)?, depth));
                        self.cx.seg(r, || format!(".{}", list[i].name))?;
                    }
                    t.end()
                }
                Format::Json => {
                    let mut m = s.serialize_map(Some(kept.len()))?;
                    for &i in &kept {
                        let name = field_ser_name(rule, &list[i], &attrs[i]);
                        let r = m.serialize_entry(&name, &self.child(node(i), value(i)?, depth));
                        self.cx.seg(r, || format!(".{}", list[i].name))?;
                    }
                    m.end()
                }
            },
        }
    }
}

/// The field values of a struct value of `def`, in declaration order (`None` for a field the
/// value lacks); `None` when the value is not a `def` at all.
fn struct_values<'v>(
    def: &TypeDef,
    fields: &FieldsDef,
    v: &'v HotVal,
) -> Option<Vec<Option<&'v HotVal>>> {
    match (fields, v) {
        (FieldsDef::Named(list), HotVal::Struct(s)) if *s.name == *def.name => {
            Some(list.iter().map(|f| v.field(&f.name)).collect())
        }
        // Tuple and unit structs are built by the VM like enum variants without an enum.
        (
            FieldsDef::Tuple(_) | FieldsDef::Unit,
            HotVal::Enum {
                ty,
                variant,
                fields: payload,
            },
        ) if (ty.is_empty() || **ty == *def.name) && **variant == *def.name => {
            variant_values(fields, payload)
        }
        (FieldsDef::Tuple(list), HotVal::Struct(s)) if *s.name == *def.name => {
            Some((0..list.len()).map(|i| v.field(&i.to_string())).collect())
        }
        (FieldsDef::Unit, HotVal::Struct(s)) if *s.name == *def.name && s.fields.is_empty() => {
            Some(Vec::new())
        }
        _ => None,
    }
}

fn variant_values<'v>(
    fields: &FieldsDef,
    payload: &'v EnumFields,
) -> Option<Vec<Option<&'v HotVal>>> {
    match (fields, payload) {
        (FieldsDef::Unit, EnumFields::Unit) => Some(Vec::new()),
        (FieldsDef::Tuple(list), EnumFields::Tuple(items)) if list.len() == items.len() => {
            Some(items.iter().map(Some).collect())
        }
        (FieldsDef::Tuple(list), EnumFields::Unit) if list.is_empty() => Some(Vec::new()),
        (FieldsDef::Named(list), EnumFields::Named(items)) => Some(
            list.iter()
                .map(|f| items.iter().find(|(n, _)| **n == *f.name).map(|(_, v)| v))
                .collect(),
        ),
        _ => None,
    }
}

/// The postcard bytes of a map key, to tell keys apart.
fn key_bytes(reg: &TypeRegistry, node: Node<'_>, key: &HotVal) -> Result<Vec<u8>, WireError> {
    let cx = Cx::new(reg, Format::Postcard, WireLimits::DEFAULT);
    let enc = Enc {
        cx: &cx,
        node,
        val: key,
        depth: 0,
    };
    postcard::to_allocvec(&enc).map_err(|e| cx.error(e.to_string()))
}

/// Whether values of `hint` have a total order the codec can compare (so a `BTreeMap` with
/// such keys is kept in key order). Floats and declared types are not.
fn orderable(reg: &TypeRegistry, module: &str, hint: &TypeHint) -> bool {
    orderable_in(reg, module, hint, 0)
}

fn orderable_in(reg: &TypeRegistry, module: &str, hint: &TypeHint, depth: u32) -> bool {
    if depth > 32 {
        return false;
    }
    let d = depth + 1;
    match hint {
        TypeHint::Unit
        | TypeHint::Bool
        | TypeHint::Char
        | TypeHint::Int { .. }
        | TypeHint::UInt { .. }
        | TypeHint::Str => true,
        TypeHint::Vec(h) | TypeHint::Option(h) | TypeHint::Box(h) | TypeHint::Array(h, _) => {
            orderable_in(reg, module, h, d)
        }
        TypeHint::Tuple(hs) => hs.iter().all(|h| orderable_in(reg, module, h, d)),
        TypeHint::Named(segs) => match reg.resolve_type(module, segs) {
            Some(TypeRef::Alias(m, t)) => orderable_in(reg, m, t, d),
            _ => false,
        },
        _ => false,
    }
}

/// The order `Ord` gives two keys of the [`orderable`] type `hint`.
fn cmp_keys(reg: &TypeRegistry, module: &str, hint: &TypeHint, a: &HotVal, b: &HotVal) -> Ordering {
    let seq = |h: &TypeHint, xs: &[HotVal], ys: &[HotVal]| {
        for (x, y) in xs.iter().zip(ys) {
            match cmp_keys(reg, module, h, x, y) {
                Ordering::Equal => {}
                o => return o,
            }
        }
        xs.len().cmp(&ys.len())
    };
    match (hint, a, b) {
        (TypeHint::Int { .. } | TypeHint::UInt { .. }, _, _)
            if a.int_value().is_some() && b.int_value().is_some() =>
        {
            a.int_value().cmp(&b.int_value())
        }
        (TypeHint::Box(h), _, _) => cmp_keys(reg, module, h, a, b),
        (TypeHint::Vec(h) | TypeHint::Array(h, _), HotVal::List(xs), HotVal::List(ys)) => {
            seq(h, xs, ys)
        }
        (TypeHint::Option(h), HotVal::Opt(x), HotVal::Opt(y)) => match (x, y) {
            (Some(x), Some(y)) => cmp_keys(reg, module, h, x, y),
            (x, y) => x.is_some().cmp(&y.is_some()),
        },
        (TypeHint::Tuple(hs), HotVal::Tuple(xs), HotVal::Tuple(ys)) => {
            for ((h, x), y) in hs.iter().zip(xs.iter()).zip(ys.iter()) {
                match cmp_keys(reg, module, h, x, y) {
                    Ordering::Equal => {}
                    o => return o,
                }
            }
            Ordering::Equal
        }
        (TypeHint::Named(segs), _, _) => match reg.resolve_type(module, segs) {
            Some(TypeRef::Alias(m, t)) => cmp_keys(reg, m, t, a, b),
            _ => Ordering::Equal,
        },
        _ => a.partial_cmp(b).unwrap_or(Ordering::Equal),
    }
}

// ---------------------------------------------------------------------------------------------
// Decoding
// ---------------------------------------------------------------------------------------------

/// Decodes a value of `node`.
#[derive(Clone, Copy)]
struct Dec<'a> {
    cx: &'a Cx<'a>,
    node: Node<'a>,
    depth: u32,
}

impl<'a> Dec<'a> {
    fn hint(&self, module: &'a str, hint: &'a TypeHint, self_def: Option<&'a TypeDef>) -> Dec<'a> {
        Dec {
            node: Node::Hint {
                module,
                hint,
                self_def,
            },
            ..*self
        }
    }

    fn fail<E: de::Error>(&self, e: WireError) -> E {
        self.cx.fail::<DeErr<E>>(e).0
    }

    fn deeper<E: de::Error>(&self) -> Result<u32, E> {
        self.cx.deeper::<DeErr<E>>(self.depth).map_err(|e| e.0)
    }
}

impl<'de> DeserializeSeed<'de> for Dec<'_> {
    type Value = HotVal;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<HotVal, D::Error> {
        self.cx.count::<DeErr<D::Error>>().map_err(|e| e.0)?;
        match self.node {
            Node::Hint {
                module,
                hint,
                self_def,
            } => match self
                .cx
                .resolve::<DeErr<D::Error>>(module, hint, self_def)
                .map_err(|e| e.0)?
            {
                Resolved::Def(def) => Dec {
                    node: Node::Def(def),
                    ..self
                }
                .def(d, def),
                Resolved::Plain {
                    module,
                    hint,
                    self_def,
                } => self.plain(d, module, hint, self_def),
            },
            Node::Def(def) => self.def(d, def),
            Node::Payload(..) => Err(self.cx.malformed::<DeErr<D::Error>>("bad payload").0),
        }
    }
}

impl<'a> Dec<'a> {
    fn plain<'de, D: Deserializer<'de>>(
        self,
        d: D,
        module: &'a str,
        hint: &'a TypeHint,
        self_def: Option<&'a TypeDef>,
    ) -> Result<HotVal, D::Error> {
        let prim = |kind| Prim {
            dec: self,
            kind,
            hint,
        };
        match hint {
            TypeHint::Unit => d.deserialize_unit(prim(PrimKind::Unit)),
            TypeHint::Bool => d.deserialize_bool(prim(PrimKind::Bool)),
            TypeHint::Char => d.deserialize_char(prim(PrimKind::Char)),
            TypeHint::Str => d.deserialize_str(prim(PrimKind::Str)),
            TypeHint::Float { bits: 32 } => d.deserialize_f32(prim(PrimKind::F32)),
            TypeHint::Float { .. } => d.deserialize_f64(prim(PrimKind::F64)),
            TypeHint::Int { bits } => {
                let p = prim(PrimKind::Int);
                match bits {
                    8 => d.deserialize_i8(p),
                    16 => d.deserialize_i16(p),
                    32 => d.deserialize_i32(p),
                    128 => d.deserialize_i128(p),
                    _ => d.deserialize_i64(p),
                }
            }
            TypeHint::UInt { bits } => {
                let p = prim(PrimKind::Int);
                match bits {
                    8 => d.deserialize_u8(p),
                    16 => d.deserialize_u16(p),
                    32 => d.deserialize_u32(p),
                    128 => d.deserialize_u128(p),
                    _ => d.deserialize_u64(p),
                }
            }
            TypeHint::Vec(item) => {
                let depth = self.deeper()?;
                d.deserialize_seq(Seq {
                    item: Dec {
                        depth,
                        ..self.hint(module, item, self_def)
                    },
                    kind: SeqKind::List,
                })
            }
            TypeHint::Array(item, n) => {
                let depth = self.deeper()?;
                self.cx.check_len::<DeErr<D::Error>>(*n).map_err(|e| e.0)?;
                d.deserialize_tuple(
                    *n,
                    Seq {
                        item: Dec {
                            depth,
                            ..self.hint(module, item, self_def)
                        },
                        kind: SeqKind::Array(*n),
                    },
                )
            }
            TypeHint::Tuple(hints) => {
                let depth = self.deeper()?;
                d.deserialize_tuple(
                    hints.len(),
                    Tuple {
                        dec: Dec { depth, ..self },
                        module,
                        hints,
                        self_def,
                    },
                )
            }
            TypeHint::Option(inner) => {
                let depth = self.deeper()?;
                d.deserialize_option(Opt(Dec {
                    depth,
                    ..self.hint(module, inner, self_def)
                }))
            }
            TypeHint::Result(ok, err) => {
                let depth = self.deeper()?;
                d.deserialize_enum(
                    "Result",
                    &["Ok", "Err"],
                    ResultV {
                        ok: Dec {
                            depth,
                            ..self.hint(module, ok, self_def)
                        },
                        err: Dec {
                            depth,
                            ..self.hint(module, err, self_def)
                        },
                    },
                )
            }
            TypeHint::HashMap(k, v) | TypeHint::BTreeMap(k, v) => {
                let depth = self.deeper()?;
                d.deserialize_map(Map {
                    key: Dec {
                        depth,
                        ..self.hint(module, k, self_def)
                    },
                    val: Dec {
                        depth,
                        ..self.hint(module, v, self_def)
                    },
                    sorted: (matches!(hint, TypeHint::BTreeMap(..))
                        && orderable(self.cx.reg, module, k))
                    .then_some((module, &**k)),
                })
            }
            TypeHint::Box(_) | TypeHint::Named(_) | TypeHint::Other(_) => {
                Err(self.cx.unknown::<DeErr<D::Error>>(hint).0)
            }
        }
    }

    fn def<'de, D: Deserializer<'de>>(self, d: D, def: &'a TypeDef) -> Result<HotVal, D::Error> {
        let r = self.def_body(d, def);
        if self.depth > 0 {
            return r;
        }
        self.cx.seg(r, || def.name.to_string())
    }

    fn def_body<'de, D: Deserializer<'de>>(
        self,
        d: D,
        def: &'a TypeDef,
    ) -> Result<HotVal, D::Error> {
        let depth = self.deeper()?;
        let dec = Dec { depth, ..self };
        match &def.kind {
            TypeKind::Struct { fields } => {
                let fv = Fields {
                    dec,
                    def,
                    variant: None,
                };
                let vals = if def.serde.transparent {
                    fv.transparent(d)?
                } else {
                    fv.read(d, fields)?
                };
                Ok(match fields {
                    FieldsDef::Named(_) => match &def.shape {
                        Some(shape) => {
                            HotVal::Struct(Rc::new(StructVal::with_shape(shape.clone(), vals)))
                        }
                        None => HotVal::new_struct(
                            def.name.clone(),
                            fields
                                .list()
                                .iter()
                                .map(|f| Rc::from(&*f.name))
                                .zip(vals)
                                .collect(),
                        ),
                    },
                    // Tuple and unit structs as the VM builds them.
                    FieldsDef::Tuple(_) => HotVal::Enum {
                        ty: Rc::from(""),
                        variant: def.name.clone(),
                        fields: EnumFields::Tuple(vals),
                    },
                    FieldsDef::Unit => HotVal::Enum {
                        ty: Rc::from(""),
                        variant: def.name.clone(),
                        fields: EnumFields::Unit,
                    },
                })
            }
            TypeKind::Enum { .. } => d.deserialize_enum("", &[], EnumV { dec, def }),
        }
    }
}

#[derive(Clone, Copy)]
enum PrimKind {
    Unit,
    Bool,
    Char,
    Str,
    F32,
    F64,
    Int,
}

/// A scalar of type `hint`.
struct Prim<'a> {
    dec: Dec<'a>,
    kind: PrimKind,
    hint: &'a TypeHint,
}

impl Prim<'_> {
    fn int<E: de::Error>(&self, v: i128) -> Result<HotVal, E> {
        let (lo, hi): (i128, i128) = match *self.hint {
            TypeHint::Int { bits: 0 | 64 } => (i64::MIN.into(), i64::MAX.into()),
            TypeHint::Int { bits: 128 } => (i64::MIN.into(), u64::MAX.into()),
            TypeHint::Int { bits } => (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1),
            TypeHint::UInt { bits: 0 | 64 | 128 } => (0, u64::MAX.into()),
            TypeHint::UInt { bits } => (0, (1i128 << bits) - 1),
            _ => (0, -1),
        };
        match HotVal::from_i128(v).filter(|_| v >= lo && v <= hi) {
            Some(out) => Ok(out),
            None => Err(self.dec.fail(WireError::OutOfRange {
                path: String::new(),
                ty: self.hint.display(),
                value: v.to_string(),
            })),
        }
    }

    fn float<E: de::Error>(&self, f: f64) -> Result<HotVal, E> {
        Ok(HotVal::Float(match self.kind {
            PrimKind::F32 => f64::from(f as f32),
            _ => f,
        }))
    }

    fn wrong<E: de::Error>(&self, found: de::Unexpected<'_>) -> E {
        de::Error::invalid_type(found, &self.hint.display().as_str())
    }
}

impl<'de> Visitor<'de> for Prim<'_> {
    type Value = HotVal;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}`", self.hint.display())
    }

    fn visit_unit<E: de::Error>(self) -> Result<HotVal, E> {
        match self.kind {
            PrimKind::Unit => Ok(HotVal::Unit),
            _ => Err(self.wrong(de::Unexpected::Unit)),
        }
    }

    fn visit_bool<E: de::Error>(self, v: bool) -> Result<HotVal, E> {
        match self.kind {
            PrimKind::Bool => Ok(HotVal::Bool(v)),
            _ => Err(self.wrong(de::Unexpected::Bool(v))),
        }
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<HotVal, E> {
        match self.kind {
            PrimKind::Int => self.int(v.into()),
            PrimKind::F32 | PrimKind::F64 => self.float(v as f64),
            _ => Err(self.wrong(de::Unexpected::Signed(v))),
        }
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<HotVal, E> {
        match self.kind {
            PrimKind::Int => self.int(v.into()),
            PrimKind::F32 | PrimKind::F64 => self.float(v as f64),
            _ => Err(self.wrong(de::Unexpected::Unsigned(v))),
        }
    }

    fn visit_i128<E: de::Error>(self, v: i128) -> Result<HotVal, E> {
        match self.kind {
            PrimKind::Int => self.int(v),
            _ => Err(self.wrong(de::Unexpected::Other("an i128"))),
        }
    }

    fn visit_u128<E: de::Error>(self, v: u128) -> Result<HotVal, E> {
        match self.kind {
            PrimKind::Int => match i128::try_from(v) {
                Ok(v) => self.int(v),
                Err(_) => Err(self.dec.fail(WireError::OutOfRange {
                    path: String::new(),
                    ty: self.hint.display(),
                    value: v.to_string(),
                })),
            },
            _ => Err(self.wrong(de::Unexpected::Other("a u128"))),
        }
    }

    fn visit_f32<E: de::Error>(self, v: f32) -> Result<HotVal, E> {
        self.visit_f64(f64::from(v))
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<HotVal, E> {
        match self.kind {
            PrimKind::F32 | PrimKind::F64 => self.float(v),
            _ => Err(self.wrong(de::Unexpected::Float(v))),
        }
    }

    fn visit_char<E: de::Error>(self, v: char) -> Result<HotVal, E> {
        match self.kind {
            PrimKind::Char => Ok(HotVal::Char(v)),
            PrimKind::Str => Ok(HotVal::str(v.encode_utf8(&mut [0; 4]))),
            _ => Err(self.wrong(de::Unexpected::Char(v))),
        }
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<HotVal, E> {
        match self.kind {
            PrimKind::Str => Ok(HotVal::str(v)),
            PrimKind::Char => {
                let mut chars = v.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => Ok(HotVal::Char(c)),
                    _ => Err(de::Error::invalid_value(
                        de::Unexpected::Str(v),
                        &"a character",
                    )),
                }
            }
            _ => Err(self.wrong(de::Unexpected::Str(v))),
        }
    }
}

enum SeqKind {
    List,
    Array(usize),
}

/// A `Vec` or an array.
struct Seq<'a> {
    item: Dec<'a>,
    kind: SeqKind,
}

/// How many items to reserve room for before any is read: the length prefix is only a claim.
const PREALLOC: usize = 256;

impl<'de> Visitor<'de> for Seq<'_> {
    type Value = HotVal;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            SeqKind::List => f.write_str("a sequence"),
            SeqKind::Array(n) => write!(f, "an array of {n} items"),
        }
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<HotVal, A::Error> {
        let cx = self.item.cx;
        let claim = match self.kind {
            SeqKind::List => seq.size_hint().unwrap_or(0),
            SeqKind::Array(n) => n,
        };
        cx.check_len::<DeErr<A::Error>>(claim).map_err(|e| e.0)?;
        let mut out = Vec::with_capacity(claim.min(PREALLOC));
        loop {
            if let SeqKind::Array(n) = self.kind {
                if out.len() == n {
                    break;
                }
            }
            let i = out.len();
            let r = seq.next_element_seed(self.item);
            match cx.seg(r, || format!("[{i}]"))? {
                Some(v) => {
                    cx.check_len::<DeErr<A::Error>>(out.len() + 1)
                        .map_err(|e| e.0)?;
                    out.push(v)
                }
                None => match self.kind {
                    SeqKind::List => break,
                    SeqKind::Array(_) => return Err(de::Error::invalid_length(i, &self)),
                },
            }
        }
        Ok(HotVal::list(out))
    }
}

/// A tuple.
struct Tuple<'a> {
    dec: Dec<'a>,
    module: &'a str,
    hints: &'a [TypeHint],
    self_def: Option<&'a TypeDef>,
}

impl<'de> Visitor<'de> for Tuple<'_> {
    type Value = HotVal;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a tuple of {} items", self.hints.len())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<HotVal, A::Error> {
        let mut out = Vec::with_capacity(self.hints.len());
        for (i, h) in self.hints.iter().enumerate() {
            let r = seq.next_element_seed(self.dec.hint(self.module, h, self.self_def));
            match self.dec.cx.seg(r, || format!(".{i}"))? {
                Some(v) => out.push(v),
                None => return Err(de::Error::invalid_length(i, &self)),
            }
        }
        Ok(HotVal::tuple(out))
    }
}

/// An `Option`.
struct Opt<'a>(Dec<'a>);

impl<'de> Visitor<'de> for Opt<'_> {
    type Value = HotVal;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an option")
    }

    fn visit_none<E: de::Error>(self) -> Result<HotVal, E> {
        Ok(HotVal::none())
    }

    fn visit_unit<E: de::Error>(self) -> Result<HotVal, E> {
        Ok(HotVal::none())
    }

    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<HotVal, D::Error> {
        self.0.deserialize(d).map(HotVal::some)
    }
}

/// A `HashMap` or `BTreeMap`, as a list of `(key, value)` tuples.
struct Map<'a> {
    key: Dec<'a>,
    val: Dec<'a>,
    /// For a `BTreeMap` with orderable keys: the key type, to keep the entries in key order.
    sorted: Option<(&'a str, &'a TypeHint)>,
}

impl<'de> Visitor<'de> for Map<'_> {
    type Value = HotVal;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a map")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<HotVal, A::Error> {
        let cx = self.key.cx;
        let claim = map.size_hint().unwrap_or(0);
        cx.check_len::<DeErr<A::Error>>(claim).map_err(|e| e.0)?;
        let mut out: Vec<(HotVal, HotVal)> = Vec::with_capacity(claim.min(PREALLOC));
        // A key given twice keeps its first place and its last value, as inserting does.
        let mut seen: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
        loop {
            let i = out.len();
            let r = map.next_entry_seed(self.key, self.val);
            let Some((k, v)) = cx.seg(r, || format!("[{i}]"))? else {
                break;
            };
            let bytes = key_bytes(cx.reg, self.key.node, &k)
                .map_err(|e| cx.fail::<DeErr<A::Error>>(e).0)?;
            match seen.get(&bytes) {
                Some(&at) => out[at].1 = v,
                None => {
                    cx.check_len::<DeErr<A::Error>>(out.len() + 1)
                        .map_err(|e| e.0)?;
                    seen.insert(bytes, out.len());
                    out.push((k, v));
                }
            }
        }
        if let Some((module, k)) = self.sorted {
            out.sort_by(|a, b| cmp_keys(cx.reg, module, k, &a.0, &b.0));
        }
        Ok(HotVal::list(
            out.into_iter()
                .map(|(k, v)| HotVal::tuple(vec![k, v]))
                .collect(),
        ))
    }
}

/// A `Result`.
struct ResultV<'a> {
    ok: Dec<'a>,
    err: Dec<'a>,
}

impl<'de> Visitor<'de> for ResultV<'_> {
    type Value = HotVal;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a `Result`")
    }

    fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<HotVal, A::Error> {
        let names = vec![vec!["Ok".to_string()], vec!["Err".to_string()]];
        let (vi, var) = data.variant_seed(VariantId {
            cx: self.ok.cx,
            names: &names,
        })?;
        let (name, seed) = if vi == 0 {
            ("Ok", self.ok)
        } else {
            ("Err", self.err)
        };
        let v = var.newtype_variant_seed(seed)?;
        Ok(HotVal::Enum {
            ty: Rc::from("Result"),
            variant: Rc::from(name),
            fields: EnumFields::Tuple(vec![v]),
        })
    }
}

/// A variant, by index (postcard) or by name (JSON).
struct VariantId<'a> {
    cx: &'a Cx<'a>,
    /// The accepted names of each variant.
    names: &'a [Vec<String>],
}

impl<'de> DeserializeSeed<'de> for VariantId<'_> {
    type Value = usize;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<usize, D::Error> {
        d.deserialize_identifier(self)
    }
}

impl<'de> Visitor<'de> for VariantId<'_> {
    type Value = usize;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a variant")
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<usize, E> {
        match usize::try_from(v) {
            Ok(i) if i < self.names.len() => Ok(i),
            _ => Err(self
                .cx
                .malformed::<DeErr<E>>(format!(
                    "variant index {v} out of range (the enum has {})",
                    self.names.len()
                ))
                .0),
        }
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<usize, E> {
        self.names
            .iter()
            .position(|ns| ns.iter().any(|n| n == v))
            .ok_or_else(|| {
                let all: Vec<&str> = self
                    .names
                    .iter()
                    .filter_map(|n| n.first())
                    .map(String::as_str)
                    .collect();
                self.cx
                    .malformed::<DeErr<E>>(format!(
                        "unknown variant `{v}`, expected one of {}",
                        all.join(", ")
                    ))
                    .0
            })
    }

    fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<usize, E> {
        match std::str::from_utf8(v) {
            Ok(s) => self.visit_str(s),
            Err(_) => Err(self.cx.malformed::<DeErr<E>>("variant name is not UTF-8").0),
        }
    }
}

/// An enum declared in interpreted code.
struct EnumV<'a> {
    dec: Dec<'a>,
    def: &'a TypeDef,
}

impl<'de> Visitor<'de> for EnumV<'_> {
    type Value = HotVal;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "enum `{}`", self.def.name)
    }

    fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<HotVal, A::Error> {
        let TypeKind::Enum { variants, .. } = &self.def.kind else {
            return Err(de::Error::custom("not an enum"));
        };
        let names: Vec<Vec<String>> = variants
            .iter()
            .enumerate()
            .map(|(i, v)| variant_de_names(self.def, i, &v.name))
            .collect();
        let (vi, var) = data.variant_seed(VariantId {
            cx: self.dec.cx,
            names: &names,
        })?;
        let vdef = &variants[vi];
        let fv = Fields {
            dec: self.dec,
            def: self.def,
            variant: Some(vi),
        };
        let fields = match &vdef.fields {
            FieldsDef::Unit => {
                var.unit_variant()?;
                EnumFields::Unit
            }
            FieldsDef::Tuple(_) if is_newtype(&vdef.fields) && !fv.skipped(0) => {
                let v = var.newtype_variant_seed(fv.field_seed(0))?;
                EnumFields::Tuple(vec![v])
            }
            FieldsDef::Tuple(_) => {
                let n = fv.kept();
                EnumFields::Tuple(var.tuple_variant(n, fv)?)
            }
            FieldsDef::Named(list) => {
                let vals = match self.dec.cx.fmt {
                    Format::Postcard => var.tuple_variant(fv.kept(), fv)?,
                    Format::Json => var.struct_variant(&[], fv)?,
                };
                EnumFields::Named(list.iter().map(|f| Rc::from(&*f.name)).zip(vals).collect())
            }
        };
        let r: Result<HotVal, A::Error> = Ok(HotVal::Enum {
            ty: self.def.name.clone(),
            variant: Rc::from(&*vdef.name),
            fields,
        });
        r
    }
}

/// The fields of a struct or of a variant, read into declaration order.
#[derive(Clone, Copy)]
struct Fields<'a> {
    dec: Dec<'a>,
    def: &'a TypeDef,
    variant: Option<usize>,
}

impl<'a> Fields<'a> {
    fn list(&self) -> &'a [FieldDef] {
        fields_of(self.def, self.variant).0.list()
    }

    fn attrs(&self) -> Vec<SerdeField> {
        fields_of(self.def, self.variant).1
    }

    fn skipped(&self, i: usize) -> bool {
        self.attrs().get(i).is_some_and(|a| a.skip_de)
    }

    fn kept(&self) -> usize {
        self.attrs().iter().filter(|a| !a.skip_de).count()
    }

    fn field_seed(&self, i: usize) -> Dec<'a> {
        self.dec
            .hint(&self.def.module, &self.list()[i].hint, Some(self.def))
    }

    /// The value of field `i` when the input does not give it.
    fn default_of<E: de::Error>(&self, i: usize, missing: bool) -> Result<HotVal, E> {
        let f = &self.list()[i];
        let a = &self.attrs()[i];
        let defaulted = !missing || a.default || (self.variant.is_none() && self.def.serde.default);
        if defaulted {
            if let Some(v) = f.hint.default_value(self.dec.cx.reg, &self.def.module) {
                return Ok(v);
            }
            return Err(self
                .dec
                .cx
                .malformed::<DeErr<E>>(format!(
                    "field `{}` of `{}` has no default value the codec can build",
                    f.name, self.def.name
                ))
                .0);
        }
        // serde reads a missing `Option` field as `None`.
        if self.is_option(&f.hint) {
            return Ok(HotVal::none());
        }
        Err(self
            .dec
            .cx
            .malformed::<DeErr<E>>(format!("missing field `{}`", unraw(&f.name)))
            .0)
    }

    fn is_option(&self, hint: &TypeHint) -> bool {
        let mut h = hint;
        let mut module: &str = &self.def.module;
        for _ in 0..32 {
            match h {
                TypeHint::Option(_) => return true,
                TypeHint::Box(inner) => h = inner,
                TypeHint::Named(segs) => match self.dec.cx.reg.resolve_type(module, segs) {
                    Some(TypeRef::Alias(m, t)) => {
                        module = m;
                        h = t;
                    }
                    _ => return false,
                },
                _ => return false,
            }
        }
        false
    }

    /// Reads the fields (a struct body) with the framing of their kind.
    fn read<'de, D: Deserializer<'de>>(
        self,
        d: D,
        fields: &'a FieldsDef,
    ) -> Result<Vec<HotVal>, D::Error> {
        match fields {
            FieldsDef::Unit => {
                d.deserialize_unit_struct("", UnitV)?;
                Ok(Vec::new())
            }
            FieldsDef::Tuple(_) if is_newtype(fields) && !self.skipped(0) => {
                Ok(vec![self.field_seed(0).deserialize(d)?])
            }
            FieldsDef::Tuple(_) => match self.dec.cx.fmt {
                Format::Postcard => d.deserialize_tuple(self.kept(), self),
                Format::Json => d.deserialize_tuple_struct("", self.kept(), self),
            },
            FieldsDef::Named(_) => match self.dec.cx.fmt {
                Format::Postcard => d.deserialize_tuple(self.kept(), self),
                Format::Json => d.deserialize_struct("", &[], self),
            },
        }
    }

    /// A `#[serde(transparent)]` struct: its one kept field, the others from their defaults.
    fn transparent<'de, D: Deserializer<'de>>(self, d: D) -> Result<Vec<HotVal>, D::Error> {
        let n = self.list().len();
        let mut out = Vec::with_capacity(n);
        let mut taken = Some(d);
        for i in 0..n {
            if self.skipped(i) {
                out.push(self.default_of(i, false)?);
            } else if let Some(d) = taken.take() {
                out.push(self.field_seed(i).deserialize(d)?);
            }
        }
        Ok(out)
    }
}

/// A unit struct (`null` in JSON, nothing in postcard).
struct UnitV;

impl<'de> Visitor<'de> for UnitV {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a unit struct")
    }

    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        Ok(())
    }
}

impl<'de> Visitor<'de> for Fields<'_> {
    type Value = Vec<HotVal>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.variant {
            None => write!(f, "struct `{}`", self.def.name),
            Some(_) => write!(f, "a variant of `{}`", self.def.name),
        }
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<HotVal>, A::Error> {
        let list = self.list();
        let attrs = self.attrs();
        let mut out = Vec::with_capacity(list.len());
        let mut read = 0;
        for (i, f) in list.iter().enumerate() {
            if attrs[i].skip_de {
                out.push(self.default_of(i, false)?);
                continue;
            }
            let r = seq.next_element_seed(self.field_seed(i));
            match self.dec.cx.seg(r, || format!(".{}", f.name))? {
                Some(v) => out.push(v),
                None if attrs[i].default || (self.variant.is_none() && self.def.serde.default) => {
                    out.push(self.default_of(i, true)?)
                }
                None => return Err(de::Error::invalid_length(read, &self)),
            }
            read += 1;
        }
        Ok(out)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Vec<HotVal>, A::Error> {
        let list = self.list();
        let attrs = self.attrs();
        let (_, rule) = field_rules(self.def, self.variant);
        let names: Vec<Vec<String>> = list
            .iter()
            .zip(&attrs)
            .map(|(f, a)| {
                if a.skip_de {
                    Vec::new()
                } else {
                    field_de_names(rule, f, a)
                }
            })
            .collect();
        let mut vals: Vec<Option<HotVal>> = vec![None; list.len()];
        while let Some(key) = map.next_key::<String>()? {
            match names.iter().position(|ns| ns.contains(&key)) {
                Some(i) => {
                    if vals[i].is_some() {
                        return Err(self
                            .dec
                            .cx
                            .malformed::<DeErr<A::Error>>(format!("duplicate field `{key}`"))
                            .0);
                    }
                    let r = map.next_value_seed(self.field_seed(i));
                    vals[i] = Some(self.dec.cx.seg(r, || format!(".{}", list[i].name))?);
                }
                None if self.def.serde.deny_unknown_fields => {
                    return Err(self
                        .dec
                        .cx
                        .malformed::<DeErr<A::Error>>(format!("unknown field `{key}`"))
                        .0);
                }
                None => {
                    map.next_value::<de::IgnoredAny>()?;
                }
            }
        }
        vals.into_iter()
            .enumerate()
            .map(|(i, v)| match v {
                Some(v) => Ok(v),
                None => self.default_of(i, !attrs[i].skip_de),
            })
            .collect()
    }
}
