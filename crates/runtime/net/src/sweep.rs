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

/// A pass of which nothing went through puts its generations back for the next, this much later;
/// each further one in a row doubles the wait, up to [`SWEEP_RETRY_MOST`].
pub const SWEEP_RETRY: Duration = Duration::from_secs(1);

/// The longest wait after a pass of which nothing went through.
pub const SWEEP_RETRY_MOST: Duration = Duration::from_secs(10);

/// What was set apart is swept again, all of it together, this far apart.
pub const SWEEP_APART: Duration = Duration::from_secs(10);

/// Whether a pass is due: [`SWEEP_BATCH`] generations wait, the oldest waited [`SWEEP_AGE`], or
/// an allocation found the pool spent while generations wait.
pub fn pass_due(waiting: usize, oldest: Option<Instant>, now: Instant, pool_spent: bool) -> bool {
    waiting >= SWEEP_BATCH
        || (waiting > 0 && pool_spent)
        || oldest.is_some_and(|at| now.saturating_duration_since(at) >= SWEEP_AGE)
}

/// What an object that the kernel did not delete keeps from being given out again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Remnant {
    /// A zone of the hub, whose number is its generation's listener port as well.
    Zone(u16),
    /// A transit address of the root namespace.
    Source(IpAddr),
}

/// A delete the kernel refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// What the object belongs to.
    pub remnant: Remnant,
    /// The kernel's reason.
    pub errno: i32,
}

/// What the purge at start did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Purged {
    /// The entries deleted.
    pub deleted: usize,
    /// The deletes the kernel refused.
    pub refused: Vec<Refusal>,
}

/// What a request over many items at once came to, item by item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Halved<T> {
    /// It went through.
    pub done: Vec<T>,
    /// It failed for the item alone.
    pub alone: Vec<T>,
    /// It was not tried, or nothing at all went through.
    pub again: Vec<T>,
}

/// Runs a request that goes through or fails as a whole over `items`, `most` at a time: one that
/// fails is tried again in halves, down to the item that fails by itself. After `failures`
/// failures the rest waits, so a host where nothing goes through is asked a bounded number of
/// times.
pub fn in_halves<T: Copy>(
    items: &[T],
    most: usize,
    mut failures: usize,
    mut run: impl FnMut(&[T]) -> bool,
) -> Halved<T> {
    let mut halved = Halved {
        done: Vec::with_capacity(items.len()),
        alone: Vec::new(),
        again: Vec::new(),
    };
    let mut parts: Vec<&[T]> = items.chunks(most.max(1)).rev().collect();
    while let Some(part) = parts.pop() {
        if failures == 0 {
            halved.again.extend_from_slice(part);
        } else if run(part) {
            halved.done.extend_from_slice(part);
        } else {
            failures -= 1;
            match part {
                [one] => halved.alone.push(*one),
                _ => {
                    let (first, second) = part.split_at(part.len() / 2);
                    parts.push(second);
                    parts.push(first);
                }
            }
        }
    }
    if halved.done.is_empty() {
        // Nobody's own failure.
        halved.again.append(&mut halved.alone);
    }
    halved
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

    /// The pass with the `zones` and transit `sources` that no generation holds: what the purge at
    /// start could not delete.
    pub fn with_stale(
        mut self,
        zones: impl IntoIterator<Item = u16>,
        sources: impl IntoIterator<Item = IpAddr>,
    ) -> Self {
        self.zones.extend(zones);
        self.transit.extend(sources);
        self
    }

    /// The generations.
    pub fn generations(&self) -> &[SlotGeneration] {
        &self.generations
    }

    /// Everything an object of the pass can be known by.
    pub fn remnants(&self) -> impl Iterator<Item = Remnant> + '_ {
        self.zones
            .iter()
            .map(|zone| Remnant::Zone(*zone))
            .chain(self.transit.iter().map(|source| Remnant::Source(*source)))
    }

    /// Whether nothing of the kernel's tables belongs to the pass.
    pub fn is_empty(&self) -> bool {
        self.zones.is_empty() && self.transit.is_empty()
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

    /// The zone of the pass a hub conntrack entry is in, where it is in one.
    pub fn zone_of(&self, entry: &CtEntry) -> Option<u16> {
        entry.zones.find(|zone| self.zones.contains(&zone))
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

    /// The zone of a hub entry that goes: one no held generation accounts for. An entry in no
    /// zone is no guest's and stays.
    pub fn stale_zone(&self, entry: &CtEntry) -> Option<u16> {
        entry.zones.find(|zone| !self.held_zones.contains(&zone))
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
