//! Chain indexes: `<name>.index` beside the sealed delta `<name>` names the owner of each block
//! of the chain `<name>` heads, so a writer attaches over the chain by reading one file.
//!
//! A capture builds its chain's index from the index of the chain below and the map of the delta
//! it sealed; where the index below is missing or does not name the chain (a crash may cut one
//! short), from every map of the chain. A fold takes its folded deltas' place in one pass over
//! the owners. An index is written whole under another name, its owner pages first and its
//! header last, then renamed in place; it never changes after.

use std::fs::{self, File};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use agentrun_cow::chain_index::OWNER_ZERO;
use agentrun_cow::delta::{BLOCK, Ownership, OwnershipMap};
use agentrun_cow::file::load_sealed_map;
use agentrun_cow::{ChainIndex, PositionalIo};
use snafu::{ResultExt, ensure};

use crate::chain::DiskChain;
use crate::error::{DeltaSnafu, FormatSnafu, IoSnafu, RefusedSnafu, Result};
use crate::names::{index_name, temporary_name};
use crate::root::{remove_name, rename};

/// The owner byte of each block of a chain: 0 the base, `k` the `k`-th sealed delta newest
/// first, 255 an owned zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owners {
    bytes: Vec<u8>,
    count: u8,
}

impl Owners {
    /// The owners of a chain of sealed deltas whose maps are `maps`, newest first.
    pub fn from_maps(maps: &[OwnershipMap]) -> Result<Self> {
        let blocks = maps.first().map_or(0, OwnershipMap::blocks);
        let mut bytes = vec![0u8; blocks as usize];
        // Oldest first, so each newer owner overwrites the older ones.
        for (k, map) in maps.iter().enumerate().rev() {
            cover(&mut bytes, k, map)?;
        }
        Ok(Owners {
            bytes,
            count: maps.len() as u8,
        })
    }

    /// The owners of `chain`, from the map of each of its sealed deltas: one map at a time is in
    /// memory.
    pub fn of_chain(chain: &DiskChain) -> Result<Self> {
        let sealed = chain.sealed();
        let mut bytes = vec![0u8; chain.size().div_ceil(BLOCK) as usize];
        ensure!(
            sealed.len() < usize::from(OWNER_ZERO),
            RefusedSnafu {
                reason: "a chain of more files than an owner byte can name",
            }
        );
        // Oldest first, so each newer owner overwrites the older ones.
        for (k, delta) in sealed.iter().enumerate().rev() {
            let map = sealed_map(&chain.dir().join(&delta.name))?;
            cover(&mut bytes, k, &map)?;
        }
        Ok(Owners {
            bytes,
            count: sealed.len() as u8,
        })
    }

    /// The owners of the chain below with `head` sealed over it: each older owner moves down
    /// by one, except the base and zero.
    pub fn extend(&self, head: &OwnershipMap) -> Result<Self> {
        ensure!(
            head.blocks() as usize == self.bytes.len(),
            RefusedSnafu {
                reason: "the head's size differs from the chain's",
            }
        );
        let mut bytes: Vec<u8> = self
            .bytes
            .iter()
            .map(|b| match *b {
                0 | OWNER_ZERO => *b,
                k => k + 1,
            })
            .collect();
        for (block, ownership) in head.owned() {
            bytes[block as usize] = match ownership {
                Ownership::Zero => OWNER_ZERO,
                _ => 1,
            };
        }
        Ok(Owners {
            bytes,
            count: self.count + 1,
        })
    }

    /// The owners after a fold of the sealed deltas at positions `newest..=oldest` (1-based,
    /// newest first) into one at position `newest`.
    pub fn fold(&mut self, newest: u8, oldest: u8) {
        let removed = oldest - newest;
        for byte in &mut self.bytes {
            *byte = match *byte {
                0 | OWNER_ZERO => *byte,
                k if k < newest => k,
                k if k <= oldest => newest,
                k => k - removed,
            };
        }
        self.count -= removed;
    }

