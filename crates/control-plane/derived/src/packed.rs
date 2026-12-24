//! The rows of the local view: 56 bytes each, their owner named by a number.
//!
//! The node, the incarnation and the data plane address are the same for every sandbox of a node,
//! so they are kept once, in a table of owners, and a row holds a place in it.

use std::sync::Arc;

use agentrun_identity::{NodeTag, SandboxId, TenantId};
use ahash::AHashMap;

use crate::directory::{HintState, Owner, Warm};

/// The key of a row: the whole sandbox ID, so that no row answers for another tenant or tag that
/// has the same number. The number is two halves: as one integer it would align a row to 16
/// bytes, and a row would take 64.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Key {
    tenant: TenantId,
    high: u64,
    low: u64,
    tag: NodeTag,
}

impl Key {
    pub(crate) fn of(sandbox: &SandboxId) -> Self {
        let id = sandbox.id();
        Key {
            tenant: sandbox.tenant(),
            high: (id >> 64) as u64,
            low: id as u64,
            tag: sandbox.tag(),
        }
    }

    pub(crate) fn sandbox(&self) -> SandboxId {
        let id = (u128::from(self.high) << 64) | u128::from(self.low);
        SandboxId::new(self.tenant, id, self.tag)
    }

    /// The table and the leaf of the key: the last two bytes of the number, which are random in
    /// every sandbox ID.
    pub(crate) fn path(&self) -> (usize, usize) {
        let [.., table, leaf] = self.low.to_be_bytes();
        (usize::from(table), usize::from(leaf))
    }
}

/// One sandbox of the view.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Row {
    pub(crate) key: Key,
    pub(crate) tenancy: u64,
    pub(crate) seq: u64,
    /// The place of the owner in the snapshot's table.
    pub(crate) owner: u32,
    pub(crate) state: HintState,
    pub(crate) warm: Option<Warm>,
}

/// A node incarnation that rows name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OwnerRow {
    pub(crate) owner: Owner,
    pub(crate) data_plane_address: String,
}

/// The owners a snapshot's rows name, by their place. A place that no row names keeps its last
/// owner until it is used again.
pub(crate) type OwnerTable = Arc<Vec<Arc<OwnerRow>>>;

/// The writer's side of the owners: which place each has, and how many rows name it. Readers need
/// neither, so a change that names a known owner copies no table.
#[derive(Debug, Default)]
pub(crate) struct Owners {
    places: AHashMap<Owner, u32>,
    rows: Vec<usize>,
    free: Vec<u32>,
}

impl Owners {
    /// The place of a known owner.
    pub(crate) fn place(&self, owner: &Owner) -> Option<u32> {
        self.places.get(owner).copied()
    }

    /// The owners that rows name.
    pub(crate) fn len(&self) -> usize {
        self.places.len()
    }

    /// The place of `owner` with its address in `table`, which is copied where it changes.
    pub(crate) fn intern(&mut self, table: &mut OwnerTable, owner: &Owner, address: &str) -> u32 {
        if let Some(place) = self.place(owner) {
            if table[place as usize].data_plane_address != address {
                Arc::make_mut(table)[place as usize] = row(owner, address);
            }
            return place;
        }
        let place = match self.free.pop() {
            Some(place) => {
                Arc::make_mut(table)[place as usize] = row(owner, address);
                place
            }
            None => {
                let owners = Arc::make_mut(table);
                owners.push(row(owner, address));
                self.rows.push(0);
                // A place is a node incarnation of the cell: 32 bits hold them all.
                (owners.len() - 1) as u32
            }
        };
        self.places.insert(owner.clone(), place);
        place
    }

    /// Counts a row that names `place` now.
    pub(crate) fn add(&mut self, place: u32) {
        self.rows[place as usize] += 1;
    }

    /// Counts `rows` rows that name `place` no more.
    pub(crate) fn sub(&mut self, place: u32, rows: usize) {
        self.rows[place as usize] -= rows;
    }

    /// Gives back the places of `named` that no row names. `table` is the one the rows are in.
    pub(crate) fn release(&mut self, table: &OwnerTable, named: impl IntoIterator<Item = u32>) {
        for place in named {
            // One place may be named twice: its owner is known only the first time.
            if self.rows[place as usize] == 0
                && self.places.remove(&table[place as usize].owner).is_some()
            {
                self.free.push(place);
            }
        }
    }
}

fn row(owner: &Owner, address: &str) -> Arc<OwnerRow> {
    Arc::new(OwnerRow {
        owner: owner.clone(),
        data_plane_address: address.to_owned(),
    })
}
