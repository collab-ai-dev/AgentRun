#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::sync::atomic::Ordering;

use agentrun_artifact_format::{
    ChainObject, Generation, GenerationBitmap, ObjectName, PageRun, Region, VmmIdentity,
};
use agentrun_identity::{ArtifactId, ChainIdentity, ObjectDigest};

use super::*;
use crate::flat::ReadRun;
use crate::testing::{FakeNode, tenant};

const PAGES: u64 = 4;

/// A chain of one generation of 4 pages, each owning every page, whose first reads were page 1;
/// its objects are written into the node's publication store, the data object only where
/// `with_data`. Answers its identity.
fn seed_chain(node: &FakeNode, with_data: bool) -> ChainIdentity {
    let objects = node.settings.data_dir.join("published").join("objects");
    fs::create_dir_all(&objects).unwrap();
    let written = |bytes: &[u8], write: bool| {
        let object = ChainObject {
            media_type: "application/octet-stream".to_owned(),
            name: ObjectName::Content(ObjectDigest::of_bytes(bytes)),
            size: bytes.len() as u64,
        };
        if write {
            fs::write(objects.join(object.name.to_string()), bytes).unwrap();
        }
        object
    };
    let mut owned = GenerationBitmap::new(PAGES);
    for page in 0..PAGES {
        owned.set(page);
    }
    let generation = Generation {
        owned: written(&owned.encode(), true),
        zero: written(&GenerationBitmap::new(PAGES).encode(), true),
        data: GenerationData::Raw {
            object: written(&vec![7u8; (PAGES * PAGE_SIZE) as usize], with_data),
        },
        owned_pages: PAGES,
        zero_pages: 0,
    };
    let frozen = MemoryChainDocument {
        minimum_reader_major: 2,
        subject: ArtifactId::new_v7(false, tenant()),
        regions: vec![Region {
            guest_base: 0,
            len: PAGES * PAGE_SIZE,
        }],
        vmm: VmmIdentity {
            backend: "firecracker".into(),
            snapshot_format: "v1".into(),
            cpu_template: "none".into(),
        },
        generations: vec![generation],
        state: written(b"vmm state", true),
        max_generation_depth: 8,
        producer: "test".into(),
        prefetch: vec![PageRun {
            first_page: 1,
            pages: 1,
        }],
    }
    .freeze()
    .unwrap();
    let chain = frozen.identity();
    let name = ObjectName::Content(ObjectDigest::from_bytes(*chain.as_bytes()));
    fs::write(objects.join(name.to_string()), frozen.bytes()).unwrap();
    chain
}

fn serving(node: &FakeNode) {
    node.remote.serves_flattens.store(true, Ordering::SeqCst);
}

#[test]
fn a_wanted_chain_held_whole_is_decoded_and_offered_with_its_first_reads() {
    let node = FakeNode::new();
    serving(&node);
    let chain = seed_chain(&node, true);
    let engine = node.engine();
    let core = &engine.core;
    assert!(core.plan_flat(Some(chain)).is_none());
    core.flat_builds.note(chain, tenant());

    let report = engine.build_flat(&|| false);
    assert_eq!((report.due, report.built, report.failed), (1, 1, 0));
    let offer = core.plan_flat(Some(chain)).expect("the image is offered");
    assert_eq!(offer.length, PAGES * PAGE_SIZE);
    assert_eq!(
        offer.read_first,
        vec![ReadRun {
            offset: PAGE_SIZE,
            len: PAGE_SIZE,
        }]
    );
    let jobs = node.remote.flattens.lock().clone();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].tenant_id, tenant());
    assert!(!jobs[0].keep_writable);
    assert!(core.flat_builds.is_empty());
    // Nothing is wanted any more: the next pass decodes nothing.
    assert_eq!(engine.build_flat(&|| false), FlatBuildReport::default());
    assert_eq!(node.remote.flattens.lock().len(), 1);
}

