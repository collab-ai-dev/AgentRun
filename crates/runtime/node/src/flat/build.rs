//! The chains the build of flat memory images wants: each checkpoint a create restored without
//! an image, the most recently restored first, and when a build that failed may run again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_identity::{ChainIdentity, TenantId};
use ahash::AHashMap;
use parking_lot::Mutex;

/// A failed build runs again after this long.
pub const RETRY_AFTER: Duration = Duration::from_secs(5 * 60);

/// A build that found a corrupt object runs again after this long.
pub const CORRUPT_RETRY_AFTER: Duration = Duration::from_secs(6 * 60 * 60);

/// The most chains wanted at once: past it, the least recently restored is forgotten.
pub const MOST_WANTED: usize = 4_096;

/// A chain the build wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wanted {
    /// The chain.
    pub chain: ChainIdentity,
    /// The tenant whose create restored it last.
    pub tenant: TenantId,
}

/// How one build ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildEnd {
    /// The image is offered, or was already: the chain is no longer wanted.
    Built,
    /// The build may not run now (objects missing, no room); it is tried at the next pass.
    Waiting,
    /// The build failed: tried again after [`RETRY_AFTER`].
    Failed,
    /// The build found a corrupt object: tried again after [`CORRUPT_RETRY_AFTER`].
    Corrupt,
}

#[derive(Debug)]
struct Want {
    tenant: TenantId,
    /// The most recent restore of the chain's checkpoint, by the count of notes.
    restored: u64,
    not_before: Option<Instant>,
}

#[derive(Debug, Default)]
struct State {
    wants: AHashMap<ChainIdentity, Want>,
    notes: u64,
}

/// The chains the build wants.
#[derive(Debug, Default)]
pub struct Builds {
    state: Mutex<State>,
    began: AtomicBool,
}

impl Builds {
    /// Whether this is the build's first pass in the catalog's life: once only, true.
    pub fn first_pass(&self) -> bool {
        !self.began.swap(true, Ordering::AcqRel)
    }

    /// A create restored `chain` for `tenant` with no image: the chain is wanted, as its most
    /// recently restored.
    pub fn note(&self, chain: ChainIdentity, tenant: TenantId) {
        let mut state = self.state.lock();
        state.notes += 1;
        let restored = state.notes;
        match state.wants.get_mut(&chain) {
            Some(want) => {
                want.tenant = tenant;
                want.restored = restored;
            }
            None => {
                if state.wants.len() >= MOST_WANTED
                    && let Some(oldest) = state
                        .wants
                        .iter()
                        .min_by_key(|(_, want)| want.restored)
                        .map(|(chain, _)| *chain)
                {
                    state.wants.remove(&oldest);
                }
                state.wants.insert(
                    chain,
                    Want {
                        tenant,
                        restored,
                        not_before: None,
                    },
                );
            }
        }
    }

    /// The chains a build may run for at `now`, the most recently restored first.
    pub fn due(&self, now: Instant) -> Vec<Wanted> {
        let state = self.state.lock();
        let mut due: Vec<(u64, Wanted)> = state
            .wants
            .iter()
            .filter(|(_, want)| want.not_before.is_none_or(|at| at <= now))
            .map(|(chain, want)| {
                (
                    want.restored,
                    Wanted {
                        chain: *chain,
                        tenant: want.tenant,
                    },
                )
            })
            .collect();
        due.sort_unstable_by_key(|(restored, _)| std::cmp::Reverse(*restored));
        due.into_iter().map(|(_, wanted)| wanted).collect()
    }

    /// The build of `chain` ended at `now`.
    pub fn ended(&self, chain: ChainIdentity, end: BuildEnd, now: Instant) {
        let mut state = self.state.lock();
        let after = match end {
            BuildEnd::Built => {
                state.wants.remove(&chain);
                return;
            }
            BuildEnd::Waiting => return,
            BuildEnd::Failed => RETRY_AFTER,
            BuildEnd::Corrupt => CORRUPT_RETRY_AFTER,
        };
        if let Some(want) = state.wants.get_mut(&chain) {
            want.not_before = Some(now + after);
        }
    }

    /// The chains wanted.
    pub fn len(&self) -> usize {
        self.state.lock().wants.len()
    }

    /// Whether no chain is wanted.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
#[path = "build.test.rs"]
mod tests;
