//! Writing a staging tree as an EROFS image.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::Write;
use std::path::Path;

use snafu::ResultExt;

use super::{
    BLOCK_BITS, BLOCK_SIZE, CHUNK_FORMAT_INDEXES, CHUNK_INDEX_BYTES, COMPACT_INODE_BYTES,
    COMPAT_SB_CHKSUM, DEVICE_SLOT_BYTES, DIRENT_BYTES, DeviceSlot, EXTENDED_INODE_BYTES, FT_BLKDEV,
    FT_CHRDEV, FT_DIR, FT_FIFO, FT_REG_FILE, FT_SOCK, FT_SYMLINK, INCOMPAT_CHUNKED_FILE,
    INCOMPAT_DEVICE_TABLE, LAYOUT_CHUNK_BASED, LAYOUT_FLAT_INLINE, LAYOUT_FLAT_PLAIN,
    MAX_NAME_BYTES, NULL_ADDR, SLOT_BYTES, SUPER_BYTES, SUPER_OFFSET, Superblock, encode_rdev,
    split_xattr_name, superblock_checksum,
};
use crate::content::ContentStore;
use crate::error::{IoSnafu, Result, bad_input, refuse};
use crate::tree::{FileData, Node, NodeId, NodeKind, StagingTree};

/// What an image is besides its tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErofsOptions {
    /// The filesystem UUID.
    pub uuid: [u8; 16],
    /// The volume label, at most 16 bytes.
    pub label: Vec<u8>,
    /// The build time.
    pub build_time: u64,
    /// Its nanoseconds.
    pub build_time_nsec: u32,
    /// The device table: one slot per layer an image of metadata maps.
    pub devices: Vec<DeviceSlot>,
    /// The image is padded with zeros to a multiple of this many bytes (a multiple of the block
    /// size).
    pub pad_to: u64,
}

/// What a written image is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WriteSummary {
    /// The image's size, padding included.
    pub size: u64,
    /// Its blocks, padding included.
    pub blocks: u64,
    /// Its inodes.
    pub inodes: u64,
    /// The bytes before the first file's data: the superblock, every inode, directory and
    /// symbolic link.
    pub metadata_bytes: u64,
    /// The root directory's node ID.
    pub root_nid: u64,
}

/// What one inode's data is and where it goes.
enum Data {
    /// No data (a device, a FIFO, a socket, an empty file).
    None,
    /// A directory's entries, rendered once node IDs are known.
    Directory { parent: NodeId },
    /// A symbolic link's target.
    Symlink(Vec<u8>),
    /// A regular file stored in the content store, copied into the image.
    Stored(crate::content::Content),
    /// A regular file mapped by one chunk from a device.
    Mapped { device: u16, blkaddr: u32 },
}

struct Planned {
    id: NodeId,
    extended: bool,
    xattrs: Vec<u8>,
    layout: u8,
    size: u64,
    nlink: u32,
    data: Data,
    /// Where the inode's metadata starts.
    offset: u64,
    /// The first block of its full blocks, or `NULL_ADDR`.
    blkaddr: u32,
    /// Bytes inlined after the inode (a tail).
    tail: u64,
    /// The chunk format of a mapped file.
    chunk_format: u16,
}

impl Planned {
    fn inode_bytes(&self) -> u64 {
        if self.extended {
            EXTENDED_INODE_BYTES
        } else {
            COMPACT_INODE_BYTES
        }
    }

    /// The bytes of the inode, its attributes, its chunk index and its tail.
    fn metadata_len(&self) -> u64 {
        let head = self.inode_bytes() + self.xattrs.len() as u64;
        if self.layout == LAYOUT_CHUNK_BASED {
            head.next_multiple_of(CHUNK_INDEX_BYTES) + CHUNK_INDEX_BYTES
        } else {
            head + self.tail
        }
    }

    fn full_blocks(&self) -> u64 {
        match self.layout {
            LAYOUT_FLAT_PLAIN => self.size.div_ceil(BLOCK_SIZE),
            LAYOUT_FLAT_INLINE => self.size / BLOCK_SIZE,
            _ => 0,
        }
    }
}

