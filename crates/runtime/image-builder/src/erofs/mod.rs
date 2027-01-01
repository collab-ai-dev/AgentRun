//! EROFS images: the on-disk format a template's layers and images of metadata use, a writer,
//! a reader, and the merge of layers into an image of metadata.
//!
//! The writer produces the one layout a template needs: 4,096-byte blocks, no compression,
//! regular files' data never inlined and block-aligned (so a guest can map each file directly),
//! directories and symbolic links with their tails inlined beside their inodes, extended
//! attributes inline, and, in an image of metadata, each file's data mapped by one chunk from
//! the layer that holds it through the device table. Inodes and directories come first, so the
//! image's metadata is one prefix. The same tree and options give the same bytes.

mod merge;
mod read;
mod write;

use agentrun_artifact_format::FilesystemProfile;

use crate::error::{Result, bad_erofs};

pub use merge::{check_metadata_image, import_layer, merge_layers};
pub use read::{ChunkMapping, DirEntry, ErofsImage, FileSource, FileSourceError, Inode, InodeData};
pub use write::{ErofsOptions, WriteSummary, write_image};

/// The superblock's magic.
pub const MAGIC: u32 = 0xE0F5_E1E2;
/// Where the superblock starts.
pub const SUPER_OFFSET: u64 = 1024;
/// The superblock's size.
pub const SUPER_BYTES: usize = 128;
/// The block size of every image this crate writes.
pub const BLOCK_SIZE: u64 = 4096;
/// Its shift.
pub const BLOCK_BITS: u8 = 12;
/// Images are padded with zeros to whole units of this size.
pub const PAD_BYTES: u64 = 2 << 20;
/// The largest image of metadata.
pub const MAX_METADATA_IMAGE_BYTES: u64 = 256 << 20;
/// A block address that maps nothing.
pub const NULL_ADDR: u32 = u32::MAX;
/// The size of one inode slot: a node ID counts slots from the metadata area's start.
pub const SLOT_BYTES: u64 = 32;
/// A compact inode.
pub const COMPACT_INODE_BYTES: u64 = 32;
/// An extended inode.
pub const EXTENDED_INODE_BYTES: u64 = 64;
/// A directory entry.
pub const DIRENT_BYTES: u64 = 12;
/// A device table slot.
pub const DEVICE_SLOT_BYTES: u64 = 128;
/// The longest name.
pub const MAX_NAME_BYTES: usize = 255;

/// Compatible feature: the superblock carries a CRC32C.
pub const COMPAT_SB_CHKSUM: u32 = 0x1;
/// Incompatible feature: zero padding of compressed data.
pub const INCOMPAT_ZERO_PADDING: u32 = 0x1;
/// Incompatible feature: chunk-based files.
pub const INCOMPAT_CHUNKED_FILE: u32 = 0x4;
/// Incompatible feature: a device table.
pub const INCOMPAT_DEVICE_TABLE: u32 = 0x8;
/// The incompatible features a reader accepts.
pub const ACCEPTED_INCOMPAT: u32 =
    INCOMPAT_ZERO_PADDING | INCOMPAT_CHUNKED_FILE | INCOMPAT_DEVICE_TABLE;

/// Data layout: plain blocks.
pub const LAYOUT_FLAT_PLAIN: u8 = 0;
/// Data layout: plain blocks and a tail beside the inode.
pub const LAYOUT_FLAT_INLINE: u8 = 2;
/// Data layout: chunks.
pub const LAYOUT_CHUNK_BASED: u8 = 4;
/// Chunk format: the chunk size's shift above the block size.
pub const CHUNK_FORMAT_BLKBITS_MASK: u16 = 0x1f;
/// Chunk format: chunk indexes (device and block) rather than a block map.
pub const CHUNK_FORMAT_INDEXES: u16 = 0x20;
/// A chunk index.
pub const CHUNK_INDEX_BYTES: u64 = 8;

/// Directory entry file types.
pub const FT_REG_FILE: u8 = 1;
/// A directory.
pub const FT_DIR: u8 = 2;
/// A character device.
pub const FT_CHRDEV: u8 = 3;
/// A block device.
pub const FT_BLKDEV: u8 = 4;
/// A FIFO.
pub const FT_FIFO: u8 = 5;
/// A socket.
pub const FT_SOCK: u8 = 6;
/// A symbolic link.
pub const FT_SYMLINK: u8 = 7;

/// The extended attribute name prefixes an image holds, by index.
pub const XATTR_PREFIXES: [(u8, &[u8]); 5] = [
    (1, b"user."),
    (2, b"system.posix_acl_access"),
    (3, b"system.posix_acl_default"),
    (4, b"trusted."),
    (6, b"security."),
];

