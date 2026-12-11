//! The node's shards: one delta root per data directory, and the placement of what each holds.
//!
//! A new VM's chain directory goes to the shard its key ranks first among those with room. A
//! launch tied to existing content (a hold it restores from, a file it lays out over) goes to
//! that content's shard. Nothing records a VM's shard: it is found again by name in each root,
//! so a restart and a recovery need no record of placement.

use std::path::{Path, PathBuf};

use crate::error::{RefusedSnafu, Result};
use crate::root::{DataDirectory, DeltaRoot};

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// The rank of the shard of `dir` for `key`: FNV-1a 64 over the directory's path, a zero and
/// the key, finished with SplitMix64's mixer.
pub fn score(dir: &Path, key: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET;
    let bytes = dir.as_os_str().as_encoded_bytes();
    for byte in bytes.iter().chain(std::iter::once(&0u8)).chain(key) {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash = (hash ^ (hash >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    hash = (hash ^ (hash >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    hash ^ (hash >> 31)
}

/// What ties a launch to a shard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tie<'a> {
    /// The hold `holds/<name>` it restores from.
    Hold(&'a str),
    /// A file under a data directory it lays out over.
    File(&'a Path),
}

/// Why a launch has no shard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unplaced {
    /// Its ties are in different shards: these data directories.
    Split(Vec<PathBuf>),
    /// Its ties are in one shard, whose data directory has no room.
    Full(PathBuf),
}

/// The delta roots of the node's data directories, in the configured order.
#[derive(Clone, Debug)]
pub struct Shards {
    shards: Vec<(PathBuf, DeltaRoot)>,
}

impl Shards {
    /// Opens the delta root of every data directory, created where absent.
    pub fn open(data_dirs: &[PathBuf]) -> Result<Self> {
        if data_dirs.is_empty() {
            return RefusedSnafu {
                reason: "a node has at least one data directory",
            }
            .fail();
        }
        let shards = data_dirs
            .iter()
            .map(|dir| Ok((dir.clone(), DataDirectory::open(dir)?.delta_root()?)))
            .collect::<Result<_>>()?;
        Ok(Shards { shards })
    }

    /// The number of shards.
    pub fn len(&self) -> usize {
        self.shards.len()
    }

    /// Whether there is no shard (never, once opened).
    pub fn is_empty(&self) -> bool {
        self.shards.is_empty()
    }

    /// The first data directory's delta root.
    pub fn first(&self) -> &DeltaRoot {
        &self.shards[0].1
    }

    /// Every delta root, in the configured order.
    pub fn roots(&self) -> impl Iterator<Item = &DeltaRoot> {
        self.shards.iter().map(|(_, root)| root)
    }

    /// Every data directory with its delta root, in the configured order.
    pub fn dirs(&self) -> impl Iterator<Item = (&Path, &DeltaRoot)> {
        self.shards.iter().map(|(dir, root)| (dir.as_path(), root))
    }

    /// The data directory of the delta root `root`.
    pub fn data_dir_of(&self, root: &DeltaRoot) -> Option<&Path> {
        self.shards
            .iter()
            .find(|(_, of)| of == root)
            .map(|(dir, _)| dir.as_path())
    }

    /// The shards ranked for `key`: the highest score first, equal scores by path.
    pub fn ranked(&self, key: &[u8]) -> Vec<(&Path, &DeltaRoot)> {
        let mut ranked: Vec<_> = self
            .shards
            .iter()
            .map(|(dir, root)| (score(dir, key), dir.as_path(), root))
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        ranked
            .into_iter()
            .map(|(_, dir, root)| (dir, root))
            .collect()
    }

    /// The shard of something new of `key`: the first ranked whose data directory has
    /// `room`, else the first ranked. A node of one shard answers it.
    pub fn for_new(&self, key: &[u8], room: impl Fn(&Path) -> bool) -> &DeltaRoot {
        if self.shards.len() == 1 {
            return self.first();
        }
        let ranked = self.ranked(key);
        ranked
            .iter()
            .find(|(dir, _)| room(dir))
            .or_else(|| ranked.first())
            .map_or_else(|| self.first(), |(_, root)| *root)
    }

    /// The root holding the chain directory of the VM `id`.
    pub fn of_vm(&self, id: &str) -> Option<&DeltaRoot> {
        self.roots()
            .find(|root| root.vms().join(id).symlink_metadata().is_ok())
    }

    /// The root holding the hold `name`.
    pub fn of_hold(&self, name: &str) -> Option<&DeltaRoot> {
        self.roots()
            .find(|root| root.holds().join(name).symlink_metadata().is_ok())
    }

    /// The shard of the data directory holding `path`: the longest one that is its prefix, as
    /// given or else canonical.
    pub fn of_path(&self, path: &Path) -> Option<&DeltaRoot> {
        let longest = |path: &Path, canonical: bool| {
            self.shards
                .iter()
                .filter_map(|(dir, root)| {
                    let dir = if canonical {
                        dir.canonicalize().ok()?
                    } else {
                        dir.clone()
                    };
                    path.starts_with(&dir)
                        .then(|| (dir.as_os_str().len(), root))
                })
                .max_by_key(|(length, _)| *length)
                .map(|(_, root)| root)
        };
        longest(path, false).or_else(|| {
            let canonical = path.canonicalize().ok()?;
            longest(&canonical, true)
        })
    }

    /// The shard of a launch of `key` tied by `ties`: their one shard, refused [`Unplaced::Full`]
    /// where its data directory has no `room` on a node of several; refused
    /// [`Unplaced::Split`] where they are in two; [`Shards::for_new`] where it has none. A tie
    /// found in no shard ties nothing.
    pub fn for_launch(
        &self,
        ties: &[Tie<'_>],
        key: &[u8],
        room: impl Fn(&Path) -> bool,
    ) -> std::result::Result<&DeltaRoot, Unplaced> {
        let mut tied: Option<&DeltaRoot> = None;
        for tie in ties {
            let root = match tie {
                Tie::Hold(name) => self.of_hold(name),
                Tie::File(path) => self.of_path(path),
            };
            let Some(root) = root else { continue };
            match tied {
                Some(earlier) if earlier != root => {
                    let dirs = [earlier, root]
                        .into_iter()
                        .filter_map(|root| self.data_dir_of(root).map(Path::to_path_buf))
                        .collect();
                    return Err(Unplaced::Split(dirs));
                }
                _ => tied = Some(root),
            }
        }
        match tied {
            Some(root) => {
                if self.shards.len() > 1
                    && let Some(dir) = self.data_dir_of(root)
                    && !room(dir)
                {
                    return Err(Unplaced::Full(dir.to_path_buf()));
                }
                Ok(root)
            }
            None => Ok(self.for_new(key, room)),
        }
    }
}

#[cfg(test)]
#[path = "shards.test.rs"]
mod tests;
