//! The part store: filled parts of memory chains over flat memory images. A filled part is a
//! sealed layer that holds generations `first` to `last` of a chain (its newest) and names them;
//! laid over a flat memory image of the generations below `first`, it is the chain's memory.
//!
//! Each part is `<chain>-<first>-<last>.m.cow` in `memory-parts/` of the node's data directory,
//! `<chain>` the chain identity's 64 lowercase hex digits. A build makes it in
//! `memory-parts/staging/` and renames it in whole, so a name in the store is always a complete,
//! sealed part. A restore leases the part it plans and links it into its VM's chain directory; the
//! disk guard removes only an idle part (no lease, no other name), the least recently modified
//! first, after the flat memory images.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_chains::DataDirectory;
use agentrun_identity::ChainIdentity;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::error::{EngineError, Result};
use crate::flat::entry::STAGING_DIR;

/// The suffix of a part's file name.
const PART_SUFFIX: &str = ".m.cow";

/// A filled part in the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilledPart {
    /// Its file.
    pub path: PathBuf,
    /// The chain it is a part of.
    pub chain: ChainIdentity,
    /// Its first generation, counted from the chain's base.
    pub first: u32,
    /// Its last generation: the chain's newest.
    pub last: u32,
}

impl FilledPart {
    /// The store's name of the part of `chain` from `first` to `last`.
    pub fn file_name(chain: ChainIdentity, first: u32, last: u32) -> String {
        format!("{}-{first}-{last}{PART_SUFFIX}", hex_of(chain))
    }

    /// The name a run links the part under, in its VM's chain directory.
    pub fn link_name(&self) -> String {
        part_name(self.chain, self.first, self.last)
    }
}

/// A remote part a restore maps from a part device of the remote process: generations `first`
/// to `last` of `chain`, its newest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemotePart {
    /// The chain it is a part of.
    pub chain: ChainIdentity,
    /// Its first generation, counted from the chain's base.
    pub first: u32,
    /// Its last generation: the chain's newest.
    pub last: u32,
}

impl RemotePart {
    /// The name of the part's descriptor in a VM's chain directory: the name a filled copy of
    /// the part takes in its place.
    pub fn link_name(&self) -> String {
        part_name(self.chain, self.first, self.last)
    }
}

/// The name of the part of `chain` from `first` to `last` in a VM's chain directory, its
/// descriptor's or its filled copy's.
pub fn part_name(chain: ChainIdentity, first: u32, last: u32) -> String {
    format!("part.{}.{first}-{last}{PART_SUFFIX}", hex_of(chain))
}

/// The 64 lowercase hex digits of `chain`.
fn hex_of(chain: ChainIdentity) -> String {
    let text = chain.to_string();
    match text.strip_prefix("sha256:") {
        Some(hex) => hex.to_owned(),
        None => text,
    }
}

/// The lease a start holds on the part it maps, until its VMM ends.
#[derive(Debug)]
pub struct PartLease {
    store: Arc<PartStore>,
    name: String,
}

impl Drop for PartLease {
    fn drop(&mut self) {
        let mut held = self.store.held.lock();
        if let Some(count) = held.get_mut(&self.name) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                held.remove(&self.name);
            }
        }
    }
}

/// What one eviction of the part store removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PartsEvicted {
    /// Parts removed.
    pub parts: usize,
    /// Their bytes on disk.
    pub bytes: u64,
}

/// The node's part store.
#[derive(Debug)]
pub struct PartStore {
    root: PathBuf,
    held: Mutex<AHashMap<String, usize>>,
}

impl PartStore {
    /// The part store of the data directory `data_dir`, it and its staging directory created
    /// where absent.
    pub fn open(data_dir: &Path) -> Result<Arc<Self>> {
        let root = DataDirectory::open(data_dir)
            .and_then(|data| data.memory_parts())
            .map_err(|source| EngineError::Chain {
                what: "open a data directory's part store".to_owned(),
                source,
                location: snafu::location!(),
            })?;
        let staging = root.join(STAGING_DIR);
        fs::create_dir_all(&staging).map_err(|error| EngineError::Io {
            what: "create the part store's staging",
            path: staging,
            error,
            location: snafu::location!(),
        })?;
        Ok(Arc::new(PartStore {
            root,
            held: Mutex::new(AHashMap::new()),
        }))
    }

