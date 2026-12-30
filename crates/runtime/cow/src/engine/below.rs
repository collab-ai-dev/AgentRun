//! What lies below a writer: the sealed deltas it stands on, the chain index of its parent, and
//! the base, and the owner of each block among them.
//!
//! An attach maps the index and reads its header and CRC table only. The owners are read from the
//! mapping, so every VM over one chain shares the page cache's one copy of them. An owner page is
//! read through the engine's own I/O and checked the first time a lookup reaches it: a page that
//! cannot be read or whose CRC does not match fails only the requests that reach it. A switch
//! keeps the index: the owners of the writers its switches sealed live in sparse owner pages above
//! it, holding only the pages those writers wrote.

use std::fs::File;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use snafu::{OptionExt, ResultExt, ensure};

use super::error::{
    BlockSnafu, ChainFullSnafu, FileSnafu, FormatSnafu, IndexSnafu, IoSnafu, PathIoSnafu, Result,
};
use super::io::{FileIo, FileRole, IoFactory};
use super::live::LiveMap;
use super::mapping::Mapping;
use crate::chain_index::{INDEX_PAGE, IndexHeader, OWNER_ZERO, Owner};
use crate::delta::{
    BLOCK, MAP_PAGE, MAX_LAYERS, Ownership, Packing, ParentKind, PartKind, check_chain_depth,
    part_device_name,
};
use crate::device::{DEVICE_HEADER, DeviceDescriptor, MAX_DEVICE_NAME};
use crate::file::{check_length, load_sealed_map, read_full, read_header};

/// A sealed delta the writer stands on.
#[derive(Debug)]
pub(crate) struct Layer {
    /// What its blocks read from: its file, or a remote part's device.
    pub(crate) io: Arc<dyn FileIo>,
    pub(crate) payload_offset: u64,
    pub(crate) inode: u64,
    pub(crate) name: String,
    /// A remote part's packing on its device, which `io` reads: none for a layer that holds its
    /// payload.
    pub(crate) packing: Option<Packing>,
}

impl Layer {
    /// The offset of disk offset `at` in what `io` reads: within the payload, or at the block's
    /// place on a part's device. A run of the layer's blocks lies in one packed range.
    pub(crate) fn offset_of(&self, at: u64) -> Result<u64> {
        match &self.packing {
            None => Ok(self.payload_offset + at),
            Some(packing) => {
                let block = packing.device_block(at / BLOCK).context(FileSnafu {
                    reason: "a remote part's device does not hold a block its map owns",
                })?;
                Ok(block * BLOCK + at % BLOCK)
            }
        }
    }
}

/// Where a block that the writer does not own reads from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// Zero.
    Zero,
    /// The sealed delta at this position, newest first.
    Layer(usize),
    /// The base.
    Base,
}

/// A chain index, its owner pages checked one at a time. The file never changes: an index is
/// written under another name and renamed.
#[derive(Debug)]
pub(crate) struct LazyIndex {
    header: IndexHeader,
    io: Arc<dyn FileIo>,
    mapping: Mapping,
    /// One bit per owner page that was read and checked.
    checked: Box<[AtomicU64]>,
}

impl LazyIndex {
    /// Attaches the index `file`, `file_length` bytes, which `factory` wraps: its header and its
    /// CRC table, no owner page.
    pub(crate) fn attach(file: File, file_length: u64, factory: &dyn IoFactory) -> Result<Self> {
        ensure!(
            file_length >= INDEX_PAGE,
            IndexSnafu {
                reason: "the index is shorter than its header",
            }
        );
        let mapping = Mapping::of(&file, file_length).context(IoSnafu {
            op: "map the chain index",
        })?;
        let io = factory.wrap(file, FileRole::Index);
        let mut bytes = vec![0u8; INDEX_PAGE as usize];
        read_full(io.as_ref(), &mut bytes, 0, "read the chain index header")?;
        let mut header = IndexHeader::decode(&bytes).context(FormatSnafu)?;
        let layout = header.layout();
        ensure!(
            file_length == layout.file_length,
            IndexSnafu {
                reason: "the index's length is not the one its size makes it",
            }
        );
        let mut crcs = vec![0u8; layout.crc_len as usize];
        read_full(
            io.as_ref(),
            &mut crcs,
            INDEX_PAGE,
            "read the chain index CRCs",
        )?;
        header
            .attach_crcs(&crcs, file_length)
            .context(FormatSnafu)?;
        let checked = (0..layout.owner_pages.div_ceil(64))
            .map(|_| AtomicU64::new(0))
            .collect();
        Ok(LazyIndex {
            header,
            io,
            mapping,
            checked,
        })
    }

