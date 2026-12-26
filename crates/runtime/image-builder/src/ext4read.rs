//! An ext4 filesystem read in user space through a byte source, with no mount: the superblock,
//! the group descriptors, inodes, extent trees and the older map of indirect blocks, directories
//! (linear and hashed alike: a hashed directory's index blocks read as empty entries), extended
//! attributes in the inode and in their block, and symbolic links.
//!
//! It reads the one profile a template's writable disk has (4,096-byte blocks, `FILETYPE`,
//! and the features of [`crate::EXT4_ACCEPTED_INCOMPAT`]); an inode of inline data and an
//! attribute value in an inode of its own are refused. An ACL is answered as the kernel's calls
//! show it, and not in the shorter form ext4 stores.
//!
//! **A guest writes its disk as it likes**, so nothing the disk says is taken for granted: an
//! inode number past the inode count, a block past the block count, a tree deeper than 5 levels,
//! extents out of their order, a name no path can hold. A tree whose nodes name one block many
//! times would stand for more blocks than any disk has: what an inode maps, its tree's own blocks
//! included, is counted against the blocks of the disk.

use std::collections::BTreeMap;

use agentrun_layer_codec::ByteSource;
use snafu::ResultExt;

use crate::error::{Result, SourceSnafu, refuse};
use crate::ext4::Ext4Superblock;
use crate::tree::{S_IFDIR, S_IFMT};

/// The root directory's inode number.
pub const ROOT_INO: u32 = 2;
/// The deepest extent tree.
const MAX_DEPTH: u16 = 5;
/// The extent header's magic.
const EXTENT_MAGIC: u16 = 0xF30A;
/// The extended attribute magic of a block and of an inode's body.
const XATTR_MAGIC: u32 = 0xEA02_0000;
/// `EXTENTS_FL`.
const FLAG_EXTENTS: u32 = 0x8_0000;
/// `INLINE_DATA_FL`.
const FLAG_INLINE_DATA: u32 = 0x1000_0000;
/// The longest symbolic link target.
const MAX_LINK: u64 = 4096;
/// The most attribute bytes an inode holds.
const MAX_XATTR_BYTES: u64 = 64 << 10;
/// The most bytes of one directory.
const MAX_DIR_BYTES: u64 = 256 << 20;
/// The smallest and the largest group descriptor.
const DESC_BYTES: std::ops::RangeInclusive<u32> = 32..=1024;
/// The inode's direct blocks in the map of indirect blocks.
const DIRECT_BLOCKS: usize = 12;
/// The most entries of an ACL.
const MAX_ACL_ENTRIES: usize = 4096;

fn le16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// One extent: `len` blocks of the file from `logical`, at `physical`; an unwritten extent
/// reads as zeros.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    /// The first block of the file it maps.
    pub logical: u64,
    /// Its blocks.
    pub len: u64,
    /// The first block on the disk.
    pub physical: u64,
    /// Whether it is unwritten.
    pub unwritten: bool,
}

/// An inode as the disk holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ext4Inode {
    /// Its number.
    pub ino: u32,
    /// Its mode, type bits included.
    pub mode: u16,
    /// Its owner.
    pub uid: u32,
    /// Its group.
    pub gid: u32,
    /// Its size.
    pub size: u64,
    /// Its link count.
    pub links: u16,
    /// Its modification time.
    pub mtime: i64,
    /// Its nanoseconds.
    pub mtime_nsec: u32,
    /// Its flags.
    pub flags: u32,
    /// The 60 bytes of its block map: an extent tree's root, a fast link's target or a device.
    pub block: [u8; 60],
    /// The block of its extended attributes, if any.
    pub xattr_block: u64,
    /// The extended attributes in its body.
    in_body: Vec<u8>,
}

impl Ext4Inode {
    /// The file type bits.
    pub fn kind(&self) -> u16 {
        self.mode & S_IFMT
    }

    /// Whether it is a directory.
    pub fn is_dir(&self) -> bool {
        self.kind() == S_IFDIR
    }

    /// The permission bits.
    pub fn permissions(&self) -> u16 {
        self.mode & 0o7777
    }

