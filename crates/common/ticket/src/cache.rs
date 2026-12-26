//! The verifier's table of tickets that passed: a fixed number of places, remembered under the
//! SHA-256 of the whole token.
//!
//! The table keeps no token, only the digest and the claims. Each bucket has its own lock, held
//! only to copy a slot in or out, on cache lines of its own: two threads at two buckets do not
//! disturb each other, and many threads with one ticket read it side by side. A full bucket gives up a slot whose ticket is refused as expired, else
//! the first slot at or after its hand that nobody asked for since the hand last passed: a ticket
//! in use stays, whatever number of others comes by once.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{PoisonError, RwLock};

use crossbeam_utils::CachePadded;

use agentrun_identity::SandboxId;

use crate::key::KeySet;
use crate::ticket::{Ticket, TicketKind};

/// The number of buckets.
pub(crate) const BUCKETS: usize = 512;

/// The slots of one bucket.
pub(crate) const WAYS: usize = 8;

/// The place in the key set that marks an empty slot; a key set never fills it.
const EMPTY: u16 = u16::MAX;

/// A profile without its port. Two profiles name one, so the port does not tell them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Profile {
    Connect,
    Ingress,
    Port,
}

/// The claims of a ticket that passed, compactly: the key by its place in the key set the
/// table belongs to, and the sandbox ID in its binary form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Remembered {
    key: u16,
    port: u16,
    profile: Profile,
    sandbox: [u8; 32],
    iat: i64,
    exp: i64,
}

impl Remembered {
    pub(crate) fn new(ticket: &Ticket, key: u16) -> Self {
        Remembered {
            key,
            port: ticket.port().unwrap_or(0),
            profile: match ticket.kind() {
                TicketKind::Connect => Profile::Connect,
                TicketKind::Ingress { .. } => Profile::Ingress,
                TicketKind::Port { .. } => Profile::Port,
            },
            sandbox: ticket.sandbox_id().to_binary(),
            iat: ticket.issued_at(),
            exp: ticket.expires_at(),
        }
    }

    /// The ticket again, its key ID taken from the key set. `None` only if the claims do not
    /// name a key of `keys`, which a table built for `keys` never holds.
    pub(crate) fn ticket(&self, keys: &KeySet) -> Option<Ticket> {
        let kid = *keys.at(self.key)?.kid();
        let port = std::num::NonZeroU16::new(self.port);
        let kind = match self.profile {
            Profile::Connect => TicketKind::Connect,
            Profile::Ingress => TicketKind::Ingress { port: port? },
            Profile::Port => TicketKind::Port { port: port? },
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
        profile: Profile::Connect,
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
    /// Which slots were asked for since the hand last passed them.
    asked: [AtomicBool; WAYS],
    hand: u8,
}

impl Bucket {
    /// The place a full bucket of tickets that are all valid gives up. One turn at most: a hand
    /// that found every place asked for took every mark away and is back where it began.
    fn give_up(&mut self) -> usize {
        for _ in 0..WAYS {
            let place = usize::from(self.hand) % WAYS;
            match self.asked.get_mut(place).map(AtomicBool::get_mut) {
                Some(asked) if *asked => *asked = false,
                _ => break,
            }
            self.hand = ((place + 1) % WAYS) as u8;
        }
        let place = usize::from(self.hand) % WAYS;
        self.hand = ((place + 1) % WAYS) as u8;
        place
    }
}

/// The table of one key set.
pub(crate) struct TicketCache {
    buckets: Box<[CachePadded<RwLock<Bucket>>]>,
}

impl TicketCache {
    pub(crate) fn new() -> Self {
        let buckets = (0..BUCKETS)
            .map(|_| {
                CachePadded::new(RwLock::new(Bucket {
                    slots: [EMPTY_SLOT; WAYS],
                    asked: [const { AtomicBool::new(false) }; WAYS],
                    hand: 0,
                }))
            })
            .collect();
        TicketCache { buckets }
    }

    fn bucket(&self, digest: &[u8; 32]) -> Option<&RwLock<Bucket>> {
        // The digest is uniform, so its first bits spread tokens evenly.
        let index = usize::from(u16::from_le_bytes([digest[0], digest[1]])) % BUCKETS;
        self.buckets.get(index).map(|bucket| &**bucket)
    }

    /// The claims remembered under `digest`.
    pub(crate) fn get(&self, digest: &[u8; 32]) -> Option<Remembered> {
        // A digest only names a token; comparing it in variable time reveals nothing that
        // admits a request.
        let bucket = self
            .bucket(digest)?
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let (slot, asked) = bucket
            .slots
            .iter()
            .zip(&bucket.asked)
            .find(|(slot, _)| !slot.is_empty() && slot.digest == *digest)?;
        // A ticket in constant use is marked already: its reads write only the lock's word.
        if !asked.load(Ordering::Relaxed) {
            asked.store(true, Ordering::Relaxed);
        }
        Some(slot.claims)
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
        let mut bucket = bucket.write().unwrap_or_else(PoisonError::into_inner);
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
        let place = place.unwrap_or_else(|| bucket.give_up());
        if let Some(asked) = bucket.asked.get_mut(place) {
            *asked.get_mut() = false;
        }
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
                    .read()
                    .unwrap_or_else(PoisonError::into_inner)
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
