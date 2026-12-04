//! The verifier's table of tickets that passed: a fixed number of places, remembered under the
//! SHA-256 of the whole token.
//!
//! The table keeps no token, only the digest and the claims. Each bucket has its own lock, held
//! only to copy a slot in or out. A full bucket gives up a slot whose ticket is refused as
//! expired, else the slot its round-robin hand points at.

use parking_lot::Mutex;

use agentrun_identity::SandboxId;

use crate::key::KeySet;
use crate::ticket::{Ticket, TicketKind};

/// The number of buckets.
pub(crate) const BUCKETS: usize = 512;

/// The slots of one bucket.
pub(crate) const WAYS: usize = 8;

/// The place in the key set that marks an empty slot; a key set never fills it.
const EMPTY: u16 = u16::MAX;

/// The claims of a ticket that passed, compactly: the key by its place in the key set the
/// table belongs to, and the sandbox ID in its binary form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Remembered {
    key: u16,
    port: u16,
    sandbox: [u8; 32],
    iat: i64,
    exp: i64,
}

impl Remembered {
    pub(crate) fn new(ticket: &Ticket, key: u16) -> Self {
        Remembered {
            key,
            port: ticket.port().unwrap_or(0),
            sandbox: ticket.sandbox_id().to_binary(),
            iat: ticket.issued_at(),
            exp: ticket.expires_at(),
        }
    }

    /// The ticket again, its key ID taken from the key set. `None` only if the claims do not
    /// name a key of `keys`, which a table built for `keys` never holds.
    pub(crate) fn ticket(&self, keys: &KeySet) -> Option<Ticket> {
        let kid = *keys.at(self.key)?.kid();
        let kind = match std::num::NonZeroU16::new(self.port) {
            None => TicketKind::Connect,
            Some(port) => TicketKind::Ingress { port },
        };
        let sandbox_id = SandboxId::from_binary(&self.sandbox).ok()?;
        Some(Ticket::new(kid, kind, sandbox_id, self.iat, self.exp))
    }

    /// Whether the ticket is refused as expired at `now`.
    fn expired(&self, now: i64, clock_skew_secs: u32) -> bool {
        i128::from(now) > i128::from(self.exp) + i128::from(clock_skew_secs)
    }
}

#[derive(Clone, Copy)]
struct Slot {
    digest: [u8; 32],
    claims: Remembered,
}

const EMPTY_SLOT: Slot = Slot {
    digest: [0u8; 32],
    claims: Remembered {
        key: EMPTY,
        port: 0,
        sandbox: [0u8; 32],
        iat: 0,
        exp: 0,
    },
};

impl Slot {
    const fn is_empty(&self) -> bool {
        self.claims.key == EMPTY
    }
}

struct Bucket {
    slots: [Slot; WAYS],
    hand: u8,
}

/// The table of one key set.
pub(crate) struct TicketCache {
    buckets: Box<[Mutex<Bucket>]>,
}

impl TicketCache {
    pub(crate) fn new() -> Self {
        let buckets = (0..BUCKETS)
            .map(|_| {
                Mutex::new(Bucket {
                    slots: [EMPTY_SLOT; WAYS],
                    hand: 0,
                })
            })
            .collect();
        TicketCache { buckets }
    }

    fn bucket(&self, digest: &[u8; 32]) -> Option<&Mutex<Bucket>> {
        // The digest is uniform, so its first bits spread tokens evenly.
        let index = usize::from(u16::from_le_bytes([digest[0], digest[1]])) % BUCKETS;
        self.buckets.get(index)
    }

    /// The claims remembered under `digest`.
    pub(crate) fn get(&self, digest: &[u8; 32]) -> Option<Remembered> {
        // A digest only names a token; comparing it in variable time reveals nothing that
        // admits a request.
        let bucket = self.bucket(digest)?.lock();
        bucket
            .slots
            .iter()
            .find(|slot| !slot.is_empty() && slot.digest == *digest)
            .map(|slot| slot.claims)
    }

    /// Remembers the claims of a ticket that passed under `digest`.
    pub(crate) fn insert(
        &self,
        digest: &[u8; 32],
        claims: Remembered,
        now: i64,
        clock_skew_secs: u32,
    ) {
        let Some(bucket) = self.bucket(digest) else {
            return;
        };
        let mut bucket = bucket.lock();
        let slots = &bucket.slots;
        let place = slots
            .iter()
            .position(|slot| !slot.is_empty() && slot.digest == *digest)
            .or_else(|| slots.iter().position(Slot::is_empty))
            .or_else(|| {
                slots
                    .iter()
                    .position(|slot| slot.claims.expired(now, clock_skew_secs))
            });
        let place = match place {
            Some(place) => place,
            None => {
                let place = usize::from(bucket.hand) % WAYS;
                bucket.hand = ((place + 1) % WAYS) as u8;
                place
            }
        };
        if let Some(slot) = bucket.slots.get_mut(place) {
            *slot = Slot {
                digest: *digest,
                claims,
            };
        }
    }

    /// The number of tickets remembered.
    pub(crate) fn len(&self) -> usize {
        self.buckets
            .iter()
            .map(|bucket| {
                bucket
                    .lock()
                    .slots
                    .iter()
                    .filter(|slot| !slot.is_empty())
                    .count()
            })
            .sum()
    }
}

#[cfg(test)]
#[path = "cache.test.rs"]
mod tests;
