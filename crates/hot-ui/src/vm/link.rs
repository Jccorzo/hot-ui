//! Links a path of one module to the item it names in another, through name resolution
//! ([`crate::resolve`]). Every answer is read from the modules as they are now (or cached for one
//! [`EngineShared::link_epoch`]), so replacing or removing a module re-links its dependents.

use std::rc::Rc;
use std::sync::Arc;

use super::{EngineShared, VmModule};
use crate::ir::HotFnIr;
use crate::resolve::{External, Kind, Ns, Resolution, Target};
use crate::scope::NotLowerable;
use crate::types::{TypeHint, TypeRef};
use crate::value::{HotVal, StructShape};

/// What a call path names in another module.
pub(super) enum CallLink {
    /// A function (or associated function) of a module.
    Fn(Rc<VmModule>, Result<Arc<HotFnIr>, NotLowerable>),
    /// A tuple struct or enum variant, by its declared path (`["Point"]`, `["Status", "Ready"]`).
    Ctor(Vec<String>),
    /// `Type::default()` of a declared type.
    Value(HotVal),
    Failed(String),
    /// Nothing in the engine: the host's, or a module that is not loaded.
    Unknown(Outside),
}

/// A path nothing in the engine names, as the host is to be asked for it.
pub(super) struct Outside {
    /// When a `use` brought part of the path in (in the module, or in a module the path goes
    /// through): the written part and the path outside the engine it stands for (`B` and
    /// `kit::Button` after `use kit::Button as B;`; `ui::Button` and `kit::Button` when `ui`
    /// has `pub use kit::Button;`), for hints. `None` when no `use` was involved.
    pub import: Option<(String, String)>,
    /// The whole path once `use` and type aliases are followed (`kit::Button::new` for
    /// `B::new`): what the host is asked for.
    pub path: Vec<String>,
}

impl Outside {
    fn new(import: Option<External>, asked: Vec<String>) -> Outside {
        match import {
            Some(External { path, tail }) => {
                let written = asked.len().saturating_sub(tail).max(1).min(asked.len());
                let stands = path.len().saturating_sub(tail).max(1).min(path.len());
                Outside {
                    import: Some((asked[..written].join("::"), path[..stands].join("::"))),
                    path,
                }
            }
            None => Outside {
                import: None,
                path: asked,
            },
        }
    }

    pub(super) fn written(segs: &[String]) -> Outside {
        Outside {
            import: None,
            path: segs.to_vec(),
        }
    }
}

/// What a value path names in another module.
pub(super) enum ValueLink {
    /// A const, by its path inside its module (`["TAX"]`, `["Order", "LIMIT"]`).
    Const(Rc<VmModule>, Vec<String>),
    Value(HotVal),
    Failed(String),
    Unknown(Outside),
}

/// What a struct literal's or a pattern's path names.
#[derive(Clone)]
pub(crate) enum TypeLink {
    /// A declared struct, with its shape (named fields) and its `Default` value.
    Struct {
        name: Rc<str>,
        shape: Option<Rc<StructShape>>,
        default: Option<HotVal>,
    },
    /// A variant of a declared enum.
    Variant {
        ty: Rc<str>,
        variant: Rc<str>,
    },
    Failed(String),
    Unknown,
}

/// The engine whose names `module` resolves through (not the `#[hot_ui]` registry's, whose
/// watched files link by file).
fn engine_of(module: &VmModule) -> Option<Rc<EngineShared>> {
    let shared = module.engine()?;
    #[cfg(feature = "dev")]
    if shared.is_registry() {
        return None;
    }
    Some(shared)
}

/// Resolves `segs` from `module`, following a type alias that a path goes through
/// (`type O = Order; O::new()`), with the path that was resolved last (the alias's target
/// followed by the rest, when an alias was followed).
fn resolve(
    shared: &EngineShared,
    module: &VmModule,
    segs: &[String],
    ns: Ns,
) -> (Resolution, Vec<String>) {
    let types = shared.types.borrow();
    let mut asked = segs.to_vec();
    let mut res = types.names().resolve(&module.name, segs, ns);
    for _ in 0..8 {
        let Resolution::Found(Target::Item {
            module: m,
            name,
            kind: Kind::Alias,
            rest,
        }) = &res
        else {
            break;
        };
        if rest.is_empty() {
            break;
        }
        let Some(TypeRef::Alias(am, TypeHint::Named(path))) =
            types.resolve_type(m, std::slice::from_ref(name))
        else {
            break;
        };
        let mut full = path.clone();
        full.extend(rest.iter().cloned());
        res = types.names().resolve(am, &full, ns);
        asked = full;
    }
    (res, asked)
}

