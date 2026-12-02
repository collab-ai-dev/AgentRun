//! An ext4 filesystem read in user space through a byte source, with no mount: the superblock,
//! the group descriptors, inodes, extent trees, directories (linear and hashed alike: a hashed
//! directory's index blocks read as empty entries), extended attributes in the inode and in
//! their block, and symbolic links.
//!
//! It reads the one profile a template's writable disk has (4,096-byte blocks, `FILETYPE`,
//! extents, and the features of [`crate::EXT4_ACCEPTED_INCOMPAT`]); an inode of inline data, an
//! attribute value in an inode of its own, and a file mapped by indirect blocks are refused.
//! Every read is bounded by the filesystem's own counts: an inode number past the inode count,
//! a block past the block count, an extent tree deeper than 5 levels.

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
        if inodes_per_group == 0 || blocks_per_group == 0 || inode_size < 128 {
            return refuse("an ext4 disk", "a superblock of no group");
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

    fn block_size(&self) -> u64 {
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

    /// Every extent of an inode's data, by logical block.
    pub fn extents(&self, inode: &Ext4Inode) -> Result<Vec<Extent>> {
        if inode.flags & FLAG_INLINE_DATA != 0 {
            return refuse("an ext4 inode", "inline data");
        }
        if inode.flags & FLAG_EXTENTS == 0 {
            if inode.block.iter().all(|&b| b == 0) {
                return Ok(Vec::new());
            }
            return refuse("an ext4 inode", "a file mapped by indirect blocks");
        }
        let mut out = Vec::new();
        self.walk_extents(&inode.block, MAX_DEPTH + 1, &mut out)?;
        out.sort_by_key(|extent| extent.logical);
        Ok(out)
    }

    fn walk_extents(&self, node: &[u8], depth_left: u16, out: &mut Vec<Extent>) -> Result<()> {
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
                let logical = u64::from(le32(node, at));
                let raw_len = le16(node, at + 4);
                let (len, unwritten) = if raw_len > 32_768 {
                    (raw_len - 32_768, true)
                } else {
                    (raw_len, false)
                };
                let physical =
                    (u64::from(le16(node, at + 6)) << 32) | u64::from(le32(node, at + 8));
                out.push(Extent {
                    logical,
                    len: u64::from(len),
                    physical,
                    unwritten,
                });
            } else {
                let child = u64::from(le32(node, at + 4)) | (u64::from(le16(node, at + 8)) << 32);
                let mut block = vec![0u8; self.block_size() as usize];
                self.read_block(child, &mut block)?;
                self.walk_extents(&block, depth, out)?;
            }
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
        let mut done = 0usize;
        while done < buf.len() {
            let at = offset + done as u64;
            if at >= inode.size {
                break;
            }
            let logical = at / block_size;
            let within = at % block_size;
            let want = (block_size - within)
                .min((buf.len() - done) as u64)
                .min(inode.size - at) as usize;
            let mapped = extents
                .iter()
                .find(|extent| logical >= extent.logical && logical < extent.logical + extent.len);
            if let Some(extent) = mapped.filter(|extent| !extent.unwritten) {
                let physical = extent.physical + (logical - extent.logical);
                if physical >= self.sb.blocks {
                    return refuse("an ext4 inode", "an extent past the disk's end");
                }
                read(
                    &self.source,
                    physical * block_size + within,
                    &mut buf[done..done + want],
                )?;
            }
            done += want;
        }
        Ok(())
    }

    /// The whole data of an inode, at most `limit` bytes.
    pub fn read_all(&self, inode: &Ext4Inode, limit: u64) -> Result<Vec<u8>> {
        if inode.size > limit {
            return refuse(
                "an ext4 inode",
                format!("data past its bound of {limit} bytes"),
            );
        }
        let extents = self.extents(inode)?;
        let mut out = vec![0u8; inode.size as usize];
        self.read_at(inode, &extents, 0, &mut out)?;
        Ok(out)
    }

    /// A directory's entries, without `.` and `..`, by name.
    pub fn read_dir(&self, inode: &Ext4Inode) -> Result<Vec<Ext4DirEntry>> {
        if !inode.is_dir() {
            return refuse("an ext4 inode", "a listing of no directory");
        }
        let extents = self.extents(inode)?;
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
        if inode.size > MAX_LINK {
            return refuse("an ext4 symbolic link", "a target past 4,096 bytes");
        }
        if inode.flags & FLAG_EXTENTS == 0 && inode.size < 60 {
            return Ok(inode.block[..inode.size as usize].to_vec());
        }
        self.read_all(inode, MAX_LINK)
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
        if !prefix.is_empty() {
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
