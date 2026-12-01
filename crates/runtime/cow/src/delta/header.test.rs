use super::*;
use crate::error::FormatError;

fn sample() -> DeltaHeader {
    DeltaHeader {
        size: 1 << 20,
        sealed: true,
        parent_kind: ParentKind::SealedDelta,
        parent_name: "base.delta".to_owned(),
        flush_policy: FlushPolicy::Order,
        payload_cache: PayloadCache::Direct,
        level: 1,
        part_kind: PartKind::Payload,
        allocate_ahead: 0,
        rebase: false,
        remote: None,
    }
}

fn part() -> RemotePart {
    RemotePart {
        digest: [7; 32],
        first: 3,
        last: 9,
    }
}

/// The header's bytes after `edit`, with the CRC written again so only the edit is refused.
fn edited(edit: impl FnOnce(&mut [u8; HEADER_LEN])) -> Vec<u8> {
    let mut bytes = sample().encode().unwrap();
    edit(&mut bytes);
    let crc = crc_without(&bytes[..], CRC_AT);
    put(&mut bytes[..], CRC_AT, &crc.to_le_bytes());
    bytes.to_vec()
}

fn refused(bytes: &[u8]) -> &'static str {
    DeltaHeader::decode(bytes).unwrap_err().refused()
}

#[test]
fn a_header_round_trips_with_every_field_set() {
    let header = DeltaHeader {
        size: 8 << 30,
        sealed: true,
        parent_kind: ParentKind::DeviceDescriptor,
        parent_name: "disk.0.dev".to_owned(),
        flush_policy: FlushPolicy::Sync,
        payload_cache: PayloadCache::PageCache,
        level: 3,
        part_kind: PartKind::RemoteDescriptor,
        allocate_ahead: MAX_ALLOCATE_AHEAD,
        rebase: true,
        remote: Some(part()),
    };
    let bytes = header.encode().unwrap();
    assert_eq!(&bytes[..8], b"ARCOW001");
    assert_eq!(DeltaHeader::decode(&bytes[..]).unwrap(), header);
    assert_eq!(header.file_length(), header.payload_offset());
}

#[test]
fn a_bad_magic_and_a_newer_version_are_refused() {
    let other = edited(|b| b[..8].copy_from_slice(b"QCOWFILE"));
    assert!(matches!(
        DeltaHeader::decode(&other),
        Err(FormatError::Magic { .. })
    ));
    let newer = edited(|b| b[..8].copy_from_slice(b"ARCOW002"));
    let error = DeltaHeader::decode(&newer).unwrap_err();
    assert!(matches!(error, FormatError::Version { .. }), "{error}");
    assert_eq!(error.refused(), "magic");
}

#[test]
fn a_header_of_another_length_is_refused() {
    let bytes = sample().encode().unwrap();
    assert_eq!(refused(&bytes[..4095]), "header_size");
    let mut longer = bytes.to_vec();
    longer.push(0);
    assert_eq!(refused(&longer), "header_size");
}

#[test]
fn a_crc_mismatch_is_refused() {
    let mut bytes = sample().encode().unwrap();
    bytes[4000] = 1;
    let error = DeltaHeader::decode(&bytes[..]).unwrap_err();
    assert!(matches!(error, FormatError::Checksum { .. }));
    assert_eq!(error.refused(), "header_crc");
}

#[test]
fn a_size_that_is_zero_unaligned_or_too_large_is_refused() {
    for size in [0, 4095, 4097, (256 << 30) + 4096, u64::MAX] {
        let bytes = edited(|b| put(b, 8, &size.to_le_bytes()));
        assert_eq!(refused(&bytes), "size", "{size}");
    }
    let largest = edited(|b| put(b, 8, &(256u64 << 30).to_le_bytes()));
    assert_eq!(DeltaHeader::decode(&largest).unwrap().size, 256 << 30);
}

#[test]
fn a_flag_byte_outside_its_table_is_refused() {
    for (at, value, field) in [
        (16, 2, "sealed"),
        (17, 3, "parent_kind"),
        (20, 2, "flush_policy"),
        (21, 2, "payload_cache"),
        (23, 2, "part_kind"),
        (24, 9, "allocate_ahead"),
        (25, 2, "rebase"),
    ] {
        let bytes = edited(|b| b[at] = value);
        assert_eq!(refused(&bytes), field, "byte {at}");
    }
}

