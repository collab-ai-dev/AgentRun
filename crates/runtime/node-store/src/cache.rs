//! Rows held decoded: every committed row that has not ended, in 16 shards.
//!
//! Every write of a sandbox row replaces or removes its entry under the writer right after its
//! commit. Every search of live rows reads this cache, not the table.

use std::sync::{Arc, PoisonError, RwLock};

use agentrun_identity::SandboxId;
use ahash::AHashMap;
use crossbeam_utils::CachePadded;

use crate::record::SandboxEntry;

/// The shards of the cache.
pub const CACHE_SHARDS: usize = 16;

type Map = AHashMap<SandboxId, Arc<SandboxEntry>>;

#[derive(Debug)]
pub(crate) struct RowCache {
    /// Each on cache lines of its own: a reader of one takes no line that another shard's core has.
    shards: [CachePadded<RwLock<Map>>; CACHE_SHARDS],
}

impl Default for RowCache {
    fn default() -> Self {
        RowCache {
            shards: std::array::from_fn(|_| CachePadded::new(RwLock::new(Map::default()))),
        }
    }
}

fn shard_index(sandbox: &SandboxId) -> usize {
    let id = sandbox.id();
    // The low bits of an ID are random; fold both halves anyway.
    ((id as u64) ^ ((id >> 64) as u64)) as usize % CACHE_SHARDS
}

impl RowCache {
    fn shard(&self, sandbox: &SandboxId) -> &RwLock<Map> {
        &self.shards[shard_index(sandbox)]
    }

    /// The held row of a sandbox.
    pub(crate) fn get(&self, sandbox: &SandboxId) -> Option<Arc<SandboxEntry>> {
        self.shard(sandbox)
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(sandbox)
            .cloned()
    }

    /// Installs a committed row, or removes the sandbox's entry when the row ended or is gone.
    /// Returns the entry it replaced.
    pub(crate) fn apply(
        &self,
        sandbox: &SandboxId,
        after: Option<&Arc<SandboxEntry>>,
    ) -> Option<Arc<SandboxEntry>> {
        let mut map = self
            .shard(sandbox)
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        match after {
            Some(entry) if !entry.state.is_ended() => map.insert(*sandbox, Arc::clone(entry)),
            _ => map.remove(sandbox),
        }
    }

    /// Visits every held row, one shard of the cache at a time.
    pub(crate) fn for_each(&self, mut visit: impl FnMut(&Arc<SandboxEntry>)) {
        for shard in &self.shards {
            let map = shard.read().unwrap_or_else(PoisonError::into_inner);
            map.values().for_each(&mut visit);
        }
    }

    /// Every held row.
    pub(crate) fn snapshot(&self) -> Vec<Arc<SandboxEntry>> {
        let mut rows = Vec::new();
        self.for_each(|entry| rows.push(Arc::clone(entry)));
        rows
    }

    /// The count of held rows.
    pub(crate) fn len(&self) -> usize {
        self.shards
            .iter()
            .map(|shard| shard.read().unwrap_or_else(PoisonError::into_inner).len())
            .sum()
    }
}
