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
    seed_chain_of(node, with_data, 7)
}

/// [`seed_chain`] with data pages of `fill`: two fills, two chains of distinct objects.
fn seed_chain_of(node: &FakeNode, with_data: bool, fill: u8) -> ChainIdentity {
    seed_generations(node, with_data, &[fill])
}

/// [`seed_chain`] of one generation for each of `fills`, oldest first, each owning every page
/// with data pages of its fill: chains of one first fill share their oldest generation.
fn seed_generations(node: &FakeNode, with_data: bool, fills: &[u8]) -> ChainIdentity {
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
    let generations: Vec<Generation> = fills
        .iter()
        .map(|fill| Generation {
            owned: written(&owned.encode(), true),
            zero: written(&GenerationBitmap::new(PAGES).encode(), true),
            data: GenerationData::Raw {
                object: written(&vec![*fill; (PAGES * PAGE_SIZE) as usize], with_data),
            },
            owned_pages: PAGES,
            zero_pages: 0,
        })
        .collect();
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
        generations,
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
    // A node with no remote process clears it too: its links stage there.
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
fn a_decode_the_maintenance_ledger_has_no_room_for_waits_and_stays_wanted() {
    let node = FakeNode::new();
    serving(&node);
    let chain = seed_chain(&node, true);
    let engine = node.engine();
    engine.core.flat_builds.note(chain, tenant());
    // 85 % used: nothing more fits under `evict_above`.
    node.disk.set(1 << 30, (1 << 30) * 15 / 100);
    let report = engine.build_flat(&|| false);
    assert_eq!((report.waiting, report.built), (1, 0));
    assert!(node.remote.flattens.lock().is_empty());
    assert_eq!(engine.core.flat_builds.len(), 1);
    // With room, the next pass decodes it, and the ledger holds nothing after.
    node.disk.set(1 << 30, 1 << 29);
    assert_eq!(engine.build_flat(&|| false).built, 1);
    assert!(engine.core.ledger.idle());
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

/// A node whose checkpoints hold their memory whole, at the guest's length.
fn whole_memory_node() -> FakeNode {
    let node = FakeNode::new();
    node.host.inject(crate::testing::FakeFault::WholeMemory);
    node.host.firecracker_memory();
    node
}

/// A snapshot of a new sandbox; answers the checkpoint and its memory image.
fn snapshot(node: &FakeNode) -> (ArtifactId, std::path::PathBuf) {
    let engine = node.engine();
    let id = node.create();
    let artifact = engine
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: crate::testing::mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let checkpoint = crate::entry::create::load_checkpoint(&engine.core, &artifact).unwrap();
    let image = std::path::Path::new(&checkpoint.directory).join(crate::testing::MEMORY_FILE);
    (artifact, image)
}

/// Encodes `image` as a seed chain into the node's publication store, as a publication's
/// encode does; answers the chain.
fn encode_own(node: &FakeNode, artifact: ArtifactId, image: &std::path::Path) -> ChainIdentity {
    use agentrun_publication::memory::{SeedInput, encode_seed};
    let length = fs::metadata(image).unwrap().len();
    let state = image.with_file_name(crate::testing::CHECKPOINT_FILE);
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let encoded = encode_seed(
        &store,
        &SeedInput {
            image,
            state: &state,
            regions: &[Region {
                guest_base: 0,
                len: length,
            }],
            vmm: VmmIdentity {
                backend: "fake".to_owned(),
                snapshot_format: "fake-v1".to_owned(),
                cpu_template: "T2".to_owned(),
            },
            compression: agentrun_publication::Compression::None,
            subject: artifact,
            producer: "agentrun-test 1",
        },
        &agentrun_publication::Stop::new(),
    )
    .unwrap();
    encoded.document.identity()
}

/// Publishes `artifact`, its encode answering `chain`.
fn publish(node: &FakeNode, artifact: ArtifactId, chain: ChainIdentity) {
    use agentrun_publication::{EncodedContent, PublicationOutcome};
    node.publisher
        .state
        .lock()
        .outcomes
        .push(PublicationOutcome::Encoded {
            content: EncodedContent {
                manifest_digest: agentrun_identity::ContentDigest::of_bytes(
                    artifact.to_string().as_bytes(),
                ),
                manifest: "{}".to_owned(),
                memory_chain: Some(chain),
                rootfs_chain: None,
                objects: 1,
                bytes: 1,
            },
        });
    let engine = node.engine();
    engine
        .ensure_publication(crate::PublicationOrder::as_it_lies(
            artifact,
            agentrun_identity::OperationId::new_create(),
            crate::PublicationKind::Snapshot,
        ))
        .unwrap();
    engine.turn_publication(artifact).unwrap();
}

#[test]
fn a_checkpoint_whose_chain_its_publication_encoded_from_its_image_is_linked_at_once() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let node = whole_memory_node();
    let (artifact, image) = snapshot(&node);
    let chain = encode_own(&node, artifact, &image);
    publish(&node, artifact, chain);

    let engine = node.engine();
    let offer = engine
        .core
        .plan_flat(Some(chain))
        .expect("the checkpoint's image is offered");
    let ours = fs::metadata(&image).unwrap();
    let linked = fs::metadata(&offer.image).unwrap();
    assert_eq!((linked.dev(), linked.ino()), (ours.dev(), ours.ino()));
    assert_eq!(ours.permissions().mode() & 0o222, 0);
    // No remote process decoded anything: the link needs none.
    assert!(node.remote.flattens.lock().is_empty());
    // A later pass links nothing again.
    assert_eq!(engine.build_flat(&|| false).linked, 0);
    assert_eq!(engine.core.flat.view().len(), 1);
    // The disk guard never evicts an image another name links.
    let evicted = engine.core.flat.evict(linked.dev(), u64::MAX);
    assert!(evicted.images.is_empty());
}

#[test]
fn a_link_a_crash_left_owed_is_made_by_the_first_pass() {
    let node = whole_memory_node();
    let (artifact, image) = snapshot(&node);
    // The publication encodes before the chain's document is held: nothing is linked.
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let chain = encode_own(&node, artifact, &image);
    let document = store.object_path(&agentrun_artifact_format::ObjectName::Content(
        ObjectDigest::from_bytes(*chain.as_bytes()),
    ));
    let held = fs::read(&document).unwrap();
    fs::remove_file(&document).unwrap();
    publish(&node, artifact, chain);
    let engine = node.engine();
    assert!(engine.core.plan_flat(Some(chain)).is_none());
    fs::write(&document, held).unwrap();
    assert_eq!(engine.build_flat(&|| false).linked, 1);
    assert!(engine.core.plan_flat(Some(chain)).is_some());
}

#[test]
fn an_image_not_of_its_chain_s_length_is_not_linked() {
    let node = whole_memory_node();
    let (artifact, image) = snapshot(&node);
    let chain = encode_own(&node, artifact, &image);
    let length = fs::metadata(&image).unwrap().len();
    fs::OpenOptions::new()
        .write(true)
        .open(&image)
        .unwrap()
        .set_len(length + PAGE_SIZE)
        .unwrap();
    publish(&node, artifact, chain);
    assert!(node.engine().core.plan_flat(Some(chain)).is_none());
    assert!(node.engine().core.flat.view().is_empty());
}

#[test]
fn a_chain_a_push_asks_an_image_of_is_built_before_a_restored_one() {
    let node = FakeNode::new();
    serving(&node);
    let restored = seed_chain(&node, true);
    let engine = node.engine();
    engine.core.flat_builds.note(restored, tenant());
    let pushed = seed_chain_of(&node, true, 8);
    engine.distribute_flat(&[(pushed, true)]);
    let report = engine.build_flat(&|| false);
    assert_eq!(report.built, 1);
    assert!(engine.core.plan_flat(Some(pushed)).is_some());
    assert!(engine.core.plan_flat(Some(restored)).is_none());
    assert_eq!(
        node.remote.flattens.lock()[0].tenant_id,
        crate::entry::startup::node_tenant().unwrap()
    );
    engine.build_flat(&|| false);
    assert!(engine.core.plan_flat(Some(restored)).is_some());
}

#[test]
fn a_build_reads_a_chain_s_objects_from_the_hydration_stores() {
    let mut node = FakeNode::new();
    let hydrated = node.dir.path().join("hydrated");
    node.settings.hydration_dirs = vec![hydrated.clone()];
    node.restart();
    serving(&node);
    let chain = seed_chain(&node, true);
    // Move every object but the document into the hydration store.
    let published = node.settings.data_dir.join("published").join("objects");
    let document = ObjectName::Content(ObjectDigest::from_bytes(*chain.as_bytes())).to_string();
    fs::create_dir_all(&hydrated).unwrap();
    for entry in fs::read_dir(&published).unwrap().flatten() {
        if entry.file_name().to_str() != Some(document.as_str()) {
            fs::rename(entry.path(), hydrated.join(entry.file_name())).unwrap();
        }
    }
    let engine = node.engine();
    engine.core.flat_builds.note(chain, tenant());
    assert_eq!(engine.build_flat(&|| false).built, 1);
    assert!(node.remote.flattens.lock()[0].roots.contains(&hydrated));
}

#[test]
fn a_chain_over_an_image_of_its_older_generations_gets_a_filled_part_and_maps_both() {
    let node = FakeNode::layered();
    serving(&node);
    let engine = node.engine();
    let core = &engine.core;
    // The image of the base chain: one generation.
    let base = seed_chain(&node, true);
    core.flat_builds.note(base, tenant());
    assert_eq!(engine.build_flat(&|| false).built, 1);
    // A chain of two generations over it: the image holds its first.
    let chain = seed_generations(&node, true, &[7, 9]);
    assert!(core.plan_flat(Some(chain)).is_none(), "no part is held yet");
    core.flat_builds.note(chain, tenant());
    assert_eq!(engine.build_flat(&|| false).built, 1);
    let job = node.remote.flattens.lock().last().cloned().unwrap();
    assert_eq!(job.onto.as_ref().unwrap().generations, vec![1]);
    let into = job.into.as_ref().unwrap();
    assert_eq!(into.chain, chain.to_string());
    assert_eq!(
        catalog_images(&node),
        1,
        "no image of the whole chain is decoded"
    );

    let offer = core.plan_flat(Some(chain)).expect("the image and its part");
    assert_eq!(offer.generations, 1);
    let part = offer.part.clone().unwrap();
    assert_eq!((part.chain, part.first, part.last), (chain, 1, 1));
    // The lease holds the part as it holds the image.
    let device = {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(core.parts.root()).unwrap().dev()
    };
    let (lease, mapped) = core.lease_flat(&offer).unwrap();
    assert_eq!(mapped.part, Some(part.clone()));
    assert_eq!(core.parts.evict(device, u64::MAX).parts, 0);
    drop(lease);
    assert_eq!(core.parts.evict(device, u64::MAX).parts, 1);
    assert!(core.plan_flat(Some(chain)).is_none());
}

#[test]
fn a_node_that_lays_no_part_decodes_the_whole_chain() {
    let node = FakeNode::new();
    serving(&node);
    let engine = node.engine();
    let base = seed_chain(&node, true);
    engine.core.flat_builds.note(base, tenant());
    assert_eq!(engine.build_flat(&|| false).built, 1);
    let chain = seed_generations(&node, true, &[7, 9]);
    engine.core.flat_builds.note(chain, tenant());
    assert_eq!(engine.build_flat(&|| false).built, 1);
    assert!(node.remote.flattens.lock().last().unwrap().into.is_none());
    let offer = engine.core.plan_flat(Some(chain)).unwrap();
    assert_eq!((offer.generations, offer.part), (2, None));
}

fn catalog_images(node: &FakeNode) -> usize {
    node.engine().core.flat.view().len()
}
