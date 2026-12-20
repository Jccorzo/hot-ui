//! Types declared in interpreted code: the [`TypeRegistry`] of struct and enum schemas.
//!
//! Every struct or enum a module declares gets a [`TypeId`]. A declaration that changes (a field
//! added, removed, renamed or retyped; a variant changed) gets a new id, and the old one records
//! the new one in [`TypeDef::superseded_by`]; values built from the old version are carried over
//! with [`TypeRegistry::migrate_value`], field by field by name. Types are namespaced per
//! module: two modules may each declare a `Card` without colliding.
//!
//! Field types are kept as exact [`TypeHint`]s (integer widths, container kinds) so a value can
//! later be checked or encoded against its declaration.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use rustc_hash::FxHashMap;

pub use crate::serde_attrs::{SerdeAttrs, UnsupportedSerdeAttr};
use crate::value::{EnumFields, HotVal, StructShape, StructVal};

/// The id of one version of one type declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeId(pub u32);

/// The declared type of a field, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TypeHint {
    /// `()`.
    Unit,
    /// `bool`.
    Bool,
    /// `char`.
    Char,
    /// `i8` .. `i128`, `isize` (`bits` 0 for `isize`).
    Int {
        /// Width in bits; 0 for `isize`.
        bits: u8,
    },
    /// `u8` .. `u128`, `usize` (`bits` 0 for `usize`).
    UInt {
        /// Width in bits; 0 for `usize`.
        bits: u8,
    },
    /// `f32` or `f64`.
    Float {
        /// 32 or 64.
        bits: u8,
    },
    /// `String`, `&str`, `Rc<str>`, `Arc<str>`, `SharedString`.
    Str,
    /// `Vec<T>` or a slice.
    Vec(Box<TypeHint>),
    /// `Option<T>`.
    Option(Box<TypeHint>),
    /// `Box<T>`, `Rc<T>`, `Arc<T>`.
    Box(Box<TypeHint>),
    /// `(A, B, ..)`.
    Tuple(Vec<TypeHint>),
    /// `[T; N]`.
    Array(Box<TypeHint>, usize),
    /// `HashMap<K, V>`.
    HashMap(Box<TypeHint>, Box<TypeHint>),
    /// `BTreeMap<K, V>`.
    BTreeMap(Box<TypeHint>, Box<TypeHint>),
    /// `Result<T, E>`.
    Result(Box<TypeHint>, Box<TypeHint>),
    /// Another named type (`Card`, `theme::Color`), with its path segments.
    Named(Vec<String>),
    /// A type not described above, as written.
    Other(String),
}