    /// The store's directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The part of `chain` from `first` to `last`, where the store holds it.
    pub fn find(&self, chain: ChainIdentity, first: u32, last: u32) -> Option<FilledPart> {
        let path = self.root.join(FilledPart::file_name(chain, first, last));
        fs::metadata(&path)
            .is_ok_and(|meta| meta.is_file())
            .then_some(FilledPart {
                path,
                chain,
                first,
                last,
            })
    }

    /// Leases `part` for a start: none where it is gone. A leased part is never evicted.
    pub fn lease(self: &Arc<Self>, part: &FilledPart) -> Option<PartLease> {
        let name = FilledPart::file_name(part.chain, part.first, part.last);
        let mut held = self.held.lock();
        if fs::metadata(self.root.join(&name)).is_err() {
            return None;
        }
        *held.entry(name.clone()).or_insert(0) += 1;
        Some(PartLease {
            store: Arc::clone(self),
            name,
        })
    }

    /// A new name in the staging directory for a part a build makes.
    pub fn stage(&self) -> PathBuf {
        self.root
            .join(STAGING_DIR)
            .join(format!("{}{PART_SUFFIX}", crate::flat::ImageId::new()))
    }

    /// Moves the sealed part `staged` into the store as the part of `chain` from `first` to
    /// `last`. A part the store holds already stays, and `staged` is removed.
    pub fn install(
        &self,
        staged: &Path,
        chain: ChainIdentity,
        first: u32,
        last: u32,
    ) -> io::Result<FilledPart> {
        let path = self.root.join(FilledPart::file_name(chain, first, last));
        if fs::symlink_metadata(&path).is_ok() {
            fs::remove_file(staged)?;
        } else {
            fs::rename(staged, &path)?;
        }
        Ok(FilledPart {
            path,
            chain,
            first,
            last,
        })
    }

    /// Removes whatever the staging directory holds: a build a previous life left unfinished.
    /// Answers how many names went.
    pub fn clear_staging(&self) -> usize {
        let Ok(entries) = fs::read_dir(self.root.join(STAGING_DIR)) else {
            return 0;
        };
        let mut cleared = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            let gone = match entry.file_type() {
                Ok(kind) if kind.is_dir() => fs::remove_dir_all(&path),
                _ => fs::remove_file(&path),
            };
            if gone.is_ok() {
                cleared += 1;
            }
        }
        cleared
    }

    /// Removes idle parts on the filesystem `device` until `need` bytes went or none is left:
    /// those no lease holds and no other name links, the least recently modified first.
    pub fn evict(&self, device: u64, need: u64) -> PartsEvicted {
        let mut evicted = PartsEvicted::default();
        if need == 0 {
            return evicted;
        }
        let Ok(entries) = fs::read_dir(&self.root) else {
            return evicted;
        };
        let held = self.held.lock();
        let mut idle: Vec<(i64, String, u64)> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                if !name.ends_with(PART_SUFFIX) || held.contains_key(&name) {
                    return None;
                }
                let meta = entry.metadata().ok()?;
                (meta.is_file() && meta.dev() == device && meta.nlink() == 1)
                    .then(|| (meta.mtime(), name, meta.blocks().saturating_mul(512)))
            })
            .collect();
        idle.sort_unstable();
        for (_, name, bytes) in idle {
            if evicted.bytes >= need {
                break;
            }
            if fs::remove_file(self.root.join(&name)).is_ok() {
                evicted.parts += 1;
                evicted.bytes = evicted.bytes.saturating_add(bytes);
            }
        }
        drop(held);
        if evicted.parts > 0 {
            tracing::info!(
                parts = evicted.parts,
                bytes = evicted.bytes,
                "filled memory parts evicted"
            );
        }
        evicted
    }
}

#[cfg(test)]
#[path = "parts.test.rs"]
mod tests;
