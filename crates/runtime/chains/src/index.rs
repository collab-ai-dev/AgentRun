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

use agentrun_cow::chain_index::{INDEX_PAGE, IndexHeader, OWNER_ZERO};
use agentrun_cow::delta::{BLOCK, Ownership, OwnershipMap};
use agentrun_cow::file::load_sealed_map;
use agentrun_cow::{ChainIndex, PageSet, PositionalIo};
use snafu::{ResultExt, ensure};

use crate::chain::DiskChain;
use crate::error::{DeltaSnafu, FormatSnafu, IoSnafu, RefusedSnafu, Result};
use crate::names::{index_name, temporary_name};
use crate::root::{remove_name, rename};

/// The bytes of one page of owners.
const PAGE: usize = INDEX_PAGE as usize;
/// The most pages of owners read with one call.
const READ_PAGES: usize = 16;

/// The owner byte of each block of a chain: 0 the base, `k` the `k`-th sealed delta newest
/// first, 255 an owned zero. A page of blocks that are all the base's costs no memory and no
/// time: the work on the owners follows what the chain owns and not the size of its disk.
#[derive(Clone, Debug)]
pub struct Owners {
    bytes: Vec<u8>,
    /// The pages with a block that is not the base's: every other page is zeros.
    pages: PageSet,
    count: u8,
}

impl PartialEq for Owners {
    fn eq(&self, other: &Self) -> bool {
        self.count == other.count && self.bytes == other.bytes
    }
}

impl Eq for Owners {}

impl Owners {
    /// The owners of a chain of no sealed delta over a disk of `blocks` blocks.
    fn of_base(blocks: u64) -> Self {
        Owners {
            bytes: vec![0; blocks as usize],
            pages: PageSet::new(blocks.div_ceil(INDEX_PAGE)),
            count: 0,
        }
    }

    /// The bytes of page `page`; the last page may be short.
    fn page_mut(&mut self, page: u64) -> &mut [u8] {
        let start = (page as usize * PAGE).min(self.bytes.len());
        let end = (start + PAGE).min(self.bytes.len());
        &mut self.bytes[start..end]
    }

    /// Puts what `map`, the map of the file of owner byte `owner`, owns over these.
    fn cover(&mut self, owner: u8, map: &OwnershipMap) -> Result<()> {
        ensure!(
            map.blocks() == self.bytes.len() as u64,
            RefusedSnafu {
                reason: "the maps of one chain differ in size",
            }
        );
        for page in map.touched_pages().iter() {
            self.pages.insert(page..page + 1);
        }
        for (block, ownership) in map.owned() {
            self.bytes[block as usize] = match ownership {
                Ownership::Zero => OWNER_ZERO,
                _ => owner,
            };
        }
        Ok(())
    }

    /// The owners of a chain of sealed deltas whose maps are `maps`, newest first.
    pub fn from_maps(maps: &[OwnershipMap]) -> Result<Self> {
        let mut owners = Owners::of_base(maps.first().map_or(0, OwnershipMap::blocks));
        owners.count = nameable(maps.len())?;
        // Oldest first, so each newer owner overwrites the older ones.
        for (map, k) in maps.iter().zip(1..=owners.count).rev() {
            owners.cover(k, map)?;
        }
        Ok(owners)
    }

    /// The owners of `chain`, from the map of each of its sealed deltas: one map at a time is in
    /// memory.
    pub fn of_chain(chain: &DiskChain) -> Result<Self> {
        let sealed = chain.sealed();
        let mut owners = Owners::of_base(chain.size().div_ceil(BLOCK));
        owners.count = nameable(sealed.len())?;
        // Oldest first, so each newer owner overwrites the older ones.
        for (delta, k) in sealed.iter().zip(1..=owners.count).rev() {
            let map = sealed_map(&chain.dir().join(&delta.name))?;
            owners.cover(k, &map)?;
        }
        Ok(owners)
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
        let mut owners = Owners::of_base(self.bytes.len() as u64);
        owners.count = nameable(usize::from(self.count) + 1)?;
        owners.pages = self.pages.clone();
        for page in self.pages.iter() {
            let start = page as usize * PAGE;
            for (to, from) in owners.page_mut(page).iter_mut().zip(&self.bytes[start..]) {
                *to = match *from {
                    0 | OWNER_ZERO => *from,
                    k => k + 1,
                };
            }
        }
        owners.cover(1, head)?;
        Ok(owners)
    }

