//! Interned names: one shared `Rc<str>` per distinct identifier, so names compiled into
//! bytecode, struct shapes and field reads compare by pointer.

use std::rc::Rc;

use rustc_hash::FxHashMap;

/// A name interned in an [`Interner`]: an index into its table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Symbol(u32);

impl Symbol {
    /// The index of the symbol in its interner.
    pub fn index(self) -> u32 {
        self.0
    }
}

/// A table of interned names.
#[derive(Default, Debug)]
pub struct Interner {
    map: FxHashMap<Rc<str>, Symbol>,
    names: Vec<Rc<str>>,
}

impl Interner {
    /// An empty table.
    pub fn new() -> Self {
        Self::default()
    }

    /// The symbol of `name`, adding it the first time.
    pub fn intern(&mut self, name: &str) -> Symbol {
        if let Some(sym) = self.map.get(name) {
            return *sym;
        }
        let sym = Symbol(self.names.len() as u32);
        let rc: Rc<str> = Rc::from(name);
        self.names.push(rc.clone());
        self.map.insert(rc, sym);
        sym
    }

    /// The shared string of `name`, adding it the first time.
    pub fn intern_rc(&mut self, name: &str) -> Rc<str> {
        let sym = self.intern(name);
        self.names[sym.0 as usize].clone()
    }

    /// The name of `sym`.
    pub fn resolve(&self, sym: Symbol) -> &str {
        &self.names[sym.0 as usize]
    }

    /// How many names are interned.
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// Whether no name is interned.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interning_is_stable_and_shared() {
        let mut i = Interner::new();
        let a = i.intern("title");
        let b = i.intern("count");
        assert_eq!(i.intern("title"), a);
        assert_ne!(a, b);
        assert_eq!(i.resolve(b), "count");
        let x = i.intern_rc("title");
        let y = i.intern_rc("title");
        assert!(Rc::ptr_eq(&x, &y));
        assert_eq!(i.len(), 2);
    }
}
