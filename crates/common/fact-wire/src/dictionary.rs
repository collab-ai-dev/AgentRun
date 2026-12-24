//! The per-connection dictionaries of a fact stream: tenant and warm key ordinals.
//!
//! Ordinals are per connection and never rebound within one. A consumer refuses an ordinal it
//! was not told about, an ordinal bound to two values, and one at or past the capacity.

use agentrun_identity::TenantId;
use agentrun_scheduling::WarmKeyText;

use crate::error::{Result, malformed};

/// The tenant dictionary's capacity: far above the sandboxes a host holds, so that a node of
/// many small tenants names each of them at one time. A consumer's table grows with what it is
/// told.
pub const TENANT_ORDINALS: u32 = 65_536;

/// The warm key dictionary's capacity.
pub const WARM_KEY_ORDINALS: u32 = 65_536;

/// A dictionary of ordinals bound to values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dictionary<V> {
    what: &'static str,
    capacity: u32,
    bound: Vec<Option<V>>,
}

/// Tenant ordinals.
pub type TenantDictionary = Dictionary<TenantId>;

/// Warm key ordinals.
pub type WarmKeyDictionary = Dictionary<WarmKeyText>;

impl TenantDictionary {
    /// An empty tenant dictionary.
    pub fn tenants() -> Self {
        Dictionary::with_capacity("tenant ordinal", TENANT_ORDINALS)
    }
}

impl WarmKeyDictionary {
    /// An empty warm key dictionary.
    pub fn warm_keys() -> Self {
        Dictionary::with_capacity("warm key ordinal", WARM_KEY_ORDINALS)
    }
}

impl<V: Clone + PartialEq> Dictionary<V> {
    fn with_capacity(what: &'static str, capacity: u32) -> Self {
        Dictionary {
            what,
            capacity,
            bound: Vec::new(),
        }
    }

    /// Makes room for `more` bindings and no other: a stream binds most of its ordinals at once,
    /// in its opening report, and keeps them for as long as it lives.
    pub fn expect(&mut self, more: usize) {
        let more = more.min((self.capacity as usize).saturating_sub(self.bound.len()));
        self.bound.reserve_exact(more);
    }

    /// Binds `ordinal` to `value`; binding the same value again changes nothing.
    pub fn bind(&mut self, ordinal: u32, value: V) -> Result<()> {
        if ordinal >= self.capacity {
            return malformed(self.what, "at or past the dictionary's capacity");
        }
        let index = ordinal as usize;
        if self.bound.len() <= index {
            self.bound.resize(index + 1, None);
        }
        match &self.bound[index] {
            Some(existing) if *existing != value => malformed(self.what, "bound to two values"),
            Some(_) => Ok(()),
            None => {
                self.bound[index] = Some(value);
                Ok(())
            }
        }
    }

    /// The value of `ordinal`; an ordinal the stream never bound is refused.
    pub fn get(&self, ordinal: u32) -> Result<&V> {
        match self.bound.get(ordinal as usize) {
            Some(Some(value)) => Ok(value),
            _ => malformed(self.what, "an ordinal the stream never bound"),
        }
    }

    /// Forgets every binding.
    pub fn clear(&mut self) {
        self.bound.clear();
    }

    /// How many ordinals are bound.
    pub fn len(&self) -> usize {
        self.bound.iter().filter(|value| value.is_some()).count()
    }

    /// Whether no ordinal is bound.
    pub fn is_empty(&self) -> bool {
        self.bound.iter().all(Option::is_none)
    }
}

#[cfg(test)]
#[path = "dictionary.test.rs"]
mod tests;
