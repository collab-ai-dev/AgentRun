//! The placement settings the scheduling vocabulary reads, with their defaults and bounds.

use crate::candidate::SELECTOR_KEEP;
use crate::error::{Result, invalid};

/// The placement settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlacementSettings {
    /// Below this use, in percent, a node with lower use ranks better.
    pub fill_low_percent: u8,
    /// Up to this use, in percent, a node with higher use ranks better; above it lower again.
    pub fill_high_percent: u8,
    /// Wait tickets a create sends under high pressure.
    pub ticket_fanout: u32,
    /// Wait tickets a large create sends.
    pub large_ticket_fanout: u32,
    /// A create above this many vCPUs is large.
    pub large_above_vcpus: u32,
    /// A create above this much memory, in MiB, is large.
    pub large_above_memory_mib: u64,
    /// How long tickets may bring no offer before the operation returns to the queue.
    pub ticket_reprobe_ms: u64,
    /// Whether nodes offer room on wait tickets.
    pub offers_enabled: bool,
    /// How long past its deadline an unknown attempt waits for its node.
    pub clock_skew_allowance_ms: u64,
    /// How many times a host fault is retried.
    pub create_retries: u32,
    /// How many silent beats make a node lost for an attempt; at least 2.
    pub node_silent_beats: u32,
    /// The longest time between two admission rounds.
    pub round_interval_ms: u64,
    /// How long a node connection may take.
    pub node_connect_timeout_ms: u64,
    /// How long a node request may take.
    pub node_request_timeout_ms: u64,
    /// How long a caller waits for a create, at most.
    pub create_wait_timeout_secs: u64,
}

impl Default for PlacementSettings {
    fn default() -> Self {
        PlacementSettings {
            fill_low_percent: 20,
            fill_high_percent: 90,
            ticket_fanout: 3,
            large_ticket_fanout: 8,
            large_above_vcpus: 32,
            large_above_memory_mib: 65_536,
            ticket_reprobe_ms: 2_000,
            offers_enabled: true,
            clock_skew_allowance_ms: 1_000,
            create_retries: 1,
            node_silent_beats: 3,
            round_interval_ms: 100,
            node_connect_timeout_ms: 5_000,
            node_request_timeout_ms: 5_000,
            create_wait_timeout_secs: 60,
        }
    }
}

impl PlacementSettings {
    /// Checks the settings' bounds.
    pub fn validate(self) -> Result<Self> {
        if self.fill_low_percent > self.fill_high_percent || self.fill_high_percent > 100 {
            return invalid(
                "placement settings",
                "fill levels not 0 <= low <= high <= 100",
            );
        }
        // No more nodes are kept for a create than this, so no more could get a ticket.
        let fanouts = 1..=SELECTOR_KEEP as u32;
        if !fanouts.contains(&self.ticket_fanout) || !fanouts.contains(&self.large_ticket_fanout) {
            return invalid(
                "placement settings",
                "ticket_fanout or large_ticket_fanout not of 1 to 8",
            );
        }
        if self.node_silent_beats < 2 {
            return invalid("placement settings", "fewer than 2 silent beats");
        }
        if self.round_interval_ms == 0
            || self.ticket_reprobe_ms == 0
            || self.node_connect_timeout_ms == 0
            || self.node_request_timeout_ms == 0
            || self.create_wait_timeout_secs == 0
        {
            return invalid("placement settings", "an interval or timeout of zero");
        }
        Ok(self)
    }

    /// Whether a create of `vcpus` and `memory_mib` takes the large-create path.
    pub const fn is_large(&self, vcpus: u32, memory_mib: u64) -> bool {
        vcpus > self.large_above_vcpus || memory_mib > self.large_above_memory_mib
    }
}

#[cfg(test)]
#[path = "settings.test.rs"]
mod tests;
