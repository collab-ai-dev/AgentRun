//! The handshake and keepalive.
//!
//! The host sends `Hello` with the wire it speaks and, on a restore, the restore seed. The agent
//! answers `HelloAck` (its wire and build) and `Ready`; an agent answers a host of another major
//! with `HelloAck` and an `unsupported` error, takes nothing the hello carries, and closes. A
//! request before `Hello` answers `conflict`. After the handshake both ends send `Keepalive`
//! after 15 s of silence, so a peer is judged by silence and never a quiet command.
//!
//! On a restore the agent takes the seed before it answers: it releases a reclaim the capture
//! stopped, thaws what the capture froze, sets the realtime clock unless a hello of the same
//! restore set a later one, writes the machine ID once for each seed, and writes the reclaim age.
//! `Ready` must name the seed's machine ID; a hello retried on a fresh connection carries the
//! same seed.

use std::time::Duration;

use crate::operations::{Hello, Ready, RestoreSeed};
use crate::version::GuestWireVersion;

/// Both ends send `Keepalive` after this much silence.
pub const KEEPALIVE_AFTER: Duration = Duration::from_secs(15);

/// The node's bound on the agent's first answer after a boot or a restore.
pub const BOOT_BUDGET: Duration = Duration::from_secs(30);

/// The node's bound on one connect and exchange.
pub const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(5);

/// The shortest gap between the node's connect attempts.
pub const MIN_RETRY_GAP: Duration = Duration::from_millis(1);

/// The longest gap between the node's connect attempts.
pub const MAX_RETRY_GAP: Duration = Duration::from_millis(2);

/// The gap before the next connect attempt: one eighth of the time already waited, between 1 ms
/// and 2 ms.
pub fn retry_gap(waited: Duration) -> Duration {
    (waited / 8).clamp(MIN_RETRY_GAP, MAX_RETRY_GAP)
}

impl Hello {
    /// The hello of a fresh boot: this build's wire, no seed.
    pub fn fresh() -> Hello {
        Hello {
            wire: GuestWireVersion::CURRENT,
            restore: None,
            reclaim_min_age_ms: None,
        }
    }

    /// The hello of a restore: this build's wire and the restore's seed, with a best-effort
    /// guest's reclaim age.
    pub fn restore(seed: RestoreSeed, reclaim_min_age_ms: Option<u64>) -> Hello {
        Hello {
            wire: GuestWireVersion::CURRENT,
            restore: Some(seed),
            reclaim_min_age_ms,
        }
    }
}

impl Ready {
    /// Whether this answer took the seed `hello` carries: a hello without a seed asks nothing,
    /// and one with a seed needs `Ready` to name its machine ID.
    pub fn took_seed_of(&self, hello: &Hello) -> bool {
        match &hello.restore {
            None => true,
            Some(seed) => self.restored.as_deref() == Some(seed.machine_id.as_str()),
        }
    }
}

#[cfg(test)]
#[path = "handshake.test.rs"]
mod tests;