/// The entries of a directory as written: `.`, `..` and its own, in byte order.
fn dir_entries(tree: &StagingTree, dir: NodeId, parent: NodeId) -> Result<Vec<(&[u8], NodeId)>> {
    let Some(entries) = tree.entries_of(dir) else {
        return bad_input("directory entries of a node that is not a directory");
    };
    let mut out: Vec<(&[u8], NodeId)> = Vec::with_capacity(entries.len() + 2);
    out.push((b".", dir));
    out.push((b"..", parent));
    for (name, id) in entries {
        if name.len() > MAX_NAME_BYTES {
            return refuse("an entry", "a name longer than 255 bytes");
        }
        out.push((name.as_slice(), *id));
    }
    out.sort_by(|a, b| a.0.cmp(b.0));
    Ok(out)
}

/// The size of a directory of these names, packed into blocks as entries then names, no entry
/// split across blocks.
fn dir_size<'a>(names: impl Iterator<Item = &'a [u8]>) -> u64 {
    let mut size = 0u64;
    for name in names {
        let len = DIRENT_BYTES + name.len() as u64;
        if size % BLOCK_SIZE + len > BLOCK_SIZE {
            size = size.next_multiple_of(BLOCK_SIZE);
        }
        size += len;
    }
    size
}

/// Renders a directory's bytes (`size` of them, as [`dir_size`] counts).
fn render_dir(entries: &[(&[u8], u64, u8)], size: u64) -> Vec<u8> {
    let mut out = vec![0u8; size as usize];
    let mut block_start = 0usize;
    let mut i = 0;
    while i < entries.len() {
        // The entries of this block.
        let mut used = 0u64;
        let mut j = i;
        while j < entries.len() {
            let len = DIRENT_BYTES + entries[j].0.len() as u64;
            if used + len > BLOCK_SIZE {
                break;
            }
            used += len;
            j += 1;
        }
        let count = (j - i) as u64;
        let mut nameoff = count * DIRENT_BYTES;
        for (k, (name, nid, file_type)) in entries[i..j].iter().enumerate() {
            let at = block_start + k * DIRENT_BYTES as usize;
            out[at..at + 8].copy_from_slice(&nid.to_le_bytes());
            out[at + 8..at + 10].copy_from_slice(&(nameoff as u16).to_le_bytes());
            out[at + 10] = *file_type;
            let name_at = block_start + nameoff as usize;
            out[name_at..name_at + name.len()].copy_from_slice(name);
            nameoff += name.len() as u64;
        }
        block_start += BLOCK_SIZE as usize;
        i = j;
    }
    out
}