    pub(crate) fn header(&self) -> &IndexHeader {
        &self.header
    }

    /// The owner of `block` in the index's chain, and the end of the run of it from there within
    /// the block's owner page, at most `limit`.
    pub(crate) fn run(&self, block: u64, limit: u64) -> Result<(Owner, u64)> {
        self.header.check_block(block).context(FormatSnafu)?;
        let page = block / INDEX_PAGE;
        let limit = limit.min((page + 1) * INDEX_PAGE);
        if !self.header.page_holds_owners(page) {
            return Ok((Owner::Base, limit));
        }
        let (word, bit) = (&self.checked[(page / 64) as usize], 1u64 << (page % 64));
        if word.load(Ordering::Relaxed) & bit == 0 {
            let mut owners = [0u8; INDEX_PAGE as usize];
            read_full(
                self.io.as_ref(),
                &mut owners,
                self.header.page_offset(page),
                "read a chain index page",
            )?;
            self.header.check_page(page, &owners).context(FormatSnafu)?;
            // A race only reads the page twice.
            word.fetch_or(bit, Ordering::Relaxed);
        }
        let at = self.header.page_offset(page) + block % INDEX_PAGE;
        let (owner, end) = self
            .mapping
            .run(at, at + (limit - block))
            .context(IndexSnafu {
                reason: "an owner lies past the index",
            })?;
        let owner = self.header.owner_of(block, owner).context(FormatSnafu)?;
        Ok((owner, block + (end - at)))
    }
}

/// The chain below a writer.
#[derive(Debug)]
pub(crate) struct Below {
    /// Per owner page, the owners of the writers sealed by switches since the index: 0 leaves
    /// the block to the index, 255 is an owned zero, and `j` is the writer sealed by the
    /// `j`-th switch, which is the layer at position `shift - j`.
    upper: Vec<Option<Arc<[u8]>>>,
    shift: u8,
    index: Option<Arc<LazyIndex>>,
    /// Newest first: the writers sealed by switches, then the index's files.
    layers: Vec<Arc<Layer>>,
    base: Arc<dyn FileIo>,
    base_id: FileId,
}

/// A file by its filesystem and inode, or a block device by its number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FileId {
    filesystem: u64,
    inode: u64,
    device: u64,
}

impl FileId {
    fn of(file: &File, path: &Path) -> Result<Self> {
        let meta = file.metadata().context(PathIoSnafu {
            op: "stat the base",
            path,
        })?;
        Ok(if meta.file_type().is_block_device() {
            FileId {
                device: meta.rdev(),
                ..FileId::default()
            }
        } else {
            FileId {
                filesystem: meta.dev(),
                inode: meta.ino(),
                device: 0,
            }
        })
    }
}

impl Below {
    /// Whether this chain and `other` end at the same base.
    pub(crate) fn has_base_of(&self, other: &Below) -> bool {
        self.base_id == other.base_id
    }

    /// The sealed deltas, newest first.
    pub(crate) fn layers(&self) -> &[Arc<Layer>] {
        &self.layers
    }

    /// The base.
    pub(crate) fn base(&self) -> &Arc<dyn FileIo> {
        &self.base
    }

    /// Where `block` reads from, and the end of the run from there that reads from the same place,
    /// at most `limit`. An owner page that no writer and no index holds is one step. The next block
    /// may read from the same place at the end of an owner page.
    pub(crate) fn run(&self, block: u64, limit: u64) -> Result<(Source, u64)> {
        let mut limit = limit.min((block / INDEX_PAGE + 1) * INDEX_PAGE);
        if let Some(Some(upper)) = self.upper.get((block / INDEX_PAGE) as usize) {
            let first = (block % INDEX_PAGE) as usize;
            let same = same_bytes(&upper[first..first + (limit - block) as usize]);
            limit = block + same as u64;
            match upper[first] {
                0 => {}
                OWNER_ZERO => return Ok((Source::Zero, limit)),
                j => {
                    let at = usize::from(self.shift).checked_sub(usize::from(j));
                    return match at {
                        Some(at) if at < self.layers.len() => Ok((Source::Layer(at), limit)),
                        _ => IndexSnafu {
                            reason: "an owner above the index is past the chain",
                        }
                        .fail(),
                    };
                }
            }
        }
        let Some(index) = &self.index else {
            return Ok((Source::Base, limit));
        };
        let (owner, end) = index.run(block, limit)?;
        let source = match owner {
            Owner::Base => Source::Base,
            Owner::Zero => Source::Zero,
            Owner::Layer(k) => {
                let at = usize::from(self.shift) + usize::from(k) - 1;
                ensure!(
                    at < self.layers.len(),
                    IndexSnafu {
                        reason: "an owner of the index is past the chain",
                    }
                );
                Source::Layer(at)
            }
        };
        Ok((source, end))
    }