#[test]
fn a_parent_name_that_is_not_one_plain_file_name_is_refused() {
    let named = |name: &[u8]| {
        edited(|b| {
            b[NAME_AT..REMOTE_AT].fill(0);
            put(b, 18, &(name.len() as u16).to_le_bytes());
            put(b, NAME_AT, name);
        })
    };
    for name in [
        &b"../escape"[..],
        b"a/b",
        b".",
        b"..",
        b"nul\0inside",
        b"\xff\xfe",
    ] {
        assert_eq!(refused(&named(name)), "parent_name", "{name:?}");
    }
    assert_eq!(refused(&named(b"")), "parent_name");
    let longest = vec![b'n'; MAX_PARENT_NAME];
    assert_eq!(
        DeltaHeader::decode(&named(&longest))
            .unwrap()
            .parent_name
            .len(),
        MAX_PARENT_NAME
    );
    let too_long = edited(|b| put(b, 18, &(MAX_PARENT_NAME as u16 + 1).to_le_bytes()));
    assert_eq!(refused(&too_long), "parent_name");
}

#[test]
fn a_reserved_byte_that_is_not_zero_is_refused() {
    for at in [26, 27, NAME_AT + "base.delta".len(), REMOTE_AT - 1] {
        let bytes = edited(|b| b[at] = 1);
        assert_eq!(refused(&bytes), "reserved", "byte {at}");
    }
}

#[test]
fn the_remote_part_fields_keep_their_rules() {
    // A file that names no part has zero generations.
    let stray = edited(|b| put(b, REMOTE_AT + 32, &1u32.to_le_bytes()));
    assert_eq!(refused(&stray), "remote_first");
    let stray = edited(|b| put(b, REMOTE_AT + 36, &1u32.to_le_bytes()));
    assert_eq!(refused(&stray), "remote_last");

    // A descriptor names its part.
    let mut header = sample();
    header.part_kind = PartKind::RemoteDescriptor;
    assert_eq!(header.validate().unwrap_err().refused(), "remote_digest");

    // A file that names a part is sealed.
    let mut header = sample();
    header.remote = Some(part());
    header.sealed = false;
    assert_eq!(header.encode().unwrap_err().refused(), "sealed");

    // The generations are in order.
    let mut header = sample();
    header.remote = Some(RemotePart {
        first: 5,
        last: 4,
        ..part()
    });
    assert_eq!(header.encode().unwrap_err().refused(), "remote_last");

    // A filled part: sealed, holding its payload, naming the part.
    let mut header = sample();
    header.remote = Some(part());
    let bytes = header.encode().unwrap();
    assert_eq!(DeltaHeader::decode(&bytes[..]).unwrap(), header);
    assert_eq!(header.file_length(), header.payload_offset() + header.size);
}

#[test]
fn the_encoder_refuses_what_the_decoder_refuses() {
    let mut header = sample();
    header.parent_name = "a/b".to_owned();
    assert_eq!(header.encode().unwrap_err().refused(), "parent_name");
    let mut header = sample();
    header.parent_name = "n".repeat(MAX_PARENT_NAME + 1);
    assert_eq!(header.encode().unwrap_err().refused(), "parent_name");
    let mut header = sample();
    header.size = 1000;
    assert_eq!(header.encode().unwrap_err().refused(), "size");
    let mut header = sample();
    header.allocate_ahead = 9;
    assert_eq!(header.encode().unwrap_err().refused(), "allocate_ahead");
}

#[test]
fn the_file_length_is_exact_and_the_parent_has_the_same_size() {
    let header = sample();
    let length = header.payload_offset() + header.size;
    header.check_file_length(length).unwrap();
    assert_eq!(
        header.check_file_length(length - 1).unwrap_err().refused(),
        "file_length"
    );
    assert_eq!(
        header.check_file_length(length + 1).unwrap_err().refused(),
        "file_length"
    );
    header.check_parent_size(1 << 20).unwrap();
    assert_eq!(
        header.check_parent_size(2 << 20).unwrap_err().refused(),
        "size"
    );
}