fn module_named(shared: &EngineShared, name: &str) -> Option<Rc<VmModule>> {
    shared.modules.borrow().get(name).cloned()
}

fn is_variant(shared: &EngineShared, module: &str, ty: &str, name: &str) -> bool {
    shared
        .types
        .borrow()
        .names()
        .module(module)
        .is_some_and(|n| n.is_variant(ty, name))
}

/// The note for a diagnostic about `segs`, which nothing answered: the glob imports of `module`
/// its first segment could have come from that do not resolve in the engine.
pub(super) fn glob_note(module: &VmModule, segs: &[String]) -> Option<String> {
    let first = segs.first()?;
    if matches!(first.as_str(), "crate" | "self" | "super") {
        return None;
    }
    let shared = engine_of(module)?;
    let types = shared.types.borrow();
    types.names().glob_note(&module.name, first)
}

/// What the call path `segs` of `module` names, when it is not a function of `module` itself.
pub(super) fn call(module: &VmModule, segs: &[String]) -> CallLink {
    let Some(shared) = engine_of(module) else {
        return CallLink::Unknown(Outside::written(segs));
    };
    let shown = segs.join("::");
    let (res, asked) = resolve(&shared, module, segs, Ns::Value);
    let (m, name, kind, rest) = match res {
        Resolution::Unknown { import } => return CallLink::Unknown(Outside::new(import, asked)),
        Resolution::Failed(why) => return CallLink::Failed(why),
        Resolution::Found(Target::Module(_)) => {
            return CallLink::Failed(format!("`{shown}` is a module, not a function"))
        }
        Resolution::Found(Target::Item {
            module,
            name,
            kind,
            rest,
        }) => (module, name, kind, rest),
    };
    let Some(owner) = module_named(&shared, &m) else {
        return CallLink::Failed(format!("no module `{m}` is loaded"));
    };
    match (kind, rest.as_slice()) {
        (Kind::Fn, []) => match owner.scope.resolve_fn(std::slice::from_ref(&name)) {
            Some(f) => CallLink::Fn(owner.clone(), f.cloned().map_err(Clone::clone)),
            None => CallLink::Failed(format!("module `{m}` has no function `{name}`")),
        },
        (Kind::Struct { ctor: true }, []) => CallLink::Ctor(vec![name]),
        (Kind::Struct { .. } | Kind::Enum | Kind::Alias, [f]) => {
            let path = [name.clone(), f.clone()];
            if let Some(found) = owner.scope.resolve_fn(&path) {
                return CallLink::Fn(owner.clone(), found.cloned().map_err(Clone::clone));
            }
            if kind == Kind::Enum && is_variant(&shared, &m, &name, f) {
                return CallLink::Ctor(path.to_vec());
            }
            if f == "default" {
                let types = shared.types.borrow();
                return match types
                    .lookup_declared(&m, &name)
                    .and_then(|id| types.default_value(id))
                {
                    Some(v) => CallLink::Value(v),
                    None => CallLink::Failed(format!(
                        "`{name}` (module `{m}`) has no `#[derive(Default)]`"
                    )),
                };
            }
            CallLink::Failed(format!(
                "`{name}` (module `{m}`) has no associated function `{f}`"
            ))
        }
        (Kind::Const, []) => CallLink::Failed(format!("`{shown}` is a const, not a function")),
        _ => CallLink::Failed(format!("`{shown}` is not a function")),
    }
}