    /// A device's major and minor numbers.
    pub fn device(&self) -> (u32, u32) {
        let old = le32(&self.block, 0);
        if old != 0 {
            ((old >> 8) & 0xff, old & 0xff)
        } else {
            let new = le32(&self.block, 4);
            (
                (new & 0xf_ff00) >> 8,
                (new & 0xff) | ((new >> 12) & 0xf_ff00),
            )
        }
    }
}

/// One directory entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ext4DirEntry {
    /// The name.
    pub name: Vec<u8>,
    /// The inode.
    pub ino: u32,
}

/// An ext4 filesystem read through `S`.
#[derive(Debug)]
pub struct Ext4Reader<S> {
    source: S,
    sb: Ext4Superblock,
    inodes_per_group: u32,
    inode_size: u32,
    desc_size: u32,
    first_data_block: u32,
    groups: u64,
}

impl<S: ByteSource> Ext4Reader<S> {
    /// Opens the filesystem `source` holds: its superblock is a template's writable disk.
    pub fn open(source: S) -> Result<Self> {
        let mut raw = vec![0u8; 1024];
        read(&source, 1024, &mut raw)?;
        let sb = Ext4Superblock::decode(&raw)?;
        sb.check_template()?;
        let inodes_per_group = le32(&raw, 0x28);
        let blocks_per_group = le32(&raw, 0x20);
        let rev = le32(&raw, 0x4C);
        let inode_size = if rev == 0 {
            128
        } else {
            u32::from(le16(&raw, 0x58))
        };
        let desc_size = if sb.incompat & 0x80 != 0 {
            u32::from(le16(&raw, 0xFE)).max(32)
        } else {
            32
        };
        if inodes_per_group == 0 || blocks_per_group == 0 {
            return refuse("an ext4 disk", "a superblock of no group");
        }
        if !inode_size.is_power_of_two() || !(128..=sb.block_size).contains(&inode_size) {
            return refuse("an ext4 disk", format!("inodes of {inode_size} bytes"));
        }
        if !DESC_BYTES.contains(&desc_size) {
            return refuse("an ext4 disk", format!("descriptors of {desc_size} bytes"));
        }
        if sb.blocks > source.len() / u64::from(sb.block_size) {
            return refuse(
                "an ext4 disk",
                format!("{} blocks in {} bytes", sb.blocks, source.len()),
            );
        }
        let first_data_block = le32(&raw, 0x14);
        let groups = sb
            .blocks
            .saturating_sub(u64::from(first_data_block))
            .div_ceil(u64::from(blocks_per_group));
        Ok(Ext4Reader {
            source,
            sb,
            inodes_per_group,
            inode_size,
            desc_size,
            first_data_block,
            groups,
        })
    }

    /// The superblock.
    pub fn superblock(&self) -> &Ext4Superblock {
        &self.sb
    }

    /// The bytes of a block.
    pub fn block_size(&self) -> u64 {
        u64::from(self.sb.block_size)
    }

    fn read_block(&self, block: u64, buf: &mut [u8]) -> Result<()> {
        if block >= self.sb.blocks {
            return refuse("an ext4 disk", format!("block {block} past the disk's end"));
        }
        read(&self.source, block * self.block_size(), buf)
    }

