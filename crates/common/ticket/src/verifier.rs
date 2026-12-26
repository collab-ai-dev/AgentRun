//! The offline verifier: one check, run by the public ingress and by owner ingress.
//!
//! Order:
//!
//! 1. The length and the `atk1` prefix; decode both parts.
//! 2. Parse the claims; another claims version is refused as that version.
//! 3. The shape (see [`crate::claims`]).
//! 4. The key by `kid`; an unknown key ID is refused.
//! 5. The Ed25519 signature over the payload bytes as received.
//! 6. The expiry, `exp` plus the clock skew.
//! 7. The request: same sandbox, an operation the profile allows, the ticket's port where it
//!    names one ([`Ticket::authorize`]).
//!
//! A ticket that passed steps 1 to 6 is remembered under the SHA-256 of its token. The next
//! request with the same token takes the remembered claims through step 6 again, against its own
//! time, and then step 7. A token longer than [`CACHEABLE_TOKEN_MAX_LEN`], or not of the ticket's
//! shape, takes the full check without a digest, so a refusal costs no more than a check.

use std::fmt;
use std::sync::Arc;

use agentrun_identity::SandboxId;
use base64::Engine as _;
use ed25519_dalek::Signature;
use sha2::{Digest, Sha256};
use snafu::{OptionExt, ensure};

use crate::cache::{BUCKETS, Remembered, TicketCache, WAYS};
use crate::claims;
use crate::error::{
    BadSignatureSnafu, ExpiredSnafu, Malformation, MalformedSnafu, TicketError, UnknownKeySnafu,
};
use crate::key::KeySet;
use crate::text::B64U;
use crate::ticket::{Access, TOKEN_MAX_LEN, TOKEN_PREFIX, Ticket};

/// The clock skew a verifier allows past `exp` unless configured otherwise, in seconds.
pub const DEFAULT_CLOCK_SKEW_SECS: u32 = 30;

/// The buckets of the verifier's table.
pub const CACHE_BUCKETS: usize = BUCKETS;

/// The places of one bucket.
pub const CACHE_WAYS: usize = WAYS;

/// The longest token the verifier remembers, in bytes.
pub const CACHEABLE_TOKEN_MAX_LEN: usize = 1024;

/// Room for both decoded parts of the longest token: at most three bytes for each four
/// characters, plus what the decoder asks for up to the next multiple of three of each part.
const SCRATCH_LEN: usize = TOKEN_MAX_LEN / 4 * 3 + 16;

/// A ticket that passed, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passed {
    /// The claims.
    pub ticket: Ticket,
    /// Whether the table had them: no signature was checked.
    pub remembered: bool,
}

/// Verifies tickets offline against one key set, with that key set's table of tickets that
/// passed.
///
/// It holds no tenant state: tenant authorization happens at issue.
pub struct OfflineVerifier {
    keys: Arc<KeySet>,
    cache: Arc<TicketCache>,
    clock_skew_secs: u32,
}

impl OfflineVerifier {
    /// A verifier of `keys` with an empty table.
    pub fn new(keys: KeySet, clock_skew_secs: u32) -> Self {
        OfflineVerifier {
            keys: Arc::new(keys),
            cache: Arc::new(TicketCache::new()),
            clock_skew_secs,
        }
    }

    /// The verifier after a reload. The same keys keep the table; another key set starts an
    /// empty one, so a ticket of a removed key is refused from the next request.
    pub fn reload(&self, keys: KeySet, clock_skew_secs: u32) -> Self {
        if *self.keys == keys {
            // The old set keeps its order, which the remembered claims refer to.
            OfflineVerifier {
                keys: Arc::clone(&self.keys),
                cache: Arc::clone(&self.cache),
                clock_skew_secs,
            }
        } else {
            OfflineVerifier::new(keys, clock_skew_secs)
        }
    }

    /// The keys.
    pub fn keys(&self) -> &KeySet {
        &self.keys
    }

    /// The clock skew allowed past `exp`, in seconds.
    pub fn clock_skew_secs(&self) -> u32 {
        self.clock_skew_secs
    }

    /// The number of tickets the table remembers. It takes every bucket's lock in turn: for
    /// metrics and tests, not for a request.
    pub fn cached_tickets(&self) -> usize {
        self.cache.len()
    }

    /// Steps 1 to 6 at `now` (Unix seconds): the ticket's claims, or the refusal.
    pub fn verify(&self, token: impl AsRef<[u8]>, now: i64) -> Result<Ticket, TicketError> {
        Ok(self.pass(token.as_ref(), now)?.ticket)
    }