impl TypeHint {
    /// The type as Rust spells it (`Vec<String>`, `Option<i64>`).
    pub fn display(&self) -> String {
        let int = |signed: bool, bits: u8| match bits {
            0 if signed => "isize".to_string(),
            0 => "usize".to_string(),
            b if signed => format!("i{b}"),
            b => format!("u{b}"),
        };
        match self {
            TypeHint::Unit => "()".into(),
            TypeHint::Bool => "bool".into(),
            TypeHint::Char => "char".into(),
            TypeHint::Int { bits } => int(true, *bits),
            TypeHint::UInt { bits } => int(false, *bits),
            TypeHint::Float { bits } => format!("f{bits}"),
            TypeHint::Str => "String".into(),
            TypeHint::Vec(h) => format!("Vec<{}>", h.display()),
            TypeHint::Option(h) => format!("Option<{}>", h.display()),
            TypeHint::Box(h) => format!("Box<{}>", h.display()),
            TypeHint::Tuple(hs) => format!(
                "({})",
                hs.iter()
                    .map(TypeHint::display)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            TypeHint::Array(h, n) => format!("[{}; {n}]", h.display()),
            TypeHint::HashMap(k, v) => format!("HashMap<{}, {}>", k.display(), v.display()),
            TypeHint::BTreeMap(k, v) => format!("BTreeMap<{}, {}>", k.display(), v.display()),
            TypeHint::Result(t, e) => format!("Result<{}, {}>", t.display(), e.display()),
            TypeHint::Named(path) => path.join("::"),
            TypeHint::Other(s) => s.clone(),
        }
    }

    /// The hint for a `syn` type.
    pub fn from_syn(ty: &syn::Type) -> TypeHint {
        match ty {
            syn::Type::Reference(r) => match &*r.elem {
                syn::Type::Path(p) if p.path.is_ident("str") => TypeHint::Str,
                syn::Type::Slice(s) => TypeHint::Vec(Box::new(TypeHint::from_syn(&s.elem))),
                other => TypeHint::from_syn(other),
            },
            syn::Type::Paren(p) => TypeHint::from_syn(&p.elem),
            syn::Type::Group(g) => TypeHint::from_syn(&g.elem),
            syn::Type::Tuple(t) if t.elems.is_empty() => TypeHint::Unit,
            syn::Type::Tuple(t) => {
                TypeHint::Tuple(t.elems.iter().map(TypeHint::from_syn).collect())
            }
            syn::Type::Slice(s) => TypeHint::Vec(Box::new(TypeHint::from_syn(&s.elem))),
            syn::Type::Array(a) => {
                let len = match &a.len {
                    syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Int(i),
                        ..
                    }) => i.base10_parse::<usize>().unwrap_or(0),
                    _ => 0,
                };
                TypeHint::Array(Box::new(TypeHint::from_syn(&a.elem)), len)
            }
            syn::Type::Path(p) if p.qself.is_none() => {
                let segs: Vec<String> = p
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                let last = p.path.segments.last();
                let args: Vec<TypeHint> = match last.map(|s| &s.arguments) {
                    Some(syn::PathArguments::AngleBracketed(a)) => a
                        .args
                        .iter()
                        .filter_map(|g| match g {
                            syn::GenericArgument::Type(t) => Some(TypeHint::from_syn(t)),
                            _ => None,
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                let arg = |i: usize| Box::new(args.get(i).cloned().unwrap_or(TypeHint::Unit));
                match segs.last().map(String::as_str).unwrap_or("") {
                    "bool" => TypeHint::Bool,
                    "char" => TypeHint::Char,
                    "i8" => TypeHint::Int { bits: 8 },
                    "i16" => TypeHint::Int { bits: 16 },
                    "i32" => TypeHint::Int { bits: 32 },
                    "i64" => TypeHint::Int { bits: 64 },
                    "i128" => TypeHint::Int { bits: 128 },
                    "isize" => TypeHint::Int { bits: 0 },
                    "u8" => TypeHint::UInt { bits: 8 },
                    "u16" => TypeHint::UInt { bits: 16 },
                    "u32" => TypeHint::UInt { bits: 32 },
                    "u64" => TypeHint::UInt { bits: 64 },
                    "u128" => TypeHint::UInt { bits: 128 },
                    "usize" => TypeHint::UInt { bits: 0 },
                    "f32" => TypeHint::Float { bits: 32 },
                    "f64" => TypeHint::Float { bits: 64 },
                    "String" | "str" | "SharedString" => TypeHint::Str,
                    "Rc" | "Arc" if matches!(args.first(), Some(TypeHint::Str)) => TypeHint::Str,
                    "Vec" | "VecDeque" => TypeHint::Vec(arg(0)),
                    "Option" => TypeHint::Option(arg(0)),
                    "Box" | "Rc" | "Arc" => TypeHint::Box(arg(0)),
                    "HashMap" => TypeHint::HashMap(arg(0), arg(1)),
                    "BTreeMap" => TypeHint::BTreeMap(arg(0), arg(1)),
                    "Result" if args.len() == 2 => TypeHint::Result(arg(0), arg(1)),
                    _ => TypeHint::Named(segs),
                }
            }
            other => TypeHint::Other(quote::ToTokens::to_token_stream(other).to_string()),
        }
    }

    /// The value a field of this type takes under `#[derive(Default)]`, when it is known.
    pub fn default_value(&self, registry: &TypeRegistry, module: &str) -> Option<HotVal> {
        self.default_in(registry, module, 0)
    }

    fn default_in(&self, registry: &TypeRegistry, module: &str, depth: u32) -> Option<HotVal> {
        if depth > 32 {
            return None;
        }
        let d = depth + 1;
        Some(match self {
            TypeHint::Unit => HotVal::Unit,
            TypeHint::Bool => HotVal::Bool(false),
            TypeHint::Char => HotVal::Char('\0'),
            TypeHint::Int { .. } | TypeHint::UInt { .. } => HotVal::Int(0),
            TypeHint::Float { .. } => HotVal::Float(0.0),
            TypeHint::Str => HotVal::str(""),
            TypeHint::Vec(_) | TypeHint::HashMap(..) | TypeHint::BTreeMap(..) => {
                HotVal::list(Vec::new())
            }
            TypeHint::Option(_) => HotVal::none(),
            TypeHint::Box(inner) => inner.default_in(registry, module, d)?,
            TypeHint::Tuple(items) => HotVal::tuple(
                items
                    .iter()
                    .map(|t| t.default_in(registry, module, d))
                    .collect::<Option<Vec<_>>>()?,
            ),
            TypeHint::Array(item, n) => {
                let v = item.default_in(registry, module, d)?;
                HotVal::list(vec![v; *n])
            }
            TypeHint::Named(segs) => match registry.resolve_type(module, segs)? {
                TypeRef::Def(id) => registry.default_value(id)?,
                TypeRef::Alias(m, target) => target.default_in(registry, m, d)?,
            },
            TypeHint::Result(..) | TypeHint::Other(_) => return None,
        })
    }
}

/// One field of a struct or of a struct-like enum variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldDef {
    /// The field name (`"0"`, `"1"` for tuple fields).
    pub name: Arc<str>,
    /// Its declared type.
    pub hint: TypeHint,
}

/// The fields of a struct or variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldsDef {
    /// No fields.
    Unit,
    /// Positional fields.
    Tuple(Vec<FieldDef>),
    /// Named fields.
    Named(Vec<FieldDef>),
}

