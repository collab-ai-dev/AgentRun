use super::*;
use crate::delta::{FlushPolicy, PayloadCache, RemotePart};

const SIZE: u64 = 1 << 20;

fn header(parent_kind: ParentKind, part_kind: PartKind) -> DeltaHeader {
    DeltaHeader {
        size: SIZE,
        sealed: true,
        parent_kind,
        parent_name: "parent".to_owned(),
        flush_policy: FlushPolicy::Order,
        payload_cache: PayloadCache::Direct,
        level: 0,
        part_kind,
        allocate_ahead: 0,
        rebase: false,
        remote: (part_kind == PartKind::RemoteDescriptor).then_some(RemotePart {
            digest: [1; 32],
            first: 1,
            last: 1,
        }),
    }
}

/// A whole sealed delta file: `owned` blocks in the map, and each `data` block's payload
/// filled with its byte.
fn file(header: &DeltaHeader, owned: &[(u64, Ownership)], data: &[(u64, u8)]) -> Vec<u8> {
    let mut map = OwnershipMap::new(header.size).unwrap();
    for (block, ownership) in owned {
        map.set(*block, *ownership).unwrap();
    }
    let layout = header.layout();
    let mut file = vec![0u8; header.file_length() as usize];
    file[..4096].copy_from_slice(&header.encode().unwrap()[..]);
    let map_at = layout.map_offset() as usize;
    file[map_at..map_at + map.as_bytes().len()].copy_from_slice(map.as_bytes());
    let crc_at = layout.crc_offset() as usize;
    let table = map.encode_crc_table();
    file[crc_at..crc_at + table.len()].copy_from_slice(&table);
    for (block, byte) in data {
        let at = layout.block_offset(*block) as usize;
        file[at..at + BLOCK_LEN].fill(*byte);
    }
    file
}

fn read(source: &impl BlockSource, block: u64) -> Block {
    let mut out = [0xEEu8; BLOCK_LEN];
    source.read_block(block, &mut out).unwrap();
    out
}

#[test]
fn each_block_reads_from_the_payload_as_zero_or_from_the_parent() {
    let bytes = file(
        &header(ParentKind::RawFile, PartKind::Payload),
        &[
            (0, Ownership::Data),
            (1, Ownership::Zero),
            (3, Ownership::Data),
        ],
        // Block 3 is `data` over a hole of the payload: it reads as zero.
        &[(0, 0xAB), (1, 0xCD)],
    );
    let delta = SealedDelta::decode(&bytes).unwrap();
    assert_eq!(
        delta.resolve(0).unwrap(),
        Resolved::Payload { offset: 12288 }
    );
    assert_eq!(delta.resolve(1).unwrap(), Resolved::Zero);
    assert_eq!(delta.resolve(2).unwrap(), Resolved::Parent);
    assert_eq!(delta.resolve(256).unwrap_err().refused(), "block");

    let base_bytes = vec![0x11u8; SIZE as usize];
    let base = RawFile::new(&base_bytes, SIZE).unwrap();
    let chain = Chain::new(vec![delta], &base).unwrap();
    assert_eq!(read(&chain, 0), [0xAB; BLOCK_LEN]);
    // The payload under a sealed zero is ignored.
    assert_eq!(read(&chain, 1), [0; BLOCK_LEN]);
    assert_eq!(read(&chain, 2), [0x11; BLOCK_LEN]);
    assert_eq!(read(&chain, 3), [0; BLOCK_LEN]);
    assert_eq!(chain.owner(2).unwrap(), None);
    assert_eq!(chain.owner(1).unwrap(), Some((0, Resolved::Zero)));
}

#[test]
fn a_writer_or_a_file_of_the_wrong_length_is_refused() {
    let mut writer = header(ParentKind::RawFile, PartKind::Payload);
    writer.sealed = false;
    let bytes = file(&writer, &[], &[]);
    assert_eq!(SealedDelta::decode(&bytes).unwrap_err().refused(), "sealed");

    let bytes = file(&header(ParentKind::RawFile, PartKind::Payload), &[], &[]);
    assert_eq!(
        SealedDelta::decode(&bytes[..bytes.len() - 1])
            .unwrap_err()
            .refused(),
        "file_length"
    );
    let mut longer = bytes.clone();
    longer.extend_from_slice(&[0; 4096]);
    assert_eq!(
        SealedDelta::decode(&longer).unwrap_err().refused(),
        "file_length"
    );
    assert_eq!(
        SealedDelta::decode(&bytes[..100]).unwrap_err().refused(),
        "header"
    );
}

#[test]
fn a_damaged_map_page_refuses_the_file() {
    let mut bytes = file(
        &header(ParentKind::RawFile, PartKind::Payload),
        &[(5, Ownership::Data)],
        &[],
    );
    bytes[4096 + 5] = 2;
    assert_eq!(
        SealedDelta::decode(&bytes).unwrap_err().refused(),
        "map_crc"
    );
}

