#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_artifact_format::{
    Generation, GenerationBitmap, MemoryChainDocument, PAGE_SIZE, PageRun, Region, VmmIdentity,
};
use agentrun_error::ErrorExt;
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
        rootfs_base: None,
        rootfs_drive: None,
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

/// The source is asked for the layers above those that it says it does not hold, which must be the
/// lowest of the chain.
#[test]
fn a_round_s_disk_is_asked_for_above_the_layers_that_its_source_does_not_hold() {
    let node = FakeNode::new();
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let artifact = ArtifactId::new_v7(false, tenant);
    let template = DiskChainDocument::decode(crate::testing::image_chain(b"template").as_bytes());
    let template = template.unwrap().document().clone();
    let mut disk = template.clone();
    let above = |name| DiskLayer {
        name,
        ..template.lowers[0].clone()
    };
    let delta = ObjectDigest::of_bytes(b"a delta");
    let assigned = agentrun_identity::AssignedName::new_v7(tenant);
    (disk.lowers).extend([ObjectName::Content(delta), ObjectName::Assigned(assigned)].map(above));
    let disk = served(&node, disk.freeze().unwrap().bytes());
    let base = ChainBase {
        layers: 1,
        image: ObjectDigest::from_bytes(*template.assembly_digest().as_bytes()),
        size: template.virtual_size,
    };
    let memory = served(&node, &chain(artifact, 1));
    let of = |rootfs_base| RoundPrefetch {
        rootfs_chain: Some(disk),
        rootfs_base,
        ..round(artifact, memory)
    };
    let asked = |rootfs_base| -> Vec<ObjectDigest> {
        node.engine().prefetch_round(&of(rootfs_base)).unwrap();
        let fetches = node.remote.peer_fetches.lock();
        let last = fetches.last().unwrap();
        assert_eq!(last.manifest, disk);
        last.objects.iter().map(|object| object.digest).collect()
    };
    // No peer serves an object of an assigned name by its content.
    assert_eq!(asked(Some(base)), [delta]);
    assert_eq!(asked(None), [ObjectDigest::of_bytes(b"template"), delta]);
    let wrong = [
        ChainBase { layers: 2, ..base },
        ChainBase { layers: 9, ..base },
        ChainBase { layers: 0, ..base },
        ChainBase { size: 4096, ..base },
        ChainBase {
            image: delta,
            ..base
        },
    ];
    for base in wrong {
        let refused = node.engine().prefetch_round(&of(Some(base))).unwrap_err();
        assert!(
            matches!(refused, EngineError::InvalidRequest { .. }),
            "{refused}"
        );
    }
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

/// A holder that sends a part of a round is a failure of that holder: what came stays, the next one
/// brings the rest, and with no other the round is missed and not answered as if it were whole.
#[test]
fn a_holder_that_sends_a_part_of_a_round_leaves_the_rest_to_the_next() {
    let node = FakeNode::new();
    let artifact = ArtifactId::new_v7(false, TenantId::parse("t0a1b2c3").unwrap());
    let chain = served(&node, &chain(artifact, 1));
    node.remote
        .peers_that_stop
        .lock()
        .insert(source().instance.clone());
    let mut asked = round(artifact, chain);
    let error = node.engine().prefetch_round(&asked).unwrap_err();
    assert!(error.is_retryable(), "{error}");
    assert!(error.to_string().contains("the peer went away"), "{error}");

    asked.holders.push(NamedPeer {
        instance: "node-b/1".into(),
        ..source()
    });
    let fetched = node.engine().prefetch_round(&asked).unwrap();
    assert_eq!(fetched.objects, 4);
    let fetches = node.remote.peer_fetches.lock().clone();
    assert_eq!(fetches.last().unwrap().source.instance, "node-b/1");
}