impl FieldsDef {
    fn from_syn(fields: &syn::Fields) -> FieldsDef {
        let def = |name: String, f: &syn::Field| FieldDef {
            name: Arc::from(name),
            hint: TypeHint::from_syn(&f.ty),
        };
        match fields {
            syn::Fields::Unit => FieldsDef::Unit,
            syn::Fields::Unnamed(u) => FieldsDef::Tuple(
                u.unnamed
                    .iter()
                    .enumerate()
                    .map(|(i, f)| def(i.to_string(), f))
                    .collect(),
            ),
            syn::Fields::Named(n) => FieldsDef::Named(
                n.named
                    .iter()
                    .map(|f| {
                        def(
                            f.ident.as_ref().map(|i| i.to_string()).unwrap_or_default(),
                            f,
                        )
                    })
                    .collect(),
            ),
        }
    }

    /// The fields, in order.
    pub fn list(&self) -> &[FieldDef] {
        match self {
            FieldsDef::Unit => &[],
            FieldsDef::Tuple(f) | FieldsDef::Named(f) => f,
        }
    }
}

/// One variant of an enum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantDef {
    /// The variant name.
    pub name: Arc<str>,
    /// Its fields.
    pub fields: FieldsDef,
}

/// What a type is.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TypeKind {
    /// A struct, with the shape its values carry.
    Struct {
        /// The fields.
        fields: FieldsDef,
    },
    /// An enum.
    Enum {
        /// The variants, in order.
        variants: Vec<VariantDef>,
        /// The variant marked `#[default]`.
        default_variant: Option<usize>,
    },
}

/// A struct or enum declaration as written in a module, before the registry gives it a
/// [`TypeId`]. Plain data, so a declaration read on one thread can be declared on another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeDecl {
    /// The type name.
    pub name: String,
    /// Struct or enum, with fields or variants.
    pub kind: TypeKind,
    /// Whether it has `#[derive(Default)]`.
    pub derives_default: bool,
    /// Its `#[serde(..)]` attributes, for the wire codec.
    pub serde: SerdeAttrs,
}

impl TypeDecl {
    /// The declaration of a struct or enum item (`None` for any other item).
    pub fn from_syn(item: &syn::Item) -> Option<TypeDecl> {
        let (ident, attrs, kind) = match item {
            syn::Item::Struct(s) => (
                &s.ident,
                &s.attrs,
                TypeKind::Struct {
                    fields: FieldsDef::from_syn(&s.fields),
                },
            ),
            syn::Item::Enum(e) => (
                &e.ident,
                &e.attrs,
                TypeKind::Enum {
                    variants: e
                        .variants
                        .iter()
                        .map(|v| VariantDef {
                            name: Arc::from(v.ident.to_string()),
                            fields: FieldsDef::from_syn(&v.fields),
                        })
                        .collect(),
                    default_variant: e
                        .variants
                        .iter()
                        .position(|v| v.attrs.iter().any(|a| a.path().is_ident("default"))),
                },
            ),
            _ => return None,
        };
        let derives_default = attrs.iter().any(|a| {
            a.path().is_ident("derive")
                && a.parse_args_with(
                    syn::punctuated::Punctuated::<syn::Path, syn::Token![,]>::parse_terminated,
                )
                .is_ok_and(|ps| {
                    ps.iter()
                        .any(|p| p.segments.last().is_some_and(|s| s.ident == "Default"))
                })
        });
        Some(TypeDecl {
            name: ident.to_string(),
            kind,
            derives_default,
            serde: SerdeAttrs::from_item(item, derives_default),
        })
    }
}

/// One version of one type declaration.
#[derive(Debug)]
pub struct TypeDef {
    /// The id of this version.
    pub id: TypeId,
    /// The module that declares it.
    pub module: Rc<str>,
    /// The type name.
    pub name: Rc<str>,
    /// Struct or enum, with fields or variants.
    pub kind: TypeKind,
    /// Whether it has `#[derive(Default)]`.
    pub derives_default: bool,
    /// The struct shape values of this version carry (structs with named fields only).
    pub shape: Option<Rc<StructShape>>,
    /// Its `#[serde(..)]` attributes, for the wire codec.
    pub serde: SerdeAttrs,
    superseded: Cell<Option<TypeId>>,
}

impl TypeDef {
    /// The version that replaced this one, if the declaration has changed since.
    pub fn superseded_by(&self) -> Option<TypeId> {
        self.superseded.get()
    }
}

/// The struct and enum declarations of the modules of one engine, by module and name, with every
/// version kept so older values can still be read and migrated.
#[derive(Default, Debug)]
pub struct TypeRegistry {
    defs: Vec<Rc<TypeDef>>,
    current: FxHashMap<(Rc<str>, Rc<str>), TypeId>,
    aliases: FxHashMap<(Rc<str>, Rc<str>), TypeHint>,
    /// Whether a declaration was ever changed or removed (until then no value can be stale).
    changed: bool,
    /// What each module declares and imports: how a name used in a module is resolved.
    names: crate::resolve::Names,
}

/// What a type name means in a module: a struct or enum, or an alias (with the module that
/// declares it, where its target's names are resolved).
#[derive(Clone, Copy, Debug)]
pub(crate) enum TypeRef<'a> {
    Def(TypeId),
    Alias(&'a str, &'a TypeHint),
}

