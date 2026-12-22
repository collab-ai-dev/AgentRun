//! What one tenant holds of a node, packed: a replica keeps a row for each tenant of each node,
//! a million of them in a large cell.
//!
//! A row is quantities alone. Their names are the node's columns, in name order: one list for all
//! nodes that sell the same.

use agentrun_scheduling::{ResourceName, ResourceVector};
use snafu::ResultExt;

use crate::error::{Result, SchedulingSnafu};

/// The columns a row holds in place. A node sells about five resources.
const IN_PLACE: usize = 5;

/// The bits of a packed quantity that shift it.
const SHIFT_BITS: u32 = 6;

/// The largest quantity a packed one holds unshifted.
const UNSHIFTED: u64 = u64::MAX >> (64 - (32 - SHIFT_BITS));

/// `quantity` as a number of up to 26 bits and how far it is shifted, where that is all of it:
/// millicores, counts, and bytes in whole mebibytes are.
const fn pack(quantity: u64) -> Option<u32> {
    let shift = (64 - quantity.leading_zeros()).saturating_sub(32 - SHIFT_BITS);
    let kept = quantity >> shift;
    if kept << shift == quantity && kept <= UNSHIFTED {
        Some((kept as u32) << SHIFT_BITS | shift)
    } else {
        None
    }
}

const fn unpack(packed: u32) -> u64 {
    (packed as u64 >> SHIFT_BITS) << (packed & ((1 << SHIFT_BITS) - 1))
}

/// The quantities of one tenant, by column. Of one list of quantities there is one row: two rows
/// are equal exactly when they hold the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    Packed([u32; IN_PLACE]),
    /// One of more columns than fit, or with a quantity that does not pack.
    Whole(Box<[u64]>),
}

impl Default for Row {
    fn default() -> Self {
        Row::Packed([0; IN_PLACE])
    }
}

impl Row {
    pub(crate) fn of(quantities: &[u64]) -> Self {
        let mut packed = [0; IN_PLACE];
        if quantities.len() > IN_PLACE {
            return Row::Whole(quantities.into());
        }
        for (to, quantity) in packed.iter_mut().zip(quantities) {
            match pack(*quantity) {
                Some(one) => *to = one,
                None => return Row::Whole(quantities.into()),
            }
        }
        Row::Packed(packed)
    }

    /// The quantity of a column.
    pub(crate) fn get(&self, column: usize) -> u64 {
        match self {
            Row::Packed(row) => row.get(column).copied().map_or(0, unpack),
            Row::Whole(row) => row.get(column).copied().unwrap_or(0),
        }
    }
}

/// What one tenant holds of a node, read where it lies.
#[derive(Clone, Copy, Debug)]
pub struct Held<'a> {
    columns: &'a [ResourceName],
    row: &'a Row,
}

impl<'a> Held<'a> {
    pub(crate) fn new(columns: &'a [ResourceName], row: &'a Row) -> Self {
        Held { columns, row }
    }

    /// What is held of each resource any is held of, sorted by name.
    pub fn iter(self) -> impl Iterator<Item = (&'a ResourceName, u64)> + Clone {
        self.columns
            .iter()
            .enumerate()
            .map(move |(column, name)| (name, self.row.get(column)))
            .filter(|(_, quantity)| *quantity > 0)
    }

    /// The quantity of `name`; 0 where none is held.
    pub fn get(self, name: &str) -> u64 {
        self.iter()
            .find(|(held, _)| held.as_str() == name)
            .map_or(0, |(_, quantity)| quantity)
    }

    /// What is held, as a vector of its own.
    pub fn to_vector(self) -> Result<ResourceVector> {
        let entries = self.iter().map(|(name, held)| (name.clone(), held));
        ResourceVector::from_sorted(entries.collect()).context(SchedulingSnafu)
    }

    /// Whether nothing is held.
    pub fn is_zero(self) -> bool {
        self.iter().next().is_none()
    }
}

impl PartialEq<ResourceVector> for Held<'_> {
    fn eq(&self, other: &ResourceVector) -> bool {
        self.iter().eq(other.iter())
    }
}

#[cfg(test)]
#[path = "held.test.rs"]
mod tests;
