#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use super::*;

/// A disk image in memory, its two copies of the table where the image's own ends put them.
struct Disk {
    bytes: Vec<u8>,
    sector: usize,
}

/// A partition's type and its first and last sector.
type Partition = ([u8; 16], u64, u64);

const DATA: [u8; 16] = [7; 16];
const COUNT: u32 = 128;
const PRIMARY_TABLE: u64 = 2;

impl Disk {
    /// A disk of `sectors` sectors of `sector` bytes with `partitions`.
    fn new(sector: usize, sectors: u64, partitions: &[Partition]) -> Disk {
        let mut disk = Disk {
            bytes: vec![0; sector * sectors as usize],
            sector,
        };
        disk.bytes[450] = 0xee;
        disk.bytes[510..512].copy_from_slice(&[0x55, 0xaa]);
        let mut table = vec![0; (COUNT * ENTRY_BYTES) as usize];
        for (index, (kind, first, last)) in partitions.iter().enumerate() {
            let at = index * ENTRY_BYTES as usize;
            table[at..at + 16].copy_from_slice(kind);
            table[at + 16] = index as u8 + 1;
            table[at + 32..at + 40].copy_from_slice(&first.to_le_bytes());
            table[at + 40..at + 48].copy_from_slice(&last.to_le_bytes());
        }
        let table_sectors = (table.len() / sector) as u64;
        let backup_table = sectors - 1 - table_sectors;
        for at in [PRIMARY_TABLE, backup_table] {
            disk.at(at)[..table.len()].copy_from_slice(&table);
        }
        for (here, peer, at) in [
            (1, sectors - 1, PRIMARY_TABLE),
            (sectors - 1, 1, backup_table),
        ] {
            let header = disk.at(here);
            header[..8].copy_from_slice(SIGNATURE);
            header[8..12].copy_from_slice(&REVISION.to_le_bytes());
            header[12..16].copy_from_slice(&(HEADER_BYTES as u32).to_le_bytes());
            header[24..32].copy_from_slice(&here.to_le_bytes());
            header[32..40].copy_from_slice(&peer.to_le_bytes());
            header[40..48].copy_from_slice(&(PRIMARY_TABLE + table_sectors).to_le_bytes());
            header[48..56].copy_from_slice(&(backup_table - 1).to_le_bytes());
            header[56..72].fill(9);
            header[72..80].copy_from_slice(&at.to_le_bytes());
            header[80..84].copy_from_slice(&COUNT.to_le_bytes());
            header[84..88].copy_from_slice(&ENTRY_BYTES.to_le_bytes());
            header[88..92].copy_from_slice(&crc(&table).to_le_bytes());
            disk.seal(here);
        }
        disk
    }

    /// A good disk of `sector` bytes a sector: an EFI system partition and another.
    fn good(sector: usize) -> Disk {
        Disk::new(sector, 256, &[(EFI_SYSTEM, 64, 95), (DATA, 96, 191)])
    }

    /// What begins at the sector `at`.
    fn at(&mut self, at: u64) -> &mut [u8] {
        &mut self.bytes[at as usize * self.sector..]
    }

    /// Writes the checksum of the header in the sector `at`.
    fn seal(&mut self, at: u64) {
        let header = self.at(at);
        header[16..20].fill(0);
        let sum = crc(&header[..HEADER_BYTES]);
        header[16..20].copy_from_slice(&sum.to_le_bytes());
    }

    fn check_as(&self, sector: u32) -> Result<WholeDisk> {
        let dir = tempfile::tempdir().unwrap();
        let path: PathBuf = dir.path().join("disk.raw");
        std::fs::write(&path, &self.bytes).unwrap();
        WholeDisk::check(
            &path,
            SectorGeometry {
                logical_sector_bytes: sector,
                physical_sector_bytes: 4_096.max(sector),
            },
        )
    }

    fn refused(&self, why: &str) {
        let error = self.check_as(self.sector as u32).unwrap_err().to_string();
        assert!(error.contains(why), "{error}\nexpected: {why}");
    }
}

#[test]
fn a_disk_is_accepted_at_the_sector_size_it_was_made_with_and_at_no_other() {
    for sector in [512, 4_096] {
        let disk = Disk::good(sector);
        let checked = disk.check_as(sector as u32).unwrap();
        assert_eq!(checked.partitions, 2);
        assert_eq!(checked.size_bytes, 256 * sector as u64);
        let other = if sector == 512 { 4_096 } else { 512 };
        let error = disk.check_as(other).unwrap_err().to_string();
        assert!(error.contains("sectors have another size"), "{error}");
    }
}

#[test]
fn a_disk_that_lost_its_end_or_part_of_a_block_is_refused() {
    let mut disk = Disk::good(512);
    disk.bytes.truncate(512 * 248);
    disk.refused("names another copy");
    disk.bytes.truncate(512 * 247);
    disk.refused("not whole blocks");
    disk.bytes.clear();
    disk.refused("not whole blocks");
    let mut disk = Disk::good(512);
    disk.bytes[510] = 0;
    disk.refused("no protective MBR");
    let mut disk = Disk::good(512);
    disk.bytes[450] = 0x07;
    disk.refused("no protective MBR");
}

#[test]
fn each_copy_of_the_header_is_checked_and_both_say_the_same() {
    for here in [1, 255] {
        let mut disk = Disk::good(512);
        disk.at(here)[60] ^= 1;
        disk.refused("checksum is another");
        disk.seal(here);
        disk.refused("headers disagree");
        let mut disk = Disk::good(512);
        disk.at(here)[0] = b'X';
        disk.refused("no such table");
        // A bit that must be zero, an older revision, and a size past the sector.
        for (at, value) in [(20, 1), (8, 1), (13, 9)] {
            let mut disk = Disk::good(512);
            disk.at(here)[at] = value;
            disk.seal(here);
            disk.refused("not of revision 1.0");
        }
    }
    let mut disk = Disk::good(512);
    for here in [1, 255] {
        disk.at(here)[56..72].fill(0);
        disk.seal(here);
    }
    disk.refused("names no disk");
}

#[test]
fn both_tables_are_read_where_their_headers_say() {
    let mut disk = Disk::good(512);
    disk.at(PRIMARY_TABLE)[200] ^= 1;
    disk.refused("checksum is another");
    let mut disk = Disk::good(512);
    disk.at(255 - 32)[200] ^= 1;
    disk.refused("backup GPT partition table differs");
    // A primary table that begins where the partitions do.
    let mut disk = Disk::good(512);
    disk.at(1)[72..80].copy_from_slice(&34u64.to_le_bytes());
    disk.seal(1);
    disk.refused("overlaps what partitions may use");
    let mut disk = Disk::good(512);
    disk.at(255)[72..80].copy_from_slice(&u64::MAX.to_le_bytes());
    disk.seal(255);
    disk.refused("overlaps what partitions may use");
}

#[test]
fn partitions_lie_in_the_disk_beside_each_other_and_one_is_the_firmware_s() {
    let of = |partitions: &[Partition]| Disk::new(512, 256, partitions);
    of(&[(DATA, 64, 95)]).refused("no EFI system partition");
    of(&[]).refused("no EFI system partition");
    of(&[(EFI_SYSTEM, 64, 96), (DATA, 96, 191)]).refused("two partitions overlap");
    of(&[(DATA, 96, 191), (EFI_SYSTEM, 64, 96)]).refused("two partitions overlap");
    of(&[(EFI_SYSTEM, 20, 95)]).refused("outside");
    of(&[(EFI_SYSTEM, 64, 254)]).refused("outside");
    of(&[(EFI_SYSTEM, 95, 64)]).refused("outside");
}
