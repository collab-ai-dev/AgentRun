//! How much of the disks each of the node's stores holds.
//!
//! One walk goes round the stores, a store after the other, and looks at [`ENTRIES_PER_TURN`]
//! entries at most in each turn of the disk's measurement: it keeps its place between turns, holds
//! no lock that a start or a read takes, and shows a store's size only once it has seen all of it.
//! A round starts at most every [`ROUND_EVERY`].
//!
//! A size is what the files occupy (their blocks, not their lengths: most of them have holes),
//! each file once however many names of the store it has. Two stores that link one file, and files
//! that share extents, each count it.

use std::fs::ReadDir;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use agentrun_metrics::LabelSet;

use crate::metrics::METRICS;
use crate::settings::EngineSettings;

/// The most entries one turn looks at.
pub const ENTRIES_PER_TURN: usize = 4096;

/// The least time from one round's start to the next's.
pub const ROUND_EVERY: Duration = Duration::from_secs(60);

/// A store of the node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "store")]
pub enum StoreLabel {
    /// Published objects, their closures and what is staged for a send.
    Published,
    /// Objects filled whole, and what fills staged.
    Hydrated,
    /// The remote process's chunk cache.
    SparseChunks,
    /// Closures imported from a peer.
    Imports,
    /// Decoded images.
    Decoded,
    /// Images assembled from their layers.
    Materialized,
    /// Decoded memory chains.
    FlatMemory,
    /// The filled parts of memory chains.
    MemoryParts,
    /// Checkpoints, the paused sandboxes' among them.
    Snapshots,
    /// The disks of the sandboxes here.
    Deltas,
    /// Images that nothing but a pin keeps.
    RetainedBases,
    /// The empty disks that scratch disks lie over.
    ScratchBases,
    /// Toolkit images.
    Toolkits,
    /// Tools disks and kernels of the templates.
    Tools,
}

/// Each store's directories on a node with `settings`.
pub(crate) fn stores_of(settings: &EngineSettings) -> Vec<(StoreLabel, Vec<PathBuf>)> {
    let first = |name: &str| vec![settings.data_dir.join(name)];
    let every = |name: &str| -> Vec<PathBuf> {
        let dirs = settings.shard_dirs();
        dirs.iter().map(|dir| dir.join(name)).collect()
    };
    let of = |dir: &Option<PathBuf>| dir.iter().cloned().collect::<Vec<_>>();
    vec![
        (StoreLabel::Published, first("published")),
        (StoreLabel::Hydrated, settings.hydration_dirs.clone()),
        (StoreLabel::SparseChunks, of(&settings.sparse_cache_dir)),
        (StoreLabel::Imports, of(&settings.peer_imports)),
        (StoreLabel::Decoded, every("decoded")),
        (StoreLabel::Materialized, every("materialized")),
        (StoreLabel::FlatMemory, every("flat-memory")),
        (StoreLabel::MemoryParts, every("memory-parts")),
        (StoreLabel::Snapshots, every("snapshots")),
        (StoreLabel::Deltas, every("deltas")),
        (StoreLabel::RetainedBases, every("retained-bases")),
        (
            StoreLabel::ScratchBases,
            first(agentrun_mounts::scratch::SCRATCH_BASES_DIR),
        ),
        (StoreLabel::Toolkits, vec![settings.toolkits_dir()]),
        (StoreLabel::Tools, every("tools")),
    ]
}

/// The walk round the stores.
#[derive(Debug, Default)]
pub(crate) struct StoreWalk {
    stores: Vec<(StoreLabel, Vec<PathBuf>)>,
    /// The store being walked; none between two rounds.
    at: Option<usize>,
    /// The directories of it still to open, and those open now, the innermost last.
    waiting: Vec<PathBuf>,
    open: Vec<ReadDir>,
    /// The bytes seen of it, and its files of more than one name.
    bytes: u64,
    linked: ahash::AHashSet<(u64, u64)>,
    began: Option<Instant>,
}

impl StoreWalk {
    /// A walk round `stores`.
    pub fn new(stores: Vec<(StoreLabel, Vec<PathBuf>)>) -> Self {
        StoreWalk {
            stores,
            ..StoreWalk::default()
        }
    }

    /// One turn at `now`: looks at `most` entries at most, or until the round ends, and calls `size`
    /// with each store seen to its end. Answers the entries looked at.
    pub fn turn(
        &mut self,
        now: Instant,
        most: usize,
        mut size: impl FnMut(StoreLabel, u64),
    ) -> usize {
        if self.at.is_none() {
            let early = |began: Instant| now.saturating_duration_since(began) < ROUND_EVERY;
            if self.stores.is_empty() || self.began.is_some_and(early) {
                return 0;
            }
            self.began = Some(now);
            self.begin(0);
        }
        let mut looked = 0;
        while let Some(at) = self.at
            && looked < most
        {
            if let Some(dir) = self.open.last_mut() {
                match dir.next() {
                    Some(Ok(entry)) => {
                        looked += 1;
                        // One that went since the directory was read holds nothing.
                        if let Ok(meta) = entry.metadata() {
                            self.count(&meta);
                            if meta.is_dir()
                                && let Ok(dir) = std::fs::read_dir(entry.path())
                            {
                                self.open.push(dir);
                            }
                        }
                    }
                    Some(Err(_)) | None => {
                        self.open.pop();
                    }
                }
            } else if let Some(dir) = self.waiting.pop() {
                looked += 1;
                // A store that was never written to has no directory yet.
                if let (Ok(meta), Ok(open)) = (std::fs::metadata(&dir), std::fs::read_dir(&dir)) {
                    self.count(&meta);
                    self.open.push(open);
                }
            } else {
                if let Some((store, _)) = self.stores.get(at) {
                    size(*store, self.bytes);
                }
                self.begin(at + 1);
            }
        }
        looked
    }

    fn begin(&mut self, at: usize) {
        self.bytes = 0;
        self.linked.clear();
        self.waiting = self
            .stores
            .get(at)
            .map_or(Vec::new(), |(_, dirs)| dirs.clone());
        self.at = (at < self.stores.len()).then_some(at);
    }

    fn count(&mut self, meta: &std::fs::Metadata) {
        let seen =
            !meta.is_dir() && meta.nlink() > 1 && !self.linked.insert((meta.dev(), meta.ino()));
        if !seen {
            self.bytes = self.bytes.saturating_add(meta.blocks().saturating_mul(512));
        }
    }
}

/// Shows that `store` holds `bytes`.
pub(crate) fn show(store: StoreLabel, bytes: u64) {
    (METRICS.node_store_bytes.with(store)).set(i64::try_from(bytes).unwrap_or(i64::MAX));
}

#[cfg(test)]
#[path = "store_sizes.test.rs"]
mod tests;
