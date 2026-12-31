//! The part store: filled parts of memory chains over flat memory images. A filled part is a
//! sealed layer that holds generations `first` to `last` of a chain (its newest) and names them;
//! laid over a flat memory image of the generations below `first`, it is the chain's memory.
//!
//! Each part is `<chain>-<first>-<last>.m.cow` in `memory-parts/` of a data directory, `<chain>`
//! the chain identity's 64 lowercase hex digits. A build makes it in `memory-parts/staging/` and
//! renames it in whole, so a name in the store is always a complete, sealed part.
//!
//! The store has a root in every data directory, and a part stays in the one it was filled in: the
//! data directory of the image it lies over. A restore leases the part it plans and links it into
//! its VM's chain directory. A run on another filesystem than the part is given one copy in its
//! own data directory's root, which every later run there links ([`PartStore::bring`]): a copy for
//! each run would share no page of memory with any other. The disk guard removes only an idle part
//! (no lease, no other name), the least recently leased first, after the flat memory images.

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
use crate::metrics::METRICS;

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
    path: PathBuf,
}

impl Drop for PartLease {
    fn drop(&mut self) {
        if let Some(used) = self.store.uses.lock().parts.get_mut(&self.path) {
            used.leases = used.leases.saturating_sub(1);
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

/// What the starts of this process did with a part.
#[derive(Clone, Copy, Debug, Default)]
struct Use {
    /// The leases that stand.
    leases: usize,
    /// The turn of its last lease: the higher, the later.
    last: u64,
}

/// The parts' uses by their files. A part no start leased yet has none.
#[derive(Debug, Default)]
struct Uses {
    turn: u64,
    parts: AHashMap<PathBuf, Use>,
}

/// The node's part store.
#[derive(Debug)]
pub struct PartStore {
    /// `memory-parts/` of each data directory, the node's first directory's first.
    roots: Vec<PathBuf>,
    uses: Mutex<Uses>,
    /// The copies being made, by the file each makes.
    bringing: Mutex<AHashMap<PathBuf, Arc<Mutex<()>>>>,
}

impl PartStore {
    /// The part store of the data directories `data_dirs`, each root and its staging directory
    /// created where absent.
    pub fn open(data_dirs: &[PathBuf]) -> Result<Arc<Self>> {
        let mut roots = Vec::with_capacity(data_dirs.len());
        for data_dir in data_dirs {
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
            roots.push(root);
        }
        if roots.is_empty() {
            return Err(EngineError::Unsupported {
                what: "a part store of no data directory".to_owned(),
                location: snafu::location!(),
            });
        }
        Ok(Arc::new(PartStore {
            roots,
            uses: Mutex::new(Uses::default()),
            bringing: Mutex::new(AHashMap::new()),
        }))
    }

    /// The store's directories, one in each data directory.
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// The root in the data directory that holds `path`, else the first.
    pub fn root_for(&self, path: &Path) -> &Path {
        crate::flat::root_holding(&self.roots, path).unwrap_or(Path::new(""))
    }

    /// The part of `chain` from `first` to `last`, where the store holds it: the one in the data
    /// directory that holds `near`, else one of any other.
    pub fn find(
        &self,
        chain: ChainIdentity,
        first: u32,
        last: u32,
        near: Option<&Path>,
    ) -> Option<FilledPart> {
        let nearest = near.map(|near| self.root_for(near));
        let others = self
            .roots
            .iter()
            .map(PathBuf::as_path)
            .filter(|root| Some(*root) != nearest);
        nearest
            .into_iter()
            .chain(others)
            .find_map(|root| Self::part_in(root, chain, first, last))
    }

    fn part_in(root: &Path, chain: ChainIdentity, first: u32, last: u32) -> Option<FilledPart> {
        let path = root.join(FilledPart::file_name(chain, first, last));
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
        let mut uses = self.uses.lock();
        if fs::metadata(&part.path).is_err() {
            uses.parts.remove(&part.path);
            return None;
        }
        uses.turn += 1;
        let turn = uses.turn;
        let used = uses.parts.entry(part.path.clone()).or_default();
        used.leases += 1;
        used.last = turn;
        Some(PartLease {
            store: Arc::clone(self),
            path: part.path.clone(),
        })
    }

    /// Whether `part` cannot be linked from the data directory of `root`: it lies on another
    /// filesystem.
    pub fn is_apart(&self, part: &FilledPart, root: &Path) -> bool {
        let device = |path: &Path| fs::metadata(path).map(|meta| meta.dev()).ok();
        device(&part.path) != device(root)
    }

    /// The part `part` in `root`, one of the store's: the copy it holds, else one made now, once
    /// for however many starts ask at the same time. `admit` answers what the copy of so many
    /// bytes holds until it stands, or refuses it; none where it refused.
    pub fn bring<Held>(
        self: &Arc<Self>,
        part: &FilledPart,
        root: &Path,
        admit: impl FnOnce(u64) -> Option<Held>,
    ) -> Result<Option<FilledPart>> {
        let (chain, first, last) = (part.chain, part.first, part.last);
        let target = root.join(FilledPart::file_name(chain, first, last));
        let one = Arc::clone(self.bringing.lock().entry(target.clone()).or_default());
        let making = one.lock();
        let brought = match Self::part_in(root, chain, first, last) {
            Some(held) => Ok(Some(held)),
            None => self.copy_into(part, root, admit),
        };
        let mut bringing = self.bringing.lock();
        if bringing
            .get(&target)
            .is_some_and(|held| Arc::ptr_eq(held, &one))
        {
            bringing.remove(&target);
        }
        drop(bringing);
        drop(making);
        brought
    }

    fn copy_into<Held>(
        self: &Arc<Self>,
        part: &FilledPart,
        root: &Path,
        admit: impl FnOnce(u64) -> Option<Held>,
    ) -> Result<Option<FilledPart>> {
        let io = |what: &'static str, path: &Path| {
            let path = path.to_path_buf();
            move |error: io::Error| EngineError::Io {
                what,
                path,
                error,
                location: snafu::location!(),
            }
        };
        let meta = fs::metadata(&part.path).map_err(io("read a filled part", &part.path))?;
        let bytes = meta.blocks().saturating_mul(512);
        let Some(_held) = admit(bytes) else {
            return Ok(None);
        };
        // Its lease keeps the source for the copy's time.
        let Some(_lease) = self.lease(part) else {
            return Ok(None);
        };
        let staged = Self::stage_in(root);
        let copied = agentrun_chains::copy_apart(&part.path, &staged)
            .map_err(|source| EngineError::Chain {
                what: "copy a filled part to another data directory".to_owned(),
                source,
                location: snafu::location!(),
            })
            .and_then(|_| {
                self.install(&staged, part.chain, part.first, part.last)
                    .map_err(io("install a copied part", &staged))
            });
        let _ = fs::remove_file(&staged);
        let copy = copied?;
        METRICS.memory_part_copies_total.inc();
        tracing::info!(
            from = %part.path.display(),
            to = %copy.path.display(),
            bytes,
            "a filled memory part is copied to another data directory"
        );
        Ok(Some(copy))
    }

    /// A new name in the staging directory of `root`, one of the store's, for a part a build
    /// makes there.
    pub fn stage_in(root: &Path) -> PathBuf {
        root.join(STAGING_DIR)
            .join(format!("{}{PART_SUFFIX}", crate::flat::ImageId::new()))
    }

    /// Moves the sealed part `staged` out of the staging directory of its root, as the part of
    /// `chain` from `first` to `last`. A part the root holds already stays, and `staged` is
    /// removed.
    pub fn install(
        &self,
        staged: &Path,
        chain: ChainIdentity,
        first: u32,
        last: u32,
    ) -> io::Result<FilledPart> {
        let root = self
            .roots
            .iter()
            .find(|root| staged.parent() == Some(root.join(STAGING_DIR).as_path()))
            .ok_or_else(|| io::Error::other("the part is staged in no root of the store"))?;
        let path = root.join(FilledPart::file_name(chain, first, last));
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

    /// Removes whatever the staging directories hold: a build a previous life left unfinished.
    /// Answers how many names went.
    pub fn clear_staging(&self) -> usize {
        let entries = self
            .roots
            .iter()
            .filter_map(|root| fs::read_dir(root.join(STAGING_DIR)).ok())
            .flatten();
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
    /// those no lease holds and no other name links, the least recently leased first. A part no
    /// start of this process leased goes before every other, the oldest first.
    pub fn evict(&self, device: u64, need: u64) -> PartsEvicted {
        let mut evicted = PartsEvicted::default();
        if need == 0 {
            return evicted;
        }
        let entries = self
            .roots
            .iter()
            .filter_map(|root| fs::read_dir(root).ok())
            .flatten();
        let mut uses = self.uses.lock();
        let mut idle: Vec<(u64, i64, PathBuf, u64)> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let used = uses.parts.get(&path).copied().unwrap_or_default();
                if !path.to_str()?.ends_with(PART_SUFFIX) || used.leases > 0 {
                    return None;
                }
                let meta = entry.metadata().ok()?;
                (meta.is_file() && meta.dev() == device && meta.nlink() == 1).then(|| {
                    let bytes = meta.blocks().saturating_mul(512);
                    (used.last, meta.mtime(), path, bytes)
                })
            })
            .collect();
        idle.sort_unstable();
        for (_, _, path, bytes) in idle {
            if evicted.bytes >= need {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                uses.parts.remove(&path);
                evicted.parts += 1;
                evicted.bytes = evicted.bytes.saturating_add(bytes);
            }
        }
        drop(uses);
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