/// The index and suffix an image stores an attribute name under.
pub fn split_xattr_name(name: &[u8]) -> Option<(u8, &[u8])> {
    for (index, prefix) in XATTR_PREFIXES {
        if index == 2 || index == 3 {
            if name == prefix {
                return Some((index, &[]));
            }
        } else if let Some(suffix) = name.strip_prefix(prefix)
            && !suffix.is_empty()
            && suffix.len() <= MAX_NAME_BYTES
        {
            return Some((index, suffix));
        }
    }
    None
}

/// The full attribute name of an index and suffix.
pub fn join_xattr_name(index: u8, suffix: &[u8]) -> Option<Vec<u8>> {
    let (_, prefix) = XATTR_PREFIXES.iter().find(|(i, _)| *i == index)?;
    let mut name = prefix.to_vec();
    name.extend_from_slice(suffix);
    Some(name)
}

/// Encodes a device number as the kernel's new encoding.
pub fn encode_rdev(major: u32, minor: u32) -> u32 {
    (minor & 0xff) | ((major & 0xfff) << 8) | ((minor & !0xff) << 12)
}

/// Decodes a device number from the kernel's new encoding.
pub fn decode_rdev(rdev: u32) -> (u32, u32) {
    (
        (rdev & 0xf_ff00) >> 8,
        (rdev & 0xff) | ((rdev >> 12) & 0xf_ff00),
    )
}

/// The lower-case, hyphenated text of a UUID: what a device table slot's tag holds.
pub fn uuid_text(uuid: &[u8; 16]) -> String {
    let hex = hex::encode(uuid);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// One device table slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeviceSlot {
    /// The device's tag: a layer's UUID text, NUL padded.
    pub tag: [u8; 64],
    /// The device's blocks.
    pub blocks: u64,
    /// The device's first block in a unified address space (0: none).
    pub uniaddr: u64,
}

impl DeviceSlot {
    /// The slot of a layer with `uuid` and `blocks`.
    pub fn for_layer(uuid: &[u8; 16], blocks: u64) -> Self {
        let mut tag = [0u8; 64];
        let text = uuid_text(uuid);
        tag[..text.len()].copy_from_slice(text.as_bytes());
        DeviceSlot {
            tag,
            blocks,
            uniaddr: 0,
        }
    }

    /// The tag's text, up to its first NUL.
    pub fn tag_text(&self) -> &[u8] {
        let end = self
            .tag
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.tag.len());
        &self.tag[..end]
    }

    pub(crate) fn encode(&self) -> [u8; DEVICE_SLOT_BYTES as usize] {
        let mut out = [0u8; DEVICE_SLOT_BYTES as usize];
        out[..64].copy_from_slice(&self.tag);
        out[64..68].copy_from_slice(&(self.blocks as u32).to_le_bytes());
        out[68..72].copy_from_slice(&(self.uniaddr as u32).to_le_bytes());
        out[72..76].copy_from_slice(&((self.blocks >> 32) as u32).to_le_bytes());
        out[76..78].copy_from_slice(&((self.uniaddr >> 32) as u16).to_le_bytes());
        out
    }

    pub(crate) fn decode(bytes: &[u8]) -> Result<Self> {
        let Some(bytes) = bytes.get(..DEVICE_SLOT_BYTES as usize) else {
            return bad_erofs("a device slot past the image");
        };
        let mut tag = [0u8; 64];
        tag.copy_from_slice(&bytes[..64]);
        let lo = u64::from(le32(bytes, 64));
        let uni_lo = u64::from(le32(bytes, 68));
        let hi = u64::from(le32(bytes, 72));
        let uni_hi = u64::from(le16(bytes, 76));
        Ok(DeviceSlot {
            tag,
            blocks: lo | (hi << 32),
            uniaddr: uni_lo | (uni_hi << 32),
        })
    }
}

/// An EROFS superblock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Superblock {
    /// The stored CRC32C, where the compatible feature says it is.
    pub checksum: u32,
    /// Compatible features.
    pub feature_compat: u32,
    /// The block size's shift.
    pub blkszbits: u8,
    /// Extra superblock slots of 16 bytes.
    pub sb_extslots: u8,
    /// The root directory's node ID.
    pub root_nid: u16,
    /// The number of inodes.
    pub inos: u64,
    /// The build time, the base of compact inodes' times.
    pub build_time: u64,
    /// Its nanoseconds.
    pub build_time_nsec: u32,
    /// The image's blocks.
    pub blocks: u32,
    /// The first block of the metadata area.
    pub meta_blkaddr: u32,
    /// The first block of the shared attribute area.
    pub xattr_blkaddr: u32,
    /// The filesystem UUID.
    pub uuid: [u8; 16],
    /// The volume label, NUL padded.
    pub volume_name: [u8; 16],
    /// Incompatible features.
    pub feature_incompat: u32,
    /// Compression algorithms or LZ4 distance; 0 in an uncompressed image.
    pub u1: u16,
    /// Devices besides the primary one.
    pub extra_devices: u16,
    /// The device table's offset in slots of 128 bytes.
    pub devt_slotoff: u16,
    /// The directory block size's shift above the block size.
    pub dirblkbits: u8,
    /// Long attribute-name prefixes.
    pub xattr_prefix_count: u8,
    /// Where they start.
    pub xattr_prefix_start: u32,
    /// The packed inode, or 0.
    pub packed_nid: u64,
}

