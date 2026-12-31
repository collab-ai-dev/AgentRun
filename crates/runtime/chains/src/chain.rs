//! A disk chain as a chain directory holds it: an immutable base, zero to 31 sealed deltas over
//! it (32 once the writer that stood on 31 is sealed), and at most one writer at the top, each naming its parent by a file name that resolves in
//! the directory. A reader walks the chain by those names alone.

use std::fs::File;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};

use agentrun_cow::PositionalIo;
use agentrun_cow::delta::{
    BLOCK, DeltaHeader, MAX_LAYERS, Ownership, OwnershipMap, ParentKind, PartKind,
};
use agentrun_cow::file::{check_length, load_sealed_map, read_header, rebuild_writer_map};
use snafu::{ResultExt, ensure};

use crate::error::{ChainFullSnafu, CopySnafu, DeltaSnafu, IoSnafu, RefusedSnafu, Result};

/// A sealed delta of a chain directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SealedDelta {
    /// Its name in the directory: the name its child names it by.
    pub name: String,
    /// Its file's device.
    pub device: u64,
    /// Its file's inode, which a chain index names.
    pub inode: u64,
    /// Its header.
    pub header: DeltaHeader,
}

impl SealedDelta {
    /// Its fold level: 0 for a writer sealed as it is.
    pub fn level(&self) -> u8 {
        self.header.level
    }
}

/// The writer at the top of a chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriterEntry {
    /// Its name in the directory.
    pub name: String,
    /// Its header.
    pub header: DeltaHeader,
}

/// A disk chain walked by its names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskChain {
    dir: PathBuf,
    writer: Option<WriterEntry>,
    sealed: Vec<SealedDelta>,
    base_kind: ParentKind,
    base_name: String,
    size: u64,
}

impl DiskChain {
    /// The chain of the writer `name` in `dir`: the writer and every sealed delta below it.
    pub fn from_writer(dir: &Path, name: &str) -> Result<Self> {
        let header = header_of(&dir.join(name))?;
        ensure!(
            !header.sealed,
            RefusedSnafu {
                reason: "the top of the chain is sealed, not a writer",
            }
        );
        let mut chain = Self::below(dir, &header)?;
        chain.writer = Some(WriterEntry {
            name: name.to_owned(),
            header,
        });
        Ok(chain)
    }

    /// The chain the sealed delta `name` in `dir` heads.
    pub fn from_head(dir: &Path, name: &str) -> Result<Self> {
        let head = sealed_delta(dir, name)?;
        let mut chain = Self::below(dir, &head.header)?;
        chain.sealed.insert(0, head);
        // A writer that stood on 31 sealed deltas is the 32nd once sealed: a chain headed by a
        // sealed file holds at most `MAX_LAYERS`.
        ensure!(
            chain.sealed.len() <= MAX_LAYERS,
            ChainFullSnafu {
                sealed: chain.sealed.len(),
            }
        );
        Ok(chain)
    }

    /// The sealed deltas below a file with `header`, walked by their names.
    fn below(dir: &Path, header: &DeltaHeader) -> Result<Self> {
        let mut sealed = Vec::new();
        let mut kind = header.parent_kind;
        let mut name = header.parent_name.clone();
        while kind == ParentKind::SealedDelta {
            check_depth(sealed.len() + 1)?;
            let delta = sealed_delta(dir, &name)?;
            ensure!(
                delta.header.size == header.size,
                RefusedSnafu {
                    reason: "a delta's parent differs in size",
                }
            );
            kind = delta.header.parent_kind;
            name = delta.header.parent_name.clone();
            sealed.push(delta);
        }
        Ok(DiskChain {
            dir: dir.to_path_buf(),
            writer: None,
            sealed,
            base_kind: kind,
            base_name: name,
            size: header.size,
        })
    }

    /// The directory the chain was walked in.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The writer at the top, if the chain was walked from one.
    pub fn writer(&self) -> Option<&WriterEntry> {
        self.writer.as_ref()
    }

    /// The sealed deltas, newest first.
    pub fn sealed(&self) -> &[SealedDelta] {
        &self.sealed
    }

    /// The newest sealed delta.
    pub fn head(&self) -> Option<&SealedDelta> {
        self.sealed.first()
    }

