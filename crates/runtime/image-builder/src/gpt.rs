//! The partition table of a whole disk, checked before the disk becomes a template.
//!
//! A whole disk is a Windows or macOS guest's: its filesystems are never opened, mounted or
//! guessed. What is checked is what its firmware reads first, both copies of the table, because
//! a disk whose sectors are not the size it is said to have boots into nothing, and a guest
//! that boots into nothing is noticed only when its create runs out of time.

use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::Path;

use agentrun_artifact_format::SectorGeometry;
use flate2::Crc;
use snafu::ResultExt;

use crate::error::{IoSnafu, Result, refuse};

const WHAT: &str = "a whole disk";
const SIGNATURE: &[u8; 8] = b"EFI PART";
const REVISION: u32 = 0x0001_0000;
const HEADER_BYTES: usize = 92;
const ENTRY_BYTES: u32 = 128;
const MAX_TABLE_BYTES: u64 = 4 << 20;
/// The blocks an encoded disk is made of.
const LOGICAL_BLOCK: u64 = 4_096;

/// The type of an EFI system partition, `C12A7328-F81F-11D2-BA4B-00A0C93EC93B`, as a disk
/// holds it.
const EFI_SYSTEM: [u8; 16] = [
    0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0x00, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b,
];

/// One copy of the header, without what differs between the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Header {
    disk: [u8; 16],
    first: u64,
    last: u64,
    count: u32,
    stride: u32,
    table_crc: u32,
}

/// What a disk's partition table says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WholeDisk {
    /// The disk's size in bytes.
    pub size_bytes: u64,
    /// How many partitions it has.
    pub partitions: usize,
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    let mut out = [0; 4];
    out.copy_from_slice(&bytes[at..at + 4]);
    u32::from_le_bytes(out)
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    let mut out = [0; 8];
    out.copy_from_slice(&bytes[at..at + 8]);
    u64::from_le_bytes(out)
}

fn crc(bytes: &[u8]) -> u32 {
    let mut crc = Crc::new();
    crc.update(bytes);
    crc.sum()
}

/// The header in the sector `bytes`, which is the sector `here`, and the sector its partition
/// table begins at; `peer` is the other copy's sector.
fn header(bytes: &[u8], which: &str, here: u64, peer: u64) -> Result<(Header, u64)> {
    if &bytes[..8] != SIGNATURE {
        return refuse(
            WHAT,
            format!(
                "no {which} GPT header at sector {here} of {} bytes: the disk has no such table, \
                 or its sectors have another size",
                bytes.len()
            ),
        );
    }
    let size = u32_at(bytes, 12) as usize;
    if u32_at(bytes, 8) != REVISION
        || !(HEADER_BYTES..=bytes.len()).contains(&size)
        || u32_at(bytes, 20) != 0
    {
        return refuse(
            WHAT,
            format!("the {which} GPT header is not of revision 1.0"),
        );
    }
    if u64_at(bytes, 24) != here || u64_at(bytes, 32) != peer {
        return refuse(
            WHAT,
            format!(
                "the {which} GPT header is not at its own sector, or names another copy: the \
                 image was cut or grown after it was partitioned"
            ),
        );
    }
    let mut checked = bytes[..size].to_vec();
    checked[16..20].fill(0);
    if crc(&checked) != u32_at(bytes, 16) {
        return refuse(
            WHAT,
            format!("the {which} GPT header's checksum is another"),
        );
    }
    let mut disk = [0; 16];
    disk.copy_from_slice(&bytes[56..72]);
    let header = Header {
        disk,
        first: u64_at(bytes, 40),
        last: u64_at(bytes, 48),
        count: u32_at(bytes, 80),
        stride: u32_at(bytes, 84),
        table_crc: u32_at(bytes, 88),
    };
    if header.disk == [0; 16]
        || header.first > header.last
        || header.count == 0
        || header.stride < ENTRY_BYTES
        || !header.stride.is_multiple_of(ENTRY_BYTES)
        || header.table_bytes() > MAX_TABLE_BYTES
    {
        return refuse(
            WHAT,
            format!("the {which} GPT header names no disk, or a partition table of no usable form"),
        );
    }
    Ok((header, u64_at(bytes, 72)))
}

