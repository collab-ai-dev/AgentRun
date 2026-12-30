//! Which waiting version of a store has its turn to be uploaded, and when the next turn is.
//!
//! One version that cannot be uploaded holds up no later one, and no outage ends an upload.
//! There are two counts. Each version has the number of its own failures in a row, which decides
//! whose turn it is; the store has the number of encodings that failed in a row over all its
//! versions, and with it the time of its next turn. What a try costs decides the wait: an encode
//! reads the disk, so its wait doubles from 15 s to 300 s, while a send starts from files that
//! are there still and is tried each 15 s.
//!
//! The clock and the spread of the waits are the caller's.

use agentrun_identity::DiskVersionId;
use ahash::AHashMap;

/// The first wait after a failure, before its spread.
const FIRST_WAIT_MS: u64 = 15_000;

/// The longest wait, with its spread.
const LONGEST_WAIT_MS: u64 = 300_000;

/// After how many encodes of a version that failed in a row the next version has the turn.
const ENCODES: u32 = 3;

/// After how many sends of a version that failed in a row the next one has the turn: more with
/// each version that was passed by since a send last worked, so that the disk is not encoded
/// again and again while the origin is away.
const SENDS: [u32; 4] = [3, 6, 12, 20];

/// How a turn failed, where a wait helps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The encode failed: it read the disk.
    Encode,
    /// A send failed: the encoded files are there still.
    Send,
    /// Nothing is wrong with the version: the control store did not answer, or its commit came
    /// too late, or the node has no room for the encode. All versions wait for the same thing,
    /// so nobody is passed by.
    Wait,
    /// Only an operator ends it: credentials, a configuration, a node that has no origin, or a
    /// run of the node that is not admitted any more.
    Operator,
}

/// What a store knows of the tries of one version.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Tries {
    encodes: u32,
    sends: u32,
    /// Since when it waits behind the versions that were not passed by.
    passed_ms: Option<u64>,
    /// When it may have a turn again.
    due_ms: u64,
}

/// The turns of one store.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Schedule {
    tries: AHashMap<DiskVersionId, Tries>,
    /// The encodes that failed in a row, over all versions.
    encodes: u32,
    /// The versions passed by since a send last worked.
    passed: usize,
    /// The end of a wait that a failure set.
    wait_until_ms: u64,
}

/// Whose turn it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// The version has the turn.
    Of(DiskVersionId),
    /// No turn before this time.
    At(u64),
    /// No version waits.
    Nobody,
}

impl Schedule {
    /// Whose turn it is among `waiting`, the versions of the store that wait for the origin,
    /// oldest first: one that was never passed by before one that was, the oldest of those
    /// first; then the one that was passed by the longest ago.
    pub fn turn(&mut self, waiting: &[DiskVersionId], now_ms: u64) -> Turn {
        self.tries.retain(|version, _| waiting.contains(version));
        if waiting.is_empty() {
            return Turn::Nobody;
        }
        if self.wait_until_ms > now_ms {
            return Turn::At(self.wait_until_ms);
        }
        let of = |version: &DiskVersionId| self.tries.get(version).copied().unwrap_or_default();
        let due = waiting
            .iter()
            .enumerate()
            .filter(|(_, version)| of(version).due_ms <= now_ms)
            .min_by_key(|(place, version)| match of(version).passed_ms {
                None => (0, u64::try_from(*place).unwrap_or(u64::MAX)),
                Some(since) => (1, since),
            });
        match due {
            Some((_, version)) => Turn::Of(*version),
            None => Turn::At(
                waiting
                    .iter()
                    .map(|version| of(version).due_ms)
                    .min()
                    .unwrap_or(now_ms),
            ),
        }
    }

    /// When an event of the store (a version that begins to wait) may bring its next turn
    /// forward to: now, but never before the end of a wait that a failure set. Else a failing
    /// disk would be tried at the rate of the takes.
    pub fn wake_at(&self, now_ms: u64) -> u64 {
        self.wait_until_ms.max(now_ms)
    }

    /// The turn of `version` failed. `jitter` is drawn from `[0, 1)`. Answers when the store has
    /// its next turn at the earliest.
    pub fn failed(
        &mut self,
        version: DiskVersionId,
        failure: Failure,
        now_ms: u64,
        jitter: f64,
    ) -> u64 {
        let first = spread(FIRST_WAIT_MS, jitter);
        let store_wait = match failure {
            Failure::Wait => first,
            Failure::Operator => LONGEST_WAIT_MS,
            Failure::Encode => {
                self.encodes = self.encodes.saturating_add(1);
                let tries = self.tries.entry(version).or_default();
                tries.encodes = tries.encodes.saturating_add(1);
                if tries.encodes >= ENCODES {
                    // The version comes back after its own wait. The next one has not failed, so
                    // the store waits no longer than for a first failure.
                    tries.passed_ms.get_or_insert(now_ms);
                    tries.due_ms = now_ms + spread(doubled(tries.encodes), jitter);
                    first
                } else {
                    spread(doubled(self.encodes), jitter)
                }
            }
            Failure::Send => {
                let limit = SENDS
                    .get(self.passed)
                    .or(SENDS.last())
                    .copied()
                    .unwrap_or(ENCODES);
                let tries = self.tries.entry(version).or_default();
                tries.sends = tries.sends.saturating_add(1);
                if tries.sends >= limit {
                    tries.sends = 0;
                    // The last in the line of those that were passed by.
                    tries.passed_ms = Some(now_ms);
                    tries.due_ms = now_ms + first;
                    self.passed += 1;
                }
                first
            }
        };
        self.wait_until_ms = now_ms + store_wait;
        self.wait_until_ms
    }

    /// An encode of `version` worked.
    pub fn encoded(&mut self, version: DiskVersionId) {
        self.encodes = 0;
        if let Some(tries) = self.tries.get_mut(&version) {
            tries.encodes = 0;
        }
    }

    /// A send worked: the origin is there. Every version that its sends held back has its turn
    /// again; an encode that failed stays counted.
    pub fn sent(&mut self) {
        self.passed = 0;
        for tries in self.tries.values_mut() {
            tries.sends = 0;
            if tries.encodes < ENCODES {
                tries.passed_ms = None;
                tries.due_ms = 0;
            }
        }
    }

    /// The upload of `version` has ended, in whatever way: it waits no more.
    pub fn ended(&mut self, version: DiskVersionId) {
        self.tries.remove(&version);
        self.wait_until_ms = 0;
    }
}

/// The wait after `failures` failures in a row: 15, 30, 60, 120, 240 and then 300 s.
fn doubled(failures: u32) -> u64 {
    FIRST_WAIT_MS
        .checked_shl(failures.saturating_sub(1))
        .filter(|_| failures <= 16)
        .unwrap_or(LONGEST_WAIT_MS)
        .min(LONGEST_WAIT_MS)
}

/// `wait_ms` spread over a half to one and a half of itself, and never past the longest.
fn spread(wait_ms: u64, jitter: f64) -> u64 {
    let part = 500 + (jitter.clamp(0.0, 1.0) * 1_000.0) as u64;
    (wait_ms.saturating_mul(part) / 1_000).min(LONGEST_WAIT_MS)
}

#[cfg(test)]
#[path = "schedule.test.rs"]
mod tests;
