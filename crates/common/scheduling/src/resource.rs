//! Resources: names, request and room vectors, and the meanings a create carries.

use std::fmt;

use crate::error::{OverflowSnafu, Result, invalid};
use crate::name::{Met, Name, Names};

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
pub struct ResourceName(Name);

thread_local! {
    static MET: Met = const { Met::new(std::collections::BTreeSet::new()) };
}

static RESOURCE_NAMES: Names = Names::new(&MET);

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
        Ok(ResourceName(RESOURCE_NAMES.name(text)))
    }

    /// The name's text.
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl fmt::Display for ResourceName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for ResourceName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

/// Quantities by resource, sorted by name with each name once and no quantity of 0: a resource the
/// vector does not name has quantity 0. Two vectors are equal exactly when they hold the same.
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
    /// order or named twice is refused, also one of quantity 0. Entries of 0 are then dropped.
    pub fn from_sorted(mut entries: Vec<(ResourceName, u64)>) -> Result<Self> {
        if entries.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
            return invalid("resource vector", "names are not sorted and unique");
        }
        entries.retain(|(_, quantity)| *quantity > 0);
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

    /// The quantity of `name`; 0 when the vector does not name it. A vector has about five
    /// entries: comparing the pointers of all of them is less than a search by text.
    #[inline]
    pub fn quantity(&self, name: &ResourceName) -> u64 {
        self.entries
            .iter()
            .find(|(entry, _)| entry == name)
            .map_or(0, |(_, quantity)| *quantity)
    }

    #[inline]
    fn index_of(&self, name: &ResourceName) -> std::result::Result<usize, usize> {
        match self.entries.iter().position(|(entry, _)| entry == name) {
            Some(index) => Ok(index),
            None => Err(self.entries.partition_point(|(entry, _)| entry < name)),
        }
    }

    /// The entries, sorted by name.
    pub fn iter(&self) -> impl Iterator<Item = (&ResourceName, u64)> + Clone {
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
        self.entries.is_empty()
    }

    /// Whether `room` holds this request: each quantity at most the room's.
    pub fn fits_in(&self, room: &ResourceVector) -> bool {
        self.entries
            .iter()
            .all(|(name, quantity)| *quantity <= room.quantity(name))
    }

    /// Whether `room` less `held` holds this request, building no vector.
    pub fn fits_in_less(&self, room: &ResourceVector, held: &ResourceVector) -> bool {
        self.entries.iter().all(|(name, quantity)| {
            *quantity <= room.quantity(name).saturating_sub(held.quantity(name))
        })
    }

    /// How many whole copies of this request `room` holds: the scarcest resource decides, and a
    /// resource the request does not use is skipped. `None` for a request that uses nothing.
    pub fn copies_in(&self, room: &ResourceVector) -> Option<u64> {
        self.entries
            .iter()
            .map(|(name, quantity)| room.quantity(name) / quantity)
            .min()
    }

    /// The sum of two vectors.
    pub fn checked_add(&self, other: &ResourceVector) -> Result<ResourceVector> {
        let mut sum = self.clone();
        sum.checked_add_assign(other)?;
        Ok(sum)
    }

    /// Adds `other`; a sum past 64 bits changes nothing.
    pub fn checked_add_assign(&mut self, other: &ResourceVector) -> Result<()> {
        self.checked_add_each(other.iter())
    }

    /// Adds these quantities, each of another resource; a sum past 64 bits changes nothing.
    pub fn checked_add_each<'a>(
        &mut self,
        more: impl Iterator<Item = (&'a ResourceName, u64)> + Clone,
    ) -> Result<()> {
        let overflows = more
            .clone()
            .any(|(name, quantity)| self.quantity(name).checked_add(quantity).is_none());
        if overflows {
            return OverflowSnafu {
                what: "resource quantity",
            }
            .fail();
        }
        for (name, quantity) in more.filter(|(_, quantity)| *quantity > 0) {
            match self.index_of(name) {
                Ok(index) => self.entries[index].1 += quantity,
                Err(index) => self.entries.insert(index, (name.clone(), quantity)),
            }
        }
        Ok(())
    }

    /// Takes `other` off a sum it is part of; a difference below 0 changes nothing: the sum is
    /// wrong and is made again from its parts.
    pub fn checked_sub_assign(&mut self, other: &ResourceVector) -> Result<()> {
        if !other.fits_in(self) {
            return invalid("resource vector", "a sum less a part it does not hold");
        }
        self.saturating_sub_assign(other);
        Ok(())
    }

    /// This vector less `other`, each quantity at least 0.
    pub fn saturating_sub(&self, other: &ResourceVector) -> ResourceVector {
        let mut rest = self.clone();
        rest.saturating_sub_assign(other);
        rest
    }

    /// Takes `other` off, each quantity at least 0.
    pub fn saturating_sub_assign(&mut self, other: &ResourceVector) {
        self.saturating_sub_each(other.iter());
    }

    /// Takes these quantities off, each of another resource; none falls below 0.
    pub fn saturating_sub_each<'a>(&mut self, less: impl Iterator<Item = (&'a ResourceName, u64)>) {
        let mut emptied = false;
        for (name, quantity) in less {
            if let Ok(index) = self.index_of(name) {
                let left = &mut self.entries[index].1;
                *left = left.saturating_sub(quantity);
                emptied |= *left == 0;
            }
        }
        if emptied {
            self.entries.retain(|(_, quantity)| *quantity > 0);
        }
    }

    /// Raises each quantity to `other`'s where that is more.
    pub fn raise_to(&mut self, other: &ResourceVector) {
        for (name, quantity) in &other.entries {
            match self.index_of(name) {
                Ok(index) => self.entries[index].1 = self.entries[index].1.max(*quantity),
                Err(index) => self.entries.insert(index, (name.clone(), *quantity)),
            }
        }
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
