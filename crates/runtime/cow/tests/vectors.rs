//! Every vector of the local delta, chain index, device descriptor, run table and dirty set
//! formats: each valid vector decodes to its expected result and encodes back to the same bytes;
//! each invalid vector is refused at the field its expected result names.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use agentrun_cow::delta::{Block, ParentKind};
use agentrun_cow::{
    BlockSource, ChainIndex, DeltaHeader, DeviceDescriptor, DirtySet, FormatError, Owner,
    Ownership, OwnershipMap, RunSource, RunTable, SealedDelta,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn vectors() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/vectors")
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(vectors().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn read_json(name: &str) -> Value {
    serde_json::from_slice(&read(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn refused(error: &FormatError) -> Value {
    json!({ "refused": error.refused() })
}

fn parent_kind(kind: ParentKind) -> u8 {
    match kind {
        ParentKind::RawFile => 0,
        ParentKind::SealedDelta => 1,
        ParentKind::DeviceDescriptor => 2,
    }
}

/// Decodes `bytes` as the format of the vector `stem` into the shape of its expected result,
/// and checks that a valid one encodes back to the same bytes.
fn decode(stem: &str, bytes: &[u8]) -> Value {
    let format = stem.split('/').nth(1).unwrap().split('.').next().unwrap();
    match format {
        "delta-header" => match DeltaHeader::decode(bytes) {
            Ok(h) => {
                assert_eq!(&h.encode().unwrap()[..], bytes, "{stem} re-encodes");
                json!({
                    "size": h.size,
                    "sealed": u8::from(h.sealed),
                    "parent_kind": parent_kind(h.parent_kind),
                    "parent_name": h.parent_name,
                    "level": h.level,
                    "payload_offset": h.payload_offset(),
                })
            }
            Err(e) => refused(&e),
        },
        "chain-index" => match ChainIndex::decode(bytes) {
            Ok(index) => {
                let owners = index.to_owner_bytes().unwrap();
                let encoded = ChainIndex::encode(index.size(), index.inodes(), &owners).unwrap();
                assert_eq!(encoded, bytes, "{stem} re-encodes");
                let mut map = serde_json::Map::new();
                for entry in index.owners() {
                    let (block, owner) = entry.unwrap();
                    map.insert(block.to_string(), json!(owner.as_byte()));
                    assert_eq!(index.owner(block).unwrap(), owner);
                }
                json!({
                    "size": index.size(),
                    "count": index.count(),
                    "inodes": index.inodes(),
                    "owners": map,
                    "other": 0,
                })
            }
            Err(e) => refused(&e),
        },
        "device-descriptor" => match DeviceDescriptor::decode(bytes) {
            Ok(d) => {
                assert_eq!(d.encode().unwrap(), bytes, "{stem} re-encodes");
                assert_eq!(d.metadata(bytes).unwrap(), &[] as &[u8]);
                json!({
                    "size": d.size,
                    "device_number": d.device_number,
                    "disk_sequence": d.disk_sequence,
                    "content": hex::encode(d.content),
                    "name": d.name,
                    "metadata_len": d.metadata_len,
                })
            }
            Err(e) => refused(&e),
        },
        "run-table" => match RunTable::decode(bytes) {
            Ok(t) => {
                assert_eq!(t.encode().unwrap(), bytes, "{stem} re-encodes");
                let runs: Vec<Value> = t
                    .runs
                    .iter()
                    .map(|r| {
                        let source = match r.source {
                            RunSource::Layer(k) => json!(k),
                            RunSource::Zero => json!("zero"),
                        };
                        json!([r.first, r.length, source, r.offset])
                    })
                    .collect();
                json!({ "layers": t.layers, "file_size": t.file_size, "runs": runs })
            }
            Err(e) => refused(&e),
        },
        "dirty-set" => match DirtySet::decode(bytes) {
            Ok(set) => {
                assert_eq!(set.encode().unwrap(), bytes, "{stem} re-encodes");
                assert_eq!(set.encoded_len(), bytes.len());
                let slots: Vec<Value> = set
                    .slots
                    .iter()
                    .map(|s| {
                        json!({
                            "slot": s.slot,
                            "guest_address": s.guest_address,
                            "size": s.size,
                            "host_address": s.host_address,
                            "written_pages": s.written_pages().collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                json!({ "page_size": set.page_size, "slots": slots })
            }
            Err(e) => refused(&e),
        },
        other => panic!("{stem}: no decoder for {other}"),
    }
}

const BINARY_VECTORS: &[&str] = &[
    "disk/delta-header.valid",
    "disk/delta-header.invalid-crc",
    "disk/delta-header.invalid-name",
    "disk/chain-index.valid",
    "disk/device-descriptor.valid",
    "memory/run-table.valid",
    "memory/run-table.invalid-crc",
    "memory/run-table.invalid-overlap",
    "vmm/dirty-set.valid",
    "vmm/dirty-set.invalid-padding",
];

const DELTA_VECTORS: &[&str] = &[
    "disk/partial-write.valid.json",
    "disk/zero-over-data.valid.json",
];

#[test]
fn every_binary_vector_decodes_to_its_expected_result() {
    for stem in BINARY_VECTORS {
        let bytes = read(&format!("{stem}.bin"));
        let expected = read_json(&format!("{stem}.expected.json"));
        assert_eq!(decode(stem, &bytes), expected, "{stem}");
        assert_eq!(
            stem.contains(".valid"),
            expected.get("refused").is_none(),
            "{stem}: a valid vector decodes, an invalid one is refused"
        );
    }
}

/// A parent that holds the same byte everywhere.
struct Uniform {
    byte: u8,
    size: u64,
}

impl BlockSource for Uniform {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_block(&self, _block: u64, out: &mut Block) -> agentrun_cow::Result<()> {
        out.fill(self.byte);
        Ok(())
    }
}

#[test]
fn each_worked_example_reads_every_block_through_its_parent() {
    for name in DELTA_VECTORS {
        let v = read_json(name);
        let size = v["size"].as_u64().unwrap();
        let file_length = v["file_length"].as_u64().unwrap();
        // Assemble the sparse file: its written segments, holes as zero.
        let mut file = vec![0u8; file_length as usize];
        let mut segments = Vec::new();
        for seg in v["segments"].as_array().unwrap() {
            let offset = seg["offset"].as_u64().unwrap() as usize;
            let bytes = hex::decode(seg["hex"].as_str().unwrap()).unwrap();
            file[offset..offset + bytes.len()].copy_from_slice(&bytes);
            segments.push((offset, bytes));
        }
        let delta = SealedDelta::decode(&file).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let header = delta.header();
        assert_eq!(header.size, size);
        assert_eq!(header.file_length(), file_length, "{name}");
        assert_eq!(
            header.payload_offset(),
            v["expect"]["payload_offset"].as_u64().unwrap(),
            "{name}"
        );

        // The map holds exactly the expected owned blocks.
        let owned: BTreeMap<String, u64> = delta
            .map()
            .owned()
            .map(|(block, o)| (block.to_string(), u64::from(o.as_byte())))
            .collect();
        let expected: BTreeMap<String, u64> = v["expect"]["map"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, n)| (k.clone(), n.as_u64().unwrap()))
            .collect();
        assert_eq!(owned, expected, "{name}");

        // Every expected block reads to its digest through the parent.
        let every_byte = hex::decode(v["parent"]["every_byte"].as_str().unwrap()).unwrap();
        let parent = Uniform {
            byte: every_byte[0],
            size,
        };
        let mut block = [0u8; 4096];
        for (index, digest) in v["expect"]["block_sha256"].as_object().unwrap() {
            delta
                .read_block(index.parse().unwrap(), &parent, &mut block)
                .unwrap();
            assert_eq!(
                hex::encode(Sha256::digest(block)),
                digest.as_str().unwrap(),
                "{name}: block {index}"
            );
        }

        // The file's segments are what the encoders write for the decoded header and map.
        let (header_at, header_bytes) = &segments[0];
        assert_eq!(*header_at, 0);
        assert_eq!(&header.encode().unwrap()[..], &header_bytes[..], "{name}");
        let layout = header.layout();
        let map = delta.map();
        let rebuilt =
            OwnershipMap::decode_sealed(size, map.as_bytes(), &map.encode_crc_table()).unwrap();
        assert_eq!(&rebuilt, map);
        for (offset, bytes) in &segments[1..] {
            let offset = *offset as u64;
            if offset == layout.map_offset() {
                assert_eq!(map.as_bytes(), &bytes[..], "{name}: map");
            } else if offset == layout.crc_offset() {
                assert_eq!(map.encode_crc_table(), *bytes, "{name}: map CRCs");
            } else {
                let block = (offset - layout.payload_offset) / 4096;
                assert_eq!(map.get(block), Some(Ownership::Data), "{name}: payload");
            }
        }
    }
}

#[test]
fn the_chain_index_vector_names_its_owners() {
    let bytes = read("disk/chain-index.valid.bin");
    let index = ChainIndex::attach(&bytes).unwrap();
    assert_eq!(index.owner(0).unwrap(), Owner::Layer(1));
    assert_eq!(index.owner(5).unwrap(), Owner::Zero);
    assert_eq!(index.owner(1).unwrap(), Owner::Base);
    assert_eq!(index.owner(255).unwrap(), Owner::Base);
    assert!(index.owner(256).is_err());
}

#[test]
fn every_vector_of_these_formats_is_checked() {
    let mut checked: BTreeSet<String> = DELTA_VECTORS.iter().map(|s| s.to_string()).collect();
    for stem in BINARY_VECTORS {
        checked.insert(format!("{stem}.bin"));
        checked.insert(format!("{stem}.expected.json"));
    }
    let mut present = BTreeSet::new();
    for (dir, prefixes) in [
        (
            "disk",
            &[
                "delta-header",
                "chain-index",
                "device-descriptor",
                "partial-write",
                "zero-over-data",
            ][..],
        ),
        ("memory", &["run-table"][..]),
        ("vmm", &["dirty-set"][..]),
    ] {
        for entry in std::fs::read_dir(vectors().join(dir)).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            if prefixes.iter().any(|p| name.starts_with(p)) {
                present.insert(format!("{dir}/{name}"));
            }
        }
    }
    let unchecked: Vec<_> = present.difference(&checked).collect();
    assert!(
        unchecked.is_empty(),
        "vectors no test checks: {unchecked:?}"
    );
    let missing: Vec<_> = checked.difference(&present).collect();
    assert!(
        missing.is_empty(),
        "vectors the tests name but the copy lacks: {missing:?}"
    );
}
