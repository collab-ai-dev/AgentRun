//! What a node keeps for the schedulers it serves, as it does with no setting of its own. The node
//! reads its defaults here, and so does whatever models a node: a model with other bounds measures
//! another system.

use std::time::Duration;

/// How often a node states its state at least.
pub const NODE_BEAT: Duration = Duration::from_secs(5);

/// The wait a node advises with a refusal for want of a place, in milliseconds.
pub const BUSY_RETRY_AFTER_MS: u64 = 1_000;

/// The bounds of a node's queue of wait tickets, and the lives of its tickets and offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TicketBounds {
    /// Tickets held at once.
    pub tickets: u32,
    /// Tickets of one scheduler.
    pub tickets_per_scheduler: u32,
    /// Tickets of one tenant.
    pub tickets_per_tenant: u32,
    /// Live offers at once.
    pub live_offers: u32,
    /// Scheduling classes queued at once.
    pub scheduling_classes: u32,
    /// Offers one turn issues.
    pub offers_per_turn: u32,
    /// An offer's life.
    pub offer_ttl: Duration,
    /// The jitter of an offer's life, either way.
    pub offer_jitter: Duration,
    /// A ticket's life from its arrival.
    pub ticket_ttl: Duration,
}

impl TicketBounds {
    /// The bounds of a node with no setting of its own.
    pub const DEFAULT: TicketBounds = TicketBounds {
        tickets: 256,
        tickets_per_scheduler: 128,
        tickets_per_tenant: 64,
        live_offers: 256,
        scheduling_classes: 256,
        offers_per_turn: 16,
        offer_ttl: Duration::from_secs(2),
        offer_jitter: Duration::from_millis(200),
        ticket_ttl: Duration::from_secs(30),
    };
}

impl Default for TicketBounds {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
#[path = "placement.test.rs"]
mod tests;
