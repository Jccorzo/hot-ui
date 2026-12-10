//! [`HotSlots`]: live child elements a parent hands to a view by name.
//!
//! A hot view cannot own stateful children (a text input, an editor, a child view): those must
//! survive a reload with their focus and text. The parent renders them and passes them in;
//! the view places each where it wants with `slots.take("name")`.

use std::collections::HashMap;
use std::fmt;

/// Named live child elements passed into a view.
pub struct HotSlots<E> {
    items: HashMap<String, E>,
    taken: Vec<String>,
}

impl<E> Default for HotSlots<E> {
    fn default() -> Self {
        HotSlots {
            items: HashMap::new(),
            taken: Vec::new(),
        }
    }
}

impl<E> fmt::Debug for HotSlots<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut names: Vec<&String> = self.items.keys().collect();
        names.sort();
        f.debug_struct("HotSlots")
            .field("items", &names)
            .field("taken", &self.taken)
            .finish()
    }
}

impl<E> HotSlots<E> {
    /// No slots.
    pub fn new() -> Self {
        Self::default()
    }

    /// The slots with `el` added under `name` (builder form).
    pub fn with(mut self, name: impl Into<String>, el: E) -> Self {
        self.insert(name, el);
        self
    }

    /// Adds `el` under `name`, replacing an element of that name.
    pub fn insert(&mut self, name: impl Into<String>, el: E) {
        self.items.insert(name.into(), el);
    }

    /// Takes the element named `name`, if it is there (and not taken yet).
    pub fn try_take(&mut self, name: &str) -> Option<E> {
        let el = self.items.remove(name);
        if el.is_some() {
            self.taken.push(name.to_string());
        }
        el
    }

    /// Takes the element named `name`.
    ///
    /// # Panics
    ///
    /// When there is no such element: the parent did not pass it, or the view takes it twice.
    /// (An interpreted view logs a warning and places nothing instead.)
    pub fn take(&mut self, name: &str) -> E {
        match self.try_take(name) {
            Some(el) => el,
            None => panic!("{}", self.missing_message(name)),
        }
    }

    /// Whether an element named `name` is there.
    pub fn contains(&self, name: &str) -> bool {
        self.items.contains_key(name)
    }

    /// The names of the elements not taken yet, sorted.
    pub fn remaining(&self) -> Vec<String> {
        let mut names: Vec<String> = self.items.keys().cloned().collect();
        names.sort();
        names
    }

    /// Whether no element is left.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Number of elements taken so far.
    pub fn taken_count(&self) -> usize {
        self.taken.len()
    }

    /// The message for a missing slot: taken already, or never passed.
    pub fn missing_message(&self, name: &str) -> String {
        if self.taken.iter().any(|t| t == name) {
            format!("hot-ui: slot \"{name}\" was already taken")
        } else {
            format!(
                "hot-ui: no slot named \"{name}\" (passed: {})",
                self.remaining().join(", ")
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_and_report() {
        let mut slots = HotSlots::new().with("a", 1).with("b", 2);
        assert!(slots.contains("a"));
        assert_eq!(slots.try_take("a"), Some(1));
        assert_eq!(slots.try_take("a"), None);
        assert!(slots.missing_message("a").contains("already taken"));
        assert!(slots.missing_message("zz").contains("passed: b"));
        assert_eq!(slots.take("b"), 2);
        assert!(slots.is_empty());
    }
}
