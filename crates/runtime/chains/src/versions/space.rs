//! What a store takes: the blocks of all its files, what the disks would take without versions,
//! and which version goes when the versions take more than they may.

use std::path::Path;

use agentrun_cow::delta::{BLOCK, Ownership};

use crate::chain::sealed_map;
use crate::error::Result;
use crate::versions::rules::{VersionFacts, VersionSource};

/// The space of one store.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Space {
    /// The allocated blocks of all files and indexes of the store, each once.
    pub all_bytes: u64,
    /// The distinct data blocks of the newest chain of each disk: what the disks would take
    /// with no versions, and what the tenant pays for as the disk.
    pub present_bytes: u64,
}

impl Space {
    /// What the versions take: all less present. This is what a store's limit holds.
    pub fn of_versions(&self) -> u64 {
        self.all_bytes.saturating_sub(self.present_bytes)
    }

    /// Whether the versions take more than `max_bytes`.
    pub fn over(&self, max_bytes: u64) -> bool {
        self.of_versions() > max_bytes
    }
}

/// What the maps of one chain say, file by file, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChainSpace {
    /// For each file: the bytes its map owns as data, and as zeros.
    pub files: Vec<(u64, u64)>,
    /// The distinct data blocks of the chain, in bytes: each block counted in the newest file
    /// that owns it, and not at all where that file owns it as zero.
    pub distinct_bytes: u64,
}

/// Reads the maps of the sealed files `names` (newest first) of the directory `dir`. This reads
/// one byte for each block of each file: a caller runs it with no lock held, and only when the
/// plain sum of the store says that it may be over its space.
pub fn read_maps(dir: &Path, names: &[String]) -> Result<ChainSpace> {
    let mut seen: Vec<bool> = Vec::new();
    let mut space = ChainSpace::default();
    for name in names {
        let map = sealed_map(&dir.join(name))?;
        let (mut data, mut zero) = (0u64, 0u64);
        for (block, ownership) in map.owned() {
            let at = block as usize;
            if at >= seen.len() {
                seen.resize(at + 1, false);
            }
            let first = !std::mem::replace(&mut seen[at], true);
            match ownership {
                Ownership::Data => {
                    data += BLOCK;
                    if first {
                        space.distinct_bytes += BLOCK;
                    }
                }
                Ownership::Zero => zero += BLOCK,
                Ownership::Inherit => {}
            }
        }
        space.files.push((data, zero));
    }
    Ok(space)
}

/// The version of `versions` (newest first) that goes to make room, by its place: the oldest
/// that a schedule asked for, then the oldest of a call. Never one the tenant marked to keep,
/// one on its way to the origin, or the newest that has a disk; where only those are left, the
/// newest of a disk that is not the newest of all and is neither kept nor uploading. The newest
/// of all never goes, so `None` means that nothing may be dropped.
pub fn for_room(versions: &[VersionFacts]) -> Option<usize> {
    let newest_root = versions.iter().position(|version| version.has_root);
    let newest_data = versions.iter().position(|version| version.has_data);
    let free =
        |place: usize, version: &VersionFacts| place != 0 && !version.keep && !version.uploading;
    let of_a_disk = |place: usize| Some(place) == newest_root || Some(place) == newest_data;
    for source in [VersionSource::Schedule, VersionSource::Call] {
        let oldest = versions
            .iter()
            .enumerate()
            .rev()
            .find(|(place, version)| {
                version.source == source && free(*place, version) && !of_a_disk(*place)
            })
            .map(|(place, _)| place);
        if oldest.is_some() {
            return oldest;
        }
    }
    versions
        .iter()
        .enumerate()
        .find(|(place, version)| free(*place, version) && of_a_disk(*place))
        .map(|(place, _)| place)
}

#[cfg(test)]
#[path = "space.test.rs"]
mod tests;