#[test]
fn the_first_pass_removes_what_a_previous_life_left_staged() {
    let node = FakeNode::new();
    let engine = node.engine();
    let left = engine.core.flat.roots()[0]
        .join(crate::flat::STAGING_DIR)
        .join(crate::flat::ImageId::new().to_string());
    fs::create_dir_all(&left).unwrap();
    fs::write(left.join(IMAGE_FILE), b"half").unwrap();
    // What this life stages is its own, never a previous life's.
    let (_, ours) = engine.core.flat.stage().unwrap();
    // A node that decodes nothing stages nothing, and clears nothing.
    engine.build_flat(&|| false);
    assert!(left.exists());
    serving(&node);
    engine.build_flat(&|| false);
    assert!(!left.exists());
    assert!(ours.exists());
    // Later passes leave staging alone.
    let (_, next) = engine.core.flat.stage().unwrap();
    engine.build_flat(&|| false);
    assert!(next.exists());
}

#[test]
fn a_chain_whose_objects_are_not_all_held_waits_and_stays_wanted() {
    let node = FakeNode::new();
    serving(&node);
    let chain = seed_chain(&node, false);
    let engine = node.engine();
    engine.core.flat_builds.note(chain, tenant());
    let report = engine.build_flat(&|| false);
    assert_eq!((report.due, report.waiting, report.built), (1, 1, 0));
    assert!(node.remote.flattens.lock().is_empty());
    assert_eq!(engine.core.flat_builds.len(), 1);
}

#[test]
fn a_node_whose_remote_process_serves_no_flatten_decodes_nothing() {
    let node = FakeNode::new();
    let chain = seed_chain(&node, true);
    let engine = node.engine();
    engine.core.flat_builds.note(chain, tenant());
    assert_eq!(engine.build_flat(&|| false), FlatBuildReport::default());
    assert!(node.remote.flattens.lock().is_empty());
    assert!(engine.core.plan_flat(Some(chain)).is_none());
}

#[test]
fn a_decode_is_admitted_by_its_bytes_under_evict_above() {
    let marks = DiskWatermarks::default();
    let reading = |size: u64, available: u64| Some(DiskReading { size, available });
    assert!(admits(None, u64::MAX, marks));
    // 80 % used, 5 % more fits under 85 %; 6 % does not.
    assert!(admits(reading(1_000, 200), 50, marks));
    assert!(!admits(reading(1_000, 200), 60, marks));
    // The available bytes cover the decode.
    assert!(!admits(
        reading(1_000, 10),
        20,
        DiskWatermarks {
            evict_above_ppm: 1_000_000,
            evict_to_ppm: 750_000,
        }
    ));
}

#[test]
fn a_running_decode_stops_above_evict_above_or_with_no_room() {
    let marks = DiskWatermarks::default();
    let gib = 1u64 << 30;
    assert!(!pressed(None, marks));
    assert!(!pressed(
        Some(DiskReading {
            size: 100 * gib,
            available: 20 * gib,
        }),
        marks
    ));
    assert!(pressed(
        Some(DiskReading {
            size: 100 * gib,
            available: 14 * gib,
        }),
        marks
    ));
    assert!(pressed(
        Some(DiskReading {
            size: 100 * gib,
            available: FLATTEN_ROOM - 1,
        }),
        DiskWatermarks {
            evict_above_ppm: 1_000_000,
            evict_to_ppm: 750_000,
        }
    ));
}

