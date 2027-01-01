use agentrun_identity::{ArtifactId, ObjectDigest};

use super::{
    FrameCodec, Generation, GenerationData, MemoryChainDocument, PageRun, Region, VmmIdentity,
};
use crate::names::{ChainObject, ObjectName};

fn object(seed: &[u8], size: u64) -> ChainObject {
    ChainObject {
        media_type: "application/octet-stream".into(),
        name: ObjectName::Content(ObjectDigest::of_bytes(seed)),
        size,
    }
}

fn assigned(text: &str, size: u64) -> ChainObject {
    ChainObject {
        media_type: "application/vnd.agentrun.bitmap.v1".into(),
        name: ObjectName::parse_document(text).unwrap(),
        size,
    }
}

fn document() -> MemoryChainDocument {
    // 64 MiB: 16,384 pages, bitmaps of 256 words.
    let pages: u64 = 16_384;
    let bitmap = pages / 64 * 8 + 4;
    let base = Generation {
        owned: object(b"owned", bitmap),
        zero: object(b"zero", bitmap),
        data: GenerationData::Zfile {
            codec: FrameCodec::Lz4,
            object: object(b"data", 1 << 20),
            index: object(b"index", 1024 + 4 * 160),
        },
        owned_pages: pages,
        zero_pages: pages - 2560,
    };
    let extension = Generation {
        owned: assigned("uuid7-t0a1b2c3-01a22be779c07d9d9d9d9d9d9d9d9d9d", bitmap),
        zero: assigned("uuid7-t0a1b2c3-01a22be779c07d9d9d9d9d9d9d9d9d9e", bitmap),
        data: GenerationData::Empty,
        owned_pages: 10,
        zero_pages: 10,
    };
    MemoryChainDocument {
        minimum_reader_major: 2,
        subject: ArtifactId::parse("art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap(),
        regions: vec![
            Region {
                guest_base: 0,
                len: 32 << 20,
            },
            Region {
                guest_base: 1 << 32,
                len: 32 << 20,
            },
        ],
        vmm: VmmIdentity {
            backend: "firecracker".into(),
            snapshot_format: "firecracker-14".into(),
            cpu_template: "T2S".into(),
        },
        generations: vec![base, extension],
        state: object(b"state", 65_536),
        max_generation_depth: 8,
        producer: "agentrun 1.0.0".into(),
        prefetch: vec![
            PageRun {
                first_page: 100,
                pages: 10,
            },
            PageRun {
                first_page: 0,
                pages: 100,
            },
        ],
    }
}

#[test]
fn a_document_round_trips_with_its_identity() {
    let frozen = document().freeze().unwrap();
    let again = MemoryChainDocument::decode(frozen.bytes()).unwrap();
    assert_eq!(again.identity(), frozen.identity());
    assert_eq!(again.document(), frozen.document());
}

#[test]
fn an_empty_prefetch_is_still_written() {
    let mut doc = document();
    doc.prefetch.clear();
    let frozen = doc.freeze().unwrap();
    assert!(frozen.bytes().ends_with(br#""prefetch":[]}"#));
}

#[test]
fn rules_of_generations_are_kept() {
    let mut base_short = document();
    base_short.generations[0].owned_pages -= 1;
    assert!(base_short.freeze().is_err());
    let mut bad_index = document();
    if let GenerationData::Zfile { index, .. } = &mut bad_index.generations[0].data {
        index.size += 4;
    }
    assert!(bad_index.freeze().is_err());
    let mut overlapping = document();
    overlapping.prefetch[1].pages = 101;
    assert!(overlapping.freeze().is_err());
    let mut too_deep = document();
    too_deep.max_generation_depth = 1;
    assert!(too_deep.freeze().is_err());
}

#[test]
fn a_generation_or_a_state_that_serves_nothing_is_refused() {
    type Change = fn(&mut MemoryChainDocument);
    let cases: [(&str, Change); 7] = [
        ("no owned page", |d| {
            d.generations[1].owned_pages = 0;
            d.generations[1].zero_pages = 0;
        }),
        ("or of no page", |d| {
            d.generations[1].data = GenerationData::Raw {
                object: object(b"nothing", 0),
            };
        }),
        ("shorter than its framing", |d| {
            if let GenerationData::Zfile { object, .. } = &mut d.generations[0].data {
                object.size = 1024 + 9 * 160 - 1;
            }
        }),
        ("empty for a VMM", |d| d.state.size = 0),
        ("a state for a round", |d| d.vmm = VmmIdentity::rounds()),
        ("printable ASCII", |d| d.vmm.cpu_template = "T2\n".into()),
        ("printable ASCII", |d| {
            d.vmm.snapshot_format = "\u{1b}[31m".into();
        }),
    ];
    for (reason, change) in cases {
        let mut changed = document();
        change(&mut changed);
        let error = changed.freeze().unwrap_err().to_string();
        assert!(error.contains(reason), "{error}, not {reason}");
    }
    // The chain of a handoff's round names no VMM and no state.
    let mut round = document();
    round.vmm = VmmIdentity::rounds();
    round.state.size = 0;
    assert!(round.freeze().unwrap().document().vmm.is_rounds());
    assert!(!document().vmm.is_rounds());
}
