//! Resources: names, request and room vectors, and the meanings a create carries.

use std::fmt;

use snafu::OptionExt;

use crate::error::{OverflowSnafu, Result, invalid};

/// A sandbox slot (a count).
pub const SANDBOX: &str = "sandbox";
/// Virtual CPUs (millicores).
pub const VCPU: &str = "vcpu";
/// Guest memory (bytes).
pub const MEMORY: &str = "memory";
/// Sold disk (bytes).
pub const DISK: &str = "disk";
/// Native network slots (a count).
pub const NATIVE_NETWORK_SLOTS: &str = "native_network_slots";

/// The longest resource name, in bytes.
pub const MAX_RESOURCE_NAME_LEN: usize = 64;

/// A resource's name: a lowercase letter, then up to 63 lowercase letters, digits and `_`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResourceName(Box<str>);

impl ResourceName {
    /// Parses a resource name.
    pub fn parse(text: &str) -> Result<Self> {
        let bytes = text.as_bytes();
        let valid = bytes.len() <= MAX_RESOURCE_NAME_LEN
            && bytes.first().is_some_and(u8::is_ascii_lowercase)
            && bytes
                .iter()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_');
        if !valid {
            return invalid("resource name", "not a lowercase name of at most 64 bytes");
        }
        Ok(ResourceName(text.into()))
    }

    /// The name's text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ResourceName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for ResourceName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.0, f)
    }
}

/// Quantities by resource, sorted by name with each name once. A resource the vector does not
/// name has quantity 0.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ResourceVector {
    entries: Vec<(ResourceName, u64)>,
}

impl ResourceVector {
    /// The empty vector.
    pub fn new() -> Self {
        ResourceVector::default()
    }

    /// A vector of entries already sorted by name, as the wire carries them; an entry out of
    /// order or named twice is refused.
    pub fn from_sorted(entries: Vec<(ResourceName, u64)>) -> Result<Self> {
        if entries.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
            return invalid("resource vector", "names are not sorted and unique");
        }
        Ok(ResourceVector { entries })
    }

    /// A vector of entries in any order; a name given twice is refused.
    pub fn from_entries(mut entries: Vec<(ResourceName, u64)>) -> Result<Self> {
        entries.sort_unstable_by(|left, right| left.0.cmp(&right.0));
        ResourceVector::from_sorted(entries)
    }

    /// The vector of `(name, quantity)` pairs given as text.
    pub fn of(entries: &[(&str, u64)]) -> Result<Self> {
        let entries = entries
            .iter()
            .map(|(name, quantity)| ResourceName::parse(name).map(|name| (name, *quantity)))
            .collect::<Result<Vec<_>>>()?;
        ResourceVector::from_entries(entries)
    }

    /// The quantity of `name`; 0 when the vector does not name it.
    pub fn get(&self, name: &str) -> u64 {
        self.entries
            .binary_search_by(|(entry, _)| entry.as_str().cmp(name))
            .map_or(0, |index| self.entries[index].1)
    }

    /// The entries, sorted by name.
    pub fn iter(&self) -> impl Iterator<Item = (&ResourceName, u64)> {
        self.entries
            .iter()
            .map(|(name, quantity)| (name, *quantity))
    }

    /// The number of named resources.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the vector names no resource.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether every quantity is 0.
    pub fn is_zero(&self) -> bool {
        self.entries.iter().all(|(_, quantity)| *quantity == 0)
    }

    /// Whether `room` holds this request: each quantity at most the room's.
    pub fn fits_in(&self, room: &ResourceVector) -> bool {
        self.entries
            .iter()
            .all(|(name, quantity)| *quantity <= room.get(name.as_str()))
    }

    /// How many whole copies of this request `room` holds: the scarcest resource decides, and a
    /// resource the request does not use is skipped. `None` for a request that uses nothing.
    pub fn copies_in(&self, room: &ResourceVector) -> Option<u64> {
        self.entries
            .iter()
            .filter(|(_, quantity)| *quantity > 0)
            .map(|(name, quantity)| room.get(name.as_str()) / quantity)
            .min()
    }

    /// The sum of two vectors.
    pub fn checked_add(&self, other: &ResourceVector) -> Result<ResourceVector> {
        let mut entries = self.entries.clone();
        for (name, quantity) in &other.entries {
            match entries.binary_search_by(|(entry, _)| entry.cmp(name)) {
                Ok(index) => {
                    let sum = entries[index].1.checked_add(*quantity);
                    entries[index].1 = sum.context(OverflowSnafu {
                        what: "resource quantity",
                    })?;
                }
                Err(index) => entries.insert(index, (name.clone(), *quantity)),
            }
        }
        Ok(ResourceVector { entries })
    }

    /// This vector less `other`, each quantity at least 0.
    pub fn saturating_sub(&self, other: &ResourceVector) -> ResourceVector {
        let mut entries = self.entries.clone();
        for (name, quantity) in &mut entries {
            *quantity = quantity.saturating_sub(other.get(name.as_str()));
        }
        ResourceVector { entries }
    }
}

/// What a resource of a request means: its name and the digest of its descriptor in the
/// sender's catalog. A node whose catalog gives the name another descriptor refuses the create.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResourceMeaning {
    /// The resource.
    pub name: ResourceName,
    /// SHA-256 of the descriptor's canonical form.
    pub descriptor_digest: [u8; 32],
}

#[cfg(test)]
#[path = "resource.test.rs"]
mod tests;
