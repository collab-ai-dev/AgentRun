use super::{
    DeviceSlot, MAGIC, Superblock, decode_rdev, encode_rdev, join_xattr_name, split_xattr_name,
    superblock_checksum, uuid_text,
};

fn table_crc(seed: u32, data: &[u8]) -> u32 {
    let mut c = seed;
    for &x in data {
        c ^= u32::from(x);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                (c >> 1) ^ 0x82f6_3b78
            } else {
                c >> 1
            };
        }
    }
    c
}

fn superblock() -> Superblock {
    Superblock {
        checksum: 0x1234_5678,
        feature_compat: 1,
        blkszbits: 12,
        sb_extslots: 0,
        root_nid: 36,
        inos: 99,
        build_time: 1_700_000_000,
        build_time_nsec: 5,
        blocks: 512,
        meta_blkaddr: 0,
        xattr_blkaddr: 0,
        uuid: [7; 16],
        volume_name: *b"ar-noinline\0\0\0\0\0",
        feature_incompat: 0xc,
        u1: 0,
        extra_devices: 2,
        devt_slotoff: 9,
        dirblkbits: 0,
        xattr_prefix_count: 0,
        xattr_prefix_start: 0,
        packed_nid: 0,
    }
}

#[test]
fn a_superblock_round_trips_at_its_offsets() {
    let sb = superblock();
    let bytes = sb.encode();
    assert_eq!(bytes[0..4], MAGIC.to_le_bytes());
    assert_eq!(bytes[12], 12);
    assert_eq!(bytes[14..16], 36u16.to_le_bytes());
    assert_eq!(bytes[36..40], 512u32.to_le_bytes());
    assert_eq!(bytes[64..75], *b"ar-noinline");
    assert_eq!(bytes[86..88], 2u16.to_le_bytes());
    assert_eq!(bytes[88..90], 9u16.to_le_bytes());
    assert_eq!(Superblock::decode(&bytes).unwrap(), sb);
    assert_eq!(sb.label(), b"ar-noinline");
    assert_eq!(sb.block_size(), 4096);
}

#[test]
fn another_magic_or_block_size_is_refused() {
    let mut bytes = superblock().encode();
    bytes[0] ^= 1;
    assert!(Superblock::decode(&bytes).is_err());
    let mut bytes = superblock().encode();
    bytes[12] = 30;
    assert!(Superblock::decode(&bytes).is_err());
    assert!(Superblock::decode(&bytes[..64]).is_err());
}

#[test]
fn the_profile_states_inline_data_by_the_label() {
    let sb = superblock();
    assert_eq!(
        sb.profile(),
        agentrun_artifact_format::FilesystemProfile::Erofs {
            block_size: 4096,
            inline_data: false,
            incompat_features: 0xc,
            extra_devices: 2,
        }
    );
    let mut other = superblock();
    other.volume_name = [0; 16];
    assert!(matches!(
        other.profile(),
        agentrun_artifact_format::FilesystemProfile::Erofs {
            inline_data: true,
            ..
        }
    ));
}

#[test]
fn the_checksum_is_the_kernels_raw_crc_from_all_ones() {
    let mut block = vec![0u8; 4096];
    for (i, b) in block.iter_mut().enumerate() {
        *b = (i * 13 % 251) as u8;
    }
    let mut copy = block[1024..].to_vec();
    copy[4..8].fill(0);
    assert_eq!(superblock_checksum(&block), table_crc(!0, &copy));
    // The stored checksum does not take part.
    block[1028] ^= 0xff;
    assert_eq!(superblock_checksum(&block), table_crc(!0, &copy));
}

#[test]
fn device_numbers_round_trip_the_new_encoding() {
    for (major, minor) in [(0, 0), (1, 3), (8, 1), (259, 65_535), (4095, 1_048_575)] {
        assert_eq!(decode_rdev(encode_rdev(major, minor)), (major, minor));
    }
    assert_eq!(encode_rdev(1, 3), 0x103);
    assert_eq!(encode_rdev(8, 0x123), 0x10_0823);
}

#[test]
fn a_device_slot_round_trips() {
    let uuid = [0xab; 16];
    let slot = DeviceSlot::for_layer(&uuid, (1 << 32) + 5);
    assert_eq!(slot.tag_text(), uuid_text(&uuid).as_bytes());
    let bytes = slot.encode();
    assert_eq!(DeviceSlot::decode(&bytes).unwrap(), slot);
    assert_eq!(bytes[64..68], 5u32.to_le_bytes());
    assert_eq!(bytes[72..76], 1u32.to_le_bytes());
    assert!(DeviceSlot::decode(&bytes[..100]).is_err());
}

#[test]
fn uuids_print_lower_case_and_hyphenated() {
    let uuid = [
        0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xfe, 0xdc, 0xba, 0x98, 0x76, 0x54, 0x32,
        0x10,
    ];
    assert_eq!(uuid_text(&uuid), "01234567-89ab-cdef-fedc-ba9876543210");
}

#[test]
fn attribute_names_split_by_their_prefix() {
    assert_eq!(split_xattr_name(b"user.mime"), Some((1, &b"mime"[..])));
    assert_eq!(
        split_xattr_name(b"trusted.overlay.opaque"),
        Some((4, &b"overlay.opaque"[..]))
    );
    assert_eq!(
        split_xattr_name(b"security.capability"),
        Some((6, &b"capability"[..]))
    );
    assert_eq!(
        split_xattr_name(b"system.posix_acl_access"),
        Some((2, &b""[..]))
    );
    assert_eq!(
        split_xattr_name(b"system.posix_acl_default"),
        Some((3, &b""[..]))
    );
    assert_eq!(split_xattr_name(b"system.posix_acl_accessx"), None);
    assert_eq!(split_xattr_name(b"user."), None);
    assert_eq!(split_xattr_name(b"other.x"), None);
    for name in [
        &b"user.a"[..],
        b"system.posix_acl_default",
        b"security.selinux",
    ] {
        let (index, suffix) = split_xattr_name(name).unwrap();
        assert_eq!(join_xattr_name(index, suffix).unwrap(), name);
    }
    assert!(join_xattr_name(5, b"x").is_none());
}
