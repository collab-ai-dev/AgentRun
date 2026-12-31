//! The macOS agent disk: a 64 MiB raw GPT image whose one basic data partition (type `0700`)
//! holds one FAT32 volume `ARAGENT` with the agent and the desktop helper, under a disk GUID and a
//! partition GUID fixed for macOS. macOS mounts the volume at `/Volumes/ARAGENT`, where launchd
//! runs the agent.
//!
//! [`build`] lays the image out byte for byte and the same files always make the same bytes: a
//! protective MBR, the primary and backup GPT headers and entry arrays with their CRCs, and a
//! FAT32 volume of 512-byte clusters whose root holds the volume label and each file under its
//! long name, its clusters contiguous. [`attestation`] writes the disk's manifest. The layout is
//! the Windows agent disk's, under the macOS GUIDs, which the wire names beside the Windows ones.

use std::fmt::Write as _;

use agentrun_guest_wire::GuestWireVersion;
use sha2::{Digest, Sha256};
use snafu::ensure;

use crate::error::{DiskSnafu, Error};

/// The image's size.
pub const DISK_BYTES: usize = 64 << 20;

/// The sector size: logical and physical.
pub const SECTOR_BYTES: usize = 512;

/// The disk GUID of a macOS agent disk.
pub const DISK_GUID: &str = agentrun_guest_wire::attestation::MACOS_AGENT_DISK.disk_guid;

/// The partition GUID of a macOS agent disk.
pub const PARTITION_GUID: &str = agentrun_guest_wire::attestation::MACOS_AGENT_DISK.partition_guid;

/// The GPT type of a basic data partition (`0700`).
pub const BASIC_DATA_TYPE: &str = "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7";

/// The FAT32 volume's label.
pub const VOLUME_LABEL: &str = agentrun_guest_wire::attestation::AGENT_DISK_LABEL;

/// The first sector of the partition: 1 MiB in.
pub const PARTITION_FIRST_LBA: u64 = 2048;

const SECTORS: u64 = (DISK_BYTES / SECTOR_BYTES) as u64;
const ENTRY_COUNT: u32 = 128;
const ENTRY_BYTES: u32 = 128;
const ENTRY_SECTORS: u64 = (ENTRY_COUNT * ENTRY_BYTES) as u64 / SECTOR_BYTES as u64;
const FIRST_USABLE_LBA: u64 = 2 + ENTRY_SECTORS;
const LAST_USABLE_LBA: u64 = SECTORS - 2 - ENTRY_SECTORS;
const PARTITION_LAST_LBA: u64 = LAST_USABLE_LBA;
const RESERVED_SECTORS: u32 = 32;
const FAT_COUNT: u32 = 2;
const END_OF_CHAIN: u32 = 0x0FFF_FFFF;
const DIRECTORY_ENTRY_BYTES: usize = 32;
/// 1980-01-01, the earliest FAT date: the image carries no build time.
const FAT_DATE: u16 = (1 << 5) | 1;

/// Where macOS mounts the volume.
pub const VOLUME_MOUNT: &str = "/Volumes/ARAGENT";

