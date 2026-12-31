//! What the first mount of an ext4 disk reads of the filesystem's own structures, as ranges of the
//! disk: the superblock, the group descriptors, and each group's two bitmaps and the part of its
//! inode table that is in use. A disk that no guest has read over a served device yet has no
//! record of first reads: with this list its first mount elsewhere finds these ranges fetched, and
//! not one request at a time.
//!
//! The list is a hint. A filesystem that this does not understand, or whose numbers cannot be, has
//! none, and what is read here is bounded whatever the disk says.

use agentrun_artifact_format::Extent;

use crate::error::Result;

/// The most groups looked at: 1 TiB of 128 MiB each.
const MAX_GROUPS: u64 = 8192;
/// The most bytes that a list names.
const MAX_NAMED: u64 = 64 << 20;
/// What the disk is read by.
const BLOCK: u64 = 4096;

const MAGIC: u16 = 0xEF53;
/// The descriptors lie apart, in their own groups.
const INCOMPAT_META_BG: u32 = 0x10;
const INCOMPAT_64BIT: u32 = 0x80;
/// `GDT_CSUM` and `METADATA_CSUM`: the descriptors say what of a group was never made.
const RO_COMPAT_CSUM: u32 = 0x10 | 0x400;
const INODE_UNINIT: u16 = 0x1;
const BLOCK_UNINIT: u16 = 0x2;

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// The number whose low half is at `low` and whose high half, on a filesystem of 64-bit block
/// numbers, at `high`.
fn wide(bytes: &[u8], low: usize, high: Option<usize>) -> Option<u64> {
    let high = high.map_or(Some(0), |at| u32_at(bytes, at))?;
    Some(u64::from(u32_at(bytes, low)?) | u64::from(high) << 32)
}

/// The ranges of the disk of `size` bytes that `read` reads (at an offset and of a length that are
/// whole 4 KiB blocks), in the disk's order, neighbours joined, at most [`MAX_NAMED`] bytes. None
/// where it holds no ext4 filesystem that this understands.
pub(crate) fn of_ext4(
    read: impl Fn(u64, &mut [u8]) -> Result<()>,
    size: u64,
) -> Result<Option<Vec<Extent>>> {
    if size < BLOCK {
        return Ok(None);
    }
    let mut first = vec![0u8; BLOCK as usize];
    read(0, &mut first)?;
    let Some(layout) = first.get(1024..).and_then(|sb| Layout::of(sb, size)) else {
        return Ok(None);
    };
    let start = layout.descriptors / BLOCK * BLOCK;
    let end = (layout.descriptors + layout.groups * layout.descriptor_bytes)
        .next_multiple_of(BLOCK)
        .min(size / BLOCK * BLOCK);
    if start >= end {
        return Ok(None);
    }
    let mut table = vec![0u8; (end - start) as usize];
    read(start, &mut table)?;
    let mut ranges = vec![(0, BLOCK), (start, end)];
    let skip = (layout.descriptors - start) as usize;
    let descriptors = table.get(skip..).unwrap_or_default();
    for descriptor in descriptors
        .chunks_exact(layout.descriptor_bytes as usize)
        .take(layout.groups as usize)
    {
        // One group that cannot be says that the others need not be right either.
        let Some(group) = layout.group(descriptor) else {
            return Ok(None);
        };
        ranges.extend(group.into_iter().flatten());
    }
    Ok(Some(joined(ranges)))
}

/// `ranges` in the disk's order, neighbours joined, cut at [`MAX_NAMED`] bytes.
fn joined(mut ranges: Vec<(u64, u64)>) -> Vec<Extent> {
    ranges.retain(|(start, end)| start < end);
    ranges.sort_unstable();
    let mut out: Vec<Extent> = Vec::new();
    for (start, end) in ranges {
        match out.last_mut() {
            Some(last) if start <= last.offset + last.length => {
                last.length = last.length.max(end - last.offset);
            }
            _ => out.push(Extent {
                offset: start,
                length: end - start,
            }),
        }
    }
    let mut room = MAX_NAMED;
    for extent in &mut out {
        extent.length = extent.length.min(room);
        room -= extent.length;
    }
    out.retain(|extent| extent.length > 0);
    out
}