#[test]
fn a_newer_layer_hides_an_older_one_and_both_hide_the_base() {
    let older = file(
        &header(ParentKind::RawFile, PartKind::Payload),
        &[(0, Ownership::Data), (1, Ownership::Data)],
        &[(0, 0x5A), (1, 0x5A)],
    );
    let newer = file(
        &header(ParentKind::SealedDelta, PartKind::Payload),
        &[(0, Ownership::Zero), (2, Ownership::Data)],
        &[(2, 0x77)],
    );
    let base_bytes = [0x11u8; 4096];
    let base = RawFile::new(&base_bytes, SIZE).unwrap();
    let layers = vec![
        SealedDelta::decode(&newer).unwrap(),
        SealedDelta::decode(&older).unwrap(),
    ];
    let chain = Chain::new(layers, &base).unwrap();
    assert_eq!(chain.size(), SIZE);
    assert_eq!(chain.layers().len(), 2);
    assert_eq!(read(&chain, 0), [0; BLOCK_LEN]);
    assert_eq!(read(&chain, 1), [0x5A; BLOCK_LEN]);
    assert_eq!(read(&chain, 2), [0x77; BLOCK_LEN]);
    assert_eq!(read(&chain, 3), [0; BLOCK_LEN], "past the base's bytes");
    assert_eq!(chain.owner(1).unwrap().map(|(i, _)| i), Some(1));
    // A single delta reads through any parent, a chain included.
    let top = SealedDelta::decode(&newer).unwrap();
    let mut out = [0u8; BLOCK_LEN];
    top.read_block(1, &chain, &mut out).unwrap();
    assert_eq!(out, [0x5A; BLOCK_LEN]);
}

#[test]
fn a_chain_refuses_a_parent_of_another_size_or_kind() {
    let base_bytes = [0u8; 0];
    let base = RawFile::new(&base_bytes, SIZE * 2).unwrap();
    let delta = file(&header(ParentKind::RawFile, PartKind::Payload), &[], &[]);
    assert_eq!(
        Chain::new(vec![SealedDelta::decode(&delta).unwrap()], &base)
            .unwrap_err()
            .refused(),
        "size"
    );

    let base = RawFile::new(&base_bytes, SIZE).unwrap();
    let over_delta = file(
        &header(ParentKind::SealedDelta, PartKind::Payload),
        &[],
        &[],
    );
    assert_eq!(
        Chain::new(vec![SealedDelta::decode(&over_delta).unwrap()], &base)
            .unwrap_err()
            .refused(),
        "parent_kind"
    );
    assert_eq!(
        Chain::new(
            vec![
                SealedDelta::decode(&delta).unwrap(),
                SealedDelta::decode(&delta).unwrap()
            ],
            &base
        )
        .unwrap_err()
        .refused(),
        "parent_kind"
    );
}

#[test]
fn a_writer_stands_on_at_most_31_sealed_files_and_a_sealed_chain_holds_32() {
    // A writer counts as a layer: at most 31 sealed files below it.
    check_chain_depth(MAX_LAYERS - 1).unwrap();
    assert_eq!(
        check_chain_depth(MAX_LAYERS).unwrap_err().refused(),
        "depth"
    );
    // Once that writer is sealed, its chain is 32 sealed files, as its index may name.
    check_sealed_depth(MAX_LAYERS).unwrap();
    assert_eq!(
        check_sealed_depth(MAX_LAYERS + 1).unwrap_err().refused(),
        "depth"
    );

    let base_bytes = [0u8; 0];
    let base = RawFile::new(&base_bytes, SIZE).unwrap();
    let oldest = file(&header(ParentKind::RawFile, PartKind::Payload), &[], &[]);
    let upper = file(
        &header(ParentKind::SealedDelta, PartKind::Payload),
        &[],
        &[],
    );
    let stack = |n: usize| {
        let mut layers: Vec<_> = (1..n)
            .map(|_| SealedDelta::decode(&upper).unwrap())
            .collect();
        layers.push(SealedDelta::decode(&oldest).unwrap());
        Chain::new(layers, &base)
    };
    assert_eq!(stack(31).unwrap().layers().len(), 31);
    assert_eq!(stack(32).unwrap().layers().len(), 32);
    assert_eq!(stack(33).unwrap_err().refused(), "depth");
}

#[test]
fn a_remote_part_descriptor_holds_a_map_and_no_payload() {
    let descriptor = header(ParentKind::SealedDelta, PartKind::RemoteDescriptor);
    let bytes = file(
        &descriptor,
        &[(0, Ownership::Data), (1, Ownership::Zero)],
        &[],
    );
    assert_eq!(bytes.len() as u64, descriptor.payload_offset());
    let delta = SealedDelta::decode(&bytes).unwrap();
    assert_eq!(delta.resolve(0).unwrap(), Resolved::Part);
    assert_eq!(delta.resolve(1).unwrap(), Resolved::Zero);
    let base = RawFile::new(&[], SIZE).unwrap();
    let mut out = [0u8; BLOCK_LEN];
    assert_eq!(
        delta.read_block(0, &base, &mut out).unwrap_err().refused(),
        "part_kind"
    );
    delta.read_block(1, &base, &mut out).unwrap();
    delta.read_block(2, &base, &mut out).unwrap();
}

#[test]
fn a_raw_file_refuses_a_block_past_its_end_and_more_bytes_than_its_size() {
    let bytes = [9u8; 6000];
    let raw = RawFile::new(&bytes, 8192).unwrap();
    let second = read(&raw, 1);
    assert!(second[..6000 - 4096].iter().all(|b| *b == 9));
    assert!(second[6000 - 4096..].iter().all(|b| *b == 0));
    let mut out = [0u8; BLOCK_LEN];
    assert_eq!(raw.read_block(2, &mut out).unwrap_err().refused(), "block");
    assert_eq!(RawFile::new(&bytes, 4096).unwrap_err().refused(), "size");
}
