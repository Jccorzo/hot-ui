//! What a name means inside a module of a [`crate::HotEngine`]: the one definition of name
//! resolution. The VM (calls, paths, struct literals, patterns, methods), the
//! [`crate::types::TypeRegistry`] (`lookup`, aliases, defaults, migration) and the wire codec all
//! ask [`Names::resolve`].
//!
//! Modules form a tree by name, as a crate's modules do: `crate` is the root, `models` is a child
//! of the root, `models::order` a child of `models`. A path resolves as Rust resolves it:
//!
//! - `crate::a::b` starts at the root, `self::a` at the module itself, `super::a` at its parent
//!   (`super::super::a` at the grandparent);
//! - otherwise the first segment names something in scope in the module: an item it declares, a
//!   child module, a name a `use` brings in (`use a::b;`, `use a::b as c;`, `use a::{b, c};`,
//!   `pub use a::b;`), or a name a glob brings in (`use a::*;`, `use Enum::*;`); failing that, a
//!   top-level module of that name (as an external crate's name is);
//! - each further segment names an item, a child module or an import of the module reached so
//!   far; after a type, the rest are its associated items or enum variants.
//!
//! A path whose first segment names nothing in the engine (`std::mem::take`, a host function's
//! path) is [`Resolution::Unknown`]: it is left to the host and the backend. A path that starts in
//! the engine and goes wrong (`crate::missing`, a module without that item, an import cycle) is
//! [`Resolution::Failed`] with the reason.
//!
//! Resolution reads the modules as they are when it runs: a module upserted before a module it
//! imports from resolves once that module arrives, and replacing or removing a module changes
//! what its dependents resolve to from then on.

use std::rc::Rc;

use rustc_hash::FxHashMap as HashMap;

use crate::ir::Span;

/// The name of the root module.
pub(crate) const ROOT: &str = "crate";

/// One `use` of a module: `use a::b as c;` or `use a::*;`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Import {
    /// The name it brings into scope; `None` for a glob.
    pub local: Option<String>,
    /// The path as written (`["super", "theme", "GAP"]`).
    pub path: Vec<String>,
    /// `use ::a::b;`: the path starts at the top-level modules.
    pub absolute: bool,
    /// Where it is written.
    pub span: Span,
    /// Written inside a function body (it applies to the whole module).
    pub in_block: bool,
}

/// What kind of item a module declares under a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Fn,
    Const,
    /// A struct; `ctor` when its name is also a value (a tuple or unit struct).
    Struct {
        ctor: bool,
    },
    Enum,
    Alias,
    /// An inline `mod name { .. }`, whose items belong to the module itself.
    InlineMod,
}

/// A namespace, as in Rust: functions and consts are values, structs, enums and aliases are
/// types (a tuple or unit struct is both).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ns {
    Value,
    Type,
    Any,
}

impl Kind {
    fn in_ns(self, ns: Ns) -> bool {
        match ns {
            Ns::Any => true,
            Ns::Value => matches!(self, Kind::Fn | Kind::Const | Kind::Struct { ctor: true }),
            Ns::Type => !matches!(self, Kind::Fn | Kind::Const),
        }
    }
}

/// The names one module declares and imports.
#[derive(Clone, Debug, Default)]
pub(crate) struct ModuleNames {
    items: HashMap<String, Vec<Kind>>,
    variants: HashMap<String, Vec<String>>,
    imports: Vec<Import>,
}

impl ModuleNames {
    /// The names of `scope`.
    pub(crate) fn of_scope(scope: &crate::scope::FileScope) -> ModuleNames {
        let mut out = ModuleNames::default();
        for name in scope.fn_names() {
            out.add(name, Kind::Fn);
        }
        for name in scope.const_names_top() {
            out.add(name, Kind::Const);
        }
        for decl in scope.types() {
            match &decl.kind {
                crate::types::TypeKind::Struct { fields } => out.add(
                    &decl.name,
                    Kind::Struct {
                        ctor: !matches!(fields, crate::types::FieldsDef::Named(_)),
                    },
                ),
                crate::types::TypeKind::Enum { variants, .. } => {
                    out.add(&decl.name, Kind::Enum);
                    out.variants.insert(
                        decl.name.clone(),
                        variants.iter().map(|v| v.name.to_string()).collect(),
                    );
                }
            }
        }
        for (name, _) in scope.aliases() {
            out.add(name, Kind::Alias);
        }
        for name in scope.inline_mods() {
            out.add(name, Kind::InlineMod);
        }
        out.imports = scope.imports().to_vec();
        out
    }

