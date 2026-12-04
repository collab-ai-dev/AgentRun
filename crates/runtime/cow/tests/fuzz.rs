//! Every decoder over hostile bytes: arbitrary input, and valid records with bytes overwritten.
//! A decoder never panics, never allocates past its format's bounds, and accepts a damaged
//! record only where the damage is itself a valid record: what it decodes encodes back to the
//! same bytes. Every lookup over an accepted record answers without panicking.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_cow::chain_index::IndexHeader;
use agentrun_cow::delta::{
    BLOCK, FlushPolicy, ParentKind, PartKind, PayloadCache, RawFile, SealedDelta,
};
use agentrun_cow::device::DeviceRecord;
use agentrun_cow::{
    BlockSource, Chain, ChainIndex, DeltaHeader, DeviceDescriptor, DirtySet, DirtySlot, Ownership,
    OwnershipMap, Run, RunSource, RunTable,
};
use proptest::prelude::*;

/// Overwrites: (position as a fraction of the length, byte).
fn damage() -> impl Strategy<Value = Vec<(u32, u8)>> {
    proptest::collection::vec((any::<u32>(), any::<u8>()), 1..6)
}

fn damaged(bytes: &[u8], damage: &[(u32, u8)]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    for (at, byte) in damage {
        let i = (u64::from(*at) * out.len() as u64 / (u64::from(u32::MAX) + 1)) as usize;
        out[i] = *byte;
    }
    out
}

fn header(size: u64, sealed: bool, kind: ParentKind) -> DeltaHeader {
    DeltaHeader {
        size,
        sealed,
        parent_kind: kind,
        parent_name: "parent.cow".to_owned(),
        flush_policy: FlushPolicy::Order,
        payload_cache: PayloadCache::Direct,
        level: 0,
        part_kind: PartKind::Payload,
        allocate_ahead: 3,
        rebase: false,
        remote: None,
    }
}

/// A sealed delta of 64 blocks: blocks owned by `marks`, each data block's payload its byte.
fn sealed_file(marks: &[(u8, u8)]) -> Vec<u8> {
    let header = header(64 * BLOCK, true, ParentKind::RawFile);
    let mut map = OwnershipMap::new(header.size).unwrap();
    for (block, kind) in marks {
        let ownership = match kind % 3 {
            0 => Ownership::Inherit,
            1 => Ownership::Data,
            _ => Ownership::Zero,
        };
        map.set(u64::from(*block % 64), ownership).unwrap();
    }
    let layout = header.layout();
    let mut file = vec![0u8; header.file_length() as usize];
    file[..4096].copy_from_slice(&header.encode().unwrap()[..]);
    let at = layout.map_offset() as usize;
    file[at..at + map.as_bytes().len()].copy_from_slice(map.as_bytes());
    let at = layout.crc_offset() as usize;
    let table = map.encode_crc_table();
    file[at..at + table.len()].copy_from_slice(&table);
    for (block, ownership) in map.owned() {
        if ownership == Ownership::Data {
            let at = layout.block_offset(block) as usize;
            file[at..at + BLOCK as usize].fill(block as u8 + 1);
        }
    }
    file
}

/// Reads every block of a decoded sealed delta over a base of `0x77`.
fn read_every_block(delta: SealedDelta<'_>) {
    let base_bytes = vec![0x77u8; (64 * BLOCK) as usize];
    let Ok(base) = RawFile::new(&base_bytes, delta.size()) else {
        return;
    };
    let size = delta.size();
    if let Ok(chain) = Chain::new(vec![delta], &base) {
        let mut out = [0u8; BLOCK as usize];
        for block in 0..size.div_ceil(BLOCK).min(64) {
            let _ = chain.read_block(block, &mut out);
        }
    }
}

fn index_file(marks: &[(u16, u8)], count: u8) -> Vec<u8> {
    let size = 8192 * BLOCK;
    let mut owners = vec![0u8; 8192];
    for (block, owner) in marks {
        owners[usize::from(*block % 8192)] = match owner % (count + 2) {
            k if k <= count => k,
            _ => 255,
        };
    }
    let inodes: Vec<u64> = (1..=u64::from(count)).map(|i| i * 11).collect();
    ChainIndex::encode(size, &inodes, &owners).unwrap()
}

