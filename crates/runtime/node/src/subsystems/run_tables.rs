//! The run tables that the restores of this process derived, by the layers they map.
//!
//! A table is a function of the sealed layers under it, and every guest of a burst from one
//! checkpoint stands on the same ones: the first derives the table, those beside it wait for it,
//! and every later one is given it. A layer is the same one by its file, or as the device of one
//! part. A filled copy of a part and the part's device keep the pages in other places, so those
//! two never share a table.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_error::BoxError;
use agentrun_identity::ChainIdentity;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::flat::RemotePart;

/// The bytes kept at most: the tables of some hundreds of checkpoints, or of a few that are in
/// many pieces. All are forgotten when a new one passes the bound.
const MOST_BYTES: usize = 16 << 20;

/// What an entry takes beside its table.
const ENTRY_BYTES: usize = 512;

/// Where a layer of a chain keeps its pages.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum LayerPlace {
    /// A sealed file with its payload in it. Its change time is none of it: each start links the
    /// file into its VM's directory, which sets that time on a file nobody wrote.
    File {
        device: u64,
        inode: u64,
        length: u64,
        /// The modification time, in seconds and nanoseconds.
        modified: (i64, i64),
    },
    /// The device of a remote part, which holds the part's data pages packed.
    Device {
        chain: ChainIdentity,
        first: u32,
        last: u32,
    },
}

impl LayerPlace {
    /// The place of the sealed file at `path`.
    pub fn of_file(path: &Path) -> std::io::Result<Self> {
        let meta = fs::metadata(path)?;
        Ok(LayerPlace::File {
            device: meta.dev(),
            inode: meta.ino(),
            length: meta.len(),
            modified: (meta.mtime(), meta.mtime_nsec()),
        })
    }

    /// The place of `part` on its device.
    pub fn of_device(part: &RemotePart) -> Self {
        LayerPlace::Device {
            chain: part.chain,
            first: part.first,
            last: part.last,
        }
    }
}

/// A derived table.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct DerivedTable {
    /// The table, encoded.
    pub encoded: Vec<u8>,
    /// The size of the memory it is of.
    pub size: u64,
}

/// The table of one chain. Its lock is held over the derivation: the restores of one moment wait
/// for the one that derives, and those of other chains do not.
type Slot = Arc<Mutex<Option<Arc<DerivedTable>>>>;

#[derive(Debug, Default)]
struct Known {
    /// By the layers of the chain, newest first.
    tables: AHashMap<Vec<LayerPlace>, Slot>,
    bytes: usize,
}

/// The tables derived by this process.
#[derive(Debug, Default)]
pub(super) struct RunTables {
    known: Mutex<Known>,
    /// The derivations made.
    derived: AtomicU64,
}

impl RunTables {
    /// The table of the chain whose layers are `layers`, newest first: the one `derive` answers,
    /// where none is known.
    pub fn table(
        &self,
        layers: Vec<LayerPlace>,
        derive: impl FnOnce() -> Result<DerivedTable, BoxError>,
    ) -> Result<Arc<DerivedTable>, BoxError> {
        let slot = {
            let mut known = self.known.lock();
            Arc::clone(known.tables.entry(layers.clone()).or_default())
        };
        let mut held = slot.lock();
        if let Some(table) = held.as_ref() {
            return Ok(Arc::clone(table));
        }
        self.derived.fetch_add(1, Ordering::Relaxed);
        let table = match derive() {
            Ok(table) => Arc::new(table),
            Err(error) => {
                self.known.lock().tables.remove(&layers);
                return Err(error);
            }
        };
        *held = Some(Arc::clone(&table));
        let takes = ENTRY_BYTES + table.encoded.len();
        let mut known = self.known.lock();
        if known.bytes + takes > MOST_BYTES {
            *known = Known::default();
        }
        if takes <= MOST_BYTES {
            known.bytes += takes;
            known.tables.insert(layers, Arc::clone(&slot));
        }
        Ok(table)
    }

    /// The derivations made since the start.
    #[cfg(test)]
    pub fn derived(&self) -> u64 {
        self.derived.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
#[path = "run_tables.test.rs"]
mod tests;
