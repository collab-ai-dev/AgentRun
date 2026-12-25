//! The chains the build of flat memory images wants: the startup checkpoints a push names at the
//! `full` distribution level, those it asks a flat memory image of first, then each checkpoint a
//! create restored without an image, the most recently restored first; and when a build that
//! failed may run again.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_identity::{ChainIdentity, TenantId};
use ahash::AHashMap;
use parking_lot::Mutex;

/// A failed build runs again after this long.
pub const RETRY_AFTER: Duration = Duration::from_secs(5 * 60);

/// A build that found a corrupt object runs again after this long.
pub const CORRUPT_RETRY_AFTER: Duration = Duration::from_secs(6 * 60 * 60);

/// The most chains only a restore wants at once: past it, the least recently restored is
/// forgotten.
pub const MOST_WANTED: usize = 4_096;

/// A chain the build wants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    /// The chain.
    pub chain: ChainIdentity,
    /// The tenant whose create restored it last.
    pub tenant: TenantId,
    /// The checkpoint the image realizes, as its last restore named it: the image is made in
    /// its data directory. None for a chain only a push names, made in the first.
    pub beside: Option<PathBuf>,
    /// The last push names the chain.
    pub pushed: bool,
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
    /// The most recent restore of the chain's checkpoint, by the count of notes; 0 for none.
    restored: u64,
    /// The last push names the chain: `Some(true)` where it asks a flat memory image of it.
    pushed: Option<bool>,
    not_before: Option<Instant>,
    /// The checkpoint directory the last restore that named one restored.
    beside: Option<PathBuf>,
}

impl Want {
    /// The rank of the want: a chain a push asks an image of, then one a push names, then one
    /// only a restore wants.
    fn rank(&self) -> u8 {
        match self.pushed {
            Some(true) => 0,
            Some(false) => 1,
            None => 2,
        }
    }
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
    /// recently restored. Its image is made where the last checkpoint a restore named is.
    pub fn note(&self, chain: ChainIdentity, tenant: TenantId) {
        self.note_of(chain, tenant, None);
    }

    /// [`Builds::note`] of a restore of the checkpoint in `checkpoint`: the image is made in
    /// its data directory.
    pub fn note_beside(&self, chain: ChainIdentity, tenant: TenantId, checkpoint: &Path) {
        self.note_of(chain, tenant, Some(checkpoint));
    }

    fn note_of(&self, chain: ChainIdentity, tenant: TenantId, checkpoint: Option<&Path>) {
        let mut state = self.state.lock();
        state.notes += 1;
        let restored = state.notes;
        match state.wants.get_mut(&chain) {
            Some(want) => {
                want.tenant = tenant;
                want.restored = restored;
                if let Some(checkpoint) = checkpoint {
                    want.beside = Some(checkpoint.to_path_buf());
                }
            }
            None => {
                let restored_only = state
                    .wants
                    .values()
                    .filter(|want| want.pushed.is_none())
                    .count();
                if restored_only >= MOST_WANTED
                    && let Some(oldest) = state
                        .wants
                        .iter()
                        .filter(|(_, want)| want.pushed.is_none())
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
                        pushed: None,
                        not_before: None,
                        beside: checkpoint.map(Path::to_path_buf),
                    },
                );
            }
        }
    }

    /// The last push names `chains` at the `full` level, each with whether it asks a flat memory
    /// image: they are wanted for `tenant` (the node's own), and a chain the push before named
    /// and this one does not is wanted only where a restore wants it. A failed build's wait is
    /// kept.
    pub fn distributed(&self, chains: &[(ChainIdentity, bool)], tenant: TenantId) {
        let pushed: AHashMap<ChainIdentity, bool> = chains.iter().copied().collect();
        let mut state = self.state.lock();
        for (chain, want) in state.wants.iter_mut() {
            want.pushed = pushed.get(chain).copied();
        }
        state
            .wants
            .retain(|_, want| want.restored > 0 || want.pushed.is_some());
        for (chain, asked) in pushed {
            state.wants.entry(chain).or_insert(Want {
                tenant,
                restored: 0,
                pushed: Some(asked),
                not_before: None,
                beside: None,
            });
        }
    }

    /// The chains a build may run for at `now`: those a push asks an image of, then those a
    /// push names, then those only a restore wants; within each, the most recently restored
    /// first.
    pub fn due(&self, now: Instant) -> Vec<Wanted> {
        let state = self.state.lock();
        let mut due: Vec<((u8, std::cmp::Reverse<u64>), Wanted)> = state
            .wants
            .iter()
            .filter(|(_, want)| want.not_before.is_none_or(|at| at <= now))
            .map(|(chain, want)| {
                (
                    (want.rank(), std::cmp::Reverse(want.restored)),
                    Wanted {
                        chain: *chain,
                        tenant: want.tenant,
                        beside: want.beside.clone(),
                        pushed: want.pushed.is_some(),
                    },
                )
            })
            .collect();
        due.sort_unstable_by_key(|(key, wanted)| (*key, wanted.chain));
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