    fn add(&mut self, name: &str, kind: Kind) {
        let kinds = self.items.entry(name.to_string()).or_default();
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }

    /// Whether the module declares an enum `ty` with a variant `name`.
    pub(crate) fn is_variant(&self, ty: &str, name: &str) -> bool {
        self.variants
            .get(ty)
            .is_some_and(|vs| vs.iter().any(|v| v == name))
    }

    /// Whether the module declares `name` (in any namespace).
    pub(crate) fn declares(&self, name: &str) -> bool {
        self.items.contains_key(name)
    }
}

/// What a path names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// An item `name` of `module`; `rest` are the segments after it (an associated item or an
    /// enum variant: `Order::new` is `Order` with rest `["new"]`).
    Item {
        module: Rc<str>,
        name: String,
        kind: Kind,
        rest: Vec<String>,
    },
    /// A module.
    Module(Rc<str>),
}

/// The outcome of resolving a path in a module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Resolution {
    Found(Target),
    /// The path names nothing in the engine (a host path, a crate outside the engine, or a
    /// module that is not loaded). `import` is the path outside the engine it stands for when a
    /// `use` brought part of it in, in the module itself or in a module the path goes through
    /// (`use kit::Button as B;` makes `B::new` `kit::Button::new`; `pub use kit::Button;` in
    /// `ui` makes `ui::Button::new` the same); `None` when no `use` was involved.
    Unknown {
        import: Option<External>,
    },
    /// The path goes into the engine and does not resolve: why.
    Failed(String),
}

/// The path outside the engine that a path stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct External {
    /// The whole path (`kit::Button::new`).
    pub path: Vec<String>,
    /// How many trailing segments of `path` are the written path's own (`new`: 1); the
    /// segments before them stand for the written ones before them.
    pub tail: usize,
}

impl External {
    fn name(path: Vec<String>) -> External {
        External { path, tail: 0 }
    }

    /// `self` followed by the written segments `more`.
    fn then(mut self, more: &[String]) -> External {
        self.path.extend(more.iter().cloned());
        self.tail += more.len();
        self
    }
}

/// What one glob import brings in under a name.
#[derive(PartialEq)]
enum Hit {
    Engine(Target),
    External(Vec<String>),
}

/// How deep imports may chain before resolution gives up.
const MAX_DEPTH: usize = 64;

/// The names of every module of an engine.
#[derive(Clone, Debug, Default)]
pub(crate) struct Names {
    modules: HashMap<Rc<str>, ModuleNames>,
    /// How many loaded modules sit below each module path (`a` and `a::b` for `a::b::c`).
    prefixes: HashMap<String, usize>,
    /// The associated-function names each module declares.
    assoc_of: HashMap<Rc<str>, Vec<String>>,
    /// For each associated-function name, how many modules declare one.
    assoc: HashMap<String, usize>,
    /// Counts the changes to which names `assoc` holds: compiled code goes by them.
    assoc_epoch: std::rc::Rc<std::cell::Cell<u64>>,
}

/// The parent of module `m`: `None` for the root.
pub(crate) fn parent(m: &str) -> Option<&str> {
    if m == ROOT {
        return None;
    }
    Some(m.rsplit_once("::").map_or(ROOT, |(p, _)| p))
}

/// The child `name` of module `m`.
pub(crate) fn child(m: &str, name: &str) -> String {
    if m == ROOT {
        name.to_string()
    } else {
        format!("{m}::{name}")
    }
}

fn describe(m: &str) -> String {
    if m == ROOT {
        "the root module `crate`".to_string()
    } else {
        format!("module `{m}`")
    }
}

/// The state of one resolution: the imports being followed (to find cycles) and the depth.
#[derive(Default)]
struct Walk {
    following: Vec<(Rc<str>, String)>,
    globs: Vec<(Rc<str>, String)>,
    /// The glob imports whose own path is being resolved (a glob does not bring in the first
    /// segment of its own path).
    sources: Vec<(Rc<str>, usize)>,
    depth: usize,
}

impl Names {
    /// Makes `names` the names of module `module` (replacing what it had), with the names of
    /// the associated functions it declares.
    pub(crate) fn set(&mut self, module: &str, names: ModuleNames, assoc: Vec<String>) {
        self.remove(module);
        let mut p = module;
        while let Some((up, _)) = p.rsplit_once("::") {
            *self.prefixes.entry(up.to_string()).or_default() += 1;
            p = up;
        }
        for a in &assoc {
            let n = self.assoc.entry(a.clone()).or_default();
            *n += 1;
            if *n == 1 {
                self.assoc_epoch.set(self.assoc_epoch.get() + 1);
            }
        }
        self.modules.insert(Rc::from(module), names);
        self.assoc_of.insert(Rc::from(module), assoc);
    }