pub(crate) fn le16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

pub(crate) fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

pub(crate) fn le64(bytes: &[u8], at: usize) -> u64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&bytes[at..at + 8]);
    u64::from_le_bytes(b)
}

impl Superblock {
    /// The block size.
    pub fn block_size(&self) -> u64 {
        1 << self.blkszbits
    }

    /// The label, up to its first NUL.
    pub fn label(&self) -> &[u8] {
        let end = self
            .volume_name
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.volume_name.len());
        &self.volume_name[..end]
    }

    /// The filesystem profile the superblock states: file data is inlined unless the label
    /// is the recipe's `ar-noinline`.
    pub fn profile(&self) -> FilesystemProfile {
        FilesystemProfile::Erofs {
            block_size: 1 << self.blkszbits,
            inline_data: self.label() != crate::recipe::LABEL_NOINLINE.as_bytes(),
            incompat_features: self.feature_incompat,
            extra_devices: self.extra_devices,
        }
    }

    /// Encodes the superblock (its checksum as stored).
    pub fn encode(&self) -> [u8; SUPER_BYTES] {
        let mut out = [0u8; SUPER_BYTES];
        out[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        out[4..8].copy_from_slice(&self.checksum.to_le_bytes());
        out[8..12].copy_from_slice(&self.feature_compat.to_le_bytes());
        out[12] = self.blkszbits;
        out[13] = self.sb_extslots;
        out[14..16].copy_from_slice(&self.root_nid.to_le_bytes());
        out[16..24].copy_from_slice(&self.inos.to_le_bytes());
        out[24..32].copy_from_slice(&self.build_time.to_le_bytes());
        out[32..36].copy_from_slice(&self.build_time_nsec.to_le_bytes());
        out[36..40].copy_from_slice(&self.blocks.to_le_bytes());
        out[40..44].copy_from_slice(&self.meta_blkaddr.to_le_bytes());
        out[44..48].copy_from_slice(&self.xattr_blkaddr.to_le_bytes());
        out[48..64].copy_from_slice(&self.uuid);
        out[64..80].copy_from_slice(&self.volume_name);
        out[80..84].copy_from_slice(&self.feature_incompat.to_le_bytes());
        out[84..86].copy_from_slice(&self.u1.to_le_bytes());
        out[86..88].copy_from_slice(&self.extra_devices.to_le_bytes());
        out[88..90].copy_from_slice(&self.devt_slotoff.to_le_bytes());
        out[90] = self.dirblkbits;
        out[91] = self.xattr_prefix_count;
        out[92..96].copy_from_slice(&self.xattr_prefix_start.to_le_bytes());
        out[96..104].copy_from_slice(&self.packed_nid.to_le_bytes());
        out
    }

    /// Decodes a superblock's 128 bytes; refuses another magic or an unusable block size.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < SUPER_BYTES {
            return bad_erofs("a superblock shorter than 128 bytes");
        }
        let magic = le32(bytes, 0);
        if magic != MAGIC {
            return bad_erofs(format!("magic {magic:#010x}, not {MAGIC:#010x}"));
        }
        let mut uuid = [0u8; 16];
        uuid.copy_from_slice(&bytes[48..64]);
        let mut volume_name = [0u8; 16];
        volume_name.copy_from_slice(&bytes[64..80]);
        let sb = Superblock {
            checksum: le32(bytes, 4),
            feature_compat: le32(bytes, 8),
            blkszbits: bytes[12],
            sb_extslots: bytes[13],
            root_nid: le16(bytes, 14),
            inos: le64(bytes, 16),
            build_time: le64(bytes, 24),
            build_time_nsec: le32(bytes, 32),
            blocks: le32(bytes, 36),
            meta_blkaddr: le32(bytes, 40),
            xattr_blkaddr: le32(bytes, 44),
            uuid,
            volume_name,
            feature_incompat: le32(bytes, 80),
            u1: le16(bytes, 84),
            extra_devices: le16(bytes, 86),
            devt_slotoff: le16(bytes, 88),
            dirblkbits: bytes[90],
            xattr_prefix_count: bytes[91],
            xattr_prefix_start: le32(bytes, 92),
            packed_nid: le64(bytes, 96),
        };
        if !(9..=16).contains(&sb.blkszbits) {
            return bad_erofs(format!("a block size of 2^{}", sb.blkszbits));
        }
        Ok(sb)
    }
}

/// The superblock CRC32C over `block` (the image's first block), its checksum field read as
/// zero: the kernel's raw CRC32C seeded with all ones.
pub fn superblock_checksum(block: &[u8]) -> u32 {
    let mut copy = block[SUPER_OFFSET as usize..].to_vec();
    copy[4..8].fill(0);
    !agentrun_artifact_format::crc32c(&copy)
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