    /// The inode numbered `ino`.
    pub fn inode(&self, ino: u32) -> Result<Ext4Inode> {
        if ino == 0 || ino > self.sb.inodes {
            return refuse("an ext4 disk", format!("inode {ino} past the inode count"));
        }
        let index = ino - 1;
        let group = u64::from(index / self.inodes_per_group);
        if group >= self.groups {
            return refuse("an ext4 disk", format!("inode {ino} past the last group"));
        }
        let mut desc = vec![0u8; self.desc_size as usize];
        let table_at = (u64::from(self.first_data_block) + 1) * self.block_size()
            + group * u64::from(self.desc_size);
        read(&self.source, table_at, &mut desc)?;
        let mut table = u64::from(le32(&desc, 0x8));
        if self.desc_size >= 64 {
            table |= u64::from(le32(&desc, 0x28)) << 32;
        }
        if table >= self.sb.blocks {
            return refuse("an ext4 disk", "an inode table past the disk's end");
        }
        let at = table * self.block_size()
            + u64::from(index % self.inodes_per_group) * u64::from(self.inode_size);
        let mut raw = vec![0u8; self.inode_size as usize];
        read(&self.source, at, &mut raw)?;
        let mode = le16(&raw, 0x0);
        let uid = u32::from(le16(&raw, 0x2)) | (u32::from(le16(&raw, 0x78)) << 16);
        let gid = u32::from(le16(&raw, 0x18)) | (u32::from(le16(&raw, 0x7A)) << 16);
        let size = u64::from(le32(&raw, 0x4)) | (u64::from(le32(&raw, 0x6C)) << 32);
        let flags = le32(&raw, 0x20);
        let mut block = [0u8; 60];
        block.copy_from_slice(&raw[0x28..0x64]);
        let xattr_block = u64::from(le32(&raw, 0x68)) | (u64::from(le16(&raw, 0x76)) << 32);
        let mut mtime = i64::from(le32(&raw, 0x10) as i32);
        let mut mtime_nsec = 0;
        let mut in_body = Vec::new();
        if self.inode_size > 128 {
            let extra = u32::from(le16(&raw, 0x80));
            if extra >= 12 && 0x80 + extra <= self.inode_size {
                let extra_time = le32(&raw, 0x88);
                mtime += i64::from(extra_time & 0x3) << 32;
                mtime_nsec = extra_time >> 2;
            }
            let body = (0x80 + extra) as usize;
            if body + 4 <= raw.len() && le32(&raw, body) == XATTR_MAGIC {
                in_body = raw[body + 4..].to_vec();
            }
        }
        Ok(Ext4Inode {
            ino,
            mode,
            uid,
            gid,
            size,
            links: le16(&raw, 0x1A),
            mtime,
            mtime_nsec,
            flags,
            block,
            xattr_block,
            in_body,
        })
    }

    /// The root directory.
    pub fn root(&self) -> Result<Ext4Inode> {
        self.inode(ROOT_INO)
    }

    /// Every extent of an inode's data, by logical block, none over another.
    pub fn extents(&self, inode: &Ext4Inode) -> Result<Vec<Extent>> {
        let mut left = self.sb.blocks;
        self.extents_within(inode, &mut left)
    }

    /// [`Ext4Reader::extents`], each block that the inode maps or its tree is made of taken from
    /// `left`.
    pub(crate) fn extents_within(&self, inode: &Ext4Inode, left: &mut u64) -> Result<Vec<Extent>> {
        if inode.flags & FLAG_INLINE_DATA != 0 {
            return refuse("an ext4 inode", "inline data");
        }
        let mut map = Map {
            extents: Vec::new(),
            left,
            blocks: self.sb.blocks,
        };
        if inode.flags & FLAG_EXTENTS == 0 {
            self.walk_indirect(inode, &mut map)?;
        } else {
            self.walk_extents(&inode.block, MAX_DEPTH + 1, &mut map)?;
        }
        Ok(map.extents)
    }

    fn walk_extents(&self, node: &[u8], depth_left: u16, map: &mut Map<'_>) -> Result<()> {
        if node.len() < 12 || le16(node, 0) != EXTENT_MAGIC {
            return refuse("an ext4 inode", "an extent node without its magic");
        }
        let entries = usize::from(le16(node, 2));
        let depth = le16(node, 6);
        if depth >= depth_left || 12 + 12 * entries > node.len() {
            return refuse("an ext4 inode", "an extent tree past its bounds");
        }
        for i in 0..entries {
            let at = 12 + 12 * i;
            if depth == 0 {
                let raw_len = le16(node, at + 4);
                let (len, unwritten) = if raw_len > 32_768 {
                    (raw_len - 32_768, true)
                } else {
                    (raw_len, false)
                };
                map.add(Extent {
                    logical: u64::from(le32(node, at)),
                    len: u64::from(len),
                    physical: (u64::from(le16(node, at + 6)) << 32) | u64::from(le32(node, at + 8)),
                    unwritten,
                })?;
            } else {
                let child = u64::from(le32(node, at + 4)) | (u64::from(le16(node, at + 8)) << 32);
                map.take(1)?;
                let mut block = vec![0u8; self.block_size() as usize];
                self.read_block(child, &mut block)?;
                self.walk_extents(&block, depth, map)?;
            }
        }
        Ok(())
    }

