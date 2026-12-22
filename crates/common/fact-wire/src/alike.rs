//! What the nodes of a cell state alike, kept once: a cell has thousands of nodes and few kinds
//! of them, so a reader that decodes a value another node stated before shares its copy.
//!
//! A value stays for as long as something uses it. A table looks for the values nothing uses any
//! more each time it doubled, so forgetting costs an insert a constant share.

use std::collections::HashSet;
use std::hash::Hash;
use std::sync::{Arc, LazyLock, PoisonError, RwLock};

use agentrun_scheduling::NodeTraits;

use crate::inventory::Catalog;

/// How many values a table holds before it looks for the unused ones.
const SWEEP_FROM: usize = 1_024;

/// The values of one kind.
#[derive(Debug)]
pub(crate) struct Alike<T: ?Sized + Eq + Hash>(RwLock<Kept<T>>);

#[derive(Debug)]
struct Kept<T: ?Sized + Eq + Hash> {
    values: HashSet<Arc<T>>,
    sweep_at: usize,
}

/// Template references and warm keys.
pub(crate) static TEXTS: LazyLock<Alike<str>> = LazyLock::new(Alike::new);

/// The traits of nodes.
pub(crate) static TRAITS: LazyLock<Alike<NodeTraits>> = LazyLock::new(Alike::new);

/// The resource catalogs of nodes.
pub(crate) static CATALOGS: LazyLock<Alike<Catalog>> = LazyLock::new(Alike::new);

impl<T: ?Sized + Eq + Hash> Alike<T> {
    pub(crate) fn new() -> Self {
        Alike(RwLock::new(Kept {
            values: HashSet::new(),
            sweep_at: SWEEP_FROM,
        }))
    }

    /// The one copy of `value`.
    pub(crate) fn share<V>(&self, value: V) -> Arc<T>
    where
        V: AsRef<T> + Into<Arc<T>>,
    {
        let held = |kept: &Kept<T>| kept.values.get(value.as_ref()).cloned();
        if let Some(kept) = held(&self.0.read().unwrap_or_else(PoisonError::into_inner)) {
            return kept;
        }
        let mut table = self.0.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(kept) = held(&table) {
            return kept;
        }
        if table.values.len() >= table.sweep_at {
            table.values.retain(|value| Arc::strong_count(value) > 1);
            table.sweep_at = (2 * table.values.len()).max(SWEEP_FROM);
        }
        let value = value.into();
        table.values.insert(Arc::clone(&value));
        value
    }
}

#[cfg(test)]
#[path = "alike.test.rs"]
mod tests;
