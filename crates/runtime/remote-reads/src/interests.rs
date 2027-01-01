//! The digests this process reads and knows no holder of, or no holder for long: what it asks the
//! control plane about.
//!
//! Most first reads are of things no other node holds, so an entry without an answer must not
//! stand in the way of a new one. The pool is bounded: past [`TRACKED`] the digest read longest ago
//! goes, and one not read for [`IDLE`] goes too. A post names at most `MAX_INTERESTS`: first
//! those never posted, the newest first, since their reads run now; then the one posted longest ago.
//! A digest with holders is left out of the posts until their hints are about to end
//! ([`RENEW_AHEAD`]), so a digest that is read all the time has a holder all the time.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::ObjectDigest;
use ahash::AHashMap;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::discovery::{Interest, InterestKind, MAX_INTERESTS};

/// Digests tracked at most.
pub const TRACKED: usize = 2048;
/// A digest not read for this long is not asked about any more.
pub const IDLE: Duration = Duration::from_secs(120);
/// How long before its hints end a digest is asked about again.
pub const RENEW_AHEAD: Duration = Duration::from_secs(45);
/// How long a post stands: the control process asks the cell this often.
pub const POST_EVERY: Duration = Duration::from_secs(2);
/// How long a post stands where digests wait that were never posted.
pub const POST_NEW_EVERY: Duration = Duration::from_millis(250);
/// The least time between two moves of one entry to the front of the pool.
const READ_AGAIN_EVERY: Duration = Duration::from_secs(1);

#[derive(Debug)]
struct Noted {
    interest: Interest,
    first_read: Instant,
    last_read: Instant,
    /// Its place in [`Interests::by_read`].
    place: u64,
    posted: Option<Instant>,
    /// Until when its last answer names a holder.
    answered_until: Option<Instant>,
}

/// What the pool counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InterestCounts {
    /// Digests tracked now.
    pub tracked: usize,
    /// Digests that went for room, since the process started.
    pub crowded_out: u64,
    /// Reads of a manifest or a root that name no tenant, which the cell answers nobody.
    pub without_tenant: u64,
}

/// The pool.
#[derive(Debug, Default)]
pub(crate) struct Interests {
    noted: AHashMap<ObjectDigest, Noted>,
    /// Each digest by when it was last read: the first is the one read longest ago.
    by_read: BTreeMap<u64, ObjectDigest>,
    next_place: u64,
    /// The digests of the post that stands, and since when.
    post: Vec<ObjectDigest>,
    posted_at: Option<Instant>,
    crowded_out: u64,
    without_tenant: u64,
    noticed: Arc<Notify>,
}

impl Interests {
    /// Told once a digest enters that was not tracked.
    pub(crate) fn noticed(&self) -> Arc<Notify> {
        Arc::clone(&self.noticed)
    }

    fn move_to_front(&mut self, digest: &ObjectDigest, now: Instant) -> bool {
        let Some(noted) = self.noted.get_mut(digest) else {
            return false;
        };
        if now.saturating_duration_since(noted.last_read) >= READ_AGAIN_EVERY {
            self.by_read.remove(&noted.place);
            noted.last_read = now;
            noted.place = self.next_place;
            self.by_read.insert(self.next_place, *digest);
            self.next_place += 1;
        }
        true
    }

    /// The digest was read again, with a holder at hand.
    pub(crate) fn read_again(&mut self, digest: &ObjectDigest, now: Instant) {
        self.move_to_front(digest, now);
    }

    /// Notes a read of a digest with no holder for long. One noted already keeps its first read.
    pub(crate) fn note(&mut self, interest: Interest, now: Instant) {
        // The cell answers a manifest or a root to the tenant that reads it.
        if interest.kind != InterestKind::Document && interest.tenant.is_none() {
            self.without_tenant += 1;
            return;
        }
        let digest = interest.digest;
        if self.move_to_front(&digest, now) {
            return;
        }
        if self.noted.len() >= TRACKED
            && let Some((_, oldest)) = self.by_read.pop_first()
        {
            self.noted.remove(&oldest);
            self.crowded_out += 1;
        }
        self.by_read.insert(self.next_place, digest);
        self.noted.insert(
            digest,
            Noted {
                interest,
                first_read: now,
                last_read: now,
                place: self.next_place,
                posted: None,
                answered_until: None,
            },
        );
        self.next_place += 1;
        self.noticed.notify_one();
    }

    /// The cell named holders of `digest` until `until`. Answers how long the digest had waited
    /// for its first holder, if this is one.
    pub(crate) fn answered(
        &mut self,
        digest: &ObjectDigest,
        until: Instant,
        now: Instant,
    ) -> Option<Duration> {
        let noted = self.noted.get_mut(digest)?;
        let first = noted.answered_until.replace(until).is_none();
        first.then(|| now.saturating_duration_since(noted.first_read))
    }

    /// The interests of the post that stands at `now`, which is made anew once it stood its time.
    pub(crate) fn post(&mut self, now: Instant) -> Vec<Interest> {
        while let Some((_, digest)) = self.by_read.first_key_value() {
            let idle = self
                .noted
                .get(digest)
                .is_none_or(|noted| now.saturating_duration_since(noted.last_read) >= IDLE);
            if !idle {
                break;
            }
            if let Some((_, digest)) = self.by_read.pop_first() {
                self.noted.remove(&digest);
            }
        }
        let asks = |noted: &Noted| {
            noted
                .answered_until
                .is_none_or(|until| until <= now + RENEW_AHEAD)
        };
        // An answered digest leaves the post that stands at once, and one still waiting to be
        // posted for the first time ends it soon.
        self.post
            .retain(|digest| self.noted.get(digest).is_some_and(asks));
        let stood = self.posted_at.map(|at| now.saturating_duration_since(at));
        let new = || self.noted.values().any(|noted| noted.posted.is_none());
        let due =
            stood.is_none_or(|stood| stood >= POST_EVERY || (stood >= POST_NEW_EVERY && new()));
        if due {
            let mut wanted: Vec<(Option<Instant>, std::cmp::Reverse<u64>, ObjectDigest)> = self
                .noted
                .iter()
                .filter(|(_, noted)| asks(noted))
                .map(|(digest, noted)| (noted.posted, std::cmp::Reverse(noted.place), *digest))
                .collect();
            // `None` first: never posted. Among equals the one read last.
            wanted.sort_unstable();
            wanted.truncate(MAX_INTERESTS);
            self.post = wanted.into_iter().map(|(_, _, digest)| digest).collect();
            for digest in &self.post {
                if let Some(noted) = self.noted.get_mut(digest) {
                    noted.posted = Some(now);
                }
            }
            // The same digests are the same post, whatever their order now.
            self.post.sort_unstable();
            if !self.post.is_empty() {
                self.posted_at = Some(now);
            }
        }
        self.post
            .iter()
            .filter_map(|digest| self.noted.get(digest))
            .map(|noted| noted.interest.clone())
            .collect()
    }

    pub(crate) fn counts(&self) -> InterestCounts {
        InterestCounts {
            tracked: self.noted.len(),
            crowded_out: self.crowded_out,
            without_tenant: self.without_tenant,
        }
    }
}

#[cfg(test)]
#[path = "interests.test.rs"]
mod tests;