    /// One byte per block.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The sealed deltas the owners count.
    pub fn count(&self) -> u8 {
        self.count
    }
}

/// Puts what `map`, the map of the file at position `k`, newest first, owns over `bytes`.
fn cover(bytes: &mut [u8], k: usize, map: &OwnershipMap) -> Result<()> {
    ensure!(
        map.blocks() as usize == bytes.len(),
        RefusedSnafu {
            reason: "the maps of one chain differ in size",
        }
    );
    for (block, ownership) in map.owned() {
        bytes[block as usize] = match ownership {
            Ownership::Zero => OWNER_ZERO,
            _ => (k + 1) as u8,
        };
    }
    Ok(())
}

/// Reads and checks the index `<name>.index` in `dir`: every owner page.
pub fn read_index(dir: &Path, name: &str) -> Result<(Vec<u64>, Owners)> {
    let path = dir.join(index_name(name));
    let bytes = fs::read(&path).context(IoSnafu {
        op: "read a chain index",
        path: &path,
    })?;
    let index = ChainIndex::decode(&bytes).context(FormatSnafu)?;
    let owners = Owners {
        bytes: index.to_owner_bytes().context(FormatSnafu)?,
        count: index.count(),
    };
    Ok((index.inodes().to_vec(), owners))
}

/// Whether `<head>.index` beside `chain`'s head exists, reads whole, and names the chain's
/// files by inode, in order.
pub fn index_matches(chain: &DiskChain) -> bool {
    let Some(head) = chain.head() else {
        return false;
    };
    read_index(chain.dir(), &head.name).is_ok_and(|(inodes, owners)| {
        inodes == chain.inodes() && owners.bytes.len() as u64 == chain.size().div_ceil(4096)
    })
}

/// Whether `<head>.index` beside `chain`'s head names the chain: read from its first page and
/// its length alone, whatever the size of the disk. That is all that can be wrong with an index
/// that is there, since one is written under another name and renamed when it is whole; the
/// sum of an owner page is checked by whoever loads the page.
pub fn index_fits(chain: &DiskChain) -> bool {
    use std::os::unix::fs::FileExt;
    let Some(head) = chain.head() else {
        return false;
    };
    let path = chain.dir().join(index_name(&head.name));
    let Ok(file) = fs::File::open(&path) else {
        return false;
    };
    let mut page = [0u8; agentrun_cow::chain_index::INDEX_PAGE as usize];
    if file.read_exact_at(&mut page, 0).is_err() {
        return false;
    }
    let Ok(header) = agentrun_cow::chain_index::IndexHeader::decode(&page) else {
        return false;
    };
    header.size() == chain.size()
        && header.inodes() == chain.inodes()
        && file
            .metadata()
            .is_ok_and(|meta| meta.len() == header.layout().file_length)
}

/// The map of each sealed delta of `chain`, newest first.
pub fn maps(chain: &DiskChain) -> Result<Vec<OwnershipMap>> {
    chain
        .sealed()
        .iter()
        .map(|sealed| sealed_map(&chain.dir().join(&sealed.name)))
        .collect()
}

/// The map of the sealed delta at `path`.
pub(crate) fn sealed_map(path: &Path) -> Result<OwnershipMap> {
    let file = File::open(path).context(IoSnafu {
        op: "open a sealed delta",
        path,
    })?;
    let io = PositionalIo::new(file.try_clone().context(IoSnafu {
        op: "duplicate a descriptor",
        path,
    })?);
    let header = agentrun_cow::file::read_header(&io).context(DeltaSnafu)?;
    load_sealed_map(&file, &io, &header).context(DeltaSnafu)
}