    /// The map of a file made without extents: 12 blocks named in the inode, then a block of
    /// names, one of blocks of names, and one of those.
    fn walk_indirect(&self, inode: &Ext4Inode, map: &mut Map<'_>) -> Result<()> {
        let mut logical = 0u64;
        for i in 0..DIRECT_BLOCKS + 3 {
            let block = u64::from(le32(&inode.block, 4 * i));
            let level = (i + 1).saturating_sub(DIRECT_BLOCKS) as u32;
            self.walk_names(block, level, &mut logical, map)?;
        }
        Ok(())
    }

    /// Maps what `block` names at `level` blocks of names above the data, from `logical` on.
    fn walk_names(
        &self,
        block: u64,
        level: u32,
        logical: &mut u64,
        map: &mut Map<'_>,
    ) -> Result<()> {
        let names = self.block_size() / 4;
        if block == 0 {
            *logical += names.pow(level);
            return Ok(());
        }
        if level == 0 {
            map.add(Extent {
                logical: *logical,
                len: 1,
                physical: block,
                unwritten: false,
            })?;
            *logical += 1;
            return Ok(());
        }
        map.take(1)?;
        let mut named = vec![0u8; self.block_size() as usize];
        self.read_block(block, &mut named)?;
        for i in 0..names as usize {
            self.walk_names(u64::from(le32(&named, 4 * i)), level - 1, logical, map)?;
        }
        Ok(())
    }

    /// Fills `buf` with the inode's data at `offset`: a hole or an unwritten extent reads as
    /// zeros.
    pub fn read_at(
        &self,
        inode: &Ext4Inode,
        extents: &[Extent],
        offset: u64,
        buf: &mut [u8],
    ) -> Result<()> {
        let block_size = self.block_size();
        buf.fill(0);
        let end = inode.size.min(offset.saturating_add(buf.len() as u64));
        let mut at = offset;
        // The first extent that ends past the offset; those after it follow in their order.
        let first = extents.partition_point(|e| (e.logical + e.len) * block_size <= offset);
        for extent in &extents[first..] {
            let starts = extent.logical * block_size;
            at = at.max(starts);
            if at >= end {
                break;
            }
            let upto = end.min(starts + extent.len * block_size);
            if !extent.unwritten {
                let from = extent.physical * block_size + (at - starts);
                let piece = (at - offset) as usize..(upto - offset) as usize;
                read(&self.source, from, &mut buf[piece])?;
            }
            at = upto;
        }
        Ok(())
    }

    /// The whole data of an inode, at most `limit` bytes.
    pub fn read_all(&self, inode: &Ext4Inode, limit: u64) -> Result<Vec<u8>> {
        let mut left = self.sb.blocks;
        self.read_all_within(inode, limit, &mut left)
    }

    fn read_all_within(&self, inode: &Ext4Inode, limit: u64, left: &mut u64) -> Result<Vec<u8>> {
        if inode.size > limit {
            return refuse(
                "an ext4 inode",
                format!("data past its bound of {limit} bytes"),
            );
        }
        let extents = self.extents_within(inode, left)?;
        let mut out = vec![0u8; inode.size as usize];
        self.read_at(inode, &extents, 0, &mut out)?;
        Ok(out)
    }

    /// A directory's entries, without `.` and `..`, by name.
    pub fn read_dir(&self, inode: &Ext4Inode) -> Result<Vec<Ext4DirEntry>> {
        let mut left = self.sb.blocks;
        self.read_dir_within(inode, &mut left)
    }