fn walk_index(index: &ChainIndex<'_>) {
    for block in (0..index.layout().blocks).step_by(97) {
        let _ = index.owner(block);
    }
    let _ = index.to_owner_bytes();
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn arbitrary_bytes_never_panic_a_decoder(bytes in proptest::collection::vec(any::<u8>(), 0..9000)) {
        let _ = DeltaHeader::decode(&bytes);
        if bytes.len() >= 4096 {
            let _ = DeltaHeader::decode(&bytes[..4096]);
            let _ = IndexHeader::decode(&bytes[..4096]);
        }
        if let Ok(delta) = SealedDelta::decode(&bytes) {
            read_every_block(delta);
        }
        if let Ok(index) = ChainIndex::attach(&bytes) {
            walk_index(&index);
        }
        let _ = ChainIndex::decode(&bytes);
        let _ = DeviceDescriptor::decode(&bytes);
        let _ = DeviceRecord::decode(&bytes);
        let _ = RunTable::decode(&bytes);
        let _ = DirtySet::decode(&bytes);
        let _ = OwnershipMap::decode_sealed(64 * BLOCK, &bytes, &[0u8; 4096]);
    }

    #[test]
    fn a_damaged_delta_header_is_refused_or_canonical(damage in damage(), sealed in any::<bool>()) {
        let good = header(1 << 20, sealed, ParentKind::SealedDelta).encode().unwrap();
        let bad = damaged(&good[..], &damage);
        if let Ok(decoded) = DeltaHeader::decode(&bad) {
            prop_assert_eq!(&decoded.encode().unwrap()[..], &bad[..]);
        }
    }

    #[test]
    fn a_damaged_sealed_delta_is_refused_or_reads_whole(
        marks in proptest::collection::vec((any::<u8>(), any::<u8>()), 0..40),
        damage in damage(),
        in_metadata in any::<bool>(),
    ) {
        let good = sealed_file(&marks);
        // Damage the header, map and CRCs (12 KiB), or anywhere.
        let bad = if in_metadata {
            let mut bad = good.clone();
            let head = damaged(&good[..12288], &damage);
            bad[..12288].copy_from_slice(&head);
            bad
        } else {
            damaged(&good, &damage)
        };
        if let Ok(delta) = SealedDelta::decode(&bad) {
            // An accepted file's header and map are exactly a valid record's.
            prop_assert_eq!(&delta.header().encode().unwrap()[..], &bad[..4096]);
            prop_assert_eq!(delta.map().as_bytes(), &bad[4096..8192]);
            read_every_block(delta);
        }
    }

    #[test]
    fn a_damaged_chain_index_is_refused_or_canonical(
        marks in proptest::collection::vec((any::<u16>(), any::<u8>()), 1..64),
        count in 1u8..=32,
        damage in damage(),
    ) {
        let good = index_file(&marks, count);
        let bad = damaged(&good, &damage);
        if let Ok(index) = ChainIndex::attach(&bad) {
            walk_index(&index);
        }
        if let Ok(index) = ChainIndex::decode(&bad) {
            // An owner page whose bit is clear is a hole a reader never reads: only the header,
            // the CRCs and the marked pages must be a valid index's.
            let owners = index.to_owner_bytes().unwrap();
            let again = ChainIndex::encode(index.size(), index.inodes(), &owners).unwrap();
            let layout = index.layout();
            let at = layout.owners_offset as usize;
            prop_assert_eq!(&again[..at], &bad[..at]);
            for page in 0..layout.owner_pages {
                if index.header().page_holds_owners(page) {
                    let range = at + page as usize * 4096..at + (page as usize + 1) * 4096;
                    prop_assert_eq!(&again[range.clone()], &bad[range]);
                }
            }
        }
    }

    #[test]
    fn a_damaged_device_descriptor_or_record_is_refused_or_canonical(
        damage in damage(),
        metadata_len in 0u32..1024,
    ) {
        let descriptor = DeviceDescriptor {
            size: 1 << 30,
            device_number: 0x0103,
            disk_sequence: 42,
            content: [9; 32],
            name: "ublkb7".to_owned(),
            metadata_len,
        };
        let good = descriptor.encode().unwrap();
        let bad = damaged(&good, &damage);
        if let Ok(decoded) = DeviceDescriptor::decode(&bad) {
            prop_assert_eq!(decoded.encode().unwrap(), bad.clone());
        }
        let record = DeviceRecord::from(&descriptor).encode().unwrap();
        let bad = damaged(&record, &damage);
        if let Ok(decoded) = DeviceRecord::decode(&bad) {
            prop_assert_eq!(decoded.encode().unwrap(), bad);
        }
    }

    #[test]
    fn a_damaged_run_table_is_refused_or_canonical(
        runs in proptest::collection::vec((1u64..8, 1u64..8, 0u32..4, 0u64..64), 0..24),
        damage in damage(),
    ) {
        let mut first = 0;
        let runs: Vec<Run> = runs
            .into_iter()
            .map(|(gap, len, source, offset)| {
                let run = Run {
                    first: (first + gap) * 4096,
                    length: len * 4096,
                    source: if source == 0 { RunSource::Zero } else { RunSource::Layer(source) },
                    offset: if source == 0 { 0 } else { offset * 4096 },
                };
                first += gap + len;
                run
            })
            .collect();
        let table = RunTable { layers: 3, file_size: 1 << 30, runs };
        let good = table.encode().unwrap();
        let bad = damaged(&good, &damage);
        if let Ok(decoded) = RunTable::decode(&bad) {
            prop_assert_eq!(decoded.encode().unwrap(), bad.clone());
            for at in (0..decoded.file_size).step_by(1 << 22) {
                let _ = decoded.run_at(at);
            }
        }
    }

    #[test]
    fn a_damaged_dirty_set_is_refused_or_canonical(
        pages in proptest::collection::vec(0u64..200, 0..32),
        damage in damage(),
    ) {
        let mut slot = DirtySlot::new(0, 0, 200 * 4096, 0x7000_0000, 4096).unwrap();
        for page in pages {
            slot.mark(page).unwrap();
        }
        let set = DirtySet { page_size: 4096, slots: vec![slot] };
        let good = set.encode().unwrap();
        let bad = damaged(&good, &damage);
        if let Ok(decoded) = DirtySet::decode(&bad) {
            prop_assert_eq!(decoded.encode().unwrap(), bad);
        }
    }
}