    /// The view after a switch that seals the writer `sealed` with the live map `map` and
    /// stands on it and on everything below it as before. Only the owner pages the writer wrote
    /// are new.
    pub(crate) fn over_sealed_writer(&self, sealed: Arc<Layer>, map: &LiveMap) -> Result<Below> {
        ensure!(
            self.layers.len() < MAX_LAYERS - 1,
            ChainFullSnafu {
                sealed: self.layers.len(),
            }
        );
        let shift = self.shift + 1;
        let mut upper = self.upper.clone();
        let pages = map.blocks().div_ceil(INDEX_PAGE) as usize;
        upper.resize(pages, None);
        let mut bytes = vec![0u8; MAP_PAGE as usize];
        for page in map.owned_pages() {
            let mut owners: Vec<u8> = match &upper[page as usize] {
                Some(old) => old.to_vec(),
                None => vec![0; INDEX_PAGE as usize],
            };
            map.page_bytes(page, &mut bytes);
            for (owner, byte) in owners.iter_mut().zip(&bytes) {
                match Ownership::from_byte(*byte) {
                    Some(Ownership::Data) => *owner = shift,
                    Some(Ownership::Zero) => *owner = OWNER_ZERO,
                    _ => {}
                }
            }
            upper[page as usize] = Some(owners.into());
        }
        let mut layers = Vec::with_capacity(self.layers.len() + 1);
        layers.push(sealed);
        layers.extend(self.layers.iter().cloned());
        Ok(Below {
            upper,
            shift,
            index: self.index.clone(),
            layers,
            base: self.base.clone(),
            base_id: self.base_id,
        })
    }
}

/// How many of `bytes`, from the first on, equal the first; eight are compared at a time.
fn same_bytes(bytes: &[u8]) -> usize {
    let Some(first) = bytes.first() else {
        return 0;
    };
    let whole = [*first; 8];
    let words = bytes
        .chunks_exact(8)
        .take_while(|chunk| **chunk == whole)
        .count()
        * 8;
    words
        + bytes[words..]
            .iter()
            .take_while(|byte| *byte == first)
            .count()
}

/// Walks the chain below a writer whose parent is `kind` `name` in `dir`, by the names its
/// headers give, and attaches the chain index beside the newest sealed delta, which must name
/// the walked files by inode, in order.
pub(crate) fn attach_below(
    dir: &Path,
    kind: ParentKind,
    name: &str,
    size: u64,
    factory: &dyn IoFactory,
) -> Result<Below> {
    let mut layers: Vec<Arc<Layer>> = Vec::new();
    let mut kind = kind;
    let mut name = name.to_owned();
    let mut parts = 0;
    while kind == ParentKind::SealedDelta {
        check_chain_depth(layers.len() + 1).context(FormatSnafu)?;
        let path = dir.join(&name);
        let file = File::open(&path).context(PathIoSnafu {
            op: "open a sealed delta",
            path: &path,
        })?;
        let inode = file
            .metadata()
            .context(PathIoSnafu {
                op: "stat a sealed delta",
                path: &path,
            })?
            .ino();
        let io = factory.wrap(clone(&file, &path)?, FileRole::Layer);
        let header = read_header(io.as_ref())?;
        ensure!(
            header.sealed,
            FileSnafu {
                reason: "a delta of the chain below the writer is not sealed",
            }
        );
        header.check_parent_size(size).context(FormatSnafu)?;
        check_length(&file, &header)?;
        // A remote part's descriptor holds no payload: its blocks read from the part's device,
        // linked beside the chain, at their places in the part's packing.
        let (io, packing) = match header.part_kind {
            PartKind::Payload => (io, None),
            PartKind::RemoteDescriptor => {
                let packing = Packing::of(&load_sealed_map(&file, io.as_ref(), &header)?);
                let device_path = dir.join(part_device_name(parts));
                parts += 1;
                let device = File::open(&device_path).context(PathIoSnafu {
                    op: "open a remote part's device",
                    path: &device_path,
                })?;
                (factory.wrap(device, FileRole::Layer), Some(packing))
            }
        };
        layers.push(Arc::new(Layer {
            io,
            payload_offset: header.payload_offset(),
            inode,
            name: name.clone(),
            packing,
        }));
        kind = header.parent_kind;
        name = header.parent_name;
    }
    let (base, base_id) = open_base(dir, kind, &name, size, factory)?;
    let index = match layers.first() {
        None => None,
        Some(newest) => {
            let index = open_index(dir, &newest.name, factory)?;
            let header = index.header();
            ensure!(
                header.size() == size,
                IndexSnafu {
                    reason: "the index's size differs from the chain's",
                }
            );
            let walked: Vec<u64> = layers.iter().map(|l| l.inode).collect();
            ensure!(
                header.inodes() == walked.as_slice(),
                IndexSnafu {
                    reason: "the index does not name the files its directory's chain walks to",
                }
            );
            Some(Arc::new(index))
        }
    };
    Ok(Below {
        upper: Vec::new(),
        shift: 0,
        index,
        layers,
        base,
        base_id,
    })
}

