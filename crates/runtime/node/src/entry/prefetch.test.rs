#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_artifact_format::{
    Generation, GenerationBitmap, MemoryChainDocument, PAGE_SIZE, PageRun, Region, VmmIdentity,
};
use agentrun_identity::TenantId;

use super::*;
use crate::testing::FakeNode;

fn object(bytes: &[u8]) -> ChainObject {
    ChainObject {
        media_type: "application/octet-stream".to_owned(),
        name: ObjectName::Content(ObjectDigest::of_bytes(bytes)),
        size: bytes.len() as u64,
    }
}

/// A memory chain of `generations` generations of 4 pages, each owning every page, for
/// `subject`; answers its document's bytes.
fn chain(subject: ArtifactId, generations: u8) -> Vec<u8> {
    let pages = 4;
    let mut owned = GenerationBitmap::new(pages);
    for page in 0..pages {
        owned.set(page);
    }
    let owned = owned.encode();
    let zero = GenerationBitmap::new(pages).encode();
    let generations = (0..generations)
        .map(|g| Generation {
            owned: object(&owned),
            zero: object(&zero),
            data: GenerationData::Raw {
                object: object(&vec![g + 1; (pages * PAGE_SIZE) as usize]),
            },
            owned_pages: pages,
            zero_pages: 0,
        })
        .collect();
    MemoryChainDocument {
        minimum_reader_major: 2,
        subject,
        regions: vec![Region {
            guest_base: 0,
            len: pages * PAGE_SIZE,
        }],
        vmm: VmmIdentity {
            backend: "firecracker".into(),
            snapshot_format: "v1".into(),
            cpu_template: "none".into(),
        },
        generations,
        state: object(b"vmm state"),
        max_generation_depth: 8,
        producer: "test".into(),
        prefetch: vec![PageRun {
            first_page: 0,
            pages: 1,
        }],
    }
    .freeze()
    .unwrap()
    .bytes()
    .to_vec()
}

fn source() -> NamedPeer {
    NamedPeer {
        endpoint: "ab".repeat(32),
        instance: "node-a/1".into(),
        addresses: vec!["10.0.0.1:7443".parse().unwrap()],
    }
}

fn served(node: &FakeNode, bytes: &[u8]) -> ContentDigest {
    let digest = ContentDigest::of_bytes(bytes);
    node.remote
        .peer_documents
        .lock()
        .insert(digest.to_string(), bytes.to_vec());
    digest
}

fn round(artifact: ArtifactId, memory_chain: ContentDigest) -> RoundPrefetch {
    RoundPrefetch {
        artifact,
        memory_chain,
        rootfs_chain: None,
        holders: vec![source()],
        deadline_unix_millis: u64::MAX,
    }
}

#[test]
fn a_chain_s_objects_are_its_state_bitmaps_and_data_each_once() {
    let artifact = ArtifactId::new_v7(false, TenantId::parse("t0a1b2c3").unwrap());
    let bytes = chain(artifact, 2);
    let memory = MemoryChainDocument::decode(&bytes).unwrap();
    let objects = memory_objects(memory.document());
    // The state, one owned and one zero bitmap shared by both generations, and two data.
    assert_eq!(objects.len(), 5);
    assert_eq!(objects[0].digest, ObjectDigest::of_bytes(b"vmm state"));
    assert_eq!(objects[0].size, 9);
}

#[test]
fn each_round_fetches_what_the_store_lacks_from_the_source() {
    let node = FakeNode::new();
    let artifact = ArtifactId::new_v7(false, TenantId::parse("t0a1b2c3").unwrap());
    let first = served(&node, &chain(artifact, 1));
    let fetched = node
        .engine()
        .prefetch_round(&round(artifact, first))
        .unwrap();
    assert_eq!(fetched.objects, 4);
    assert_eq!(fetched.fetched_bytes, fetched.bytes);
    // The next round's chain adds one generation: only its data is new.
    let second = served(&node, &chain(artifact, 2));
    let fetched = node
        .engine()
        .prefetch_round(&round(artifact, second))
        .unwrap();
    assert_eq!(fetched.objects, 5);
    assert_eq!(fetched.fetched_bytes, 4 * PAGE_SIZE);
    let asked = node.remote.peer_fetches.lock().clone();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1].manifest, second);
    assert_eq!(asked[1].tenant, artifact.tenant());
    assert_eq!(asked[1].source, source());
}

#[test]
fn a_chain_not_named_for_the_checkpoint_is_refused() {
    let node = FakeNode::new();
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let artifact = ArtifactId::new_v7(false, tenant);
    let other = ArtifactId::new_v7(false, tenant);
    let digest = served(&node, &chain(other, 1));
    let error = node
        .engine()
        .prefetch_round(&round(artifact, digest))
        .unwrap_err();
    assert!(
        matches!(error, EngineError::InvalidRequest { .. }),
        "{error}"
    );
    assert!(node.remote.peer_fetches.lock().is_empty());
    // A document the peer does not hold fails the round.
    let missing = ContentDigest::of_bytes(b"missing");
    assert!(
        node.engine()
            .prefetch_round(&round(artifact, missing))
            .is_err()
    );
}