    /// What the base is, and its name.
    pub fn base(&self) -> (ParentKind, &str) {
        (self.base_kind, &self.base_name)
    }

    /// The chain's logical size.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The layers over the base, the writer counted.
    pub fn layers(&self) -> usize {
        self.sealed.len() + usize::from(self.writer.is_some())
    }

    /// Refuses a cut that would pass `MAX_LAYERS` layers, its writer counted: the cut seals the
    /// writer and adds a new one.
    pub fn check_room_for_cut(&self) -> Result<()> {
        if self.sealed.len() + 2 > MAX_LAYERS {
            crate::METRICS.cut_refused_full();
        }
        ensure!(
            self.sealed.len() + 2 <= MAX_LAYERS,
            ChainFullSnafu {
                sealed: self.sealed.len(),
            }
        );
        Ok(())
    }

    /// Whether a sealed delta of the chain owns a block, as data or as zeros: the disk is not its
    /// base alone. Reads the deltas' maps, newest first, up to the first that owns one.
    pub fn is_written(&self) -> Result<bool> {
        for sealed in &self.sealed {
            let map = sealed_map(&self.dir.join(&sealed.name))?;
            if map.owned().next().is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The inode of each sealed delta, newest first: what the chain's index names.
    pub fn inodes(&self) -> Vec<u64> {
        self.sealed.iter().map(|s| s.inode).collect()
    }
}

/// Refuses a chain of more than `MAX_LAYERS - 1` sealed deltas above its base.
fn check_depth(sealed: usize) -> Result<()> {
    ensure!(sealed < MAX_LAYERS, ChainFullSnafu { sealed });
    Ok(())
}

/// The blocks of `size` bytes of the file at `path` that hold data, in order and apart, found
/// with `SEEK_DATA` and `SEEK_HOLE` (the whole file where the filesystem seeks for no data): a
/// base's data, which a memory chain's run plan pays to copy and its holes do not.
pub fn data_blocks(path: &Path, size: u64) -> Result<Vec<std::ops::Range<u64>>> {
    let file = File::open(path).context(IoSnafu {
        op: "open a base",
        path,
    })?;
    let runs = agentrun_block_sys::DataExtents::collect(&file, 0..size).context(CopySnafu)?;
    let block = agentrun_cow::delta::BLOCK;
    let mut blocks: Vec<std::ops::Range<u64>> = Vec::with_capacity(runs.len());
    for run in runs {
        let first = run.start / block;
        let end = run.end.div_ceil(block);
        match blocks.last_mut() {
            Some(last) if last.end >= first => last.end = last.end.max(end),
            _ => blocks.push(first..end),
        }
    }
    Ok(blocks)
}

/// The header of the delta at `path`.
pub fn header_of(path: &Path) -> Result<DeltaHeader> {
    let file = File::open(path).context(IoSnafu {
        op: "open a delta",
        path,
    })?;
    read_header(&PositionalIo::new(file)).context(DeltaSnafu)
}

/// The ownership map of the sealed delta at `path`: which blocks it owns as data and as zeros.
pub(crate) fn sealed_map(path: &Path) -> Result<OwnershipMap> {
    Ok(OpenDelta::open(path, true)?.map)
}

/// Opens the sealed delta `name` in `dir`.
fn sealed_delta(dir: &Path, name: &str) -> Result<SealedDelta> {
    let path = dir.join(name);
    let file = File::open(&path).context(IoSnafu {
        op: "open a sealed delta",
        path: &path,
    })?;
    let meta = file.metadata().context(IoSnafu {
        op: "stat a sealed delta",
        path: &path,
    })?;
    let header = read_header(&PositionalIo::new(file.try_clone().context(IoSnafu {
        op: "duplicate a descriptor",
        path: &path,
    })?))
    .context(DeltaSnafu)?;
    ensure!(
        header.sealed,
        RefusedSnafu {
            reason: "a delta below the top of the chain is not sealed",
        }
    );
    check_length(&file, &header).context(DeltaSnafu)?;
    Ok(SealedDelta {
        name: name.to_owned(),
        device: meta.dev(),
        inode: meta.ino(),
        header,
    })
}

/// One file of a chain, open for reads, with its map.
#[derive(Debug)]
struct OpenDelta {
    path: PathBuf,
    file: File,
    header: DeltaHeader,
    map: OwnershipMap,
}

impl OpenDelta {
    fn open(path: &Path, sealed: bool) -> Result<Self> {
        let file = File::open(path).context(IoSnafu {
            op: "open a delta",
            path,
        })?;
        let io = PositionalIo::new(file.try_clone().context(IoSnafu {
            op: "duplicate a descriptor",
            path,
        })?);
        let header = read_header(&io).context(DeltaSnafu)?;
        let map = if sealed {
            load_sealed_map(&file, &io, &header).context(DeltaSnafu)?
        } else {
            rebuild_writer_map(&file, &io, &header).context(DeltaSnafu)?
        };
        Ok(OpenDelta {
            path: path.to_path_buf(),
            file,
            header,
            map,
        })
    }
}

/// A reader of a chain's blocks through its files: what the chain's disk holds. A writer no
/// engine holds is read through the map its allocation and recorded zeros rebuild.
#[derive(Debug)]
pub struct ChainReader {
    layers: Vec<OpenDelta>,
    base: File,
    base_path: PathBuf,
    size: u64,
}

impl ChainReader {
    /// A reader of `chain`, whose base is at `base`: a raw file, or the served device its
    /// descriptor binds, which is checked to be that one.
    pub fn open(chain: &DiskChain, base: &Path) -> Result<Self> {
        let mut layers = Vec::new();
        if let Some(writer) = chain.writer() {
            layers.push(OpenDelta::open(&chain.dir().join(&writer.name), false)?);
        }
        for sealed in chain.sealed() {
            layers.push(OpenDelta::open(&chain.dir().join(&sealed.name), true)?);
        }
        let base_path = base.to_path_buf();
        let base = File::open(base).context(IoSnafu {
            op: "open the base",
            path: base,
        })?;
        if let (ParentKind::DeviceDescriptor, name) = chain.base() {
            crate::device::check_bound(chain.dir(), name, &base)?;
        }
        Ok(ChainReader {
            layers,
            base,
            base_path,
            size: chain.size(),
        })
    }

    /// The disk's size.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Fills `out` (4096 bytes) with block `block`.
    pub fn read_block(&self, block: u64, out: &mut [u8]) -> Result<()> {
        for layer in &self.layers {
            match layer.map.get(block) {
                Some(Ownership::Inherit) => continue,
                Some(Ownership::Zero) => {
                    out.fill(0);
                    return Ok(());
                }
                Some(Ownership::Data) => {
                    ensure!(
                        layer.header.part_kind == PartKind::Payload,
                        RefusedSnafu {
                            reason: "a remote part's descriptor holds no payload: its device serves the block",
                        }
                    );
                    let at = layer.header.payload_offset() + block * BLOCK;
                    return read_exact(&layer.file, out, at).context(IoSnafu {
                        op: "read a sealed delta",
                        path: &layer.path,
                    });
                }
                None => {
                    return RefusedSnafu {
                        reason: "the block is past the chain's end",
                    }
                    .fail();
                }
            }
        }
        read_exact(&self.base, out, block * BLOCK).context(IoSnafu {
            op: "read the base",
            path: &self.base_path,
        })
    }

    /// Reads `buf.len()` bytes at `offset`, both multiples of 4096.
    pub fn read(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        ensure!(
            offset.is_multiple_of(BLOCK) && (buf.len() as u64).is_multiple_of(BLOCK),
            RefusedSnafu {
                reason: "a chain read is of whole blocks",
            }
        );
        for (i, chunk) in buf.chunks_exact_mut(BLOCK as usize).enumerate() {
            self.read_block(offset / BLOCK + i as u64, chunk)?;
        }
        Ok(())
    }

    /// The owned blocks of the layer at `position` (newest first, the writer counted).
    pub fn map(&self, position: usize) -> Option<&OwnershipMap> {
        self.layers.get(position).map(|l| &l.map)
    }
}

/// Reads all of `buf` at `offset`; past the file's end reads as zero.
pub(crate) fn read_exact(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<()> {
    let mut done = 0;
    while done < buf.len() {
        let n = match file.read_at(&mut buf[done..], offset + done as u64) {
            Ok(n) => n,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if n == 0 {
            buf[done..].fill(0);
            break;
        }
        done += n;
    }
    Ok(())
}

#[cfg(test)]
#[path = "chain.test.rs"]
mod tests;