/// What the value path `segs` of `module` names, when it is not a const of `module` itself.
pub(super) fn value(module: &VmModule, segs: &[String]) -> ValueLink {
    let Some(shared) = engine_of(module) else {
        return ValueLink::Unknown(Outside::written(segs));
    };
    let shown = segs.join("::");
    let (res, asked) = resolve(&shared, module, segs, Ns::Value);
    let (m, name, kind, rest) = match res {
        Resolution::Unknown { import } => return ValueLink::Unknown(Outside::new(import, asked)),
        Resolution::Failed(why) => return ValueLink::Failed(why),
        Resolution::Found(Target::Module(_)) => {
            return ValueLink::Failed(format!("`{shown}` is a module, not a value"))
        }
        Resolution::Found(Target::Item {
            module,
            name,
            kind,
            rest,
        }) => (module, name, kind, rest),
    };
    let Some(owner) = module_named(&shared, &m) else {
        return ValueLink::Failed(format!("no module `{m}` is loaded"));
    };
    match (kind, rest.as_slice()) {
        (Kind::Const, []) => ValueLink::Const(owner, vec![name]),
        // A unit struct.
        (Kind::Struct { .. }, []) => ValueLink::Value(HotVal::unit_variant("", &name)),
        (Kind::Struct { .. } | Kind::Enum | Kind::Alias, [c]) => {
            let path = vec![name.clone(), c.clone()];
            if owner.scope.resolve_const(&path).is_some() {
                return ValueLink::Const(owner, path);
            }
            if kind == Kind::Enum && is_variant(&shared, &m, &name, c) {
                return ValueLink::Value(HotVal::unit_variant(&name, c));
            }
            ValueLink::Failed(format!(
                "`{name}` (module `{m}`) has no associated const or variant `{c}`"
            ))
        }
        // A function used as a value is left to the caller.
        (Kind::Fn, []) => ValueLink::Unknown(Outside::written(segs)),
        _ => ValueLink::Failed(format!("`{shown}` is not a value")),
    }
}

/// What the type path `segs` of `module` names (a struct literal's or a pattern's path).
pub(crate) fn type_path(module: &VmModule, segs: &[String]) -> TypeLink {
    let Some(shared) = engine_of(module) else {
        return TypeLink::Unknown;
    };
    match resolve(&shared, module, segs, Ns::Any).0 {
        Resolution::Unknown { .. } => TypeLink::Unknown,
        Resolution::Failed(why) => TypeLink::Failed(why),
        Resolution::Found(Target::Item {
            module: m,
            name,
            kind: Kind::Struct { .. },
            rest,
        }) if rest.is_empty() => {
            let types = shared.types.borrow();
            let id = types.lookup_declared(&m, &name);
            TypeLink::Struct {
                shape: id
                    .and_then(|id| types.get(id))
                    .and_then(|d| d.shape.clone()),
                default: id.and_then(|id| types.default_value(id)),
                name: Rc::from(name),
            }
        }
        Resolution::Found(Target::Item {
            module: m,
            name,
            kind: Kind::Enum,
            rest,
        }) if rest.len() == 1 && is_variant(&shared, &m, &name, &rest[0]) => TypeLink::Variant {
            ty: Rc::from(name),
            variant: Rc::from(rest[0].as_str()),
        },
        Resolution::Found(_) => TypeLink::Failed(format!(
            "`{}` is not a struct or an enum variant",
            segs.join("::")
        )),
    }
}

/// The link of a struct literal of `module`, cached for one link epoch.
pub(super) fn struct_link(
    module: &VmModule,
    desc: &crate::compiler::StructDesc,
) -> Option<TypeLink> {
    let shared = engine_of(module)?;
    let epoch = shared.link_epoch.get();
    if let Some((at, link)) = &*desc.link.borrow() {
        if *at == epoch {
            return Some(link.clone());
        }
    }
    let link = match &desc.shape {
        // A struct of the module itself: its shape is the module's; its default may read
        // types of other modules.
        Some(shape) => {
            let types = shared.types.borrow();
            TypeLink::Struct {
                name: shape.type_name.clone(),
                shape: Some(shape.clone()),
                default: types
                    .lookup_declared(&module.name, &shape.type_name)
                    .and_then(|id| types.default_value(id)),
            }
        }
        None => type_path(module, &desc.path),
    };
    *desc.link.borrow_mut() = Some((epoch, link.clone()));
    Some(link)
}

/// The module that declares the type of `recv` (a struct or enum value), when it is not
/// `module`: where its methods are declared.
pub(super) fn method_owner(module: &VmModule, recv: &HotVal, ty: &str) -> Option<Rc<VmModule>> {
    let shared = engine_of(module)?;
    let owner: Rc<str> = {
        let types = shared.types.borrow();
        let by_shape = match recv {
            HotVal::Struct(s) => s
                .shape()
                .and_then(|shape| types.get(crate::types::TypeId(shape.type_id)))
                .map(|d| d.module.clone()),
            _ => None,
        };
        match by_shape {
            Some(m) => m,
            None => match types.resolve_type(&module.name, &[ty.to_string()]) {
                Some(TypeRef::Def(id)) => types.get(id)?.module.clone(),
                _ => {
                    let mut all = types.modules_declaring(ty);
                    if all.len() != 1 {
                        return None;
                    }
                    all.pop()?
                }
            },
        }
    };
    if *owner == *module.name {
        return None;
    }
    module_named(&shared, &owner)
}