    /// The owners after a fold of the sealed deltas at positions `newest..=oldest` (1-based,
    /// newest first) into one at position `newest`.
    pub fn fold(&mut self, newest: u8, oldest: u8) {
        let removed = oldest - newest;
        let pages = std::mem::take(&mut self.pages);
        for page in pages.iter() {
            for byte in self.page_mut(page) {
                *byte = match *byte {
                    0 | OWNER_ZERO => *byte,
                    k if k < newest => k,
                    k if k <= oldest => newest,
                    k => k - removed,
                };
            }
        }
        self.pages = pages;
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

/// The count of a chain of `files` sealed deltas, each of which an owner byte can name.
fn nameable(files: usize) -> Result<u8> {
    let count = u8::try_from(files).ok().filter(|k| *k < OWNER_ZERO);
    count.ok_or_else(|| {
        RefusedSnafu {
            reason: "a chain of more files than an owner byte can name",
        }
        .build()
    })
}

/// Reads and checks the index `<name>.index` in `dir`: every page with an owner in it, and no
/// other, which is a hole.
pub fn read_index(dir: &Path, name: &str) -> Result<(Vec<u64>, Owners)> {
    let path = dir.join(index_name(name));
    let read = |op: &'static str| IoSnafu { op, path: &path };
    let file = File::open(&path).context(read("open a chain index"))?;
    let length = file.metadata().context(read("stat a chain index"))?.len();
    let mut buffer = vec![0u8; READ_PAGES * PAGE];
    file.read_exact_at(&mut buffer[..PAGE], 0)
        .context(read("read a chain index's header"))?;
    let mut header = IndexHeader::decode(&buffer[..PAGE]).context(FormatSnafu)?;
    let layout = header.layout();
    let mut crcs = vec![0u8; layout.crc_len as usize];
    file.read_exact_at(&mut crcs, INDEX_PAGE)
        .context(read("read a chain index's CRC table"))?;
    header.attach_crcs(&crcs, length).context(FormatSnafu)?;
    let mut owners = Owners::of_base(layout.blocks);
    owners.count = header.count();
    let mut page = 0;
    while page < layout.owner_pages {
        let most = (layout.owner_pages - page).min(READ_PAGES as u64);
        let run = (0..most)
            .take_while(|at| header.page_holds_owners(page + at))
            .count();
        let bytes = &mut buffer[..run * PAGE];
        file.read_exact_at(bytes, header.page_offset(page))
            .context(read("read a chain index's owners"))?;
        for (at, bytes) in (page..).zip(bytes.chunks_exact(PAGE)) {
            header.check_owners(at, bytes).context(FormatSnafu)?;
            let kept = owners.page_mut(at);
            kept.copy_from_slice(&bytes[..kept.len()]);
        }
        owners.pages.insert(page..page + run as u64);
        page += run.max(1) as u64;
    }
    Ok((header.inodes().to_vec(), owners))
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
    let bytes = ChainIndex::encode_pages(size, inodes, &owners.bytes, owners.pages.iter())
        .context(FormatSnafu)?;
    let owners_at = agentrun_cow::chain_index::IndexLayout::new(size).owners_offset as usize;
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
        // The CRC table and the pages that hold owners, then the header.
        let table = (PAGE..owners_at).step_by(PAGE);
        let owned = owners
            .pages
            .iter()
            .map(|page| owners_at + page as usize * PAGE);
        for at in table.chain(owned) {
            let page = &bytes[at..at + PAGE];
            if page.iter().any(|b| *b != 0) {
                file.write_all_at(page, at as u64).context(IoSnafu {
                    op: "write a chain index",
                    path: &staged,
                })?;
            }
        }
        file.write_all_at(&bytes[..PAGE], 0).context(IoSnafu {
            op: "write a chain index header",
            path: &staged,
        })
    })();
    if result.is_err() {
        let _ = remove_name(&staged);
    }
    result.map(|()| staged)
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
