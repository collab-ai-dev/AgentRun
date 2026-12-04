use super::{PAX_SIZE_FROM, TAR_BLOCK, pax_record, tar_headers, tar_payload, tar_trailer};
use crate::chain::OpenLayer;
use crate::lsmt::LayerEncoder;

#[test]
fn a_small_member_has_one_ustar_header() {
    let head = tar_headers("overlaybd.commit", 12_345).unwrap();
    assert_eq!(head.len() as u64, TAR_BLOCK);
    let extent = tar_payload(&head).unwrap();
    assert_eq!((extent.offset, extent.length), (512, 12_345));
    assert_eq!(tar_trailer(12_345).len(), (12_800 - 12_345) + 1024);
}

#[test]
fn a_member_from_eight_gib_carries_a_pax_size() {
    let size = PAX_SIZE_FROM + 7;
    let head = tar_headers("overlaybd.commit", size).unwrap();
    assert_eq!(head.len() as u64, 3 * TAR_BLOCK);
    assert_eq!(&head[1024 + 124..1024 + 135], b"00000000000");
    let extent = tar_payload(&head).unwrap();
    assert_eq!((extent.offset, extent.length), (1536, size));
}

#[test]
fn a_pax_record_counts_its_own_length() {
    for value in ["7", "8589934599", &"9".repeat(95)] {
        let record = pax_record("size", value);
        let text = std::str::from_utf8(&record).unwrap();
        let (length, _) = text.split_once(' ').unwrap();
        assert_eq!(length.parse::<usize>().unwrap(), record.len(), "{text}");
    }
}

#[test]
fn a_damaged_header_is_refused() {
    let mut head = tar_headers("layer", 1).unwrap();
    head[0] = b'x';
    assert!(tar_payload(&head).is_err());
}

#[test]
fn a_layer_in_its_tar_object_opens_at_its_payload() {
    let mut encoder = LayerEncoder::new(Vec::new(), 1 << 20).unwrap();
    encoder.data(0, &[5u8; 4096]).unwrap();
    let (file, _) = encoder.finish().unwrap();
    let mut object = tar_headers("overlaybd.commit", file.len() as u64).unwrap();
    object.extend_from_slice(&file);
    object.extend_from_slice(&tar_trailer(file.len() as u64));
    let payload = tar_payload(&object).unwrap();
    let layer = OpenLayer::open_payload(object, payload).unwrap();
    assert_eq!(layer.lsmt().mappings().len(), 1);
}