    /// [`Ext4Reader::read_dir`], the directory's blocks taken from `left`.
    pub(crate) fn read_dir_within(
        &self,
        inode: &Ext4Inode,
        left: &mut u64,
    ) -> Result<Vec<Ext4DirEntry>> {
        if !inode.is_dir() {
            return refuse("an ext4 inode", "a listing of no directory");
        }
        if inode.size > MAX_DIR_BYTES {
            return refuse(
                "an ext4 directory",
                format!("{} bytes, more than {MAX_DIR_BYTES}", inode.size),
            );
        }
        let extents = self.extents_within(inode, left)?;
        let block_size = self.block_size();
        let blocks = inode.size.div_ceil(block_size);
        let mut out = BTreeMap::new();
        let mut block = vec![0u8; block_size as usize];
        for logical in 0..blocks {
            self.read_at(inode, &extents, logical * block_size, &mut block)?;
            let mut at = 0usize;
            while at + 8 <= block.len() {
                let ino = le32(&block, at);
                let rec_len = usize::from(le16(&block, at + 4));
                let name_len = usize::from(block[at + 6]);
                if rec_len < 8 || at + rec_len > block.len() || 8 + name_len > rec_len {
                    return refuse("an ext4 directory", "an entry past its block");
                }
                if ino != 0 {
                    let name = block[at + 8..at + 8 + name_len].to_vec();
                    if name.is_empty() || name.iter().any(|&b| b == b'/' || b == 0) {
                        return refuse("an ext4 directory", "a name that no path can hold");
                    }
                    if name != b"." && name != b".." {
                        if ino > self.sb.inodes {
                            return refuse("an ext4 directory", "an entry past the inode count");
                        }
                        out.insert(name, ino);
                    }
                }
                at += rec_len;
            }
        }
        Ok(out
            .into_iter()
            .map(|(name, ino)| Ext4DirEntry { name, ino })
            .collect())
    }

    /// A symbolic link's target.
    pub fn read_link(&self, inode: &Ext4Inode) -> Result<Vec<u8>> {
        let mut left = self.sb.blocks;
        self.read_link_within(inode, &mut left)
    }

    /// [`Ext4Reader::read_link`], the target's block taken from `left`.
    pub(crate) fn read_link_within(&self, inode: &Ext4Inode, left: &mut u64) -> Result<Vec<u8>> {
        if inode.size > MAX_LINK {
            return refuse("an ext4 symbolic link", "a target past 4,096 bytes");
        }
        if inode.flags & FLAG_EXTENTS == 0 && inode.size < 60 {
            return Ok(inode.block[..inode.size as usize].to_vec());
        }
        self.read_all_within(inode, MAX_LINK, left)
    }

    /// The inode's extended attributes by full name: those in its body, then its block's.
    pub fn xattrs(&self, inode: &Ext4Inode) -> Result<BTreeMap<Vec<u8>, Vec<u8>>> {
        let mut out = BTreeMap::new();
        if !inode.in_body.is_empty() {
            parse_xattrs(&inode.in_body, &inode.in_body, &mut out)?;
        }
        if inode.xattr_block != 0 {
            let mut block = vec![0u8; self.block_size() as usize];
            self.read_block(inode.xattr_block, &mut block)?;
            if le32(&block, 0) != XATTR_MAGIC {
                return refuse("an ext4 attribute block", "a block without its magic");
            }
            parse_xattrs(&block[32..], &block, &mut out)?;
        }
        Ok(out)
    }
}

/// What an inode maps as its tree is walked.
struct Map<'a> {
    extents: Vec<Extent>,
    /// The blocks that may still be found.
    left: &'a mut u64,
    /// The blocks of the disk.
    blocks: u64,
}

impl Map<'_> {
    /// Takes `blocks` from those that are left.
    fn take(&mut self, blocks: u64) -> Result<()> {
        match self.left.checked_sub(blocks) {
            Some(left) => *self.left = left,
            None => return refuse("an ext4 disk", "inodes of more blocks than the disk has"),
        }
        Ok(())
    }

    /// Adds the next extent, joined to the last where it goes on from it.
    fn add(&mut self, extent: Extent) -> Result<()> {
        let next = self.extents.last().map_or(0, |e| e.logical + e.len);
        if extent.len == 0 || extent.logical < next {
            return refuse("an ext4 inode", "extents out of their order");
        }
        if extent.physical + extent.len > self.blocks {
            return refuse("an ext4 inode", "an extent past the disk's end");
        }
        self.take(extent.len)?;
        if let Some(last) = self.extents.last_mut()
            && extent.logical == next
            && extent.physical == last.physical + last.len
            && extent.unwritten == last.unwritten
        {
            last.len += extent.len;
        } else {
            self.extents.push(extent);
        }
        Ok(())
    }
}