/// What the superblock says of where the other structures are.
struct Layout {
    block: u64,
    blocks: u64,
    groups: u64,
    /// Where the group descriptors begin, and the bytes of each.
    descriptors: u64,
    descriptor_bytes: u64,
    inodes_per_group: u64,
    inode_bytes: u64,
    /// Whether the descriptors say what of their group was never made.
    says_unused: bool,
}

impl Layout {
    fn of(sb: &[u8], size: u64) -> Option<Layout> {
        let incompat = u32_at(sb, 0x60)?;
        let log = u32_at(sb, 0x18)?;
        if u16_at(sb, 0x38)? != MAGIC || log > 6 || incompat & INCOMPAT_META_BG != 0 {
            return None;
        }
        let block = 1024u64 << log;
        let is_wide = incompat & INCOMPAT_64BIT != 0;
        let blocks = wide(sb, 0x04, is_wide.then_some(0x150))?;
        let first = u64::from(u32_at(sb, 0x14)?);
        let per_group = u64::from(u32_at(sb, 0x20)?);
        let inodes_per_group = u64::from(u32_at(sb, 0x28)?);
        // The first revision had inodes of one size.
        let inode_bytes = match u32_at(sb, 0x4C)? {
            0 => 128,
            _ => u64::from(u16_at(sb, 0x58)?),
        };
        let descriptor_bytes = if is_wide {
            u64::from(u16_at(sb, 0xFE)?)
        } else {
            32
        };
        let fits = per_group > 0
            && first < blocks
            && blocks <= size / block
            && inodes_per_group <= 8 * block
            && (128..=block).contains(&inode_bytes)
            && (if is_wide { 64 } else { 32 }..=1024).contains(&descriptor_bytes);
        if !fits {
            return None;
        }
        Some(Layout {
            block,
            blocks,
            groups: (blocks - first).div_ceil(per_group).min(MAX_GROUPS),
            descriptors: (first + 1) * block,
            descriptor_bytes,
            inodes_per_group,
            inode_bytes,
            says_unused: u32_at(sb, 0x64)? & RO_COMPAT_CSUM != 0,
        })
    }

    /// The block bitmap, the inode bitmap and the used part of the inode table that `descriptor`
    /// names, as ranges of the disk.
    fn group(&self, descriptor: &[u8]) -> Option<[Option<(u64, u64)>; 3]> {
        let high = |at: usize| (descriptor.len() >= 64).then_some(at);
        let (flags, unused) = if self.says_unused {
            let unused = u64::from(u16_at(descriptor, 0x1C)?);
            let above = high(0x32).map_or(Some(0), |at| u16_at(descriptor, at))?;
            (u16_at(descriptor, 0x12)?, unused | u64::from(above) << 16)
        } else {
            (0, 0)
        };
        let range = |at: u64, bytes: u64| {
            let end = at.checked_mul(self.block)?.checked_add(bytes)?;
            (at > 0 && end <= self.blocks * self.block).then_some((at * self.block, end))
        };
        let blocks_at = wide(descriptor, 0x0, high(0x20))?;
        let inodes_at = wide(descriptor, 0x4, high(0x24))?;
        let table_at = wide(descriptor, 0x8, high(0x28))?;
        let mut named = [None; 3];
        if flags & BLOCK_UNINIT == 0 {
            named[0] = Some(range(blocks_at, self.block)?);
        }
        if flags & INODE_UNINIT == 0 {
            named[1] = Some(range(inodes_at, self.block)?);
            let used = self.inodes_per_group.saturating_sub(unused) * self.inode_bytes;
            named[2] = Some(range(table_at, used)?);
        }
        Some(named)
    }
}

#[cfg(test)]
#[path = "mount_reads.test.rs"]
mod tests;
