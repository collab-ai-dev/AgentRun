//! Reading an EROFS image: its superblock, inodes, attributes, directories and data.
//!
//! Every read is bounds-checked against the image. Only uncompressed layouts are read (flat
//! plain, flat inline, chunk-based); a compressed layout, the long attribute-name prefixes or
//! the 48-bit layout refuse the image.

use std::any::Any;
use std::collections::HashSet;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use agentrun_error::{BoxError, ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_layer_codec::ByteSource;
use snafu::{Location, ResultExt, Snafu};

use super::{
    ACCEPTED_INCOMPAT, CHUNK_FORMAT_BLKBITS_MASK, CHUNK_FORMAT_INDEXES, CHUNK_INDEX_BYTES,
    COMPACT_INODE_BYTES, COMPAT_SB_CHKSUM, DEVICE_SLOT_BYTES, DIRENT_BYTES, DeviceSlot,
    EXTENDED_INODE_BYTES, LAYOUT_CHUNK_BASED, LAYOUT_FLAT_INLINE, LAYOUT_FLAT_PLAIN,
    MAX_NAME_BYTES, NULL_ADDR, SLOT_BYTES, SUPER_BYTES, SUPER_OFFSET, Superblock, join_xattr_name,
    le16, le32, le64, superblock_checksum,
};
use crate::error::{IoSnafu, Result, SourceSnafu, bad_erofs};
use crate::tree::{S_IFDIR, S_IFLNK, S_IFMT, S_IFREG};

/// The largest directory read.
const MAX_DIR_BYTES: u64 = 256 << 20;
/// The largest attribute body read.
const MAX_XATTR_BYTES: u64 = 256 << 10;
/// The most inodes a walk visits.
const MAX_WALK: u64 = 16 << 20;

/// A local file read at offsets.
#[derive(Debug)]
pub struct FileSource {
    file: File,
    len: u64,
    path: PathBuf,
}

impl FileSource {
    /// Opens `path` for reads.
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path).context(IoSnafu {
            action: "open",
            path,
        })?;
        let len = file
            .metadata()
            .context(IoSnafu {
                action: "stat",
                path,
            })?
            .len();
        Ok(FileSource {
            file,
            len,
            path: path.to_path_buf(),
        })
    }

    /// The file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl ByteSource for FileSource {
    type Error = FileSourceError;

    fn len(&self) -> u64 {
        self.len
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), FileSourceError> {
        if offset
            .checked_add(buf.len() as u64)
            .is_none_or(|end| end > self.len)
        {
            return PastEndSnafu {
                offset,
                length: buf.len() as u64,
                size: self.len,
            }
            .fail();
        }
        self.file
            .read_exact_at(buf, offset)
            .context(ReadFileSnafu { path: &self.path })
    }
}

