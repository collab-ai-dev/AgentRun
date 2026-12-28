//! What an open of a store rebuilds from its records and the headers of its files, and what a
//! dropped version gives back. Counts are never written down: they follow from the files.

use std::collections::BTreeMap;
use std::path::Path;

use agentrun_cow::delta::ParentKind;

use crate::chain::header_of;
use crate::error::Result;
use crate::names::index_name;
use crate::versions::dir::{VersionsDir, sequence_of};

/// One file of a store, as its header and the directory say it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountedFile {
    /// What names it as their parent, and the versions whose head it is.
    pub names: u32,
    /// The name of its parent, where its parent is a sealed delta of the store.
    pub parent: Option<String>,
    /// Its inode.
    pub inode: u64,
    /// The blocks its file holds on the disk, with its map and its header.
    pub allocated_bytes: u64,
    /// The blocks the index beside it holds, where there is one.
    pub index_bytes: u64,
}

/// What a store holds: each file with its count, and the names that nothing reaches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counted {
    /// The counted files by name.
    pub files: BTreeMap<String, CountedFile>,
    /// The names in the directory that no version and no held chain reaches: files, indexes,
    /// documents and block sets alike. An open removes them.
    pub unreached: Vec<String>,
}

impl Counted {
    /// The blocks every file and index of the store holds, each counted once.
    pub fn all_bytes(&self) -> u64 {
        self.files
            .values()
            .map(|file| file.allocated_bytes + file.index_bytes)
            .sum()
    }
}

/// Counts the store's files from the heads `heads` (the head of each disk of each version, and
/// the head of the chain the last upload went over), walking each chain by the headers and
/// stopping at the first name that is counted already: what is below it was counted with it. So
/// an open reads each header once, whatever the number of versions.
///
/// `kept` names the files that are no deltas of a chain but that the store keeps all the same:
/// the bases it holds, the documents and block sets its versions name, and its small records.
pub fn count_store(dir: &VersionsDir, heads: &[String], kept: &[String]) -> Result<Counted> {
    let mut files: BTreeMap<String, CountedFile> = BTreeMap::new();
    for head in heads {
        let mut name = head.clone();
        loop {
            if files.contains_key(&name) {
                break;
            }
            let path = dir.file(&name);
            let Ok(meta) = std::fs::metadata(&path) else {
                break;
            };
            let header = header_of(&path)?;
            let parent =
                (header.parent_kind == ParentKind::SealedDelta).then(|| header.parent_name.clone());
            let index = dir.file(&index_name(&name));
            files.insert(
                name.clone(),
                CountedFile {
                    names: 0,
                    parent: parent.clone(),
                    inode: inode_of(&meta),
                    allocated_bytes: allocated(&meta),
                    index_bytes: std::fs::metadata(&index)
                        .as_ref()
                        .map(allocated)
                        .unwrap_or(0),
                },
            );
            let Some(parent) = parent else { break };
            name = parent;
        }
    }
    // One name for each version whose head the file is, and one for each file of the store that
    // names it as its parent.
    let parents: Vec<String> = files
        .values()
        .filter_map(|file| file.parent.clone())
        .collect();
    for name in heads.iter().chain(parents.iter()) {
        if let Some(file) = files.get_mut(name) {
            file.names += 1;
        }
    }
    let mut counted = Counted {
        files,
        unreached: Vec::new(),
    };
    counted.unreached = unreached(dir, &counted, kept)?;
    Ok(counted)
}

/// The names of the directory that nothing reaches: no delta of a counted chain, no index of
/// one, no record, and nothing the caller named as kept.
fn unreached(dir: &VersionsDir, counted: &Counted, kept: &[String]) -> Result<Vec<String>> {
    let mut left = Vec::new();
    for name in dir.names()? {
        if sequence_of(&name).is_some() || kept.contains(&name) {
            continue;
        }
        let delta = name.strip_suffix(".index").unwrap_or(&name);
        if counted.files.contains_key(delta) {
            continue;
        }
        left.push(name);
    }
    Ok(left)
}

/// Takes one name off `head` and answers the files that nothing counts any more, newest first:
/// the caller takes each off the store and gives its blocks back with no lock held.
pub fn release_head(counted: &mut Counted, head: &str) -> Vec<String> {
    let mut freed = Vec::new();
    let mut name = head.to_owned();
    while let Some(file) = counted.files.get_mut(&name) {
        file.names = file.names.saturating_sub(1);
        if file.names > 0 {
            break;
        }
        let parent = file.parent.clone();
        counted.files.remove(&name);
        freed.push(name.clone());
        // The parent loses the name that the file gave it.
        let Some(parent) = parent else { break };
        name = parent;
    }
    freed
}

/// The inode of `meta`.
fn inode_of(meta: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.ino()
}

/// The bytes the file holds on the disk, from its allocated blocks.
fn allocated(meta: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.blocks() * 512
}

/// The index of `name`, as the store calls it.
pub fn index_of(name: &str) -> String {
    index_name(name)
}

/// Whether `path` is inside a store: a guard for a caller that removes by a path it was given.
pub fn inside(dir: &VersionsDir, path: &Path) -> bool {
    path.starts_with(dir.path())
}

#[cfg(test)]
#[path = "counts.test.rs"]
mod tests;
