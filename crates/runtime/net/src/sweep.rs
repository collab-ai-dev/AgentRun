//! The sweep of retired generations: what a pass deletes in the kernel before the IPAM gives a
//! generation's zone, port and addresses out again, and when a pass runs.
//!
//! A pass, many generations at once: the hub's TCP sockets on their listener ports (in any
//! state, one dump per family), the hub's conntrack entries of their zones (one dump of the
//! hub's table), the root's conntrack entries from their transit addresses, and whatever a
//! failed release left of their policy-table elements. Then the IPAM releases them.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use agentrun_network_policy::Family;

use crate::conntrack::{CtEntry, SockEntry};
use crate::hub::{LISTENER4, LISTENER6};
use crate::ipam::SlotGeneration;

/// A pass runs once this many generations wait.
pub const SWEEP_BATCH: usize = 64;

/// A pass runs once the oldest waiting generation waited this long.
pub const SWEEP_AGE: Duration = Duration::from_secs(10);

/// A failed pass puts its generations back for the next, this much later.
pub const SWEEP_RETRY: Duration = Duration::from_secs(1);

/// Whether a pass is due: [`SWEEP_BATCH`] generations wait, the oldest waited [`SWEEP_AGE`], or
/// an allocation found the pool spent while generations wait.
pub fn pass_due(waiting: usize, oldest: Option<Instant>, now: Instant, pool_spent: bool) -> bool {
    waiting >= SWEEP_BATCH
        || (waiting > 0 && pool_spent)
        || oldest.is_some_and(|at| now.saturating_duration_since(at) >= SWEEP_AGE)
}

/// One pass's generations and what of the kernel's tables belongs to them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SweepPass {
    generations: Vec<SlotGeneration>,
    zones: BTreeSet<u16>,
    ports: BTreeSet<u16>,
    transit: BTreeSet<IpAddr>,
}

impl SweepPass {
    /// A pass over `generations`.
    pub fn new(generations: Vec<SlotGeneration>) -> Self {
        let zones = generations.iter().map(|g| g.zone.get()).collect();
        let ports = generations.iter().map(|g| g.listener_port()).collect();
        let transit = generations
            .iter()
            .flat_map(SlotGeneration::transit)
            .collect();
        SweepPass {
            generations,
            zones,
            ports,
            transit,
        }
    }

    /// The generations.
    pub fn generations(&self) -> &[SlotGeneration] {
        &self.generations
    }

    /// Whether the pass is empty.
    pub fn is_empty(&self) -> bool {
        self.generations.is_empty()
    }

    /// The transit addresses of one family, the sources of the root's conntrack dumps.
    pub fn sources(&self, family: Family) -> Vec<IpAddr> {
        self.transit
            .iter()
            .copied()
            .filter(|address| match family {
                Family::V4 => address.is_ipv4(),
                Family::V6 => address.is_ipv6(),
            })
            .collect()
    }

    /// Whether a hub TCP socket belongs to the pass: bound on a listener address at one of its
    /// ports, in any state (a `TIME_WAIT` would meet a later generation's first connection).
    pub fn owns_socket(&self, socket: &SockEntry) -> bool {
        let listener =
            socket.local == IpAddr::V4(LISTENER4) || socket.local == IpAddr::V6(LISTENER6);
        listener && self.ports.contains(&socket.local_port)
    }

    /// Whether a hub conntrack entry belongs to the pass: it is in one of its zones.
    pub fn owns_hub_entry(&self, entry: &CtEntry) -> bool {
        entry.zone != 0 && self.zones.contains(&entry.zone)
    }

    /// Whether a root conntrack entry belongs to the pass: its original source is one of its
    /// transit addresses.
    pub fn owns_root_entry(&self, entry: &CtEntry) -> bool {
        self.transit.contains(&entry.source)
    }
}

/// The purge at start: what no held generation accounts for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Purge {
    held_zones: BTreeSet<u16>,
    held_addresses: BTreeSet<IpAddr>,
    pools: Vec<agentrun_network_policy::Cidr>,
}

impl Purge {
    /// A purge that keeps `zones` and `addresses`, within the transit `pools`.
    pub fn new(
        zones: impl IntoIterator<Item = u16>,
        addresses: impl IntoIterator<Item = IpAddr>,
        pools: Vec<agentrun_network_policy::Cidr>,
    ) -> Self {
        Purge {
            held_zones: zones.into_iter().collect(),
            held_addresses: addresses.into_iter().collect(),
            pools,
        }
    }

    /// Whether the node has a transit pool of `family`.
    pub fn has_pool(&self, family: Family) -> bool {
        self.pools.iter().any(|pool| pool.family() == family)
    }

    /// Whether a hub entry of a zone no held generation accounts for goes.
    pub fn purges_hub_entry(&self, entry: &CtEntry) -> bool {
        entry.zone != 0 && !self.held_zones.contains(&entry.zone)
    }

    /// Whether a root entry from a pool address no held generation accounts for goes. The
    /// uplink's subnet is held by no generation and is kept.
    pub fn purges_root_entry(&self, entry: &CtEntry, uplink: &[IpAddr]) -> bool {
        self.pools.iter().any(|pool| pool.contains(entry.source))
            && !self.held_addresses.contains(&entry.source)
            && !uplink.contains(&entry.source)
    }
}

#[cfg(test)]
#[path = "sweep.test.rs"]
mod tests;