/// Opens `<name>.index` in `dir`.
fn open_index(dir: &Path, name: &str, factory: &dyn IoFactory) -> Result<LazyIndex> {
    let path = dir.join(format!("{name}.index"));
    let file = File::open(&path).context(PathIoSnafu {
        op: "open the chain index",
        path: &path,
    })?;
    let length = file
        .metadata()
        .context(PathIoSnafu {
            op: "stat the chain index",
            path: &path,
        })?
        .len();
    LazyIndex::attach(file, length, factory)
}

/// Opens the base: a raw file exactly the disk's size, or the read-only device a descriptor
/// names, checked to be that exact incarnation.
fn open_base(
    dir: &Path,
    kind: ParentKind,
    name: &str,
    size: u64,
    factory: &dyn IoFactory,
) -> Result<(Arc<dyn FileIo>, FileId)> {
    let path = dir.join(name);
    match kind {
        ParentKind::RawFile => {
            let file = File::open(&path).context(PathIoSnafu {
                op: "open the base",
                path: &path,
            })?;
            let length = file
                .metadata()
                .context(PathIoSnafu {
                    op: "stat the base",
                    path: &path,
                })?
                .len();
            ensure!(
                length == size,
                FileSnafu {
                    reason: "the raw base is not exactly the disk's size",
                }
            );
            let id = FileId::of(&file, &path)?;
            Ok((factory.wrap(file, FileRole::Base), id))
        }
        ParentKind::DeviceDescriptor => {
            let descriptor = read_descriptor(&path, factory)?;
            ensure!(
                descriptor.size == size,
                FileSnafu {
                    reason: "the device descriptor's size differs from the disk's",
                }
            );
            let device_path = dir.join(&descriptor.name);
            let device = File::open(&device_path).context(PathIoSnafu {
                op: "open the device base",
                path: &device_path,
            })?;
            let identity = agentrun_block_sys::BlockIdentity::read(&device).context(BlockSnafu)?;
            identity
                .verify(&agentrun_block_sys::ExpectedDevice {
                    device_number: descriptor.device_number,
                    size: descriptor.size,
                    disk_sequence: descriptor.disk_sequence,
                })
                .context(BlockSnafu)?;
            let id = FileId::of(&device, &device_path)?;
            Ok((factory.wrap(device, FileRole::Base), id))
        }
        ParentKind::SealedDelta => FileSnafu {
            reason: "a sealed delta is not a base",
        }
        .fail(),
    }
}

/// Reads a device descriptor's fixed header and name, never its metadata, through the engine's
/// own I/O: a switch that stands on the chain's names again reads it on the thread of a queue,
/// whose system call filter names the ring's calls and no positional read.
fn read_descriptor(path: &Path, factory: &dyn IoFactory) -> Result<DeviceDescriptor> {
    let file = File::open(path).context(PathIoSnafu {
        op: "open the device descriptor",
        path,
    })?;
    let file = factory.wrap(file, FileRole::Layer);
    let mut bytes = vec![0u8; DEVICE_HEADER + MAX_DEVICE_NAME];
    let mut read = 0;
    while read < bytes.len() {
        let n = file
            .read_at(&mut bytes[read..], read as u64)
            .context(PathIoSnafu {
                op: "read the device descriptor",
                path,
            })?;
        if n == 0 {
            break;
        }
        read += n;
    }
    bytes.truncate(read);
    DeviceDescriptor::decode(&bytes).context(FormatSnafu)
}

/// A second descriptor of `file`.
pub(crate) fn clone(file: &File, path: &Path) -> Result<File> {
    file.try_clone().context(PathIoSnafu {
        op: "duplicate a descriptor",
        path,
    })
}

#[cfg(test)]
#[path = "below.test.rs"]
mod tests;
