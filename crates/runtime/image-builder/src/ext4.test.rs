use super::{EXT4_ACCEPTED_INCOMPAT, Ext4Superblock};

fn superblock(log: u32, incompat: u32) -> Vec<u8> {
    let mut sb = vec![0u8; 1024];
    sb[0x00..0x04].copy_from_slice(&65_536u32.to_le_bytes());
    sb[0x04..0x08].copy_from_slice(&262_144u32.to_le_bytes());
    sb[0x18..0x1c].copy_from_slice(&log.to_le_bytes());
    sb[0x38..0x3a].copy_from_slice(&0xEF53u16.to_le_bytes());
    sb[0x5c..0x60].copy_from_slice(&0x3cu32.to_le_bytes());
    sb[0x60..0x64].copy_from_slice(&incompat.to_le_bytes());
    sb[0x64..0x68].copy_from_slice(&0x46bu32.to_le_bytes());
    sb[0x68..0x78].copy_from_slice(&[9u8; 16]);
    sb[0x150..0x154].copy_from_slice(&1u32.to_le_bytes());
    sb
}

#[test]
fn a_template_disk_states_its_profile() {
    let sb = Ext4Superblock::decode(&superblock(2, 0x2c2)).unwrap();
    assert_eq!(sb.block_size, 4096);
    assert_eq!(sb.blocks, (1 << 32) + 262_144, "64BIT counts the high half");
    assert_eq!(sb.inodes, 65_536);
    assert_eq!(sb.uuid, [9; 16]);
    assert_eq!(
        sb.check_template().unwrap(),
        agentrun_artifact_format::FilesystemProfile::Ext4 {
            block_size: 4096,
            incompat_features: 0x2c2,
            ro_compat_features: 0x46b,
        }
    );
    let small = Ext4Superblock::decode(&superblock(2, 0x242)).unwrap();
    assert_eq!(
        small.blocks, 262_144,
        "without 64BIT the high half is not read"
    );
}

#[test]
fn a_disk_a_template_cannot_hold_is_refused() {
    let recover = Ext4Superblock::decode(&superblock(2, 0x2c2 | 0x4)).unwrap();
    let error = recover.check_template().unwrap_err();
    assert!(error.to_string().contains("recovery"), "{error}");
    let inline = Ext4Superblock::decode(&superblock(2, 0x2c2 | 0x8000)).unwrap();
    assert!(inline.check_template().is_err());
    let no_filetype = Ext4Superblock::decode(&superblock(2, 0x2c0)).unwrap();
    assert!(no_filetype.check_template().is_err());
    let small_blocks = Ext4Superblock::decode(&superblock(0, 0x2c2)).unwrap();
    assert!(small_blocks.check_template().is_err());
    assert_eq!(EXT4_ACCEPTED_INCOMPAT & 0x4, 0);
}

#[test]
fn bytes_that_are_not_ext4_are_refused() {
    let mut sb = superblock(2, 0x2c2);
    sb[0x38] = 0;
    assert!(Ext4Superblock::decode(&sb).is_err());
    assert!(Ext4Superblock::decode(&sb[..100]).is_err());
    assert!(Ext4Superblock::decode(&superblock(9, 0x2c2)).is_err());
}