/// The error of a [`FileSource`] read.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum FileSourceError {
    #[snafu(display("cannot read `{}`", path.display()))]
    ReadFile {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a read of {length} bytes at {offset} passes the end of {size} bytes"))]
    PastEnd {
        offset: u64,
        length: u64,
        size: u64,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for FileSourceError {
    fn status_code(&self) -> StatusCode {
        match self {
            FileSourceError::ReadFile { .. } => StatusCode::Internal(InternalCode::BackingFailed),
            FileSourceError::PastEnd { .. } => {
                StatusCode::Internal(InternalCode::ArtifactUnavailable)
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// An inode as the image stores it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inode {
    /// Its node ID.
    pub nid: u64,
    /// Whether it is the 64-byte form.
    pub extended: bool,
    /// Its data layout.
    pub layout: u8,
    /// Its attribute count field.
    pub xattr_icount: u16,
    /// Its mode, type bits included.
    pub mode: u16,
    /// Its link count.
    pub nlink: u32,
    /// Its size.
    pub size: u64,
    /// The union field: a block address, a device number or a chunk format.
    pub raw: u32,
    /// Its 32-bit inode number.
    pub ino: u32,
    /// Its owner.
    pub uid: u32,
    /// Its group.
    pub gid: u32,
    /// Its modification time.
    pub mtime: i64,
    /// Its nanoseconds.
    pub mtime_nsec: u32,
    /// Where it starts in the image.
    pub offset: u64,
}

impl Inode {
    /// The inode's own bytes.
    pub fn inode_bytes(&self) -> u64 {
        if self.extended {
            EXTENDED_INODE_BYTES
        } else {
            COMPACT_INODE_BYTES
        }
    }

    /// The bytes of its inline attribute body.
    pub fn xattr_bytes(&self) -> u64 {
        if self.xattr_icount == 0 {
            0
        } else {
            12 + 4 * (u64::from(self.xattr_icount) - 1)
        }
    }

    /// Where its attributes end: a tail or chunk indexes follow.
    pub fn body_end(&self) -> u64 {
        self.offset + self.inode_bytes() + self.xattr_bytes()
    }

    /// Whether it is a directory.
    pub fn is_dir(&self) -> bool {
        self.mode & S_IFMT == S_IFDIR
    }

    /// Whether it is a regular file.
    pub fn is_file(&self) -> bool {
        self.mode & S_IFMT == S_IFREG
    }

    /// Whether it is a symbolic link.
    pub fn is_symlink(&self) -> bool {
        self.mode & S_IFMT == S_IFLNK
    }
}

/// One directory entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirEntry {
    /// The name.
    pub name: Vec<u8>,
    /// The node ID.
    pub nid: u64,
    /// The file type.
    pub file_type: u8,
}

/// One chunk of a chunk-based file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkMapping {
    /// The chunk's first byte in the file.
    pub logical: u64,
    /// The chunk's bytes in the file.
    pub length: u64,
    /// The device: 0 for the image itself, `i` for the `i`th entry of its device table.
    pub device: u16,
    /// The first block, or `None` for a hole.
    pub blkaddr: Option<u32>,
}

/// Where an inode's data is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InodeData {
    /// Plain blocks from `blkaddr` (`None` for no data).
    Plain { blkaddr: Option<u32> },
    /// Plain blocks from `blkaddr` and a tail of `tail` bytes at `tail_at`.
    Inline {
        blkaddr: Option<u32>,
        tail_at: u64,
        tail: u64,
    },
    /// Chunks.
    Chunks(Vec<ChunkMapping>),
}

/// An EROFS image read through a byte source.
#[derive(Debug)]
pub struct ErofsImage<S> {
    source: S,
    sb: Superblock,
}

impl<S: ByteSource> ErofsImage<S> {
    /// Opens an image: reads and checks its superblock (magic, block size, checksum and the
    /// incompatible features a reader accepts).
    pub fn open(source: S) -> Result<Self> {
        let mut raw = [0u8; SUPER_BYTES];
        read_source(&source, SUPER_OFFSET, &mut raw)?;
        let sb = Superblock::decode(&raw)?;
        if sb.feature_incompat & !ACCEPTED_INCOMPAT != 0 {
            return bad_erofs(format!(
                "incompatible features {:#x} past what a reader accepts",
                sb.feature_incompat & !ACCEPTED_INCOMPAT
            ));
        }
        if sb.xattr_prefix_count != 0 {
            return bad_erofs("long attribute-name prefixes");
        }
        if sb.dirblkbits != 0 {
            return bad_erofs("directory blocks larger than the block size");
        }
        let image = ErofsImage { source, sb };
        let block = image.sb.block_size();
        if image.sb.feature_compat & COMPAT_SB_CHKSUM != 0
            && block > SUPER_OFFSET + SUPER_BYTES as u64
        {
            let mut first = vec![0u8; block as usize];
            image.read(0, &mut first)?;
            let crc = superblock_checksum(&first);
            if crc != image.sb.checksum {
                return bad_erofs(format!(
                    "superblock checksum {crc:#010x}, not the stored {:#010x}",
                    image.sb.checksum
                ));
            }
        }
        if u64::from(image.sb.blocks) * block > image.source.len() {
            return bad_erofs("more blocks than the image holds");
        }
        Ok(image)
    }

    /// The superblock.
    pub fn superblock(&self) -> &Superblock {
        &self.sb
    }

    /// The byte source.
    pub fn source(&self) -> &S {
        &self.source
    }

    /// The block size.
    pub fn block_size(&self) -> u64 {
        self.sb.block_size()
    }

    fn read(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        read_source(&self.source, offset, buf)
    }

    /// The device table.
    pub fn devices(&self) -> Result<Vec<DeviceSlot>> {
        let mut out = Vec::with_capacity(usize::from(self.sb.extra_devices));
        let base = u64::from(self.sb.devt_slotoff) * DEVICE_SLOT_BYTES;
        for i in 0..u64::from(self.sb.extra_devices) {
            let mut raw = [0u8; DEVICE_SLOT_BYTES as usize];
            self.read(base + i * DEVICE_SLOT_BYTES, &mut raw)?;
            out.push(DeviceSlot::decode(&raw)?);
        }
        Ok(out)
    }

    /// The root directory's inode.
    pub fn root(&self) -> Result<Inode> {
        let root = self.inode(u64::from(self.sb.root_nid))?;
        if !root.is_dir() {
            return bad_erofs("a root that is not a directory");
        }
        Ok(root)
    }

    /// The inode `nid`.
    pub fn inode(&self, nid: u64) -> Result<Inode> {
        let Some(offset) = nid
            .checked_mul(SLOT_BYTES)
            .and_then(|o| o.checked_add(u64::from(self.sb.meta_blkaddr) * self.block_size()))
        else {
            return bad_erofs(format!("node {nid} past the image"));
        };
        let mut raw = [0u8; EXTENDED_INODE_BYTES as usize];
        self.read(offset, &mut raw[..COMPACT_INODE_BYTES as usize])?;
        let format = le16(&raw, 0);
        if format & !0x1f != 0 {
            return bad_erofs(format!("node {nid} has inode format {format:#x}"));
        }
        let extended = format & 1 != 0;
        let layout = ((format >> 1) & 0x7) as u8;
        if !matches!(
            layout,
            LAYOUT_FLAT_PLAIN | LAYOUT_FLAT_INLINE | LAYOUT_CHUNK_BASED
        ) {
            return bad_erofs(format!("node {nid} has data layout {layout}"));
        }
        let inode = if extended {
            self.read(offset, &mut raw)?;
            Inode {
                nid,
                extended,
                layout,
                xattr_icount: le16(&raw, 2),
                mode: le16(&raw, 4),
                nlink: le32(&raw, 44),
                size: le64(&raw, 8),
                raw: le32(&raw, 16),
                ino: le32(&raw, 20),
                uid: le32(&raw, 24),
                gid: le32(&raw, 28),
                mtime: le64(&raw, 32) as i64,
                mtime_nsec: le32(&raw, 40),
                offset,
            }
        } else {
            let nlink = if format & 0x10 != 0 {
                1
            } else {
                u32::from(le16(&raw, 6))
            };
            Inode {
                nid,
                extended,
                layout,
                xattr_icount: le16(&raw, 2),
                mode: le16(&raw, 4),
                nlink,
                size: u64::from(le32(&raw, 8)),
                raw: le32(&raw, 16),
                ino: le32(&raw, 20),
                uid: u32::from(le16(&raw, 24)),
                gid: u32::from(le16(&raw, 26)),
                mtime: (self.sb.build_time as i64).wrapping_add(i64::from(le32(&raw, 12))),
                mtime_nsec: self.sb.build_time_nsec,
                offset,
            }
        };
        Ok(inode)
    }

    /// The inode's extended attributes by full name, shared ones first.
    pub fn xattrs(&self, inode: &Inode) -> Result<Vec<Xattr>> {
        let len = inode.xattr_bytes();
        if len == 0 {
            return Ok(Vec::new());
        }
        if len > MAX_XATTR_BYTES {
            return bad_erofs("an attribute body past its bound");
        }
        let mut body = vec![0u8; len as usize];
        self.read(inode.offset + inode.inode_bytes(), &mut body)?;
        let shared = usize::from(body[4]);
        let inline_at = 12 + 4 * shared;
        if inline_at > body.len() {
            return bad_erofs("more shared attributes than the body holds");
        }
        let mut out = Vec::new();
        for i in 0..shared {
            let id = u64::from(le32(&body, 12 + 4 * i));
            let at = u64::from(self.sb.xattr_blkaddr) * self.block_size() + id * 4;
            let mut head = [0u8; 4];
            self.read(at, &mut head)?;
            let total = 4 + usize::from(head[0]) + usize::from(le16(&head, 2));
            let mut entry = vec![0u8; total];
            self.read(at, &mut entry)?;
            out.push(parse_entry(&entry)?.0);
        }
        let mut pos = inline_at;
        while pos + 4 <= body.len() {
            let ((name, value), used) = parse_entry(&body[pos..])?;
            out.push((name, value));
            pos += used;
        }
        Ok(out)
    }

    /// Where the inode's data is.
    pub fn data(&self, inode: &Inode) -> Result<InodeData> {
        let block = self.block_size();
        let blkaddr = (inode.raw != NULL_ADDR).then_some(inode.raw);
        match inode.layout {
            LAYOUT_FLAT_PLAIN => {
                if inode.size > 0 && blkaddr.is_none() {
                    return bad_erofs(format!("node {} has data and no block", inode.nid));
                }
                Ok(InodeData::Plain {
                    blkaddr: blkaddr.filter(|_| inode.size > 0),
                })
            }
            LAYOUT_FLAT_INLINE => {
                let blocks = inode.size.div_ceil(block);
                let full = blocks.saturating_sub(1);
                let tail = inode.size - full * block;
                let tail_at = inode.body_end();
                if tail_at % block + tail > block {
                    return bad_erofs(format!("node {}'s tail crosses a block", inode.nid));
                }
                if full > 0 && blkaddr.is_none() {
                    return bad_erofs(format!("node {} has blocks and no address", inode.nid));
                }
                Ok(InodeData::Inline {
                    blkaddr: blkaddr.filter(|_| full > 0),
                    tail_at,
                    tail,
                })
            }
            _ => self.chunks(inode).map(InodeData::Chunks),
        }
    }

    fn chunks(&self, inode: &Inode) -> Result<Vec<ChunkMapping>> {
        let format = inode.raw as u16;
        if inode.raw >> 16 != 0 || format & !(CHUNK_FORMAT_INDEXES | CHUNK_FORMAT_BLKBITS_MASK) != 0
        {
            return bad_erofs(format!(
                "node {} has chunk format {:#x}",
                inode.nid, inode.raw
            ));
        }
        let bits = u32::from(self.sb.blkszbits) + u32::from(format & CHUNK_FORMAT_BLKBITS_MASK);
        let chunk = 1u64 << bits;
        let count = inode.size.div_ceil(chunk);
        let indexes = format & CHUNK_FORMAT_INDEXES != 0;
        let unit = if indexes { CHUNK_INDEX_BYTES } else { 4 };
        if count > MAX_WALK {
            return bad_erofs("more chunks than a reader maps");
        }
        let start = inode.body_end().next_multiple_of(unit);
        let mut raw = vec![0u8; (count * unit) as usize];
        self.read(start, &mut raw)?;
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            let at = (i * unit) as usize;
            let (device, address) = if indexes {
                if le16(&raw, at) != 0 {
                    return bad_erofs("a chunk index of the 48-bit layout");
                }
                (le16(&raw, at + 2), le32(&raw, at + 4))
            } else {
                (0, le32(&raw, at))
            };
            if device > self.sb.extra_devices {
                return bad_erofs(format!("a chunk on device {device}, past the table"));
            }
            let logical = i * chunk;
            out.push(ChunkMapping {
                logical,
                length: chunk.min(inode.size - logical),
                device,
                blkaddr: (address != NULL_ADDR).then_some(address),
            });
        }
        Ok(out)
    }

    /// Reads `buf.len()` bytes of the inode's data at `offset`; data on another device
    /// refuses the read.
    pub fn read_data(&self, inode: &Inode, offset: u64, buf: &mut [u8]) -> Result<()> {
        self.read_mapped::<S>(&[], inode, &self.data(inode)?, offset, buf)
    }

    /// Reads `buf.len()` bytes at `offset` of the inode whose data is where `data` says; what is on
    /// the `i`th device of the table comes from `devices[i - 1]`.
    pub fn read_mapped<D: ByteSource>(
        &self,
        devices: &[D],
        inode: &Inode,
        data: &InodeData,
        offset: u64,
        buf: &mut [u8],
    ) -> Result<()> {
        if offset
            .checked_add(buf.len() as u64)
            .is_none_or(|end| end > inode.size)
        {
            return bad_erofs(format!("a read past node {}'s data", inode.nid));
        }
        let block = self.block_size();
        match data {
            InodeData::Plain { blkaddr } => {
                if buf.is_empty() {
                    return Ok(());
                }
                let Some(blkaddr) = *blkaddr else {
                    return bad_erofs("data with no block");
                };
                self.read(past(u64::from(blkaddr) * block, offset), buf)
            }
            InodeData::Inline {
                blkaddr,
                tail_at,
                tail,
            } => {
                let full = inode.size - tail;
                let mut done = 0usize;
                if offset < full {
                    let n = (full - offset).min(buf.len() as u64) as usize;
                    let Some(blkaddr) = *blkaddr else {
                        return bad_erofs("data with no block");
                    };
                    self.read(past(u64::from(blkaddr) * block, offset), &mut buf[..n])?;
                    done = n;
                }
                if done < buf.len() {
                    let at = offset + done as u64 - full;
                    self.read(tail_at + at, &mut buf[done..])?;
                }
                Ok(())
            }
            InodeData::Chunks(chunks) => {
                let mut pos = offset;
                let mut done = 0usize;
                while done < buf.len() {
                    // In order, with nothing between two of them.
                    let next = chunks.partition_point(|chunk| chunk.logical <= pos);
                    let Some(chunk) =
                        (chunks[..next].last()).filter(|chunk| pos < chunk.logical + chunk.length)
                    else {
                        return bad_erofs("a read past the chunks");
                    };
                    let n = (chunk.logical + chunk.length - pos).min((buf.len() - done) as u64)
                        as usize;
                    match (chunk.device, chunk.blkaddr) {
                        (_, None) => buf[done..done + n].fill(0),
                        (0, Some(address)) => self.read(
                            u64::from(address) * block + (pos - chunk.logical),
                            &mut buf[done..done + n],
                        )?,
                        (device, Some(address)) => {
                            let Some(source) = devices.get(usize::from(device) - 1) else {
                                return bad_erofs(format!("data held by device {device}"));
                            };
                            read_source(
                                source,
                                u64::from(address) * block + (pos - chunk.logical),
                                &mut buf[done..done + n],
                            )?;
                        }
                    }
                    done += n;
                    pos += n as u64;
                }
                Ok(())
            }
        }
    }

    /// Reads all of a small inode's data (a directory or a link).
    pub fn read_all(&self, inode: &Inode, limit: u64) -> Result<Vec<u8>> {
        if inode.size > limit {
            return bad_erofs(format!("node {}'s data past {limit} bytes", inode.nid));
        }
        let mut out = vec![0u8; inode.size as usize];
        self.read_data(inode, 0, &mut out)?;
        Ok(out)
    }

    /// The entries of directory `inode`, `.` and `..` included, as stored.
    pub fn read_dir(&self, inode: &Inode) -> Result<Vec<DirEntry>> {
        if !inode.is_dir() {
            return bad_erofs(format!("node {} is not a directory", inode.nid));
        }
        let data = self.read_all(inode, MAX_DIR_BYTES)?;
        let block = self.block_size() as usize;
        let mut out = Vec::new();
        for start in (0..data.len()).step_by(block) {
            let chunk = &data[start..(start + block).min(data.len())];
            parse_dir_block(chunk, block, &mut out)?;
        }
        Ok(out)
    }

    /// The entry `name` of directory `inode`, found by halves: a directory's blocks, and the
    /// entries of each, are in the order of their names.
    pub fn find(&self, inode: &Inode, name: &[u8]) -> Result<Option<DirEntry>> {
        if !inode.is_dir() {
            return bad_erofs(format!("node {} is not a directory", inode.nid));
        }
        if inode.size > MAX_DIR_BYTES {
            return bad_erofs(format!(
                "node {}'s data past {MAX_DIR_BYTES} bytes",
                inode.nid
            ));
        }
        let block = self.block_size();
        let (mut low, mut high) = (0, inode.size.div_ceil(block));
        while low < high {
            let middle = low + (high - low) / 2;
            let start = middle * block;
            let mut chunk = vec![0u8; block.min(inode.size - start) as usize];
            self.read_data(inode, start, &mut chunk)?;
            let mut entries = Vec::new();
            parse_dir_block(&chunk, block as usize, &mut entries)?;
            match entries.binary_search_by(|entry| entry.name.as_slice().cmp(name)) {
                Ok(at) => return Ok(Some(entries.swap_remove(at))),
                Err(0) => high = middle,
                Err(at) if at == entries.len() => low = middle + 1,
                Err(_) => return Ok(None),
            }
        }
        Ok(None)
    }

    /// The image's metadata as extents: the superblock's block, every inode with its
    /// attributes, chunk indexes and tail, and every directory's and link's blocks. Sorted and
    /// merged.
    pub fn metadata_extents(&self) -> Result<Vec<(u64, u64)>> {
        let block = self.block_size();
        // An inode says how long its body is, and its file may be damaged.
        let within = |offset: u64, length: u64| match offset.checked_add(length) {
            Some(end) if end <= self.source.len() => Ok((offset, length)),
            _ => bad_erofs("metadata past the end of the image"),
        };
        let mut extents = vec![(0, block)];
        let mut seen = HashSet::new();
        let mut pending = vec![self.root()?];
        seen.insert(self.sb.root_nid as u64);
        while let Some(inode) = pending.pop() {
            if seen.len() as u64 > MAX_WALK {
                return bad_erofs("more inodes than a walk visits");
            }
            let mut end = inode.body_end();
            match self.data(&inode)? {
                InodeData::Chunks(chunks) => {
                    let unit = if inode.raw as u16 & CHUNK_FORMAT_INDEXES != 0 {
                        CHUNK_INDEX_BYTES
                    } else {
                        4
                    };
                    end = end.next_multiple_of(unit) + unit * chunks.len() as u64;
                }
                InodeData::Inline {
                    blkaddr,
                    tail_at,
                    tail,
                } => {
                    end = tail_at + tail;
                    if (inode.is_dir() || inode.is_symlink())
                        && let Some(address) = blkaddr
                    {
                        let full = inode.size - tail;
                        extents.push(within(u64::from(address) * block, full)?);
                    }
                }
                InodeData::Plain { blkaddr } => {
                    if (inode.is_dir() || inode.is_symlink())
                        && let Some(address) = blkaddr
                    {
                        let blocks = inode.size.div_ceil(block);
                        let length = blocks.saturating_mul(block);
                        extents.push(within(u64::from(address) * block, length)?);
                    }
                }
            }
            extents.push(within(inode.offset, end - inode.offset)?);
            if inode.is_dir() {
                for entry in self.read_dir(&inode)? {
                    if entry.name == b"." || entry.name == b".." {
                        continue;
                    }
                    if seen.insert(entry.nid) {
                        pending.push(self.inode(entry.nid)?);
                    }
                }
            }
        }
        extents.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::with_capacity(extents.len());
        for (offset, length) in extents {
            if length == 0 {
                continue;
            }
            match merged.last_mut() {
                Some((o, l)) if offset <= *o + *l => *l = (*l).max(offset + length - *o),
                _ => merged.push((offset, length)),
            }
        }
        Ok(merged)
    }
}

/// The byte `offset` past `start`: a file's length is what its inode says, so the sum may pass a
/// `u64`, and what saturates is past every source.
fn past(start: u64, offset: u64) -> u64 {
    start.saturating_add(offset)
}

fn read_source<S: ByteSource>(source: &S, offset: u64, buf: &mut [u8]) -> Result<()> {
    source
        .read_exact_at(offset, buf)
        .map_err(BoxError::new)
        .context(SourceSnafu)
}

/// An extended attribute: its full name and its value.
type Xattr = (Vec<u8>, Vec<u8>);

/// Parses one attribute entry; answers it and its padded length.
fn parse_entry(bytes: &[u8]) -> Result<(Xattr, usize)> {
    if bytes.len() < 4 {
        return bad_erofs("an attribute entry past its body");
    }
    let name_len = usize::from(bytes[0]);
    let index = bytes[1];
    let value_len = usize::from(le16(bytes, 2));
    let total = (4 + name_len + value_len).next_multiple_of(4);
    if 4 + name_len + value_len > bytes.len() {
        return bad_erofs("an attribute entry past its body");
    }
    if index & 0x80 != 0 {
        return bad_erofs("a long attribute-name prefix");
    }
    let suffix = &bytes[4..4 + name_len];
    let Some(name) = join_xattr_name(index, suffix) else {
        return bad_erofs(format!("attribute name index {index}"));
    };
    let value = bytes[4 + name_len..4 + name_len + value_len].to_vec();
    Ok(((name, value), total))
}

fn parse_dir_block(chunk: &[u8], block: usize, out: &mut Vec<DirEntry>) -> Result<()> {
    if chunk.len() < DIRENT_BYTES as usize {
        return bad_erofs("a directory block shorter than one entry");
    }
    let first = usize::from(le16(chunk, 8));
    let dirent = DIRENT_BYTES as usize;
    if first < dirent || first >= block || first % dirent != 0 || first > chunk.len() {
        return bad_erofs(format!("a directory block's first name at {first}"));
    }
    let count = first / dirent;
    for i in 0..count {
        let at = i * dirent;
        let nid = le64(chunk, at);
        let nameoff = usize::from(le16(chunk, at + 8));
        let file_type = chunk[at + 10];
        let end = if i + 1 < count {
            usize::from(le16(chunk, at + dirent + 8))
        } else {
            let rest = chunk.get(nameoff..).unwrap_or_default();
            nameoff + rest.iter().position(|&b| b == 0).unwrap_or(rest.len())
        };
        if nameoff < first || end < nameoff || end > chunk.len() {
            return bad_erofs("a directory entry's name out of its block");
        }
        let name = &chunk[nameoff..end];
        if name.is_empty() || name.len() > MAX_NAME_BYTES {
            return bad_erofs("a directory entry with no name or a long one");
        }
        out.push(DirEntry {
            name: name.to_vec(),
            nid,
            file_type,
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "read.test.rs"]
mod tests;
