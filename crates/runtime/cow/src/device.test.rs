use super::*;
use crate::error::FormatError;

fn sample() -> DeviceDescriptor {
    DeviceDescriptor {
        size: 1 << 30,
        device_number: (259 << 20) | 3,
        disk_sequence: 42,
        content: [0xAB; 32],
        name: "dev0".to_owned(),
        metadata_len: 0,
    }
}

/// The descriptor's bytes after `edit`, with the CRC written again.
fn edited(edit: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut bytes = sample().encode().unwrap();
    edit(&mut bytes);
    let end = DEVICE_HEADER + usize::from(u16_at(&bytes, NAME_LEN_AT));
    let crc = crc_without(&bytes[..end.min(bytes.len())], CRC_AT);
    put(&mut bytes, CRC_AT, &crc.to_le_bytes());
    bytes
}

fn refused(bytes: &[u8]) -> &'static str {
    DeviceDescriptor::decode(bytes).unwrap_err().refused()
}

fn renamed(name: &[u8]) -> Vec<u8> {
    edited(|b| {
        b.truncate(DEVICE_HEADER);
        b.extend_from_slice(name);
        put(b, NAME_LEN_AT, &(name.len() as u16).to_le_bytes());
    })
}

#[test]
fn a_descriptor_round_trips_and_its_metadata_follows_the_name() {
    let descriptor = DeviceDescriptor {
        metadata_len: 5,
        ..sample()
    };
    let mut file = descriptor.encode().unwrap();
    assert_eq!(file.len(), descriptor.header_len());
    file.extend_from_slice(b"hello");
    // A reader reads the header and the name, not the metadata.
    assert_eq!(DeviceDescriptor::decode(&file).unwrap(), descriptor);
    assert_eq!(DeviceDescriptor::decode(&file[..84]).unwrap(), descriptor);
    assert_eq!(descriptor.metadata(&file).unwrap(), b"hello");
    assert_eq!(
        descriptor.metadata(&file[..86]).unwrap_err().refused(),
        "file_length"
    );
}

#[test]
fn a_bad_magic_a_newer_version_or_a_crc_mismatch_is_refused() {
    assert!(matches!(
        DeviceDescriptor::decode(&edited(|b| b[..8].copy_from_slice(b"ARCOW001"))),
        Err(FormatError::Magic { .. })
    ));
    assert!(matches!(
        DeviceDescriptor::decode(&edited(|b| b[..8].copy_from_slice(b"ARCDB002"))),
        Err(FormatError::Version { .. })
    ));
    let mut bytes = sample().encode().unwrap();
    bytes[81] ^= 1;
    assert_eq!(refused(&bytes), "header_crc");
    assert_eq!(refused(&bytes[..79]), "header");
    assert_eq!(refused(&sample().encode().unwrap()[..83]), "name");
}

#[test]
fn an_alias_that_is_not_a_plain_file_name_is_refused() {
    for name in [
        &b""[..],
        b"a/b",
        b"..",
        b".",
        b"nul\0",
        b"\xc3",
        &[b'n'; MAX_DEVICE_NAME + 1],
    ] {
        assert_eq!(refused(&renamed(name)), "name", "{name:?}");
    }
    let longest = renamed(&[b'n'; MAX_DEVICE_NAME]);
    assert_eq!(DeviceDescriptor::decode(&longest).unwrap().name.len(), 255);
}

#[test]
fn the_fields_keep_their_bounds() {
    for size in [0u64, 4095, (256 << 30) + 4096] {
        assert_eq!(
            refused(&edited(|b| put(b, 8, &size.to_le_bytes()))),
            "size",
            "{size}"
        );
    }
    assert_eq!(
        refused(&edited(|b| put(b, 24, &0u64.to_le_bytes()))),
        "disk_sequence"
    );
    assert_eq!(refused(&edited(|b| b[32..64].fill(0))), "content");
    assert_eq!(
        refused(&edited(|b| put(
            b,
            METADATA_LEN_AT,
            &(MAX_METADATA + 1).to_le_bytes()
        ))),
        "metadata_len"
    );
    let largest = edited(|b| put(b, METADATA_LEN_AT, &MAX_METADATA.to_le_bytes()));
    assert_eq!(
        DeviceDescriptor::decode(&largest).unwrap().metadata_len,
        MAX_METADATA
    );
    for at in 70..76 {
        assert_eq!(refused(&edited(|b| b[at] = 1)), "reserved", "byte {at}");
    }
}

#[test]
fn the_encoder_refuses_what_the_decoder_refuses() {
    let mut descriptor = sample();
    descriptor.name = "../x".to_owned();
    assert_eq!(descriptor.encode().unwrap_err().refused(), "name");
    let mut descriptor = sample();
    descriptor.disk_sequence = 0;
    assert_eq!(descriptor.encode().unwrap_err().refused(), "disk_sequence");
}

#[test]
fn a_record_names_no_device() {
    let record = DeviceRecord::from(&sample());
    let bytes = record.encode().unwrap();
    assert_eq!(bytes.len(), DEVICE_HEADER);
    assert_eq!(&bytes[..8], b"ARCDR001");
    assert_eq!(DeviceRecord::decode(&bytes).unwrap(), record);
    assert_eq!(record.metadata(&bytes).unwrap(), b"");
    // A descriptor is not a record, and a record is not a descriptor.
    assert_eq!(
        DeviceRecord::decode(&sample().encode().unwrap())
            .unwrap_err()
            .refused(),
        "magic"
    );
    assert_eq!(refused(&bytes), "magic");

    let named = |edit: &dyn Fn(&mut Vec<u8>)| {
        let mut b = bytes.clone();
        edit(&mut b);
        let end = DEVICE_HEADER + usize::from(u16_at(&b, NAME_LEN_AT));
        let crc = crc_without(&b[..end], CRC_AT);
        put(&mut b, CRC_AT, &crc.to_le_bytes());
        DeviceRecord::decode(&b).unwrap_err().refused()
    };
    assert_eq!(named(&|b| put(b, 16, &1u64.to_le_bytes())), "device_number");
    assert_eq!(named(&|b| put(b, 24, &1u64.to_le_bytes())), "disk_sequence");
    assert_eq!(
        named(&|b| {
            b.extend_from_slice(b"x");
            put(b, NAME_LEN_AT, &1u16.to_le_bytes());
        }),
        "name"
    );
    assert_eq!(named(&|b| b[32..64].fill(0)), "content");
}