/// An ACL as ext4 stores it (version 1, an ID only where an entry names one) in the form that the
/// kernel's calls show and other filesystems store (version 2, 8 bytes for each entry).
fn acl_of_disk(stored: &[u8]) -> Result<Vec<u8>> {
    /// The tags of an entry that names a user or a group.
    const NAMED: [u16; 2] = [0x02, 0x08];
    /// The tags of the owner, the owning group, the mask and the others.
    const UNNAMED: [u16; 4] = [0x01, 0x04, 0x10, 0x20];
    let malformed = || refuse("an ext4 attribute", "a malformed ACL");
    if stored.len() < 4 || le32(stored, 0) != 1 {
        return malformed();
    }
    let mut out = 2u32.to_le_bytes().to_vec();
    let mut at = 4;
    while at < stored.len() {
        if stored.len() - at < 4 || out.len() >= 4 + 8 * MAX_ACL_ENTRIES {
            return malformed();
        }
        let tag = le16(stored, at);
        out.extend_from_slice(&stored[at..at + 4]);
        at += 4;
        if NAMED.contains(&tag) && stored.len() - at >= 4 {
            out.extend_from_slice(&stored[at..at + 4]);
            at += 4;
        } else if UNNAMED.contains(&tag) {
            out.extend_from_slice(&u32::MAX.to_le_bytes());
        } else {
            return malformed();
        }
    }
    Ok(out)
}

/// Parses attribute entries from `entries`; each value's offset counts from `values`' start.
fn parse_xattrs(entries: &[u8], values: &[u8], out: &mut BTreeMap<Vec<u8>, Vec<u8>>) -> Result<()> {
    let mut at = 0usize;
    let mut total = 0u64;
    while at + 16 <= entries.len() && le32(entries, at) != 0 {
        let name_len = usize::from(entries[at]);
        let index = entries[at + 1];
        let value_offs = usize::from(le16(entries, at + 2));
        let value_inum = le32(entries, at + 4);
        let value_size = le32(entries, at + 8) as usize;
        if at + 16 + name_len > entries.len() {
            return refuse("an ext4 attribute", "a name past its body");
        }
        if value_inum != 0 {
            return refuse("an ext4 attribute", "a value in an inode of its own");
        }
        let suffix = &entries[at + 16..at + 16 + name_len];
        let prefix: &[u8] = match index {
            1 => b"user.",
            2 => b"system.posix_acl_access",
            3 => b"system.posix_acl_default",
            4 => b"trusted.",
            6 => b"security.",
            7 => b"system.",
            8 => b"system.richacl",
            _ => b"",
        };
        let Some(value) = values.get(value_offs..value_offs + value_size) else {
            return refuse("an ext4 attribute", "a value past its body");
        };
        total += (name_len + value_size) as u64;
        if total > MAX_XATTR_BYTES {
            return refuse("an ext4 attribute", "attributes past their bound");
        }
        if matches!(index, 2 | 3) {
            if !suffix.is_empty() {
                return refuse("an ext4 attribute", "an ACL with a name of its own");
            }
            out.insert(prefix.to_vec(), acl_of_disk(value)?);
        } else if !prefix.is_empty() {
            let mut name = prefix.to_vec();
            name.extend_from_slice(suffix);
            out.insert(name, value.to_vec());
        }
        at += (16 + name_len + 3) & !3;
    }
    Ok(())
}

fn read<S: ByteSource>(source: &S, offset: u64, buf: &mut [u8]) -> Result<()> {
    source
        .read_exact_at(offset, buf)
        .map_err(agentrun_error::BoxError::new)
        .context(SourceSnafu)
}

#[cfg(test)]
#[path = "ext4read.test.rs"]
pub(crate) mod tests;