/// The owners of `chain`: from the index of the chain below its head (looked up in `index_dir`,
/// which must name the files below the head) and the head's map, else from every map of the
/// chain.
pub fn build_owners(chain: &DiskChain, index_dir: &Path) -> Result<Owners> {
    let sealed = chain.sealed();
    ensure!(
        !sealed.is_empty(),
        RefusedSnafu {
            reason: "a chain of no sealed delta has no index",
        }
    );
    if let Some(below) = sealed.get(1) {
        let inodes: Vec<u64> = sealed[1..].iter().map(|s| s.inode).collect();
        if let Ok((named, owners)) = read_index(index_dir, &below.name)
            && named == inodes
            && owners.bytes.len() as u64 == chain.size().div_ceil(BLOCK)
        {
            let head = sealed_map(&chain.dir().join(&sealed[0].name))?;
            return owners.extend(&head);
        }
    }
    Owners::of_chain(chain)
}

/// Writes `<head>.index` into `dir` for a chain of `size` bytes whose sealed deltas have
/// `inodes` (newest first): whole under a temporary name, owner pages first and header last,
/// then renamed in place.
pub fn write_index(
    dir: &Path,
    head: &str,
    size: u64,
    inodes: &[u64],
    owners: &Owners,
) -> Result<PathBuf> {
    let staged = stage_index(dir, head, size, inodes, owners)?;
    let to = dir.join(index_name(head));
    rename(&staged, &to).inspect_err(|_| {
        let _ = remove_name(&staged);
    })?;
    Ok(to)
}

/// Writes the index that [`write_index`] writes whole under a temporary name in `dir` and leaves
/// it there: the caller renames it to its place, in another directory of the same filesystem
/// where it likes.
pub(crate) fn stage_index(
    dir: &Path,
    head: &str,
    size: u64,
    inodes: &[u64],
    owners: &Owners,
) -> Result<PathBuf> {
    ensure!(
        inodes.len() == usize::from(owners.count),
        RefusedSnafu {
            reason: "the index names another count of files than its owners",
        }
    );
    let bytes = ChainIndex::encode(size, inodes, &owners.bytes).context(FormatSnafu)?;
    let staged = dir.join(temporary_name(&index_name(head), "index"));
    let result = (|| {
        let file = File::options()
            .write(true)
            .create_new(true)
            .mode(0o440)
            .open(&staged)
            .context(IoSnafu {
                op: "create a chain index",
                path: &staged,
            })?;
        file.set_len(bytes.len() as u64).context(IoSnafu {
            op: "size a chain index",
            path: &staged,
        })?;
        let header = 4096.min(bytes.len());
        // The owner pages that hold owners, then the CRC table, then the header.
        write_sparse(&file, &bytes[header..], header as u64).context(IoSnafu {
            op: "write a chain index",
            path: &staged,
        })?;
        file.write_all_at(&bytes[..header], 0).context(IoSnafu {
            op: "write a chain index header",
            path: &staged,
        })
    })();
    if result.is_err() {
        let _ = remove_name(&staged);
    }
    result.map(|()| staged)
}

/// Writes the 4096-byte pages of `bytes` at `offset` that are not all zero; the others stay
/// holes.
fn write_sparse(file: &File, bytes: &[u8], offset: u64) -> std::io::Result<()> {
    for (i, page) in bytes.chunks(4096).enumerate() {
        if page.iter().any(|b| *b != 0) {
            file.write_all_at(page, offset + i as u64 * 4096)?;
        }
    }
    Ok(())
}

/// Writes `chain`'s index beside its head unless one that names the chain is there already;
/// returns whether it wrote one.
pub fn ensure_index(chain: &DiskChain) -> Result<bool> {
    if index_fits(chain) {
        return Ok(false);
    }
    let owners = build_owners(chain, chain.dir())?;
    let head = chain.head().map(|h| h.name.clone()).unwrap_or_default();
    write_index(chain.dir(), &head, chain.size(), &chain.inodes(), &owners)?;
    Ok(true)
}

#[cfg(test)]
#[path = "index.test.rs"]
mod tests;