    /// Forgets module `module`.
    pub(crate) fn remove(&mut self, module: &str) {
        if self.modules.remove(module).is_none() {
            return;
        }
        let mut p = module;
        while let Some((up, _)) = p.rsplit_once("::") {
            if let Some(n) = self.prefixes.get_mut(up) {
                *n -= 1;
                if *n == 0 {
                    self.prefixes.remove(up);
                }
            }
            p = up;
        }
        for a in self.assoc_of.remove(module).unwrap_or_default() {
            if let Some(n) = self.assoc.get_mut(&a) {
                *n -= 1;
                if *n == 0 {
                    self.assoc.remove(&a);
                    self.assoc_epoch.set(self.assoc_epoch.get() + 1);
                }
            }
        }
    }

    /// The names of module `module`, when it is loaded.
    pub(crate) fn module(&self, module: &str) -> Option<&ModuleNames> {
        self.modules.get(module)
    }

    /// Counts the changes to what [`Names::any_assoc_named`] answers.
    pub(crate) fn assoc_epoch(&self) -> std::rc::Rc<std::cell::Cell<u64>> {
        self.assoc_epoch.clone()
    }

    /// Whether some module declares an associated function `name`.
    pub(crate) fn any_assoc_named(&self, name: &str) -> bool {
        self.assoc.contains_key(name)
    }

    /// Whether `m` is a loaded module, or has loaded modules below it (the root always has:
    /// the top-level modules).
    fn exists(&self, m: &str) -> bool {
        m == ROOT || self.modules.contains_key(m) || self.prefixes.contains_key(m)
    }

    /// What `segs` names in module `from`, in namespace `ns` (for its last segment; the others
    /// are modules or types).
    pub(crate) fn resolve(&self, from: &str, segs: &[String], ns: Ns) -> Resolution {
        self.path(from, segs, false, ns, &mut Walk::default())
    }

    /// Why each `use` of module `module` does not resolve, at its place. A `use` of a path
    /// outside the engine (`use std::fmt::Write;`) is not checked.
    pub(crate) fn import_errors(&self, module: &str) -> Vec<(Span, String)> {
        let Some(names) = self.modules.get(module) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut seen: HashMap<&str, Span> = HashMap::default();
        for imp in &names.imports {
            let mut shown = imp.path.join("::");
            if imp.local.is_none() {
                shown.push_str("::*");
            }
            if let Some(local) = &imp.local {
                if let Some(first) = seen.get(local.as_str()) {
                    out.push((
                        imp.span,
                        format!(
                            "`{local}` is imported twice (first at line {}, column {})",
                            first.line, first.col
                        ),
                    ));
                    continue;
                }
                seen.insert(local, imp.span);
                if imp.in_block && names.declares(local) {
                    out.push((
                        imp.span,
                        format!(
                            "`use {shown}` inside a function shadows the module's own `{local}`, \
                             which is not supported: a `use` in a function body applies to the \
                             whole module; rename one of them"
                        ),
                    ));
                    continue;
                }
            }
            let ns = if imp.local.is_some() {
                Ns::Any
            } else {
                Ns::Type
            };
            let res = self.path(module, &imp.path, imp.absolute, ns, &mut Walk::default());
            let why = match res {
                Resolution::Failed(why) => why,
                Resolution::Found(Target::Item { kind, name, .. })
                    if imp.local.is_none() && kind != Kind::Enum =>
                {
                    format!("`{name}` is not a module or an enum, so it cannot be glob-imported")
                }
                _ => continue,
            };
            out.push((imp.span, format!("unresolved import `{shown}`: {why}")));
        }
        out
    }