/// The inline attribute body of `xattrs`: a 12-byte header and each entry padded to 4 bytes,
/// in index and name order; empty where there is none.
fn xattr_body(xattrs: &BTreeMap<Vec<u8>, Vec<u8>>) -> Result<Vec<u8>> {
    if xattrs.is_empty() {
        return Ok(Vec::new());
    }
    let mut entries = Vec::with_capacity(xattrs.len());
    for (name, value) in xattrs {
        let Some((index, suffix)) = split_xattr_name(name) else {
            return refuse(
                "an extended attribute",
                format!(
                    "`{}` has no prefix an EROFS image holds",
                    String::from_utf8_lossy(name)
                ),
            );
        };
        let Ok(value_len) = u16::try_from(value.len()) else {
            return refuse("an extended attribute", "a value longer than 65,535 bytes");
        };
        entries.push((index, suffix, value, value_len));
    }
    entries.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    let mut body = vec![0u8; 12];
    for (index, suffix, value, value_len) in entries {
        body.push(suffix.len() as u8);
        body.push(index);
        body.extend_from_slice(&value_len.to_le_bytes());
        body.extend_from_slice(suffix);
        body.extend_from_slice(value);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    if (body.len() - 12) / 4 + 1 > usize::from(u16::MAX) {
        return refuse("extended attributes", "more than an inode holds");
    }
    Ok(body)
}

fn file_type(kind: &NodeKind) -> u8 {
    match kind {
        NodeKind::Directory(_) => FT_DIR,
        NodeKind::File(_) => FT_REG_FILE,
        NodeKind::Symlink(_) => FT_SYMLINK,
        NodeKind::CharDevice { .. } => FT_CHRDEV,
        NodeKind::BlockDevice { .. } => FT_BLKDEV,
        NodeKind::Fifo => FT_FIFO,
        NodeKind::Socket => FT_SOCK,
    }
}

/// Every node in the order its inode is placed: breadth first from the root, each directory's
/// entries in name order, a node with several names at its first. Answers each directory's
/// parent too.
fn inode_order(tree: &StagingTree) -> Result<(Vec<NodeId>, HashMap<NodeId, NodeId>)> {
    let mut order = vec![tree.root()];
    let mut seen: HashMap<NodeId, ()> = HashMap::from([(tree.root(), ())]);
    let mut parents = HashMap::from([(tree.root(), tree.root())]);
    let mut queue = VecDeque::from([tree.root()]);
    while let Some(dir) = queue.pop_front() {
        let Some(entries) = tree.entries_of(dir) else {
            continue;
        };
        for id in entries.values() {
            if seen.insert(*id, ()).is_some() {
                continue;
            }
            order.push(*id);
            if tree.node(*id)?.kind.is_dir() {
                parents.insert(*id, dir);
                queue.push_back(*id);
            }
        }
    }
    Ok((order, parents))
}

fn plan_node(
    tree: &StagingTree,
    id: NodeId,
    node: &Node,
    parents: &HashMap<NodeId, NodeId>,
    options: &ErofsOptions,
) -> Result<Planned> {
    let xattrs = xattr_body(&node.meta.xattrs)?;
    let (size, data, nlink) = match &node.kind {
        NodeKind::Directory(entries) => {
            let parent = parents.get(&id).copied().unwrap_or(tree.root());
            let sorted = dir_entries(tree, id, parent)?;
            let names = sorted.iter().map(|(name, _)| *name);
            let subdirs = entries
                .values()
                .filter(|c| tree.get(**c).is_some_and(|n| n.kind.is_dir()))
                .count() as u64;
            let Ok(nlink) = u32::try_from(subdirs + 2) else {
                return refuse("a directory", "more subdirectories than a link count holds");
            };
            (dir_size(names), Data::Directory { parent }, nlink)
        }
        NodeKind::File(FileData::Stored(content)) => {
            let data = if content.size() == 0 {
                Data::None
            } else {
                Data::Stored(*content)
            };
            (content.size(), data, node.links())
        }
        NodeKind::File(FileData::Mapped {
            device,
            blkaddr,
            size,
        }) => {
            if *device == 0 || usize::from(*device) > options.devices.len() {
                return bad_input(format!(
                    "a file mapped from device {device}, not in the table"
                ));
            }
            let data = if *size == 0 {
                Data::None
            } else {
                Data::Mapped {
                    device: *device,
                    blkaddr: *blkaddr,
                }
            };
            (*size, data, node.links())
        }
        NodeKind::Symlink(target) => {
            if target.is_empty() || target.len() as u64 > BLOCK_SIZE {
                return refuse(
                    "a symbolic link",
                    "a target that is empty or past 4,096 bytes",
                );
            }
            (
                target.len() as u64,
                Data::Symlink(target.clone()),
                node.links(),
            )
        }
        NodeKind::CharDevice { .. }
        | NodeKind::BlockDevice { .. }
        | NodeKind::Fifo
        | NodeKind::Socket => (0, Data::None, node.links()),
    };
    let mtime_is_build = node.meta.mtime == options.build_time as i64
        && node.meta.mtime_nsec == options.build_time_nsec;
    let extended = node.meta.uid > u32::from(u16::MAX)
        || node.meta.gid > u32::from(u16::MAX)
        || nlink > u32::from(u16::MAX)
        || size > u64::from(u32::MAX)
        || !mtime_is_build;
    let mut planned = Planned {
        id,
        extended,
        xattrs,
        layout: LAYOUT_FLAT_PLAIN,
        size,
        nlink,
        data,
        offset: 0,
        blkaddr: NULL_ADDR,
        tail: 0,
        chunk_format: 0,
    };
    match planned.data {
        Data::Directory { .. } | Data::Symlink(_) => {
            let tail = size % BLOCK_SIZE;
            let head = planned.inode_bytes() + planned.xattrs.len() as u64;
            if tail != 0 && head + tail <= BLOCK_SIZE {
                planned.layout = LAYOUT_FLAT_INLINE;
                planned.tail = tail;
            }
        }
        Data::Mapped { .. } => {
            let bits = u64::BITS - (size - 1).leading_zeros();
            let chunk_bits = bits.max(u32::from(BLOCK_BITS));
            let shift = chunk_bits - u32::from(BLOCK_BITS);
            if shift > u32::from(super::CHUNK_FORMAT_BLKBITS_MASK) {
                return refuse("a file", "larger than one chunk maps");
            }
            planned.layout = LAYOUT_CHUNK_BASED;
            planned.chunk_format = CHUNK_FORMAT_INDEXES | shift as u16;
        }
        Data::None | Data::Stored(_) => {}
    }
    Ok(planned)
}

fn block_address(offset: u64) -> Result<u32> {
    match u32::try_from(offset / BLOCK_SIZE) {
        Ok(block) if block != NULL_ADDR => Ok(block),
        _ => refuse("an image", "more blocks than 32-bit addresses reach"),
    }
}

/// Writes `tree` as an EROFS image into `sink`, its file data read from `store`. `path` names
/// the sink in errors.
pub fn write_image(
    tree: &StagingTree,
    store: &ContentStore,
    options: &ErofsOptions,
    sink: &mut dyn Write,
    path: &Path,
) -> Result<WriteSummary> {
    if options.label.len() > 16 {
        return bad_input("a volume label longer than 16 bytes");
    }
    if options.pad_to == 0 || !options.pad_to.is_multiple_of(BLOCK_SIZE) {
        return bad_input("a padding that is not whole blocks");
    }
    let Ok(device_count) = u16::try_from(options.devices.len()) else {
        return bad_input("more devices than a table holds");
    };
    let (order, parents) = inode_order(tree)?;
    let mut planned = Vec::with_capacity(order.len());
    for id in &order {
        planned.push(plan_node(tree, *id, tree.node(*id)?, &parents, options)?);
    }

    // Metadata: the superblock, the device table, then every inode in order; an inode, its
    // attributes and its tail never cross a block where they fit in one.
    let device_table = SUPER_OFFSET + SUPER_BYTES as u64;
    let mut cursor =
        (device_table + DEVICE_SLOT_BYTES * u64::from(device_count)).next_multiple_of(SLOT_BYTES);
    for p in &mut planned {
        let len = p.metadata_len();
        let in_block = cursor % BLOCK_SIZE;
        if (len <= BLOCK_SIZE && in_block + len > BLOCK_SIZE) || (len > BLOCK_SIZE && in_block != 0)
        {
            cursor = cursor.next_multiple_of(BLOCK_SIZE);
        }
        p.offset = cursor;
        cursor = (cursor + len).next_multiple_of(SLOT_BYTES);
    }
    let root_nid = planned[0].offset / SLOT_BYTES;
    let Ok(root_nid16) = u16::try_from(root_nid) else {
        return refuse("an image", "a root inode past what the superblock names");
    };

    // Data: the full blocks of directories and links first, then files.
    let mut next = cursor.next_multiple_of(BLOCK_SIZE);
    for p in &mut planned {
        if matches!(p.data, Data::Directory { .. } | Data::Symlink(_)) && p.full_blocks() > 0 {
            p.blkaddr = block_address(next)?;
            next += p.full_blocks() * BLOCK_SIZE;
        }
    }
    let metadata_bytes = next;
    for p in &mut planned {
        if matches!(p.data, Data::Stored(_)) {
            p.blkaddr = block_address(next)?;
            next += p.full_blocks() * BLOCK_SIZE;
        }
    }
    let size = next.next_multiple_of(options.pad_to);
    let blocks = size / BLOCK_SIZE;
    let Ok(blocks32) = u32::try_from(blocks) else {
        return refuse("an image", "more blocks than the superblock counts");
    };

    let nids: HashMap<NodeId, u64> = planned
        .iter()
        .map(|p| (p.id, p.offset / SLOT_BYTES))
        .collect();
    let nid_of = |id: &NodeId| -> Result<u64> {
        match nids.get(id) {
            Some(nid) => Ok(*nid),
            None => bad_input("an entry whose node has no inode"),
        }
    };

    let mut head = vec![0u8; metadata_bytes as usize];
    for (index, p) in planned.iter().enumerate() {
        let node = tree.node(p.id)?;
        let mut data_bytes: Vec<u8> = Vec::new();
        match &p.data {
            Data::Directory { parent } => {
                let entries = dir_entries(tree, p.id, *parent)?;
                let mut rendered = Vec::with_capacity(entries.len());
                for (name, id) in entries {
                    rendered.push((name, nid_of(&id)?, file_type(&tree.node(id)?.kind)));
                }
                data_bytes = render_dir(&rendered, p.size);
            }
            Data::Symlink(target) => data_bytes = target.clone(),
            Data::None | Data::Stored(_) | Data::Mapped { .. } => {}
        }
        let union = match (&node.kind, &p.data) {
            (NodeKind::CharDevice { major, minor } | NodeKind::BlockDevice { major, minor }, _) => {
                encode_rdev(*major, *minor)
            }
            (NodeKind::Fifo | NodeKind::Socket, _) => 0,
            (_, Data::Mapped { .. }) => u32::from(p.chunk_format),
            _ => p.blkaddr,
        };
        let ino = (index + 1) as u32;
        let mut inode = [0u8; EXTENDED_INODE_BYTES as usize];
        let format = u16::from(p.extended) | (u16::from(p.layout) << 1);
        inode[0..2].copy_from_slice(&format.to_le_bytes());
        let icount = if p.xattrs.is_empty() {
            0
        } else {
            ((p.xattrs.len() - 12) / 4 + 1) as u16
        };
        inode[2..4].copy_from_slice(&icount.to_le_bytes());
        inode[4..6].copy_from_slice(&node.mode().to_le_bytes());
        if p.extended {
            inode[8..16].copy_from_slice(&p.size.to_le_bytes());
            inode[16..20].copy_from_slice(&union.to_le_bytes());
            inode[20..24].copy_from_slice(&ino.to_le_bytes());
            inode[24..28].copy_from_slice(&node.meta.uid.to_le_bytes());
            inode[28..32].copy_from_slice(&node.meta.gid.to_le_bytes());
            inode[32..40].copy_from_slice(&(node.meta.mtime as u64).to_le_bytes());
            inode[40..44].copy_from_slice(&node.meta.mtime_nsec.to_le_bytes());
            inode[44..48].copy_from_slice(&p.nlink.to_le_bytes());
        } else {
            inode[6..8].copy_from_slice(&(p.nlink as u16).to_le_bytes());
            inode[8..12].copy_from_slice(&(p.size as u32).to_le_bytes());
            inode[16..20].copy_from_slice(&union.to_le_bytes());
            inode[20..24].copy_from_slice(&ino.to_le_bytes());
            inode[24..26].copy_from_slice(&(node.meta.uid as u16).to_le_bytes());
            inode[26..28].copy_from_slice(&(node.meta.gid as u16).to_le_bytes());
        }
        let at = p.offset as usize;
        let inode_len = p.inode_bytes() as usize;
        head[at..at + inode_len].copy_from_slice(&inode[..inode_len]);
        let mut cursor = at + inode_len;
        head[cursor..cursor + p.xattrs.len()].copy_from_slice(&p.xattrs);
        cursor += p.xattrs.len();
        if let Data::Mapped { device, blkaddr } = &p.data {
            let index_at = (cursor as u64).next_multiple_of(CHUNK_INDEX_BYTES) as usize;
            head[index_at + 2..index_at + 4].copy_from_slice(&device.to_le_bytes());
            head[index_at + 4..index_at + 8].copy_from_slice(&blkaddr.to_le_bytes());
        }
        if !data_bytes.is_empty() {
            let full = (p.full_blocks() * BLOCK_SIZE).min(data_bytes.len() as u64) as usize;
            if full > 0 {
                let block_at = (u64::from(p.blkaddr) * BLOCK_SIZE) as usize;
                head[block_at..block_at + full].copy_from_slice(&data_bytes[..full]);
            }
            if p.layout == LAYOUT_FLAT_INLINE {
                let tail = &data_bytes[full..];
                head[cursor..cursor + tail.len()].copy_from_slice(tail);
            }
        }
    }

    let mut volume_name = [0u8; 16];
    volume_name[..options.label.len()].copy_from_slice(&options.label);
    let mut incompat = 0;
    if planned.iter().any(|p| p.layout == LAYOUT_CHUNK_BASED) {
        incompat |= INCOMPAT_CHUNKED_FILE;
    }
    if device_count > 0 {
        incompat |= INCOMPAT_DEVICE_TABLE;
    }
    let mut sb = Superblock {
        checksum: 0,
        feature_compat: COMPAT_SB_CHKSUM,
        blkszbits: BLOCK_BITS,
        sb_extslots: 0,
        root_nid: root_nid16,
        inos: planned.len() as u64,
        build_time: options.build_time,
        build_time_nsec: options.build_time_nsec,
        blocks: blocks32,
        meta_blkaddr: 0,
        xattr_blkaddr: 0,
        uuid: options.uuid,
        volume_name,
        feature_incompat: incompat,
        u1: 0,
        extra_devices: device_count,
        devt_slotoff: if device_count > 0 {
            (device_table / DEVICE_SLOT_BYTES) as u16
        } else {
            0
        },
        dirblkbits: 0,
        xattr_prefix_count: 0,
        xattr_prefix_start: 0,
        packed_nid: 0,
    };
    for (i, slot) in options.devices.iter().enumerate() {
        let at = (device_table + DEVICE_SLOT_BYTES * i as u64) as usize;
        head[at..at + DEVICE_SLOT_BYTES as usize].copy_from_slice(&slot.encode());
    }
    let sb_at = SUPER_OFFSET as usize;
    head[sb_at..sb_at + SUPER_BYTES].copy_from_slice(&sb.encode());
    sb.checksum = superblock_checksum(&head[..BLOCK_SIZE as usize]);
    head[sb_at..sb_at + SUPER_BYTES].copy_from_slice(&sb.encode());

    let write_err = || IoSnafu {
        action: "write the EROFS image",
        path,
    };
    sink.write_all(&head).context(write_err())?;
    let mut written = head.len() as u64;
    for p in &planned {
        if let Data::Stored(content) = &p.data {
            store.copy_to(content, sink, path)?;
            let padded = p.full_blocks() * BLOCK_SIZE;
            write_zeros(sink, padded - content.size(), path)?;
            written += padded;
        }
    }
    write_zeros(sink, size - written, path)?;
    sink.flush().context(write_err())?;
    Ok(WriteSummary {
        size,
        blocks,
        inodes: planned.len() as u64,
        metadata_bytes,
        root_nid,
    })
}

fn write_zeros(sink: &mut dyn Write, mut count: u64, path: &Path) -> Result<()> {
    let zeros = [0u8; 64 << 10];
    while count > 0 {
        let n = count.min(zeros.len() as u64) as usize;
        sink.write_all(&zeros[..n]).context(IoSnafu {
            action: "write the EROFS image",
            path,
        })?;
        count -= n as u64;
    }
    Ok(())
}

#[cfg(test)]
#[path = "write.test.rs"]
mod tests;
