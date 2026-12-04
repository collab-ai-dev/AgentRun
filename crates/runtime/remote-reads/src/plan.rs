//! Source plans: how one logical read becomes a bounded number of physical attempts.
//!
//! The built-in plan (no route configured): local classes first (the broker reads them before
//! any plan); the first object-storage source is primary; peers are secondaries, at most 31, one
//! per provider; a foreground read races the primary and one secondary; a background read is
//! ordered; a single remote source is `single`. With `background_peer_first`, a background read
//! of an object a peer is known to hold leads with the peer, and the origin follows.

use std::time::Duration;

use crate::source::SourceKind;

/// The most peers a plan names.
pub const MAX_SECONDARIES: usize = 31;
/// Lifetime attempt starts of the built-in plan.
pub const BUILT_IN_TOTAL_ATTEMPTS: u16 = 8;

/// How a plan runs its sources.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanMode {
    /// One source.
    Single,
    /// One source at a time, in order.
    Ordered,
    /// The primary and one secondary at once.
    Race,
    /// The primary, then a secondary after `hedge_delay`.
    Hedged,
}

/// What happens to a losing attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoserDisposal {
    /// The engine decides (abort).
    Auto,
    /// Abort it at once.
    Abort,
    /// Let it drain a bounded number of bytes.
    Drain { max_bytes: u64 },
}

/// One fetch's plan: indexes into the sources the admitted caller supplied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourcePlan {
    pub primary: usize,
    pub secondaries: Vec<usize>,
    pub mode: PlanMode,
    pub hedge_delay: Duration,
    pub max_active_attempts: u8,
    pub max_total_attempts: u16,
    pub reserved_failover_attempts: u16,
    pub loser_disposal: LoserDisposal,
    pub adaptive: bool,
}

impl SourcePlan {
    /// The plan's sources in the order a pass tries them.
    pub fn order(&self) -> Vec<usize> {
        let mut order = vec![self.primary];
        order.extend(self.secondaries.iter().copied());
        order
    }

    /// Whether an optional attempt (a race's second source, a hedge) may start after `started`.
    pub fn optional_allowed(&self, started: u16) -> bool {
        started
            < self
                .max_total_attempts
                .saturating_sub(self.reserved_failover_attempts)
    }

    /// Whether a failover may start after `started`.
    pub fn failover_allowed(&self, started: u16) -> bool {
        started < self.max_total_attempts
    }
}

/// The built-in plan over `sources` (the kinds of the admitted remote sources, in their order):
/// `None` when there is no remote source. `peer_holds` says whether a peer among them is known to
/// hold the object.
pub fn built_in(
    sources: &[SourceKind],
    foreground: bool,
    background_peer_first: bool,
) -> Option<SourcePlan> {
    if sources.is_empty() {
        return None;
    }
    let origin = sources
        .iter()
        .position(|k| matches!(k, SourceKind::ObjectStorage | SourceKind::Registry));
    let mut peers: Vec<usize> = Vec::new();
    let mut providers = Vec::new();
    for (index, kind) in sources.iter().enumerate() {
        if let SourceKind::Peer(provider) = kind
            && !providers.contains(provider)
            && peers.len() < MAX_SECONDARIES
        {
            providers.push(provider.clone());
            peers.push(index);
        }
    }
    let others: Vec<usize> = sources
        .iter()
        .enumerate()
        .filter(|(i, k)| !matches!(k, SourceKind::Peer(_)) && Some(*i) != origin)
        .map(|(i, _)| i)
        .collect();
    let (primary, mut secondaries) = match origin {
        Some(origin) if !foreground && background_peer_first && !peers.is_empty() => {
            let mut rest = peers[1..].to_vec();
            rest.push(origin);
            (peers[0], rest)
        }
        Some(origin) => (origin, peers.clone()),
        None => (peers[0], peers[1..].to_vec()),
    };
    secondaries.extend(others);
    secondaries.truncate(MAX_SECONDARIES);
    let single = secondaries.is_empty();
    let mode = if single {
        PlanMode::Single
    } else if foreground {
        PlanMode::Race
    } else {
        PlanMode::Ordered
    };
    Some(SourcePlan {
        primary,
        secondaries,
        mode,
        hedge_delay: Duration::ZERO,
        max_active_attempts: if single { 1 } else { 2 },
        max_total_attempts: BUILT_IN_TOTAL_ATTEMPTS,
        reserved_failover_attempts: u16::from(!single),
        loser_disposal: LoserDisposal::Auto,
        adaptive: foreground && !single,
    })
}

#[cfg(test)]
#[path = "plan.test.rs"]
mod tests;