    /// A note for a diagnostic about `name`, which nothing in module `module` or the host
    /// names: the glob imports of the module that could have brought it in but do not resolve
    /// in the engine (one that fails, with why, or one of a module that is not loaded).
    pub(crate) fn glob_note(&self, module: &str, name: &str) -> Option<String> {
        let names = self.modules.get_key_value(module)?;
        let mut notes = Vec::new();
        for (ix, imp) in names.1.imports.iter().enumerate() {
            if imp.local.is_some() {
                continue;
            }
            let mut walk = Walk::default();
            walk.sources.push((names.0.clone(), ix));
            let shown = imp.path.join("::");
            match self.path(module, &imp.path, imp.absolute, Ns::Type, &mut walk) {
                Resolution::Failed(why) => notes.push(format!(
                    "`use {shown}::*` (line {}) does not resolve ({why}), so `{name}` may be \
                     missing from it",
                    imp.span.line
                )),
                Resolution::Unknown { import } => {
                    let root = import
                        .as_ref()
                        .map_or(&imp.path, |e| &e.path)
                        .first()
                        .cloned()
                        .unwrap_or_default();
                    notes.push(format!(
                        "`{name}` may come from `use {shown}::*`, and no module `{root}` is \
                         loaded: upsert it (or register the host item)"
                    ));
                }
                Resolution::Found(_) => {}
            }
        }
        (!notes.is_empty()).then(|| notes.join("; "))
    }

    fn path(
        &self,
        from: &str,
        segs: &[String],
        absolute: bool,
        ns: Ns,
        walk: &mut Walk,
    ) -> Resolution {
        let Some(first) = segs.first() else {
            return Resolution::Failed("the path is empty".into());
        };
        let start: Rc<str>;
        let mut i = 1;
        if absolute {
            if !self.exists(first) {
                return Resolution::Unknown { import: None };
            }
            start = Rc::from(first.as_str());
        } else {
            match first.as_str() {
                "crate" => start = Rc::from(ROOT),
                "self" => start = Rc::from(from),
                "super" => {
                    let mut cur = from;
                    i = 0;
                    while segs.get(i).map(String::as_str) == Some("super") {
                        match parent(cur) {
                            Some(p) => cur = p,
                            None => {
                                return Resolution::Failed(format!(
                                    "too many `super`: {} has no parent",
                                    describe(cur)
                                ))
                            }
                        }
                        i += 1;
                    }
                    start = Rc::from(cur);
                }
                _ => {
                    let only = segs.len() == 1;
                    let found = self.lookup(from, first, if only { ns } else { Ns::Type }, walk);
                    match found {
                        Resolution::Found(t) => return self.descend(t, &segs[1..], ns, walk),
                        Resolution::Failed(why) => return Resolution::Failed(why),
                        Resolution::Unknown { import: Some(e) } => {
                            return Resolution::Unknown {
                                import: Some(e.then(&segs[1..])),
                            };
                        }
                        Resolution::Unknown { import: None } => {
                            // A function or const used as a module (`f::x`).
                            if !only {
                                if let Resolution::Found(Target::Item { kind, .. }) =
                                    self.lookup(from, first, Ns::Any, walk)
                                {
                                    if matches!(kind, Kind::Fn | Kind::Const) {
                                        return Resolution::Failed(self.not_found(
                                            from,
                                            first,
                                            &segs[1..],
                                            walk,
                                        ));
                                    }
                                }
                            }
                            // A top-level module, as an external crate's name is.
                            if !self.exists(first) || (only && ns == Ns::Value) {
                                return Resolution::Unknown { import: None };
                            }
                            start = Rc::from(first.as_str());
                        }
                    }
                }
            }
        }
        if !self.exists(&start) {
            return Resolution::Failed(format!("no {} is loaded", describe(&start)));
        }
        self.descend(Target::Module(start), &segs[i..], ns, walk)
    }

    /// Follows `rest` from `t`.
    fn descend(&self, mut t: Target, rest: &[String], ns: Ns, walk: &mut Walk) -> Resolution {
        for (k, seg) in rest.iter().enumerate() {
            let m = match &mut t {
                Target::Item {
                    kind: Kind::InlineMod,
                    module,
                    name,
                    ..
                } => {
                    return Resolution::Failed(format!(
                        "`{name}` is an inline `mod` of {}: its items belong to the module \
                         itself, so name them without `{name}::`, or upsert `{}` as its own \
                         module",
                        describe(module),
                        child(module, name)
                    ))
                }
                Target::Item {
                    kind: Kind::Fn | Kind::Const,
                    name,
                    ..
                } => {
                    return Resolution::Failed(format!(
                        "`{name}` is not a module or a type, so `{name}::{seg}` names nothing"
                    ))
                }
                Target::Item { rest: r, .. } => {
                    r.extend(rest[k..].iter().cloned());
                    return Resolution::Found(t);
                }
                Target::Module(m) => m.clone(),
            };
            let last = k + 1 == rest.len();
            match self.lookup(&m, seg, if last { ns } else { Ns::Type }, walk) {
                Resolution::Found(next) => t = next,
                Resolution::Failed(why) => return Resolution::Failed(why),
                // A name the module brings in from outside the engine stands for its path
                // there, followed by the rest.
                Resolution::Unknown { import: Some(e) } => {
                    return Resolution::Unknown {
                        import: Some(e.then(&rest[k + 1..])),
                    }
                }
                Resolution::Unknown { import: None } => {
                    return match self.external_glob(&m, seg, walk) {
                        Some(Ok(path)) => Resolution::Unknown {
                            import: Some(External::name(path).then(&rest[k + 1..])),
                        },
                        Some(Err(why)) => Resolution::Failed(why),
                        None => Resolution::Failed(self.not_found(&m, seg, &rest[k + 1..], walk)),
                    }
                }
            }
        }
        Resolution::Found(t)
    }

