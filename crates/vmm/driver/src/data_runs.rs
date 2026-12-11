//! The data runs of a load's base file, so that its VMM seeks nothing in the base.
//!
//! A file's runs are found at its first restore after the driver starts: the file is sought with
//! `SEEK_DATA` and `SEEK_HOLE`, and two runs apart by less than 2 MiB are joined, since the VMM maps
//! no smaller hole as anonymous memory. The result is kept by the file's device and inode, with
//! its size and modification time; a later restore costs one `stat`, and a file whose size or time
//! changed is sought again. Each file has its own lock: the first restore of a file seeks it while
//! the other restores of that file wait; restores of other files do not wait. A file with more than
//! 1,024 runs after the join is told none, and its VMM seeks its holes. At most 4,096 files are
//! kept; a new file past that bound clears the cache.
//!
//! The cache does not seek a file itself: each backend hands it the finder of a file's data
//! extents ([`FindExtents`]), so the driver crate links no block-device crate.

use std::fs::{File, Metadata};
use std::ops::Range;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::Path;
use std::sync::Arc;

use ahash::AHashMap;
use parking_lot::Mutex;

/// Two runs apart by less than this are one.
pub const JOIN_GAP: u64 = 2 << 20;
/// A file with more runs than this after the join is told none.
pub const MAX_RUNS: usize = 1024;
/// The most files the cache keeps.
pub const MAX_FILES: usize = 4096;

/// Finds the data extents of an open file of the given size, in order; none where it cannot be
/// sought.
pub type FindExtents = fn(&File, u64) -> Option<Vec<Range<u64>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    dev: u64,
    ino: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    size: u64,
    mtime: i64,
    mtime_nsec: i64,
}

impl Stamp {
    fn of(metadata: &Metadata) -> Self {
        Stamp {
            size: metadata.len(),
            mtime: metadata.mtime(),
            mtime_nsec: metadata.mtime_nsec(),
        }
    }
}

/// A file's runs as found, none where the file is told none.
type Runs = Option<Arc<Vec<[u64; 2]>>>;

#[derive(Debug, Default)]
struct Slot {
    found: Option<(Stamp, Runs)>,
}

/// The cache of base files' data runs.
#[derive(Debug)]
pub struct DataRunCache {
    files: Mutex<AHashMap<Key, Arc<Mutex<Slot>>>>,
    find: FindExtents,
}

impl DataRunCache {
    /// An empty cache that seeks a file's extents with `find`.
    pub fn new(find: FindExtents) -> Self {
        DataRunCache {
            files: Mutex::new(AHashMap::new()),
            find,
        }
    }

    /// The data runs a load names for the file at `path`, `[offset, length]` in order: none for a
    /// device, a file that cannot be sought, or one with more than 1,024 runs.
    pub fn runs(&self, path: &Path) -> Option<Arc<Vec<[u64; 2]>>> {
        let metadata = std::fs::metadata(path).ok()?;
        if metadata.file_type().is_block_device() || !metadata.is_file() {
            return None;
        }
        let key = Key {
            dev: metadata.dev(),
            ino: metadata.ino(),
        };
        let slot = {
            let mut files = self.files.lock();
            if !files.contains_key(&key) && files.len() >= MAX_FILES {
                files.clear();
            }
            Arc::clone(files.entry(key).or_default())
        };
        let mut slot = slot.lock();
        let stamp = Stamp::of(&metadata);
        if let Some((kept, runs)) = &slot.found
            && *kept == stamp
        {
            return runs.clone();
        }
        let file = File::open(path).ok()?;
        let opened = file.metadata().ok()?;
        // Keep the result only when the file opened is the key's.
        if opened.dev() != key.dev || opened.ino() != key.ino {
            return None;
        }
        let stamp = Stamp::of(&opened);
        let extents = (self.find)(&file, stamp.size)?;
        let runs = join(&extents).map(Arc::new);
        slot.found = Some((stamp, runs.clone()));
        runs
    }

    /// The number of files the cache keeps.
    pub fn len(&self) -> usize {
        self.files.lock().len()
    }

    /// Whether the cache keeps no file.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Joins data extents apart by less than [`JOIN_GAP`] into `[offset, length]` runs; none where
/// more than [`MAX_RUNS`] remain.
pub fn join(extents: &[Range<u64>]) -> Option<Vec<[u64; 2]>> {
    let mut runs: Vec<Range<u64>> = Vec::new();
    for extent in extents.iter().filter(|extent| extent.start < extent.end) {
        match runs.last_mut() {
            Some(last) if extent.start.saturating_sub(last.end) < JOIN_GAP => {
                last.end = last.end.max(extent.end);
            }
            _ => runs.push(extent.clone()),
        }
    }
    if runs.len() > MAX_RUNS {
        return None;
    }
    Some(
        runs.into_iter()
            .map(|run| [run.start, run.end - run.start])
            .collect(),
    )
}

#[cfg(test)]
#[path = "data_runs.test.rs"]
mod tests;
