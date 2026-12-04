//! The ext4 superblock of a writable disk: its profile and the features a template accepts.

use agentrun_artifact_format::FilesystemProfile;

use crate::error::{RecipeSnafu, Result};

/// The superblock's magic.
const EXT4_MAGIC: u16 = 0xEF53;
/// `FILETYPE`: directory entries carry a type; required.
const INCOMPAT_FILETYPE: u32 = 0x2;
/// `RECOVER`: the journal needs recovery.
const INCOMPAT_RECOVER: u32 = 0x4;
/// The incompatible features a template's writable disk may carry: `FILETYPE`, `EXTENTS`,
/// `64BIT`, `MMP`, `FLEX_BG`, `CSUM_SEED` and `LARGEDIR`, the set a user-space reader of the
/// disk accepts.
pub const EXT4_ACCEPTED_INCOMPAT: u32 = 0x2 | 0x40 | 0x80 | 0x100 | 0x200 | 0x2000 | 0x4000;

/// An ext4 superblock's fields a template needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ext4Superblock {
    /// The block size.
    pub block_size: u32,
    /// The block count.
    pub blocks: u64,
    /// The inode count.
    pub inodes: u32,
    /// Compatible features.
    pub compat: u32,
    /// Incompatible features.
    pub incompat: u32,
    /// Read-only compatible features.
    pub ro_compat: u32,
    /// The filesystem UUID.
    pub uuid: [u8; 16],
}

fn disagree<T>(detail: impl Into<String>) -> Result<T> {
    RecipeSnafu {
        detail: detail.into(),
    }
    .fail()
}

impl Ext4Superblock {
    /// Decodes the superblock from the image's bytes 1024 to 2048.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 1024 {
            return disagree("an ext4 superblock shorter than 1,024 bytes");
        }
        let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let u32_at = |at: usize| {
            u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        if u16_at(0x38) != EXT4_MAGIC {
            return disagree("not an ext4 filesystem (magic)");
        }
        let log = u32_at(0x18);
        if log > 6 {
            return disagree(format!("a block size of 1 KiB << {log}"));
        }
        let incompat = u32_at(0x60);
        let mut blocks = u64::from(u32_at(0x04));
        if incompat & 0x80 != 0 {
            blocks |= u64::from(u32_at(0x150)) << 32;
        }
        let mut uuid = [0u8; 16];
        uuid.copy_from_slice(&bytes[0x68..0x78]);
        Ok(Ext4Superblock {
            block_size: 1024 << log,
            blocks,
            inodes: u32_at(0x00),
            compat: u32_at(0x5C),
            incompat,
            ro_compat: u32_at(0x64),
            uuid,
        })
    }

    /// The filesystem profile.
    pub fn profile(&self) -> FilesystemProfile {
        FilesystemProfile::Ext4 {
            block_size: self.block_size,
            incompat_features: self.incompat,
            ro_compat_features: self.ro_compat,
        }
    }

    /// Checks the superblock is a template's writable disk: 4,096-byte blocks, `FILETYPE`, no
    /// incompatible feature past the accepted set, and no journal waiting for recovery.
    pub fn check_template(&self) -> Result<FilesystemProfile> {
        if self.block_size != 4096 {
            return disagree(format!("a block size of {}", self.block_size));
        }
        if self.incompat & INCOMPAT_RECOVER != 0 {
            return disagree("journal needs recovery: not cut with its filesystem frozen");
        }
        if self.incompat & INCOMPAT_FILETYPE == 0 {
            return disagree("no FILETYPE feature");
        }
        let extra = self.incompat & !EXT4_ACCEPTED_INCOMPAT;
        if extra != 0 {
            return disagree(format!("incompatible features {extra:#x}"));
        }
        Ok(self.profile())
    }
}

#[cfg(test)]
#[path = "ext4.test.rs"]
mod tests;
