use agentrun_guest_wire::{ToolsAttestation, ToolsFormat};

use super::*;

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

fn sector_of(disk: &[u8], lba: u64) -> &[u8] {
    &disk[lba as usize * SECTOR_BYTES..(lba as usize + 1) * SECTOR_BYTES]
}

/// Reads the FAT32 root: each long name with its bytes.
fn read_files(disk: &[u8]) -> Vec<(String, Vec<u8>)> {
    let boot = sector_of(disk, PARTITION_FIRST_LBA);
    assert_eq!(&boot[82..90], b"FAT32   ");
    assert_eq!(&boot[510..512], &[0x55, 0xAA]);
    let reserved = u64::from(u16_at(boot, 14));
    let fats = u64::from(boot[16]);
    let fat_sectors = u64::from(u32_at(boot, 36));
    let root_cluster = u32_at(boot, 44);
    let fat_at = (PARTITION_FIRST_LBA + reserved) as usize * SECTOR_BYTES;
    let data = PARTITION_FIRST_LBA + reserved + fats * fat_sectors;
    let next = |cluster: u32| u32_at(disk, fat_at + cluster as usize * 4) & 0x0FFF_FFFF;
    let read_chain = |first: u32, size: Option<usize>| -> Vec<u8> {
        let mut out = Vec::new();
        let mut cluster = first;
        while (2..0x0FFF_FFF8).contains(&cluster) {
            out.extend_from_slice(sector_of(disk, data + u64::from(cluster - 2)));
            cluster = next(cluster);
        }
        if let Some(size) = size {
            out.truncate(size);
        }
        out
    };
    let root = read_chain(root_cluster, None);
    let mut files = Vec::new();
    let mut long: Vec<u16> = Vec::new();
    for entry in root.chunks(32) {
        match (entry[0], entry[11]) {
            (0, _) => break,
            (_, 0x0F) => {
                let part = usize::from(entry[0] & 0x1F) - 1;
                let offsets = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
                let units: Vec<u16> = offsets
                    .iter()
                    .map(|&at| u16_at(entry, at))
                    .take_while(|&unit| unit != 0 && unit != 0xFFFF)
                    .collect();
                if long.len() < part * 13 + units.len() {
                    long.resize(part * 13 + units.len(), 0);
                }
                long[part * 13..part * 13 + units.len()].copy_from_slice(&units);
            }
            (_, 0x08) => assert_eq!(&entry[..7], VOLUME_LABEL.as_bytes()),
            _ => {
                let first = (u32::from(u16_at(entry, 20)) << 16) | u32::from(u16_at(entry, 26));
                let size = u32_at(entry, 28) as usize;
                let name = String::from_utf16(&long).unwrap();
                files.push((name, read_chain(first, Some(size))));
                long.clear();
            }
        }
    }
    files
}

#[test]
fn guids_are_mixed_endian() {
    assert_eq!(
        guid_bytes(BASIC_DATA_TYPE).unwrap(),
        [
            0xA2, 0xA0, 0xD0, 0xEB, 0xE5, 0xB9, 0x33, 0x44, 0x87, 0xC0, 0x68, 0xB6, 0xB7, 0x26,
            0x99, 0xC7
        ]
    );
    assert!(guid_bytes("not-a-guid").is_none());
    assert_eq!(VOLUME_MOUNT, "/Volumes/ARAGENT");
}

#[test]
fn the_crc_is_ieee() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(crc32(b""), 0);
}

#[test]
fn the_geometry_is_fat32() {
    let geometry = FatGeometry::of_partition();
    // FAT32 needs at least 65,525 clusters; every cluster has its FAT entry.
    assert!(geometry.clusters >= 65_525);
    assert!(u64::from(geometry.fat_sectors) * 128 >= u64::from(geometry.clusters) + 2);
    assert_eq!(geometry.data_sector() + geometry.clusters, geometry.sectors);
}

#[test]
fn the_disk_holds_its_gpt_with_fixed_guids() {
    let disk = build(&[]).unwrap();
    assert_eq!(disk.len(), DISK_BYTES);
    let mbr = sector_of(&disk, 0);
    assert_eq!(mbr[446 + 4], 0xEE);
    assert_eq!(&mbr[510..512], &[0x55, 0xAA]);
    let last = (DISK_BYTES / SECTOR_BYTES) as u64 - 1;
    for (lba, other) in [(1, last), (last, 1)] {
        let header = sector_of(&disk, lba);
        assert_eq!(&header[..8], b"EFI PART");
        let mut zeroed = header[..92].to_vec();
        zeroed[16..20].fill(0);
        assert_eq!(crc32(&zeroed), u32_at(header, 16));
        assert_eq!(u64_at(header, 24), lba);
        assert_eq!(u64_at(header, 32), other);
        assert_eq!(&header[56..72], &guid_bytes(DISK_GUID).unwrap());
        let entries = u64_at(header, 72) as usize * SECTOR_BYTES;
        let array = &disk[entries..entries + 128 * 128];
        assert_eq!(crc32(array), u32_at(header, 88));
        assert_eq!(&array[0..16], &guid_bytes(BASIC_DATA_TYPE).unwrap());
        assert_eq!(&array[16..32], &guid_bytes(PARTITION_GUID).unwrap());
        assert_eq!(u64_at(array, 32), PARTITION_FIRST_LBA);
        assert!(array[128..].iter().all(|&b| b == 0));
    }
}

#[test]
fn the_volume_holds_the_agent_and_the_helper_under_their_long_names() {
    let agent: Vec<u8> = (0..70_000u32).map(|i| (i % 251) as u8).collect();
    let helper = vec![7u8; 513];
    let empty: Vec<u8> = Vec::new();
    let files = [
        DiskFile {
            name: "agentrun-agent-macos",
            bytes: &agent,
        },
        DiskFile {
            name: "agentrun-desktop-macos",
            bytes: &helper,
        },
        DiskFile {
            name: "empty.txt",
            bytes: &empty,
        },
    ];
    let disk = build(&files).unwrap();
    let read = read_files(&disk);
    assert_eq!(
        read,
        vec![
            ("agentrun-agent-macos".to_string(), agent.clone()),
            ("agentrun-desktop-macos".to_string(), helper.clone()),
            ("empty.txt".to_string(), empty.clone()),
        ]
    );
    // The same files make the same bytes.
    assert_eq!(build(&files).unwrap(), disk);
}

#[test]
fn files_past_the_volume_are_refused() {
    let huge = vec![0u8; DISK_BYTES];
    assert!(
        build(&[DiskFile {
            name: "huge.bin",
            bytes: &huge,
        }])
        .is_err()
    );
}

#[test]
fn the_attestation_checks_out() {
    let disk = build(&[]).unwrap();
    let agent = crate::signature::tests::signed_agent([0x5a; 20]);
    let requirement = crate::signature::requirement(&agent).unwrap();
    let text = attestation(&disk, &agent, b"helper", &requirement);
    let parsed = ToolsAttestation::parse(&text).unwrap();
    assert_eq!(parsed.format(), ToolsFormat::AgentDiskFat32);
    assert_eq!(parsed.agent_wire_version(), GuestWireVersion::CURRENT);
    let ToolsAttestation::AgentDisk(disk_attestation) = parsed else {
        panic!("not an agent disk");
    };
    assert_eq!(disk_attestation.partition_guid, PARTITION_GUID);
    assert_eq!(disk_attestation.volume_label, VOLUME_LABEL);
    // What a node does not check it keeps: the next disk's builder reads the line.
    assert_eq!(
        disk_attestation.recorded["agent_requirement"],
        requirement.to_string()
    );
}
