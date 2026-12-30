//! The network slots a jailed pooled VMM process is born holding.
//!
//! A Firecracker VMM takes its TAP queue only as a descriptor inherited at its spawn, so a
//! stocked process can serve a start with a NIC only if it was spawned holding the queue of the
//! slot the start's run then takes. The jailed partitions' refill takes a ready slot from the
//! network's stock ([`SlotSource::take_ready`]) and spawns the process holding its queue; a
//! start whose VM has a NIC claims such a process together with its slot
//! ([`crate::Driver::claim_pooled`]). A pooled process that ends with no VM and whose slot no
//! run took gives the slot back to the stock as it was ([`SlotSource::returned`]): no guest
//! used it.

use std::os::fd::OwnedFd;
use std::sync::Arc;

/// A ready slot lent to a pooled process: the token the network knows it by, and a copy of its
/// TAP queue for the process to inherit.
#[derive(Debug)]
pub struct PooledSlot {
    pub token: u64,
    pub queue: OwnedFd,
}

/// A slot taken for a build: dropped before [`TakenSlot::keep`], it goes back to its source, also
/// where the build panics.
#[derive(Debug)]
pub struct TakenSlot {
    source: Arc<dyn SlotSource>,
    slot: PooledSlot,
    kept: bool,
}

impl TakenSlot {
    /// Takes a ready slot of `source`; none where none is ready.
    pub fn take(source: Arc<dyn SlotSource>) -> Option<Self> {
        let slot = source.take_ready()?;
        Some(TakenSlot {
            source,
            slot,
            kept: false,
        })
    }

    /// The slot.
    pub fn slot(&self) -> &PooledSlot {
        &self.slot
    }

    /// A process holds the slot's queue: the slot is that process's.
    pub fn keep(mut self) {
        self.kept = true;
    }
}

impl Drop for TakenSlot {
    fn drop(&mut self) {
        if !self.kept {
            self.source.returned(self.slot.token);
        }
    }
}

/// Where a jailed partition's refill takes the slots its processes are born holding.
pub trait SlotSource: Send + Sync + std::fmt::Debug {
    /// A ready slot of the stock, moving no target of it; none where none is ready (the
    /// partition backs off and looks again).
    fn take_ready(&self) -> Option<PooledSlot>;

    /// The pooled process that held the slot `token` ended with no VM and no run took the slot:
    /// it goes back to the stock as it was.
    fn returned(&self, token: u64);
}
