//! Encode then decode gives back every valid value of each format, and a single flipped bit of a
//! checksummed record is always refused.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_cow::delta::{
    FlushPolicy, MAX_PARENT_NAME, ParentKind, PartKind, PayloadCache, RemotePart,
};
use agentrun_cow::{
    ChainIndex, DeltaHeader, DeviceDescriptor, DirtySet, DirtySlot, Ownership, OwnershipMap, Run,
    RunSource, RunTable,
};
use proptest::prelude::*;

fn file_name(max: usize) -> impl Strategy<Value = String> {
    proptest::string::string_regex(&format!("[a-zA-Z0-9._-]{{1,{max}}}"))
        .unwrap()
        .prop_filter("a plain file name", |n| n != "." && n != "..")
}

fn size() -> impl Strategy<Value = u64> {
    (1u64..=(64 << 20)).prop_map(|blocks| blocks * 4096)
}

prop_compose! {
    fn delta_header()(
        size in size(),
        sealed in any::<bool>(),
        parent_kind in prop_oneof![
            Just(ParentKind::RawFile),
            Just(ParentKind::SealedDelta),
            Just(ParentKind::DeviceDescriptor)
        ],
        parent_name in file_name(64),
        sync in any::<bool>(),
        page_cache in any::<bool>(),
        level in any::<u8>(),
        allocate_ahead in 0u8..=8,
        rebase in any::<bool>(),
        part in proptest::option::of((any::<[u8; 32]>(), any::<u32>(), any::<u32>(), any::<bool>())),
    ) -> DeltaHeader {
        let (sealed, part_kind, remote) = match part {
            Some((mut digest, a, b, descriptor)) => {
                digest[0] |= 1;
                let kind = if descriptor { PartKind::RemoteDescriptor } else { PartKind::Payload };
                (true, kind, Some(RemotePart { digest, first: a.min(b), last: a.max(b) }))
            }
            None => (sealed, PartKind::Payload, None),
        };
        DeltaHeader {
            size,
            sealed,
            parent_kind,
            parent_name,
            flush_policy: if sync { FlushPolicy::Sync } else { FlushPolicy::Order },
            payload_cache: if page_cache { PayloadCache::PageCache } else { PayloadCache::Direct },
            level,
            part_kind,
            allocate_ahead,
            rebase,
            remote,
        }
    }
}

prop_compose! {
    fn run_table()(
        layers in 0u32..8,
        gaps in proptest::collection::vec((0u64..4, 1u64..8, any::<u8>(), 0u64..64), 0..32),
        tail in 0u64..4,
    ) -> RunTable {
        let mut runs = Vec::new();
        let mut at = 0u64;
        for (gap, pages, source, offset) in gaps {
            let first = at + gap * 4096;
            let length = pages * 4096;
            let source = if layers == 0 || source % 3 == 0 {
                RunSource::Zero
            } else {
                RunSource::Layer(1 + u32::from(source) % layers)
            };
            let offset = if source == RunSource::Zero { 0 } else { offset * 4096 };
            runs.push(Run { first, length, source, offset });
            at = first + length;
        }
        RunTable { layers, file_size: at + tail * 4096, runs }
    }
}

prop_compose! {
    fn dirty_set()(
        shift in 12u32..22,
        slots in proptest::collection::vec(
            (any::<u32>(), any::<u64>(), 0u64..300, any::<u64>(), proptest::collection::vec(any::<u16>(), 0..16)),
            0..6,
        ),
    ) -> DirtySet {
        let page_size = 1u64 << shift;
        let slots = slots
            .into_iter()
            .map(|(slot, guest, pages, host, marks)| {
                let mut s = DirtySlot::new(slot, guest, pages * page_size, host, page_size).unwrap();
                if pages > 0 {
                    for mark in marks {
                        s.mark(u64::from(mark) % pages).unwrap();
                    }
                }
                s
            })
            .collect();
        DirtySet { page_size, slots }
    }
}