impl Header {
    fn table_bytes(&self) -> u64 {
        u64::from(self.count) * u64::from(self.stride)
    }
}

impl WholeDisk {
    /// Checks the disk image at `path`, whose sectors have the sizes of `geometry`: a protective
    /// MBR, two equal and intact copies of a GPT where the image's own ends put them, an EFI
    /// system partition, and partitions that lie inside the disk and beside each other.
    pub fn check(path: &Path, geometry: SectorGeometry) -> Result<WholeDisk> {
        let file = File::open(path).context(IoSnafu {
            action: "open the disk",
            path,
        })?;
        let size = file
            .metadata()
            .context(IoSnafu {
                action: "stat the disk",
                path,
            })?
            .len();
        let sector = u64::from(geometry.logical_sector_bytes);
        if !sector.is_power_of_two() || !(512..=65_536).contains(&sector) {
            return refuse(WHAT, format!("sectors of {sector} bytes"));
        }
        if size < sector * 6 || !size.is_multiple_of(sector) || !size.is_multiple_of(LOGICAL_BLOCK)
        {
            return refuse(
                WHAT,
                format!("{size} bytes, not whole blocks of 4,096 bytes and sectors of {sector}"),
            );
        }
        let read = |at: u64, bytes: &mut [u8]| {
            file.read_exact_at(bytes, at).context(IoSnafu {
                action: "read the partition table",
                path,
            })
        };
        let backup_at = size / sector - 1;
        let mut bytes = vec![0; geometry.logical_sector_bytes as usize];
        read(0, &mut bytes)?;
        if bytes[510..512] != [0x55, 0xaa] || !(0..4).any(|of| bytes[446 + 16 * of + 4] == 0xee) {
            return refuse(WHAT, "no protective MBR: firmware boots a GPT disk alone");
        }
        read(sector, &mut bytes)?;
        let (primary, primary_table) = header(&bytes, "primary", 1, backup_at)?;
        read(backup_at * sector, &mut bytes)?;
        let (backup, backup_table) = header(&bytes, "backup", backup_at, 1)?;
        if primary != backup {
            return refuse(WHAT, "the two GPT headers disagree");
        }
        let table_sectors = primary.table_bytes().div_ceil(sector);
        let ends = |table: u64, by: u64| {
            table
                .checked_add(table_sectors)
                .is_some_and(|end| end <= by)
        };
        if primary_table < 2
            || !ends(primary_table, primary.first)
            || primary.last >= backup_table
            || !ends(backup_table, backup_at)
        {
            return refuse(
                WHAT,
                "a GPT partition table overlaps what partitions may use",
            );
        }
        // At most 4 MiB, as the header's check bounds it.
        let mut table = vec![0; primary.table_bytes() as usize];
        read(primary_table * sector, &mut table)?;
        if crc(&table) != primary.table_crc {
            return refuse(WHAT, "the GPT partition table's checksum is another");
        }
        let mut other = vec![0; table.len()];
        read(backup_table * sector, &mut other)?;
        if table != other {
            return refuse(WHAT, "the backup GPT partition table differs");
        }
        let partitions = check_partitions(&table, &primary)?;
        Ok(WholeDisk {
            size_bytes: size,
            partitions,
        })
    }
}

/// Checks the partitions of `table`, and answers how many there are.
fn check_partitions(table: &[u8], header: &Header) -> Result<usize> {
    let mut ranges = Vec::new();
    let mut has_efi = false;
    for entry in table.chunks_exact(header.stride as usize) {
        if entry[..16] == [0; 16] {
            continue;
        }
        let (first, last) = (u64_at(entry, 32), u64_at(entry, 40));
        if first > last || first < header.first || last > header.last {
            return refuse(WHAT, "a partition lies outside what partitions may use");
        }
        has_efi |= entry[..16] == EFI_SYSTEM;
        ranges.push((first, last));
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[0].1 >= pair[1].0) {
        return refuse(WHAT, "two partitions overlap");
    }
    if !has_efi {
        return refuse(
            WHAT,
            "no EFI system partition: firmware finds nothing to boot",
        );
    }
    Ok(ranges.len())
}

#[cfg(test)]
#[path = "gpt.test.rs"]
mod tests;