/// A paused sandbox whose checkpoint's memory chain is encoded into the node's publication
/// store; answers the checkpoint and its chain.
fn paused_with_chain(node: &FakeNode) -> (ArtifactId, ChainIdentity) {
    use agentrun_publication::memory::{SeedInput, encode_seed};
    use agentrun_publication::selected::SelectedResult;
    let id = node.create();
    let paused = node
        .engine()
        .pause(
            id,
            crate::PauseRequest {
                mutation: crate::testing::mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            },
        )
        .unwrap();
    let artifact = paused.checkpoint().unwrap();
    node.engine()
        .owe_memory_encode(artifact, id, agentrun_node_store::EncodeOwner::Pause)
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("memory.bin");
    let state = dir.path().join("vmstate.bin");
    fs::write(&image, vec![5u8; (PAGES * PAGE_SIZE) as usize]).unwrap();
    fs::write(&state, b"state").unwrap();
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let encoded = encode_seed(
        &store,
        &SeedInput {
            image: &image,
            state: &state,
            regions: &[Region {
                guest_base: 0,
                len: PAGES * PAGE_SIZE,
            }],
            vmm: VmmIdentity {
                backend: "firecracker".to_owned(),
                snapshot_format: "firecracker-14".to_owned(),
                cpu_template: "T2".to_owned(),
            },
            compression: agentrun_publication::Compression::None,
            subject: artifact,
            producer: "agentrun-test 1",
        },
        &agentrun_publication::Stop::new(),
    )
    .unwrap();
    let chain = encoded.document.identity();
    node.engine()
        .settle_memory_encode(artifact, move || {
            Ok(SelectedResult {
                document: encoded.document,
                objects: encoded.objects,
            })
        })
        .unwrap();
    (artifact, chain)
}

fn create_from(node: &FakeNode, artifact: ArtifactId) {
    let mut request = node.boot_request(crate::testing::sandbox());
    request.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    node.engine().create(request).unwrap();
}

#[test]
fn a_checkpoint_a_create_restored_with_no_image_is_built_and_its_next_create_maps_it() {
    let node = FakeNode::new();
    serving(&node);
    let (artifact, chain) = paused_with_chain(&node);
    let engine = node.engine();
    assert!(engine.core.flat_builds.is_empty());

    create_from(&node, artifact);
    assert_eq!(
        engine.core.flat_builds.due(Instant::now())[0].chain,
        chain,
        "a create that found no image wants one"
    );
    let report = engine.build_flat(&|| false);
    assert_eq!((report.built, report.failed), (1, 0));
    let roots = &node.remote.flattens.lock()[0].roots;
    assert!(
        roots.contains(
            &crate::entry::maintenance::publication_store(&node.settings)
                .unwrap()
                .objects()
        ),
        "the decode reads the node's publication store: {roots:?}"
    );

    assert!(node.host.read_aheads().is_empty());
    create_from(&node, artifact);
    let view = engine.core.flat.view();
    assert_eq!(view.len(), 1);
    assert_eq!((view[0].chain, view[0].leases), (Some(chain), 1));
    assert!(engine.core.flat_builds.is_empty());
    // The create's restore had the driver read the image's first reads ahead: the seed
    // recorded none, so its read-ahead is asked of nothing.
    let offer = engine.core.plan_flat(Some(chain)).unwrap();
    assert!(offer.read_first.is_empty());
    assert!(node.host.read_aheads().is_empty());
}

#[test]
fn a_restore_of_an_image_has_the_driver_read_its_first_reads_ahead() {
    let node = FakeNode::new();
    let engine = node.engine();
    let (artifact, chain) = paused_with_chain(&node);
    let (_, document) = engine.core.chain_document(chain).unwrap();
    let root = engine.core.flat.roots()[0].clone();
    let (id, staged) = engine.core.flat.stage().unwrap();
    let image = staged.join(IMAGE_FILE);
    fs::write(&image, vec![0u8; (PAGES * PAGE_SIZE) as usize]).unwrap();
    seal(&image).unwrap();
    let read_first = vec![ReadRun {
        offset: PAGE_SIZE,
        len: 2 * PAGE_SIZE,
    }];
    FlatEntry::describe(
        &staged,
        id,
        chain,
        GenerationNames::of_chain(&document),
        IMAGE_FILE,
        read_first,
    )
    .unwrap()
    .write(&staged)
    .unwrap();
    engine.core.flat.install(&staged).unwrap();

    create_from(&node, artifact);
    let asked = node.host.read_aheads();
    assert_eq!(
        asked,
        vec![(
            root.join(id.to_string()).join(IMAGE_FILE),
            vec![agentrun_vmm_driver::ByteRun {
                offset: PAGE_SIZE,
                len: 2 * PAGE_SIZE,
            }]
        )]
    );
}
