use super::{LayerEncoder, LsmtLayer, SECTOR, SegmentMapping};
use crate::error::Refusal;

#[test]
fn a_mapping_packs_its_fields() {
    let m = SegmentMapping::new(16, 8, 8, false).unwrap();
    let again = SegmentMapping::from_bytes(&m.to_bytes());
    assert_eq!(again, m);
    assert_eq!((m.offset(), m.length(), m.media_offset()), (16, 8, 8));
    assert!(!m.zeroed());
    let z = SegmentMapping::new(64, 16, 0, true).unwrap().with_tag(3);
    assert!(z.zeroed());
    assert_eq!(z.tag(), 3);
    assert!(SegmentMapping::new(0, 16_384, 0, false).is_none());
    assert!(SegmentMapping::new(0, 0, 0, false).is_none());
}

#[test]
fn the_encoder_merges_neighbors_and_splits_long_runs() {
    let mut encoder = LayerEncoder::new(Vec::new(), 64 << 20).unwrap();
    encoder.data(0, &[1u8; 4096]).unwrap();
    encoder.data(4096, &[2u8; 4096]).unwrap();
    encoder.zero(8192, 8192).unwrap();
    encoder.zero(16384, 16_383 * 512).unwrap();
    encoder.data(32 << 20, &vec![3u8; 16_384 * 512]).unwrap();
    let (file, summary) = encoder.finish().unwrap();
    assert_eq!(summary.layer_size, file.len() as u64);
    let layer = LsmtLayer::decode(&file).unwrap();
    let got: Vec<_> = layer
        .mappings()
        .iter()
        .map(|m| (m.offset(), m.length(), m.media_offset(), m.zeroed()))
        .collect();
    assert_eq!(
        got,
        vec![
            (0, 16, 8, false),
            (16, 16_383, 24, true),
            (16_399, 16, 24, true),
            (65_536, 16_383, 24, false),
            (81_919, 1, 16_407, false),
        ]
    );
    assert_eq!(layer.index(), summary.index);
    assert_eq!(summary.index.offset % SECTOR, 0);
    let data = &file[4096..8192];
    assert!(data.iter().all(|&b| b == 1));
}

#[test]
fn runs_out_of_order_are_refused() {
    let mut encoder = LayerEncoder::new(Vec::new(), 1 << 20).unwrap();
    encoder.data(8192, &[0u8; 512]).unwrap();
    assert!(encoder.data(4096, &[0u8; 512]).is_err());
    assert!(encoder.zero(8192, 512).is_err());
    assert!(encoder.data(1 << 20, &[0u8; 512]).is_err());
    assert!(encoder.data(16384, &[0u8; 100]).is_err());
}

#[test]
fn a_bound_refuses_a_layer_past_it() {
    let mut encoder = LayerEncoder::with_limit(Vec::new(), 1 << 20, 8192).unwrap();
    encoder.data(0, &[0u8; 4096]).unwrap();
    assert!(encoder.data(4096, &[0u8; 512]).is_err());
}

#[test]
fn a_layer_reads_back_what_the_encoder_wrote() {
    let mappings = [
        SegmentMapping::new(0, 1, 8, false).unwrap(),
        SegmentMapping::new(4, 4, 9, true).unwrap(),
    ];
    let file = LsmtLayer::encode(1 << 20, &mappings, &[7u8; 512]).unwrap();
    assert_eq!(file.len(), 4096 + 512 + 4096 + 4096);
    let layer = LsmtLayer::decode(&file).unwrap();
    assert_eq!(layer.mappings(), &mappings);
}

#[test]
fn a_tagged_or_overlapping_mapping_is_refused() {
    let tagged = [SegmentMapping::new(0, 1, 8, false).unwrap().with_tag(1)];
    let file = LsmtLayer::encode(1 << 20, &tagged, &[0u8; 512]).unwrap();
    assert_eq!(
        LsmtLayer::decode(&file).unwrap_err().refusal(),
        Some(Refusal::Tag)
    );
    let overlapping = [
        SegmentMapping::new(0, 2, 8, false).unwrap(),
        SegmentMapping::new(1, 1, 9, false).unwrap(),
    ];
    let file = LsmtLayer::encode(1 << 20, &overlapping, &[0u8; 1024]).unwrap();
    assert_eq!(
        LsmtLayer::decode(&file).unwrap_err().refusal(),
        Some(Refusal::Mapping)
    );
    let outside = [SegmentMapping::new(0, 2, 8, false).unwrap()];
    let file = LsmtLayer::encode(1 << 20, &outside, &[0u8; 512]).unwrap();
    assert_eq!(
        LsmtLayer::decode(&file).unwrap_err().refusal(),
        Some(Refusal::Mapping)
    );
}

#[test]
fn upstream_index_padding_is_skipped() {
    let mut padding = [0u8; 16];
    padding[..8].copy_from_slice(&((1u64 << 50) - 1).to_le_bytes());
    let real = SegmentMapping::new(0, 1, 8, false).unwrap();
    let mut file = LsmtLayer::encode(1 << 20, &[real, real], &[0u8; 512]).unwrap();
    file[4608 + 16..4608 + 32].copy_from_slice(&padding);
    let layer = LsmtLayer::decode(&file).unwrap();
    assert_eq!(layer.mappings(), &[real]);
    assert_eq!(layer.index_entries(), 2);
}