impl TypeRegistry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Declares `type Name = ...;` of `module` (replacing an earlier alias of that name).
    pub fn declare_alias(&mut self, module: &str, item: &syn::ItemType) {
        self.aliases.insert(
            (Rc::from(module), Rc::from(item.ident.to_string())),
            TypeHint::from_syn(&item.ty),
        );
    }

    /// Forgets every alias of `module` (before its aliases are declared again).
    pub fn clear_aliases(&mut self, module: &str) {
        self.aliases.retain(|(m, _), _| &**m != module);
    }

    /// What alias `name` stands for in `module`: an alias `module` declares, or one it
    /// imports with `use` (see [`TypeRegistry::lookup`] for the names accepted).
    pub fn alias(&self, module: &str, name: &str) -> Option<&TypeHint> {
        let segs: Vec<String> = name.split("::").map(str::to_string).collect();
        match self.resolve_type(module, &segs)? {
            TypeRef::Alias(_, hint) => Some(hint),
            TypeRef::Def(_) => None,
        }
    }

    /// What the type path `segs` names in `module`: a type or alias it declares, one it imports
    /// with `use`, or one a path reaches (`models::Order`, `crate::models::Order`,
    /// `super::Order`). The one place type names are resolved.
    pub(crate) fn resolve_type(&self, module: &str, segs: &[String]) -> Option<TypeRef<'_>> {
        if let [name] = segs {
            if let Some(found) = self.declared(module, name) {
                return Some(found);
            }
        }
        use crate::resolve::{Kind, Ns, Resolution, Target};
        match self.names.resolve(module, segs, Ns::Type) {
            Resolution::Found(Target::Item {
                module: m,
                name,
                kind: Kind::Struct { .. } | Kind::Enum | Kind::Alias,
                rest,
            }) if rest.is_empty() => self.declared(&m, &name),
            Resolution::Found(_) | Resolution::Failed(_) => None,
            // A module the registry has no names for (types declared directly), by its name.
            Resolution::Unknown { .. } => match segs {
                [prefix @ .., name] if !prefix.is_empty() => {
                    self.declared(&prefix.join("::"), name)
                }
                _ => None,
            },
        }
    }

    /// The current id of the struct or enum `name` that `module` itself declares (what code
    /// compiled for one version of the module may depend on).
    pub(crate) fn lookup_declared(&self, module: &str, name: &str) -> Option<TypeId> {
        self.current
            .get(&(Rc::from(module), Rc::from(name)))
            .copied()
    }

    /// The modules that declare a struct or enum named `name`.
    pub(crate) fn modules_declaring(&self, name: &str) -> Vec<Rc<str>> {
        self.current
            .keys()
            .filter(|(_, n)| &**n == name)
            .map(|(m, _)| m.clone())
            .collect()
    }

    /// The type or alias `name` that `module` itself declares.
    fn declared(&self, module: &str, name: &str) -> Option<TypeRef<'_>> {
        let key = (Rc::from(module), Rc::from(name));
        if let Some(id) = self.current.get(&key) {
            return Some(TypeRef::Def(*id));
        }
        self.aliases
            .get_key_value(&key)
            .map(|((m, _), hint)| TypeRef::Alias(m, hint))
    }

    /// The names module `module` declares and imports (replacing what it had), with the
    /// associated functions it declares.
    pub(crate) fn set_names(
        &mut self,
        module: &str,
        names: crate::resolve::ModuleNames,
        assoc: Vec<String>,
    ) {
        self.names.set(module, names, assoc);
    }

    /// How names are resolved in the modules.
    pub(crate) fn names(&self) -> &crate::resolve::Names {
        &self.names
    }

    /// Forgets module `module`: its types (old versions stay readable by id), aliases and names.
    pub(crate) fn remove_module(&mut self, module: &str) {
        for name in self.names_in(module) {
            self.remove(module, &name);
        }
        self.clear_aliases(module);
        self.names.remove(module);
    }

    /// Declares `type Name = ...;` of `module` from its target type.
    pub fn declare_alias_hint(&mut self, module: &str, name: &str, hint: TypeHint) {
        self.aliases
            .insert((Rc::from(module), Rc::from(name)), hint);
    }

    /// Declares (or redeclares) a struct or enum of `module` from its source item. An unchanged
    /// declaration keeps its id; a changed one gets a new id and supersedes the old.
    pub fn declare(&mut self, module: &str, item: &syn::Item) -> Option<TypeId> {
        TypeDecl::from_syn(item).map(|decl| self.declare_decl(module, &decl))
    }

    /// Declares (or redeclares) `decl` in `module`: an unchanged declaration keeps its id, a
    /// changed one gets a new id and supersedes the old.
    pub fn declare_decl(&mut self, module: &str, decl: &TypeDecl) -> TypeId {
        let name: Rc<str> = Rc::from(decl.name.as_str());
        let module: Rc<str> = Rc::from(module);
        let key = (module.clone(), name.clone());
        if let Some(old) = self
            .current
            .get(&key)
            .map(|id| self.defs[id.0 as usize].clone())
        {
            if old.kind == decl.kind
                && old.derives_default == decl.derives_default
                && old.serde == decl.serde
            {
                return old.id;
            }
        }
        let id = TypeId(self.defs.len() as u32);
        let shape = match &decl.kind {
            TypeKind::Struct {
                fields: FieldsDef::Named(fields),
            } => Some(Rc::new(StructShape {
                type_id: id.0,
                type_name: name.clone(),
                names: fields.iter().map(|f| Rc::from(&*f.name)).collect(),
            })),
            _ => None,
        };
        if let Some(old) = self.current.get(&key) {
            self.defs[old.0 as usize].superseded.set(Some(id));
            self.changed = true;
        }
        self.defs.push(Rc::new(TypeDef {
            id,
            module,
            name,
            kind: decl.kind.clone(),
            derives_default: decl.derives_default,
            shape,
            serde: decl.serde.clone(),
            superseded: Cell::new(None),
        }));
        self.current.insert(key, id);
        id
    }

    /// Forgets that `module` declares `name` (the declaration was removed). Old versions stay
    /// readable by id.
    pub fn remove(&mut self, module: &str, name: &str) {
        if self
            .current
            .remove(&(Rc::from(module), Rc::from(name)))
            .is_some()
        {
            self.changed = true;
        }
    }

    /// Whether `id` is the version of its type that its module declares now.
    pub fn is_current(&self, id: TypeId) -> bool {
        self.get(id)
            .is_some_and(|d| self.current.get(&(d.module.clone(), d.name.clone())) == Some(&id))
    }

    /// Whether `value` holds a struct built from a version of its type that is no longer
    /// current (changed or removed by a later upsert).
    ///
    /// A value nested more than 256 levels deep counts as stale (so
    /// [`TypeRegistry::migrate_checked`] refuses it): the walks recurse once per level.
    pub fn is_stale(&self, value: &HotVal) -> bool {
        if !self.changed {
            return false;
        }
        if too_deep(value) {
            return true;
        }
        self.stale_in(value, &mut Walked::default())
    }

    fn stale_in(&self, value: &HotVal, seen: &mut Walked<bool>) -> bool {
        walk_once(value, seen, |seen| self.stale_parts(value, seen))
    }

    fn stale_parts(&self, value: &HotVal, seen: &mut Walked<bool>) -> bool {
        match value {
            HotVal::Struct(s) => {
                s.shape()
                    .is_some_and(|shape| !self.is_current(TypeId(shape.type_id)))
                    || s.fields.iter().any(|(_, v)| self.stale_in(v, seen))
            }
            HotVal::List(items) => items.iter().any(|v| self.stale_in(v, seen)),
            HotVal::Tuple(items) => items.iter().any(|v| self.stale_in(v, seen)),
            HotVal::Opt(Some(v)) => self.stale_in(v, seen),
            HotVal::Enum { fields, .. } => match fields {
                EnumFields::Unit => false,
                EnumFields::Tuple(v) => v.iter().any(|x| self.stale_in(x, seen)),
                EnumFields::Named(v) => v.iter().any(|(_, x)| self.stale_in(x, seen)),
            },
            _ => false,
        }
    }

    /// Carries a value that outlived an upsert over to the types declared now, refusing what
    /// cannot be carried: `Ok(None)` when nothing in it is stale, `Ok(Some(new))` when it was
    /// migrated (fields matched by name, new fields from their defaults, removed fields
    /// dropped), and `Err(why)` when a kept field's value no longer fits its declared type or
    /// the struct's type was removed, or the value is nested more than 256 levels deep (more
    /// than the engine builds with its default limits; the walk recurses once per level, so a
    /// deeper value could overflow the stack).
    pub fn migrate_checked(&self, value: &HotVal) -> Result<Option<HotVal>, String> {
        if !self.is_stale(value) {
            return Ok(None);
        }
        if too_deep(value) {
            return Err(format!(
                "the kept value is nested more than {MAX_WALK_DEPTH} levels deep"
            ));
        }
        self.migrate_strict(value, &mut Walked::default(), &mut Fits::default())
            .map(Some)
    }

    fn migrate_strict(
        &self,
        value: &HotVal,
        seen: &mut Walked<HotVal>,
        fits: &mut Fits,
    ) -> Result<HotVal, String> {
        try_walk_once(value, seen, |seen| {
            self.migrate_strict_parts(value, seen, fits)
        })
    }

    fn migrate_strict_parts(
        &self,
        value: &HotVal,
        seen: &mut Walked<HotVal>,
        fits: &mut Fits,
    ) -> Result<HotVal, String> {
        match value {
            HotVal::Struct(s) => {
                let fields = s
                    .fields
                    .iter()
                    .map(|(k, v)| Ok((k.clone(), self.migrate_strict(v, seen, fits)?)))
                    .collect::<Result<Vec<(Rc<str>, HotVal)>, String>>()?;
                let Some(shape) = s.shape() else {
                    return Ok(HotVal::Struct(Rc::new(StructVal::new(
                        s.name.clone(),
                        fields,
                    ))));
                };
                let old = TypeId(shape.type_id);
                let new = self.latest(old);
                let def = self
                    .get(new)
                    .filter(|_| self.is_current(new))
                    .ok_or_else(|| format!("type `{}` no longer exists", shape.type_name))?;
                let Some(new_shape) = &def.shape else {
                    return Err(format!(
                        "`{}` is no longer a struct with named fields",
                        def.name
                    ));
                };
                let vals = def
                    .kind_fields()
                    .iter()
                    .map(|f| match fields.iter().find(|(k, _)| **k == *f.name) {
                        Some((_, v)) if hint_fits(self, &def.module, &f.hint, v, fits) => {
                            Ok(v.clone())
                        }
                        Some((_, v)) => Err(format!(
                            "field `{}` of `{}` is now `{}`, and the kept value {} does not fit",
                            f.name,
                            def.name,
                            f.hint.display(),
                            // Shown as the engine shows values in diagnostics: cut at
                            // the string limit, however much text the value would make.
                            match v {
                                HotVal::Str(_) => crate::text::preview(v),
                                v => crate::text::display_preview(v),
                            }
                        )),
                        None => f.hint.default_value(self, &def.module).ok_or_else(|| {
                            format!(
                                "new field `{}` of `{}` has no default value",
                                f.name, def.name
                            )
                        }),
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                Ok(HotVal::Struct(Rc::new(StructVal::with_shape(
                    new_shape.clone(),
                    vals,
                ))))
            }
            HotVal::List(items) => Ok(HotVal::list(
                items
                    .iter()
                    .map(|v| self.migrate_strict(v, seen, fits))
                    .collect::<Result<_, _>>()?,
            )),
            HotVal::Opt(Some(v)) => Ok(HotVal::some(self.migrate_strict(v, seen, fits)?)),
            HotVal::Tuple(items) => Ok(HotVal::tuple(
                items
                    .iter()
                    .map(|v| self.migrate_strict(v, seen, fits))
                    .collect::<Result<_, _>>()?,
            )),
            HotVal::Enum {
                ty,
                variant,
                fields,
            } => Ok(HotVal::Enum {
                ty: ty.clone(),
                variant: variant.clone(),
                fields: match fields {
                    EnumFields::Unit => EnumFields::Unit,
                    EnumFields::Tuple(v) => EnumFields::Tuple(
                        v.iter()
                            .map(|x| self.migrate_strict(x, seen, fits))
                            .collect::<Result<_, _>>()?,
                    ),
                    EnumFields::Named(v) => EnumFields::Named(
                        v.iter()
                            .map(|(k, x)| Ok((k.clone(), self.migrate_strict(x, seen, fits)?)))
                            .collect::<Result<_, String>>()?,
                    ),
                },
            }),
            other => Ok(other.clone()),
        }
    }

    /// The names of the types `module` currently declares.
    pub fn names_in(&self, module: &str) -> Vec<Rc<str>> {
        self.current
            .keys()
            .filter(|(m, _)| &**m == module)
            .map(|(_, n)| n.clone())
            .collect()
    }

    /// The current id of the struct or enum `name` names in `module`: one the module declares,
    /// one it imports with `use` (`use crate::models::Order;`, `use models::Order as O;`, a glob,
    /// a `pub use` re-export), or a path (`models::Order`, `crate::models::Order`,
    /// `super::Order`), resolved as the engine resolves names in that module.
    pub fn lookup(&self, module: &str, name: &str) -> Option<TypeId> {
        let segs: Vec<String> = name.split("::").map(str::to_string).collect();
        match self.resolve_type(module, &segs)? {
            TypeRef::Def(id) => Some(id),
            TypeRef::Alias(..) => None,
        }
    }

    /// The declaration version `id`.
    pub fn get(&self, id: TypeId) -> Option<&Rc<TypeDef>> {
        self.defs.get(id.0 as usize)
    }

    /// The newest version of the type `id` is a version of.
    pub fn latest(&self, mut id: TypeId) -> TypeId {
        while let Some(next) = self.get(id).and_then(|d| d.superseded_by()) {
            id = next;
        }
        id
    }

    /// The value of type `id` under `#[derive(Default)]` (or the `#[default]` unit variant of an
    /// enum), when the type has one.
    pub fn default_value(&self, id: TypeId) -> Option<HotVal> {
        let def = self.get(id)?;
        match &def.kind {
            TypeKind::Struct { fields } if def.derives_default => {
                let vals = fields
                    .list()
                    .iter()
                    .map(|f| f.hint.default_value(self, &def.module))
                    .collect::<Option<Vec<_>>>()?;
                Some(match (&def.shape, fields) {
                    (Some(shape), _) => {
                        HotVal::Struct(Rc::new(StructVal::with_shape(shape.clone(), vals)))
                    }
                    (None, FieldsDef::Unit) => HotVal::new_struct(def.name.clone(), Vec::new()),
                    (None, _) => HotVal::new_struct(
                        def.name.clone(),
                        fields
                            .list()
                            .iter()
                            .map(|f| Rc::from(&*f.name))
                            .zip(vals)
                            .collect(),
                    ),
                })
            }
            TypeKind::Enum {
                variants,
                default_variant: Some(ix),
            } if def.derives_default => {
                let v = variants.get(*ix)?;
                Some(HotVal::unit_variant(&def.name, &v.name))
            }
            _ => None,
        }
    }

    /// Carries a value built from an older version of a struct over to the newest version: fields
    /// are matched by name, a new field takes its default, a removed field is dropped. Values of
    /// current types, and values the registry cannot place, are returned unchanged. Nested
    /// structs, lists, options and tuples are migrated too.
    ///
    /// A list, tuple or struct the value holds more than one reference to is migrated once,
    /// and the result holds as many references to the one migrated copy.
    ///
    /// A value nested more than 256 levels deep is returned unchanged: the walk recurses once
    /// per level.
    pub fn migrate_value(&self, value: &HotVal) -> HotVal {
        if too_deep(value) {
            return value.clone();
        }
        self.migrate_shared(value, &mut Walked::default())
    }

    fn migrate_shared(&self, value: &HotVal, seen: &mut Walked<HotVal>) -> HotVal {
        walk_once(value, seen, |seen| self.migrate_parts(value, seen))
    }

    fn migrate_parts(&self, value: &HotVal, seen: &mut Walked<HotVal>) -> HotVal {
        match value {
            HotVal::Struct(s) => {
                let migrated_fields: Vec<(Rc<str>, HotVal)> = s
                    .fields
                    .iter()
                    .map(|(k, v)| (k.clone(), self.migrate_shared(v, seen)))
                    .collect();
                let Some(shape) = s.shape() else {
                    return HotVal::Struct(Rc::new(StructVal::new(
                        s.name.clone(),
                        migrated_fields,
                    )));
                };
                let old = TypeId(shape.type_id);
                let new = self.latest(old);
                let Some(def) = self.get(new) else {
                    return value.clone();
                };
                let Some(new_shape) = &def.shape else {
                    return value.clone();
                };
                if new == old {
                    return HotVal::Struct(Rc::new(StructVal::with_shape(
                        new_shape.clone(),
                        migrated_fields.into_iter().map(|(_, v)| v).collect(),
                    )));
                }
                let fields = def.kind_fields();
                let vals = fields
                    .iter()
                    .map(|f| {
                        migrated_fields
                            .iter()
                            .find(|(k, _)| **k == *f.name)
                            .map(|(_, v)| v.clone())
                            .or_else(|| f.hint.default_value(self, &def.module))
                            .unwrap_or(HotVal::Unit)
                    })
                    .collect();
                HotVal::Struct(Rc::new(StructVal::with_shape(new_shape.clone(), vals)))
            }
            HotVal::List(items) => {
                HotVal::list(items.iter().map(|v| self.migrate_shared(v, seen)).collect())
            }
            HotVal::Opt(Some(v)) => HotVal::some(self.migrate_shared(v, seen)),
            HotVal::Tuple(items) => {
                HotVal::tuple(items.iter().map(|v| self.migrate_shared(v, seen)).collect())
            }
            HotVal::Enum {
                ty,
                variant,
                fields,
            } => HotVal::Enum {
                ty: ty.clone(),
                variant: variant.clone(),
                fields: match fields {
                    EnumFields::Unit => EnumFields::Unit,
                    EnumFields::Tuple(v) => {
                        EnumFields::Tuple(v.iter().map(|x| self.migrate_shared(x, seen)).collect())
                    }
                    EnumFields::Named(v) => EnumFields::Named(
                        v.iter()
                            .map(|(k, x)| (k.clone(), self.migrate_shared(x, seen)))
                            .collect(),
                    ),
                },
            },
            other => other.clone(),
        }
    }
}

impl TypeDef {
    fn kind_fields(&self) -> &[FieldDef] {
        match &self.kind {
            TypeKind::Struct { fields } => fields.list(),
            TypeKind::Enum { .. } => &[],
        }
    }
}

/// Whether `value` can stand for a value of type `hint` (declared in `module`). Types the
/// registry cannot check (named host types, generic parameters) accept anything.
fn hint_fits(
    reg: &TypeRegistry,
    module: &str,
    hint: &TypeHint,
    value: &HotVal,
    fits: &mut Fits,
) -> bool {
    // A shared list, tuple or struct is checked once against the same type.
    let Some(at) = shared_at(value) else {
        return hint_fits_parts(reg, module, hint, value, fits);
    };
    let key = (
        at,
        hint as *const TypeHint as usize,
        module.as_ptr() as usize,
    );
    if let Some(&known) = fits.get(&key) {
        return known;
    }
    let answer = hint_fits_parts(reg, module, hint, value, fits);
    fits.insert(key, answer);
    answer
}

fn hint_fits_parts(
    reg: &TypeRegistry,
    module: &str,
    hint: &TypeHint,
    value: &HotVal,
    fits: &mut Fits,
) -> bool {
    match (hint, value) {
        (TypeHint::Unit, HotVal::Unit) => true,
        (TypeHint::Bool, HotVal::Bool(_)) => true,
        (TypeHint::Char, HotVal::Char(_)) => true,
        (TypeHint::Int { .. } | TypeHint::UInt { .. }, v) if v.is_int() => true,
        (TypeHint::Float { .. }, HotVal::Float(_)) => true,
        (TypeHint::Str, HotVal::Str(_)) => true,
        (TypeHint::Box(h), v) => hint_fits(reg, module, h, v, fits),
        (TypeHint::Vec(h) | TypeHint::Array(h, _), HotVal::List(items)) => {
            items.iter().all(|v| hint_fits(reg, module, h, v, fits))
        }
        (TypeHint::Option(_), HotVal::Opt(None)) => true,
        (TypeHint::Option(h), HotVal::Opt(Some(v))) => hint_fits(reg, module, h, v, fits),
        (
            TypeHint::Result(ok, err),
            HotVal::Enum {
                variant,
                fields: EnumFields::Tuple(items),
                ..
            },
        ) if items.len() == 1 => match &**variant {
            "Ok" => hint_fits(reg, module, ok, &items[0], fits),
            "Err" => hint_fits(reg, module, err, &items[0], fits),
            _ => false,
        },
        (TypeHint::Tuple(hs), HotVal::Tuple(items)) => {
            hs.len() == items.len()
                && hs
                    .iter()
                    .zip(items.iter())
                    .all(|(h, v)| hint_fits(reg, module, h, v, fits))
        }
        (TypeHint::Named(path), v) => match (reg.resolve_type(module, path), v) {
            // A declared struct: the value must be that struct (any version).
            (Some(TypeRef::Def(id)), HotVal::Struct(s)) => s.shape().is_none_or(|shape| {
                reg.latest(TypeId(shape.type_id)) == id
                    || reg.get(id).is_some_and(|d| d.name == shape.type_name)
            }),
            (Some(TypeRef::Def(id)), HotVal::Enum { ty, .. }) => {
                reg.get(id).is_some_and(|d| *d.name == **ty)
            }
            (Some(TypeRef::Def(_)), _) => false,
            (Some(TypeRef::Alias(m, target)), v) => hint_fits(reg, m, target, v, fits),
            (None, _) => true,
        },
        (
            TypeHint::Unit
            | TypeHint::Bool
            | TypeHint::Char
            | TypeHint::Int { .. }
            | TypeHint::UInt { .. }
            | TypeHint::Float { .. }
            | TypeHint::Str
            | TypeHint::Vec(_)
            | TypeHint::Array(..)
            | TypeHint::Option(_)
            | TypeHint::Result(..)
            | TypeHint::Tuple(_),
            _,
        ) => false,
        _ => true,
    }
}

/// How deep a value the stale check and the migrations walk: they recurse once per level of the
/// value (with frames of a few hundred bytes), so they look at a value only after finding,
/// without recursing, that it is at most this deep. Twice the engine's default
/// `EvalLimits::max_value_depth`, so a value the engine built with its defaults always fits.
const MAX_WALK_DEPTH: u32 = 256;

/// Whether `value` nests deeper than [`MAX_WALK_DEPTH`] (found without recursing).
fn too_deep(value: &HotVal) -> bool {
    let mut budget = u64::MAX;
    crate::nest::depth(value, MAX_WALK_DEPTH, false, &mut budget).is_err()
}

/// What a walk found for each shared list, tuple or struct it has visited, by the address of
/// the shared allocation (the value walked holds every one of them alive for the whole walk, so
/// an address stands for one allocation).
type Walked<T> = FxHashMap<usize, T>;

/// Whether a shared value fits a type, by its address, the type's and its module's.
type Fits = FxHashMap<(usize, usize, usize), bool>;

/// The address of the allocation `value` shares, when it is a list, tuple or struct.
fn shared_at(value: &HotVal) -> Option<usize> {
    match value {
        HotVal::List(x) => Some(Rc::as_ptr(x) as *const () as usize),
        HotVal::Tuple(x) => Some(Rc::as_ptr(x) as *const () as usize),
        HotVal::Struct(x) => Some(Rc::as_ptr(x) as *const () as usize),
        _ => None,
    }
}

/// `walk(value)`, done once per shared allocation: a list, tuple or struct seen before gives
/// what its first walk gave.
fn walk_once<T: Clone>(
    value: &HotVal,
    seen: &mut Walked<T>,
    walk: impl FnOnce(&mut Walked<T>) -> T,
) -> T {
    let Some(at) = shared_at(value) else {
        return walk(seen);
    };
    if let Some(known) = seen.get(&at) {
        return known.clone();
    }
    let found = walk(seen);
    seen.insert(at, found.clone());
    found
}

/// [`walk_once`] of a walk that can fail (a failure ends the whole walk, so it is not kept).
fn try_walk_once<T: Clone, E>(
    value: &HotVal,
    seen: &mut Walked<T>,
    walk: impl FnOnce(&mut Walked<T>) -> Result<T, E>,
) -> Result<T, E> {
    let Some(at) = shared_at(value) else {
        return walk(seen);
    };
    if let Some(known) = seen.get(&at) {
        return Ok(known.clone());
    }
    let found = walk(seen)?;
    seen.insert(at, found.clone());
    Ok(found)
}