proptest! {
    #[test]
    fn a_delta_header_round_trips(header in delta_header()) {
        let bytes = header.encode().unwrap();
        prop_assert_eq!(DeltaHeader::decode(&bytes[..]).unwrap(), header);
    }

    #[test]
    fn a_run_table_round_trips(table in run_table()) {
        let bytes = table.encode().unwrap();
        prop_assert_eq!(RunTable::decode(&bytes).unwrap(), table);
    }

    #[test]
    fn a_dirty_set_round_trips(set in dirty_set()) {
        let bytes = set.encode().unwrap();
        prop_assert_eq!(bytes.len(), set.encoded_len());
        prop_assert_eq!(DirtySet::decode(&bytes).unwrap(), set);
    }

    #[test]
    fn a_device_descriptor_round_trips(
        blocks in 1u64..=(64 << 20),
        device_number in any::<u64>(),
        disk_sequence in 1u64..,
        mut content in any::<[u8; 32]>(),
        name in file_name(255),
        metadata_len in 0u32..=(64 << 20),
    ) {
        content[31] |= 1;
        let descriptor = DeviceDescriptor {
            size: blocks * 4096,
            device_number,
            disk_sequence,
            content,
            name,
            metadata_len,
        };
        let bytes = descriptor.encode().unwrap();
        prop_assert_eq!(DeviceDescriptor::decode(&bytes).unwrap(), descriptor);
    }

    #[test]
    fn a_chain_index_round_trips(
        pages in 1u64..4,
        count in 1u8..=32,
        marks in proptest::collection::vec((any::<u16>(), any::<u8>()), 0..64),
    ) {
        let size = pages * 4096 * 4096;
        let mut owners = vec![0u8; (pages * 4096) as usize];
        for (block, owner) in marks {
            let owner = match owner % (count + 2) {
                0 => 0,
                k if k == count + 1 => 255,
                k => k,
            };
            let len = owners.len();
            owners[usize::from(block) % len] = owner;
        }
        let inodes: Vec<u64> = (0..u64::from(count)).map(|i| 100 + i).collect();
        let bytes = ChainIndex::encode(size, &inodes, &owners).unwrap();
        let index = ChainIndex::decode(&bytes).unwrap();
        prop_assert_eq!(index.inodes(), &inodes[..]);
        prop_assert_eq!(index.to_owner_bytes().unwrap(), owners);
    }

    #[test]
    fn a_sealed_map_round_trips(
        blocks in 1u64..10_000,
        marks in proptest::collection::vec((any::<u16>(), 0u8..3), 0..64),
    ) {
        let size = blocks * 4096;
        let mut map = OwnershipMap::new(size).unwrap();
        for (block, byte) in marks {
            let ownership = Ownership::from_byte(byte).unwrap();
            map.set(u64::from(block) % blocks, ownership).unwrap();
        }
        let decoded = OwnershipMap::decode_sealed(size, map.as_bytes(), &map.encode_crc_table()).unwrap();
        prop_assert_eq!(decoded, map);
    }
}

#[test]
fn any_flipped_bit_of_a_delta_header_is_refused() {
    let header = DeltaHeader {
        size: 1 << 30,
        sealed: true,
        parent_kind: ParentKind::SealedDelta,
        parent_name: "n".repeat(MAX_PARENT_NAME),
        flush_policy: FlushPolicy::Order,
        payload_cache: PayloadCache::Direct,
        level: 2,
        part_kind: PartKind::Payload,
        allocate_ahead: 4,
        rebase: false,
        remote: None,
    };
    let bytes = header.encode().unwrap();
    let mut flipped = *bytes;
    for bit in 0..4096 * 8 {
        flipped[bit / 8] ^= 1 << (bit % 8);
        assert!(DeltaHeader::decode(&flipped).is_err(), "bit {bit}");
        flipped[bit / 8] ^= 1 << (bit % 8);
    }
    assert_eq!(DeltaHeader::decode(&flipped).unwrap(), header);
}

#[test]
fn any_flipped_bit_of_a_run_table_or_a_descriptor_is_refused() {
    let table = RunTable {
        layers: 1,
        file_size: 1 << 20,
        runs: vec![Run {
            first: 4096,
            length: 8192,
            source: RunSource::Layer(1),
            offset: 4096,
        }],
    };
    let descriptor = DeviceDescriptor {
        size: 1 << 30,
        device_number: 7,
        disk_sequence: 9,
        content: [3; 32],
        name: "dev0".to_owned(),
        metadata_len: 0,
    };
    type Refused = fn(&[u8]) -> bool;
    let records: [(Vec<u8>, Refused); 2] = [
        (table.encode().unwrap(), |b| RunTable::decode(b).is_err()),
        (descriptor.encode().unwrap(), |b| {
            DeviceDescriptor::decode(b).is_err()
        }),
    ];
    for (bytes, refused) in records {
        let mut flipped = bytes.clone();
        for bit in 0..bytes.len() * 8 {
            flipped[bit / 8] ^= 1 << (bit % 8);
            assert!(refused(&flipped), "bit {bit}");
            flipped[bit / 8] ^= 1 << (bit % 8);
        }
    }
}