    fn pass(&self, token: &[u8], now: i64) -> Result<Passed, TicketError> {
        let Some(digest) = cache_digest(token) else {
            return Ok(Passed {
                ticket: self.verify_uncached(token, now)?,
                remembered: false,
            });
        };
        if let Some(ticket) = self
            .cache
            .get(&digest)
            .and_then(|remembered| remembered.ticket(&self.keys))
        {
            self.check_expiry(&ticket, now)?;
            return Ok(Passed {
                ticket,
                remembered: true,
            });
        }
        let (ticket, key) = self.check(token)?;
        self.check_expiry(&ticket, now)?;
        self.cache.insert(
            &digest,
            Remembered::new(&ticket, key),
            now,
            self.clock_skew_secs,
        );
        Ok(Passed {
            ticket,
            remembered: false,
        })
    }

    /// Steps 1 to 7: the ticket's claims if it covers `access` to `sandbox_id` at `now`.
    pub fn authorize(
        &self,
        token: impl AsRef<[u8]>,
        now: i64,
        sandbox_id: &SandboxId,
        access: Access,
    ) -> Result<Passed, TicketError> {
        let passed = self.pass(token.as_ref(), now)?;
        passed.ticket.authorize(sandbox_id, access)?;
        Ok(passed)
    }

    /// Steps 1 to 6 without the table: neither reads nor fills it.
    pub fn verify_uncached(
        &self,
        token: impl AsRef<[u8]>,
        now: i64,
    ) -> Result<Ticket, TicketError> {
        let (ticket, _) = self.check(token.as_ref())?;
        self.check_expiry(&ticket, now)?;
        Ok(ticket)
    }

    /// Steps 1 to 5: the claims and the place of their key in the set.
    fn check(&self, token: &[u8]) -> Result<(Ticket, u16), TicketError> {
        ensure!(
            token.len() <= TOKEN_MAX_LEN,
            MalformedSnafu {
                reason: Malformation::Oversize
            }
        );
        let shape = MalformedSnafu {
            reason: Malformation::Shape,
        };
        let rest = token.strip_prefix(TOKEN_PREFIX.as_bytes()).context(shape)?;
        let dot = rest.iter().position(|&c| c == b'.').context(shape)?;
        let (payload_text, signature_text) = (&rest[..dot], &rest[dot + 1..]);
        ensure!(!signature_text.contains(&b'.'), shape);

        let encoding = MalformedSnafu {
            reason: Malformation::Encoding,
        };
        let mut scratch = [0u8; SCRATCH_LEN];
        let payload_len = B64U
            .decode_slice(payload_text, &mut scratch)
            .ok()
            .context(encoding)?;
        let (payload, rest) = scratch.split_at_mut(payload_len);
        let signature_len = B64U
            .decode_slice(signature_text, rest)
            .ok()
            .context(encoding)?;
        // A signature of another length is refused at its step, after the claims.
        let signature = rest
            .get(..signature_len)
            .and_then(|bytes| <[u8; 64]>::try_from(bytes).ok());

        let ticket = claims::parse(payload)?;
        let kid = *ticket.kid();
        let (index, key) = self
            .keys
            .find(kid.as_str())
            .context(UnknownKeySnafu { kid })?;
        let signature = signature.context(BadSignatureSnafu { kid })?;
        ensure!(
            key.verifying_key()
                .verify_strict(payload, &Signature::from_bytes(&signature))
                .is_ok(),
            BadSignatureSnafu { kid }
        );
        Ok((ticket, index))
    }

    /// Step 6.
    fn check_expiry(&self, ticket: &Ticket, now: i64) -> Result<(), TicketError> {
        ensure!(
            !ticket.is_expired(now, self.clock_skew_secs),
            ExpiredSnafu {
                exp: ticket.expires_at(),
                now,
                skew_secs: self.clock_skew_secs,
            }
        );
        Ok(())
    }
}

/// The digest a token is remembered under, if it is short enough and of the ticket's shape:
/// the prefix and exactly one more dot.
fn cache_digest(token: &[u8]) -> Option<[u8; 32]> {
    if token.len() > CACHEABLE_TOKEN_MAX_LEN {
        return None;
    }
    let rest = token.strip_prefix(TOKEN_PREFIX.as_bytes())?;
    if rest.iter().filter(|&&c| c == b'.').count() != 1 {
        return None;
    }
    Some(Sha256::digest(token).into())
}

impl fmt::Debug for OfflineVerifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OfflineVerifier")
            .field("keys", &self.keys)
            .field("clock_skew_secs", &self.clock_skew_secs)
            .finish_non_exhaustive()
    }
}

const _: () = assert!(CACHE_BUCKETS * CACHE_WAYS == 4096);

#[cfg(test)]
#[path = "verifier.test.rs"]
mod tests;