    /// The path outside the engine that `name`, reached through module `m` and found nowhere
    /// in it, stands for when the only place it can come from is a glob import of `m` of a
    /// path outside the engine (`pub use kit::*;`): `kit::name`. The engine cannot know what
    /// such a glob holds, so with one it is taken to hold the name, and with several it is
    /// `Err` naming them. `None` when the name is in `m` under another namespace, or `m` has
    /// no such glob.
    fn external_glob(
        &self,
        m: &str,
        name: &str,
        walk: &mut Walk,
    ) -> Option<Result<Vec<String>, String>> {
        let (module, names) = self.modules.get_key_value(m)?;
        if !matches!(
            self.lookup(m, name, Ns::Any, walk),
            Resolution::Unknown { import: None }
        ) {
            return None;
        }
        let mut found: Vec<Vec<String>> = Vec::new();
        for (ix, imp) in names.imports.iter().enumerate() {
            let source_key = (module.clone(), ix);
            if imp.local.is_some() || walk.sources.contains(&source_key) {
                continue;
            }
            walk.sources.push(source_key);
            let source = self.path(m, &imp.path, imp.absolute, Ns::Type, walk);
            walk.sources.pop();
            if let Resolution::Unknown { import } = source {
                let mut path = import.map_or_else(|| imp.path.clone(), |e| e.path);
                path.push(name.to_string());
                if !found.contains(&path) {
                    found.push(path);
                }
            }
        }
        match found.len() {
            0 => None,
            1 => found.pop().map(Ok),
            _ => {
                let globs: Vec<String> = found
                    .iter()
                    .map(|p| format!("`use {}::*`", p[..p.len() - 1].join("::")))
                    .collect();
                Some(Err(format!(
                    "{} has no `{name}` of its own, and it may come from any of {}, which are \
                     outside the engine; import it by its path there",
                    describe(m),
                    globs.join(", ")
                )))
            }
        }
    }

    /// Why `seg`, followed by `after`, names nothing in module `m`.
    fn not_found(&self, m: &str, seg: &str, after: &[String], walk: &mut Walk) -> String {
        if let (Some(next), Resolution::Found(Target::Item { .. })) =
            (after.first(), self.lookup(m, seg, Ns::Any, walk))
        {
            return format!("`{seg}` is not a module or a type, so `{seg}::{next}` names nothing");
        }
        if self.modules.contains_key(m) || m == ROOT {
            format!("{} has no `{seg}`", describe(m))
        } else {
            format!("no {} is loaded", describe(&child(m, seg)))
        }
    }

    /// What `name` means inside module `m`, in namespace `ns`.
    fn lookup(&self, m: &str, name: &str, ns: Ns, walk: &mut Walk) -> Resolution {
        walk.depth += 1;
        let out = self.lookup_inner(m, name, ns, walk);
        walk.depth -= 1;
        out
    }