/// A GUID's 16 bytes in GPT's mixed-endian layout: the first three fields little-endian.
pub fn guid_bytes(text: &str) -> Option<[u8; 16]> {
    let parts: Vec<&str> = text.split('-').collect();
    let lengths = [8, 4, 4, 4, 12];
    if parts.len() != 5
        || parts
            .iter()
            .zip(lengths)
            .any(|(part, len)| part.len() != len)
    {
        return None;
    }
    let mut hex = [0u8; 16];
    let digits: String = parts.concat();
    for (index, byte) in hex.iter_mut().enumerate() {
        *byte = u8::from_str_radix(digits.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    let mut out = hex;
    out[0..4].copy_from_slice(&[hex[3], hex[2], hex[1], hex[0]]);
    out[4..6].copy_from_slice(&[hex[5], hex[4]]);
    out[6..8].copy_from_slice(&[hex[7], hex[6]]);
    Some(out)
}

/// The CRC-32 GPT uses (IEEE 802.3, reflected).
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn put_u16(buf: &mut [u8], at: usize, value: u16) {
    buf[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(buf: &mut [u8], at: usize, value: u32) {
    buf[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u64(buf: &mut [u8], at: usize, value: u64) {
    buf[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

fn sector(disk: &mut [u8], lba: u64) -> &mut [u8] {
    let at = lba as usize * SECTOR_BYTES;
    &mut disk[at..at + SECTOR_BYTES]
}

/// One file the volume holds.
#[derive(Clone, Copy, Debug)]
pub struct DiskFile<'a> {
    /// Its long name.
    pub name: &'a str,
    /// Its bytes.
    pub bytes: &'a [u8],
}

/// The FAT32 geometry of the partition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FatGeometry {
    /// The volume's sectors.
    pub sectors: u32,
    /// The sectors of one FAT.
    pub fat_sectors: u32,
    /// The data clusters, each one sector.
    pub clusters: u32,
}

impl FatGeometry {
    /// The geometry of the agent disk's partition.
    pub fn of_partition() -> FatGeometry {
        let sectors = (PARTITION_LAST_LBA - PARTITION_FIRST_LBA + 1) as u32;
        let mut fat_sectors = 1u32;
        loop {
            let clusters = sectors - RESERVED_SECTORS - FAT_COUNT * fat_sectors;
            let need = ((clusters + 2) * 4).div_ceil(SECTOR_BYTES as u32);
            if need <= fat_sectors {
                return FatGeometry {
                    sectors,
                    fat_sectors,
                    clusters,
                };
            }
            fat_sectors = need;
        }
    }

    /// The volume sector of the first data cluster.
    pub fn data_sector(&self) -> u32 {
        RESERVED_SECTORS + FAT_COUNT * self.fat_sectors
    }
}

/// The short name of the `index`th long name (from 1): `NAME~N.EXT`, uppercase.
fn short_name(long: &str, index: usize) -> [u8; 11] {
    let mut out = [b' '; 11];
    let (stem, ext) = match long.rfind('.') {
        Some(dot) if dot > 0 => (&long[..dot], &long[dot + 1..]),
        _ => (long, ""),
    };
    let clean = |text: &str| -> Vec<u8> {
        text.bytes()
            .filter(u8::is_ascii_alphanumeric)
            .map(|b| b.to_ascii_uppercase())
            .collect()
    };
    let tail = format!("~{index}");
    let stem = clean(stem);
    let keep = stem.len().min(8 - tail.len());
    out[..keep].copy_from_slice(&stem[..keep]);
    out[keep..keep + tail.len()].copy_from_slice(tail.as_bytes());
    let ext = clean(ext);
    let take = ext.len().min(3);
    out[8..8 + take].copy_from_slice(&ext[..take]);
    out
}

/// The checksum a long name's entries carry of its short name.
fn short_name_checksum(name: &[u8; 11]) -> u8 {
    name.iter()
        .fold(0u8, |sum, &b| sum.rotate_right(1).wrapping_add(b))
}

/// The directory entries of one file: its long name's entries, last part first, then its short
/// entry.
fn file_entries(long: &str, short: [u8; 11], first_cluster: u32, size: u32) -> Vec<[u8; 32]> {
    let units: Vec<u16> = long.encode_utf16().collect();
    let parts = units.len().div_ceil(13);
    let checksum = short_name_checksum(&short);
    let mut entries = Vec::with_capacity(parts + 1);
    for part in (0..parts).rev() {
        let mut entry = [0u8; 32];
        let order = (part + 1) as u8 | if part + 1 == parts { 0x40 } else { 0 };
        entry[0] = order;
        entry[11] = 0x0F;
        entry[13] = checksum;
        let offsets = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
        for (slot, at) in offsets.into_iter().enumerate() {
            let index = part * 13 + slot;
            let unit = match index.cmp(&units.len()) {
                std::cmp::Ordering::Less => units[index],
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 0xFFFF,
            };
            put_u16(&mut entry, at, unit);
        }
        entries.push(entry);
    }
    let mut entry = [0u8; 32];
    entry[..11].copy_from_slice(&short);
    entry[11] = 0x20;
    put_u16(&mut entry, 16, FAT_DATE);
    put_u16(&mut entry, 18, FAT_DATE);
    put_u16(&mut entry, 20, (first_cluster >> 16) as u16);
    put_u16(&mut entry, 24, FAT_DATE);
    put_u16(&mut entry, 26, first_cluster as u16);
    put_u32(&mut entry, 28, size);
    entries.push(entry);
    entries
}

fn label_entry() -> [u8; 32] {
    let mut entry = [b' '; 32];
    entry[11..].fill(0);
    entry[..VOLUME_LABEL.len()].copy_from_slice(VOLUME_LABEL.as_bytes());
    entry[11] = 0x08;
    put_u16(&mut entry, 24, FAT_DATE);
    entry
}

/// Lays out the agent disk holding `files`.
pub fn build(files: &[DiskFile<'_>]) -> Result<Vec<u8>, Error> {
    let disk_guid = guid_bytes(DISK_GUID).ok_or_else(|| bad("the disk GUID"))?;
    let partition_guid = guid_bytes(PARTITION_GUID).ok_or_else(|| bad("the partition GUID"))?;
    let type_guid = guid_bytes(BASIC_DATA_TYPE).ok_or_else(|| bad("the partition type"))?;
    let geometry = FatGeometry::of_partition();
    let cluster_bytes = SECTOR_BYTES as u32;

    // The root directory: the label, then each file's entries.
    let mut entries = vec![label_entry()];
    let mut layout = Vec::with_capacity(files.len());
    let mut next_cluster = 2u32;
    let root_entries = 1 + files
        .iter()
        .map(|file| file.name.encode_utf16().count().div_ceil(13) + 1)
        .sum::<usize>();
    let root_clusters = (root_entries * DIRECTORY_ENTRY_BYTES).div_ceil(SECTOR_BYTES) as u32;
    next_cluster += root_clusters;
    for (index, file) in files.iter().enumerate() {
        ensure!(
            !file.name.is_empty() && file.name.len() <= 255,
            DiskSnafu {
                reason: format!("the file name `{}` is empty or too long", file.name),
            }
        );
        let size = u32::try_from(file.bytes.len()).map_err(|_| bad("a file over 4 GiB"))?;
        let clusters = size.div_ceil(cluster_bytes);
        let first = if clusters == 0 { 0 } else { next_cluster };
        entries.extend(file_entries(
            file.name,
            short_name(file.name, index + 1),
            first,
            size,
        ));
        layout.push((first, clusters));
        next_cluster += clusters;
    }
    let used = next_cluster - 2;
    ensure!(
        used <= geometry.clusters,
        DiskSnafu {
            reason: format!(
                "the files take {used} clusters; the volume has {}",
                geometry.clusters
            ),
        }
    );

    let mut disk = vec![0u8; DISK_BYTES];
    write_gpt(&mut disk, disk_guid, partition_guid, type_guid);

    let volume = PARTITION_FIRST_LBA;
    let boot = boot_sector(&geometry, partition_guid);
    let info = fs_info(geometry.clusters - used, next_cluster);
    for (offset, bytes) in [(0, &boot), (1, &info), (6, &boot), (7, &info)] {
        sector(&mut disk, volume + offset).copy_from_slice(bytes);
    }

    // The FATs: the two reserved entries, the root's chain, then each file's.
    let mut fat = vec![0u8; geometry.fat_sectors as usize * SECTOR_BYTES];
    put_u32(&mut fat, 0, 0x0FFF_FFF8);
    put_u32(&mut fat, 4, END_OF_CHAIN);
    let mut chain = |first: u32, count: u32| {
        for cluster in first..first + count {
            let next = if cluster + 1 == first + count {
                END_OF_CHAIN
            } else {
                cluster + 1
            };
            put_u32(&mut fat, cluster as usize * 4, next);
        }
    };
    chain(2, root_clusters);
    for &(first, clusters) in &layout {
        chain(first, clusters);
    }
    for copy in 0..FAT_COUNT {
        let at = (volume + u64::from(RESERVED_SECTORS + copy * geometry.fat_sectors)) as usize
            * SECTOR_BYTES;
        disk[at..at + fat.len()].copy_from_slice(&fat);
    }

    let cluster_at = |cluster: u32| -> usize {
        (volume + u64::from(geometry.data_sector()) + u64::from(cluster - 2)) as usize
            * SECTOR_BYTES
    };
    let root: Vec<u8> = entries.concat();
    let at = cluster_at(2);
    disk[at..at + root.len()].copy_from_slice(&root);
    for (file, &(first, clusters)) in files.iter().zip(&layout) {
        if clusters > 0 {
            let at = cluster_at(first);
            disk[at..at + file.bytes.len()].copy_from_slice(file.bytes);
        }
    }
    Ok(disk)
}

fn bad(what: &str) -> Error {
    DiskSnafu {
        reason: format!("{what} does not encode"),
    }
    .build()
}

fn write_gpt(disk: &mut [u8], disk_guid: [u8; 16], partition_guid: [u8; 16], type_guid: [u8; 16]) {
    // The protective MBR: one partition of type 0xEE over the whole disk.
    let mbr = sector(disk, 0);
    mbr[446 + 1..446 + 4].copy_from_slice(&[0x00, 0x02, 0x00]);
    mbr[446 + 4] = 0xEE;
    mbr[446 + 5..446 + 8].copy_from_slice(&[0xFF, 0xFF, 0xFF]);
    put_u32(mbr, 446 + 8, 1);
    put_u32(
        mbr,
        446 + 12,
        u32::try_from(SECTORS - 1).unwrap_or(u32::MAX),
    );
    mbr[510] = 0x55;
    mbr[511] = 0xAA;

    let mut array = vec![0u8; (ENTRY_COUNT * ENTRY_BYTES) as usize];
    array[0..16].copy_from_slice(&type_guid);
    array[16..32].copy_from_slice(&partition_guid);
    put_u64(&mut array, 32, PARTITION_FIRST_LBA);
    put_u64(&mut array, 40, PARTITION_LAST_LBA);
    for (index, unit) in "AgentRun agent".encode_utf16().enumerate() {
        put_u16(&mut array, 56 + index * 2, unit);
    }
    let array_crc = crc32(&array);
    let primary_array = 2 * SECTOR_BYTES;
    let backup_array_lba = SECTORS - 1 - ENTRY_SECTORS;
    let backup_array = backup_array_lba as usize * SECTOR_BYTES;
    disk[primary_array..primary_array + array.len()].copy_from_slice(&array);
    disk[backup_array..backup_array + array.len()].copy_from_slice(&array);

    for (current, backup, entries) in [(1, SECTORS - 1, 2), (SECTORS - 1, 1, backup_array_lba)] {
        let header = sector(disk, current);
        header[0..8].copy_from_slice(b"EFI PART");
        put_u32(header, 8, 0x0001_0000);
        put_u32(header, 12, 92);
        put_u64(header, 24, current);
        put_u64(header, 32, backup);
        put_u64(header, 40, FIRST_USABLE_LBA);
        put_u64(header, 48, LAST_USABLE_LBA);
        header[56..72].copy_from_slice(&disk_guid);
        put_u64(header, 72, entries);
        put_u32(header, 80, ENTRY_COUNT);
        put_u32(header, 84, ENTRY_BYTES);
        put_u32(header, 88, array_crc);
        let crc = crc32(&header[..92]);
        put_u32(header, 16, crc);
    }
}

fn boot_sector(geometry: &FatGeometry, partition_guid: [u8; 16]) -> [u8; SECTOR_BYTES] {
    let mut boot = [0u8; SECTOR_BYTES];
    boot[0..3].copy_from_slice(&[0xEB, 0x58, 0x90]);
    boot[3..11].copy_from_slice(b"MSWIN4.1");
    put_u16(&mut boot, 11, SECTOR_BYTES as u16);
    boot[13] = 1;
    put_u16(&mut boot, 14, RESERVED_SECTORS as u16);
    boot[16] = FAT_COUNT as u8;
    boot[21] = 0xF8;
    put_u16(&mut boot, 24, 63);
    put_u16(&mut boot, 26, 255);
    put_u32(&mut boot, 28, PARTITION_FIRST_LBA as u32);
    put_u32(&mut boot, 32, geometry.sectors);
    put_u32(&mut boot, 36, geometry.fat_sectors);
    put_u32(&mut boot, 44, 2);
    put_u16(&mut boot, 48, 1);
    put_u16(&mut boot, 50, 6);
    boot[64] = 0x80;
    boot[66] = 0x29;
    // The volume serial is the partition GUID's first word: fixed, as the GUIDs are.
    boot[67..71].copy_from_slice(&partition_guid[0..4]);
    let mut label = [b' '; 11];
    label[..VOLUME_LABEL.len()].copy_from_slice(VOLUME_LABEL.as_bytes());
    boot[71..82].copy_from_slice(&label);
    boot[82..90].copy_from_slice(b"FAT32   ");
    boot[510] = 0x55;
    boot[511] = 0xAA;
    boot
}

fn fs_info(free: u32, next_free: u32) -> [u8; SECTOR_BYTES] {
    let mut info = [0u8; SECTOR_BYTES];
    put_u32(&mut info, 0, 0x4161_5252);
    put_u32(&mut info, 484, 0x6141_7272);
    put_u32(&mut info, 488, free);
    put_u32(&mut info, 492, next_free);
    put_u32(&mut info, 508, 0xAA55_0000);
    info
}

/// The disk's manifest, `key=value` lines a node reads as its tools image's attestation. The agent's
/// `requirement` is for whoever builds the next disk: an image's grants hold for an agent of the same
/// one.
pub fn attestation(
    disk: &[u8],
    agent: &[u8],
    helper: &[u8],
    requirement: &crate::signature::Requirement,
) -> String {
    let hex = |bytes: &[u8]| -> String {
        Sha256::digest(bytes)
            .iter()
            .fold(String::with_capacity(64), |mut out, byte| {
                let _ = write!(out, "{byte:02x}");
                out
            })
    };
    format!(
        "format=agent-disk-fat32\nguest_os=macos\nvolume_label={VOLUME_LABEL}\n\
         disk_guid={DISK_GUID}\npartition_guid={PARTITION_GUID}\ndisk_sha256={}\n\
         agent_sha256={}\nhelper_sha256={}\nagent_wire_version={}\n\
         agent_requirement={requirement}\n",
        hex(disk),
        hex(agent),
        hex(helper),
        GuestWireVersion::CURRENT,
    )
}

#[cfg(test)]
#[path = "disk.test.rs"]
mod tests;
