use agentrun_artifact_format::Extent;

use super::{PAX_SIZE_FROM, TAR_BLOCK, pax_record, tar_headers, tar_trailer};
use crate::chain::OpenLayer;
use crate::lsmt::LayerEncoder;

/// Where the headers of an archive say its one member's payload lies.
fn payload_of(head: &[u8]) -> Extent {
    let octal = |field: &[u8]| {
        let text = std::str::from_utf8(field).unwrap();
        u64::from_str_radix(text.trim_matches(['\0', ' ']), 8).unwrap()
    };
    let header = |at: u64| {
        let block = &head[at as usize..(at + TAR_BLOCK) as usize];
        assert_eq!(&block[257..262], b"ustar");
        let summed = |i: usize| {
            if (148..156).contains(&i) {
                b' '
            } else {
                block[i]
            }
        };
        let sum: u64 = (0..block.len()).map(|i| u64::from(summed(i))).sum();
        assert_eq!(octal(&block[148..156]), sum);
        (block[156], octal(&block[124..136]))
    };
    let (kind, length) = header(0);
    let (at, size) = if kind == b'x' {
        let record = &head[TAR_BLOCK as usize..(TAR_BLOCK + length) as usize];
        let text = std::str::from_utf8(record).unwrap();
        let (_, size) = text.trim_end().split_once(" size=").unwrap();
        let at = TAR_BLOCK + length.next_multiple_of(TAR_BLOCK);
        assert_eq!(header(at), (b'0', 0));
        (at, size.parse().unwrap())
    } else {
        assert_eq!(kind, b'0');
        (0, length)
    };
    Extent {
        offset: at + TAR_BLOCK,
        length: size,
    }
}

#[test]
fn a_small_member_has_one_ustar_header() {
    let head = tar_headers("overlaybd.commit", 12_345).unwrap();
    assert_eq!(head.len() as u64, TAR_BLOCK);
    let extent = payload_of(&head);
    assert_eq!((extent.offset, extent.length), (512, 12_345));
    assert_eq!(tar_trailer(12_345).len(), (12_800 - 12_345) + 1024);
}

#[test]
fn a_member_from_eight_gib_carries_a_pax_size() {
    let size = PAX_SIZE_FROM + 7;
    let head = tar_headers("overlaybd.commit", size).unwrap();
    assert_eq!(head.len() as u64, 3 * TAR_BLOCK);
    assert_eq!(&head[1024 + 124..1024 + 135], b"00000000000");
    let extent = payload_of(&head);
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
fn a_layer_in_its_tar_object_opens_at_its_payload() {
    let mut encoder = LayerEncoder::new(Vec::new(), 1 << 20).unwrap();
    encoder.data(0, &[5u8; 4096]).unwrap();
    let (file, _) = encoder.finish().unwrap();
    let mut object = tar_headers("overlaybd.commit", file.len() as u64).unwrap();
    object.extend_from_slice(&file);
    object.extend_from_slice(&tar_trailer(file.len() as u64));
    let payload = payload_of(&object);
    let layer = OpenLayer::open_payload(object, payload).unwrap();
    assert_eq!(layer.lsmt().mappings().len(), 1);
}