    fn lookup_inner(&self, m: &str, name: &str, ns: Ns, walk: &mut Walk) -> Resolution {
        if walk.depth > MAX_DEPTH {
            return Resolution::Failed(format!("`{name}` is imported through too many `use`s"));
        }
        let names = self.modules.get_key_value(m);
        let module: Rc<str> = match names {
            Some((k, _)) => k.clone(),
            None => Rc::from(m),
        };
        if let Some((_, names)) = names {
            // An item the module declares.
            if let Some(kind) = names
                .items
                .get(name)
                .and_then(|kinds| kinds.iter().copied().find(|k| k.in_ns(ns)))
            {
                return Resolution::Found(Target::Item {
                    module,
                    name: name.to_string(),
                    kind,
                    rest: Vec::new(),
                });
            }
        }
        // A child module (only a module with modules below it has one).
        if ns != Ns::Value && (m == ROOT || self.prefixes.contains_key(m)) {
            let c = child(m, name);
            if self.exists(&c) {
                return Resolution::Found(Target::Module(Rc::from(c)));
            }
        }
        let Some((_, names)) = names else {
            return Resolution::Unknown { import: None };
        };
        // A name a `use` brings in.
        for imp in names.imports.iter() {
            if imp.local.as_deref() != Some(name) {
                continue;
            }
            let key = (module.clone(), name.to_string());
            if walk.following.contains(&key) {
                let mut cycle: Vec<String> = walk
                    .following
                    .iter()
                    .skip_while(|k| **k != key)
                    .map(|(m, n)| format!("`{}`", child(m, n)))
                    .collect();
                cycle.push(format!("`{}`", child(&module, name)));
                return Resolution::Failed(format!(
                    "the imports of `{name}` form a cycle ({})",
                    cycle.join(" -> ")
                ));
            }
            walk.following.push(key);
            let res = self.path(m, &imp.path, imp.absolute, Ns::Any, walk);
            walk.following.pop();
            return match res {
                Resolution::Found(t) if in_ns(&t, ns) => Resolution::Found(t),
                // The import names something of the other namespace.
                Resolution::Found(_) => Resolution::Unknown { import: None },
                Resolution::Unknown { import } => Resolution::Unknown {
                    import: Some(External::name(
                        import.map_or_else(|| imp.path.clone(), |e| e.path),
                    )),
                },
                Resolution::Failed(why) => Resolution::Failed(format!(
                    "`use {}` does not resolve: {why}",
                    imp.path.join("::")
                )),
            };
        }
        // A name a glob brings in, from the engine or from outside it.
        let mut hit: Option<Hit> = None;
        for (ix, imp) in names.imports.iter().enumerate() {
            if imp.local.is_some() {
                continue;
            }
            let key = (module.clone(), name.to_string());
            let source_key = (module.clone(), ix);
            if walk.globs.contains(&key) || walk.sources.contains(&source_key) {
                continue;
            }
            walk.globs.push(key);
            walk.sources.push(source_key);
            let source = self.path(m, &imp.path, imp.absolute, Ns::Type, walk);
            walk.sources.pop();
            let found = match source {
                Resolution::Found(Target::Module(g)) => self.lookup(&g, name, ns, walk),
                Resolution::Found(Target::Item {
                    module: em,
                    name: e,
                    kind: Kind::Enum,
                    rest,
                }) if rest.is_empty() && ns != Ns::Type => {
                    let is_variant = self
                        .modules
                        .get(&em)
                        .and_then(|n| n.variants.get(&e))
                        .is_some_and(|vs| vs.iter().any(|v| v == name));
                    if is_variant {
                        Resolution::Found(Target::Item {
                            module: em,
                            name: e,
                            kind: Kind::Enum,
                            rest: vec![name.to_string()],
                        })
                    } else {
                        Resolution::Unknown { import: None }
                    }
                }
                // A glob whose own path does not resolve brings nothing in: it is reported at
                // the glob, and a name found nowhere else may mention it ([`Names::glob_note`]).
                _ => Resolution::Unknown { import: None },
            };
            walk.globs.pop();
            let next = match found {
                Resolution::Found(t) => Hit::Engine(t),
                Resolution::Unknown { import: Some(e) } => Hit::External(e.path),
                Resolution::Failed(why) => return Resolution::Failed(why),
                Resolution::Unknown { import: None } => continue,
            };
            match &hit {
                Some(h) if *h != next => {
                    return Resolution::Failed(format!(
                        "`{name}` is ambiguous: more than one glob import of {} brings it in",
                        describe(m)
                    ))
                }
                _ => hit = Some(next),
            }
        }
        match hit {
            Some(Hit::Engine(t)) => Resolution::Found(t),
            Some(Hit::External(path)) => Resolution::Unknown {
                import: Some(External::name(path)),
            },
            None => Resolution::Unknown { import: None },
        }
    }
}

fn in_ns(t: &Target, ns: Ns) -> bool {
    match t {
        Target::Module(_) => ns != Ns::Value,
        // An enum variant (through `use Enum::Variant`) is a value and a pattern.
        Target::Item {
            kind: Kind::Enum,
            rest,
            ..
        } if !rest.is_empty() => ns != Ns::Type,
        Target::Item { kind, .. } => kind.in_ns(ns),
    }
}
