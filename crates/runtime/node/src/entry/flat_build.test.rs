#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::sync::atomic::Ordering;

use agentrun_artifact_format::{ObjectName, Region, VmmIdentity};
use agentrun_identity::{ArtifactId, ChainIdentity, ObjectDigest};
use agentrun_remote_reads::{ChunkStore, SparseCache};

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
    crate::testing::memory_chain(node, with_data, fills)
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
    let wanted = engine.core.flat_builds.due(Instant::now());
    assert_eq!(
        wanted[0].chain, chain,
        "a create that found no image wants one"
    );
    // Its image is made beside the checkpoint the create restored.
    let checkpoint = crate::entry::create::load_checkpoint(&engine.core, &artifact)
        .unwrap()
        .directory;
    assert_eq!(
        wanted[0].beside.as_deref(),
        Some(std::path::Path::new(&checkpoint))
    );
    // The empty base that restore made holds nothing of the checkpoint.
    assert!(engine.decoded_checkpoints().is_empty(), "no image yet");
    let report = engine.build_flat(&|| false);
    assert_eq!((report.built, report.failed), (1, 0));
    // The node says that it holds the checkpoint's memory, for as long as it does.
    assert_eq!(engine.decoded_checkpoints(), [(artifact, false)]);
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
    // Beside the empty base the first restore of the length made, one image of the chain.
    let view: Vec<_> = engine
        .core
        .flat
        .view()
        .into_iter()
        .filter(|image| image.generations > 1)
        .collect();
    assert_eq!(view.len(), 1);
    assert_eq!((view[0].chain, view[0].leases), (Some(chain), 1));
    assert_eq!(engine.decoded_checkpoints(), [(artifact, true)]);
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
    let document = engine.core.chain_document(chain).unwrap().document.clone();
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
    let whole = |image: &crate::flat::ImageView| image.generations > 1;
    assert_eq!(
        engine.core.flat.view().iter().filter(|i| whole(i)).count(),
        1
    );
    // The disk guard never evicts an image another name links.
    // (The empty base of the length allocates nothing and stays too.)
    let evicted = engine.core.flat.evict(linked.dev(), u64::MAX);
    assert!(!evicted.images.contains(&offer.id));
    assert!(
        engine
            .core
            .flat
            .view()
            .iter()
            .any(|image| image.id == offer.id)
    );
}

#[test]
fn a_recorded_checkpoint_s_image_is_linked_and_reads_its_order_first() {
    let node = whole_memory_node();
    let (artifact, image) = snapshot(&node);
    // The startup build's recorder encoded the image as a seed and named its first reads in a
    // chain of their own, which the publication takes as the checkpoint's sealed chain.
    let seed = encode_own(&node, artifact, &image);
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let chain = agentrun_publication::memory::with_prefetch(
        &store,
        seed,
        vec![agentrun_artifact_format::PageRun {
            first_page: 1,
            pages: 2,
        }],
    )
    .unwrap()
    .identity();
    node.engine()
        .store()
        .node()
        .write(agentrun_node_store::WriterUse::Metadata, |txn| {
            txn.put_metadata(
                &crate::entry::recorder::recorded_key(artifact),
                &chain.to_string(),
            )
        })
        .unwrap();
    publish(&node, artifact, chain);

    let offer = node
        .engine()
        .core
        .plan_flat(Some(chain))
        .expect("the recorded checkpoint's image is offered");
    assert_eq!(
        offer.read_first,
        vec![ReadRun {
            offset: PAGE_SIZE,
            len: 2 * PAGE_SIZE,
        }]
    );
    // One image of the same generations serves the seed beneath it too.
    assert_eq!(
        node.engine().core.plan_flat(Some(seed)).map(|seed| seed.id),
        Some(offer.id)
    );
    // A restore of the checkpoint maps the image and has the driver read the order ahead.
    create_from(&node, artifact);
    assert_eq!(
        node.host.read_aheads(),
        vec![(
            offer.image.clone(),
            vec![agentrun_vmm_driver::ByteRun {
                offset: PAGE_SIZE,
                len: 2 * PAGE_SIZE,
            }]
        )]
    );
    let view = node.engine().core.flat.view();
    assert_eq!((view[0].chain, view[0].leases), (Some(chain), 1));
}

#[test]
fn a_startup_build_s_image_is_linked_as_soon_as_its_recording_ends() {
    let node = whole_memory_node();
    let (artifact, image) = snapshot(&node);
    let seed = encode_own(&node, artifact, &image);
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let chain = agentrun_publication::memory::with_prefetch(
        &store,
        seed,
        vec![agentrun_artifact_format::PageRun {
            first_page: 0,
            pages: 1,
        }],
    )
    .unwrap()
    .identity();
    assert!(
        node.engine().core.plan_flat(Some(chain)).is_none(),
        "nothing offers the chain before the recording ends"
    );
    use std::os::unix::fs::MetadataExt;
    // The recording ends: no publication, no restart, the image is offered at once.
    crate::entry::recorder::offer_recorded(&node.engine().core, artifact, chain, &image);
    let offer = node
        .engine()
        .core
        .plan_flat(Some(chain))
        .expect("the recorded checkpoint's image is offered");
    assert_eq!(
        std::fs::metadata(&offer.image).unwrap().ino(),
        std::fs::metadata(&image).unwrap().ino(),
        "linked, no byte copied"
    );
}

#[test]
fn a_startup_s_recorded_image_is_linked_by_the_first_pass_with_no_publication() {
    let node = whole_memory_node();
    let (artifact, image) = snapshot(&node);
    let seed = encode_own(&node, artifact, &image);
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let chain = agentrun_publication::memory::with_prefetch(
        &store,
        seed,
        vec![agentrun_artifact_format::PageRun {
            first_page: 0,
            pages: 1,
        }],
    )
    .unwrap()
    .identity();
    // The recording ended and named its chain, and a stop came before the link: no
    // publication of the checkpoint, nothing offered.
    node.engine()
        .store()
        .node()
        .write(agentrun_node_store::WriterUse::Metadata, |txn| {
            txn.put_metadata(
                &crate::entry::recorder::recorded_key(artifact),
                &chain.to_string(),
            )
        })
        .unwrap();
    let engine = node.engine();
    assert!(engine.core.plan_flat(Some(chain)).is_none());
    assert_eq!(engine.build_flat(&|| false).linked, 1);
    assert!(engine.core.plan_flat(Some(chain)).is_some());
    // A second pass links nothing.
    assert_eq!(engine.build_flat(&|| false).linked, 0);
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
    // The job has ended meanwhile, as one whose artifact is ready does.
    engine.publication_readied(artifact).unwrap();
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
    // At most the empty base of the length: no image of the chain is linked.
    assert!(
        node.engine()
            .core
            .flat
            .view()
            .iter()
            .all(|image| image.generations == 1)
    );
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
fn a_part_whose_chunks_are_all_in_the_sparse_cache_is_made_a_file() {
    let mut node = FakeNode::layered();
    let cache = node.dir.path().join("chunks");
    node.settings.sparse_cache_dir = Some(cache.clone());
    node.restart();
    serving(&node);
    let base = seed_chain(&node, true);
    let engine = node.engine();
    let core = &engine.core;
    core.flat_builds.note(base, tenant());
    assert_eq!(engine.build_flat(&|| false).built, 1);
    let chain = seed_generations(&node, true, &[7, 9]);
    let document = core.chain_document(chain).unwrap().document.clone();
    let data = |generation: usize| match &document.generations[generation].data {
        GenerationData::Raw { object } => object.name,
        other => panic!("raw data, not {other:?}"),
    };
    // The template's data went when its image was made: a part over the image reads none of it.
    let published = node.settings.data_dir.join("published").join("objects");
    fs::remove_file(published.join(data(0).to_string())).unwrap();
    let own = published.join(data(1).to_string());
    let bytes = fs::read(&own).unwrap();
    fs::remove_file(own).unwrap();
    // Its own are here in no form: no file is made, and nobody is asked for them.
    core.flat_builds.note(chain, tenant());
    let asked = node.remote.flattens.lock().len();
    let report = engine.build_flat(&|| false);
    assert_eq!((report.built, report.waiting), (0, 1));
    assert_eq!(node.remote.flattens.lock().len(), asked);
    // A hot fill, or a guest's reads, left every chunk of them.
    let object = ObjectRef::new(data(1), bytes.len() as u64);
    let chunks = SparseCache::new(&cache);
    chunks.write_run(&object, 0, &[bytes.into()]).unwrap();
    core.flat_builds.note(chain, tenant());
    assert_eq!(engine.build_flat(&|| false).built, 1);
    let job = node.remote.flattens.lock().last().cloned().unwrap();
    assert!(job.chunks, "the decode reads the sparse cache too");
    assert_eq!(job.onto.unwrap().generations, vec![1]);
    assert!(core.plan_flat(Some(chain)).unwrap().part.is_some());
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
        fs::metadata(&core.parts.roots()[0]).unwrap().dev()
    };
    let (lease, mapped) = core.lease_flat(&offer).unwrap().unwrap();
    assert_eq!(mapped.part, Some(part.clone()));
    assert_eq!(core.parts.evict(device, u64::MAX).parts, 0);
    drop(lease);
    // The part goes after the first plan: the restore is planned again with what is left.
    let plans = std::cell::Cell::new(0);
    let leased = core.plan_and_lease(&|| {
        let offer = core.plan_flat(Some(chain));
        if plans.replace(plans.get() + 1) == 0 {
            assert_eq!(core.parts.evict(device, u64::MAX).parts, 1);
        }
        offer
    });
    assert!(leased.unwrap().is_none());
    assert_eq!(plans.get(), 2);
    assert!(core.plan_flat(Some(chain)).is_none());
    // One whose every offer is gone is refused rather than planned for ever.
    let refused = core.plan_and_lease(&|| Some(offer.clone())).unwrap_err();
    assert!(refused.to_string().contains("went before"), "{refused}");
}

/// The checkpoint of a paused sandbox that started from the startup checkpoint of `template`.
fn paused_from_startup(node: &FakeNode, template: &str) -> ArtifactId {
    let id = crate::testing::sandbox();
    let mut request = node.boot_request(id);
    request.source = crate::StartSource::Startup {
        template: template.to_owned(),
    };
    node.engine().create(request).unwrap();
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
    paused.checkpoint().unwrap()
}

/// The first checkpoint of a template that is restored here stays on the template's device; once a
/// second one is, what both stand on is decoded, and of each what its guest wrote.
#[test]
fn what_several_checkpoints_stand_on_is_decoded_once_and_no_chain_of_them_whole() {
    let node = FakeNode::layered();
    serving(&node);
    let engine = node.engine();
    let core = &engine.core;
    engine
        .build_startup(
            crate::testing::TEMPLATE,
            agentrun_domain::Size::new(1, 512).unwrap(),
        )
        .unwrap();
    let images = catalog_images(&node);
    let over_a_template = |fill: u8| {
        let chain = seed_generations(&node, true, &[7, fill]);
        let artifact = paused_from_startup(&node, crate::testing::TEMPLATE);
        let record = engine.checkpoint_record(&artifact).unwrap();
        assert!(record.memory_base.is_some());
        core.checkpoint_chains.note(artifact, chain);
        core.flat_builds.note(chain, tenant());
        chain
    };
    let first = over_a_template(20);
    for _ in 0..2 {
        assert_eq!(engine.build_flat(&|| false).built, 0);
        // Restored again and again, it is still alone.
        core.flat_builds.note(first, tenant());
    }
    assert!(node.remote.flattens.lock().is_empty());

    let mut chains = vec![first];
    chains.extend((21..24).map(over_a_template));
    while engine.build_flat(&|| false).built > 0 {}
    assert!(core.flat_builds.is_empty());
    let jobs = node.remote.flattens.lock().clone();
    let (whole, parts): (Vec<_>, Vec<_>) = jobs.iter().partition(|job| job.onto.is_none());
    assert_eq!((whole.len(), parts.len()), (1, chains.len()));
    let base = MemoryChainDocument::decode(whole[0].manifest.as_bytes()).unwrap();
    assert_eq!(base.document().generations.len(), 1);
    for part in parts {
        assert_eq!(part.onto.as_ref().unwrap().generations, vec![1]);
    }
    assert_eq!(catalog_images(&node), images + 1);
    for chain in chains {
        let offer = core.plan_flat(Some(chain)).expect("the image and its part");
        assert_eq!(offer.generations, 1);
        assert_eq!(offer.part.unwrap().chain, chain);
    }
}

/// A checkpoint that restores from one file alone gets it, whatever else stands on its base; and
/// so does one that stands on nothing.
#[test]
fn a_chain_that_is_needed_as_one_file_is_decoded_whole() {
    let node = FakeNode::layered();
    serving(&node);
    let engine = node.engine();
    let core = &engine.core;
    let chains = [20, 21].map(|fill| seed_generations(&node, true, &[7, fill]));
    let beside = node.settings.snapshots_dir().join("a-checkpoint");
    core.flat_builds.note_whole(chains[0], tenant(), &beside);
    assert_eq!(engine.build_flat(&|| false).built, 1);
    let offer = core.plan_flat(Some(chains[0])).unwrap();
    assert_eq!((offer.generations, offer.part), (2, None));
    core.flat_builds.note(chains[1], tenant());
    assert_eq!(engine.build_flat(&|| false).built, 1);
    let offer = core.plan_flat(Some(chains[1])).unwrap();
    assert_eq!((offer.generations, offer.part), (2, None));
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

/// A node over the data directories `data` and `data/data-2`; answers it and both.
fn two_data_dirs() -> (FakeNode, std::path::PathBuf, std::path::PathBuf) {
    let node = FakeNode::with(crate::subsystems::TemplateHooks::default(), |settings| {
        settings.data_dirs = vec![settings.data_dir.clone(), settings.data_dir.join("data-2")];
    });
    let first = node.settings.data_dir.clone();
    let second = first.join("data-2");
    (node, first, second)
}

/// The offered image of all of `chain`'s generations a restore of `checkpoint` maps.
fn mapped(
    node: &FakeNode,
    checkpoint: &std::path::Path,
    chain: ChainIdentity,
) -> Option<crate::flat::ImageId> {
    node.engine()
        .core
        .plan_flat_in(checkpoint, Some(chain))
        .filter(|offer| offer.part.is_none() && offer.remote.is_none())
        .map(|offer| offer.id)
}

#[test]
fn the_image_of_a_checkpoint_in_the_second_data_directory_is_built_there_and_its_restore_stays_there()
 {
    let (node, first, second) = two_data_dirs();
    serving(&node);
    let chain = seed_generations(&node, true, &[3, 5]);
    let engine = node.engine();
    let checkpoint = second.join("snapshots").join("s1");
    engine
        .core
        .flat_builds
        .note_beside(chain, tenant(), &checkpoint);
    let wanted = engine.core.flat_builds.due(Instant::now());
    assert_eq!(wanted[0].beside.as_deref(), Some(checkpoint.as_path()));

    assert_eq!(engine.build_flat(&|| false).built, 1);
    let flat = second.join("flat-memory");
    assert!(
        node.remote.flattens.lock()[0]
            .output
            .starts_with(flat.join(crate::flat::STAGING_DIR)),
        "the decode writes beside the checkpoint"
    );
    let view: Vec<_> = engine
        .core
        .flat
        .view()
        .into_iter()
        .filter(|image| image.chain == Some(chain))
        .collect();
    assert_eq!(view.len(), 1);
    assert!(view[0].dir.starts_with(&flat), "{}", view[0].dir.display());
    // A restore of the checkpoint maps it; one in the first data directory maps none.
    assert_eq!(mapped(&node, &checkpoint, chain), Some(view[0].id));
    assert_eq!(
        mapped(&node, &first.join("snapshots").join("s2"), chain),
        None
    );
}

#[test]
fn a_restore_maps_no_image_of_another_data_directory_and_wants_one_of_its_own() {
    let (node, first, second) = two_data_dirs();
    serving(&node);
    let chain = seed_generations(&node, true, &[3, 5]);
    let engine = node.engine();
    // A want that names no checkpoint: its image is made in the first.
    engine.core.flat_builds.note(chain, tenant());
    assert_eq!(engine.build_flat(&|| false).built, 1);
    let in_first = mapped(&node, &first.join("snapshots").join("s1"), chain).unwrap();
    let checkpoint = second.join("snapshots").join("s2");
    assert_eq!(mapped(&node, &checkpoint, chain), None);

    // The restore of a checkpoint in the second wants one of its own, which is made there.
    engine
        .core
        .flat_builds
        .note_beside(chain, tenant(), &checkpoint);
    assert_eq!(engine.build_flat(&|| false).built, 1);
    let in_second = mapped(&node, &checkpoint, chain).unwrap();
    assert_ne!(in_first, in_second);
    let view = engine.core.flat.view();
    let dir_of = |id: crate::flat::ImageId| {
        view.iter()
            .find(|image| image.id == id)
            .unwrap()
            .dir
            .clone()
    };
    assert!(dir_of(in_second).starts_with(second.join("flat-memory")));
    assert!(dir_of(in_first).starts_with(first.join("flat-memory")));
    // The first is still offered to a restore of any data directory's.
    assert!(engine.core.plan_flat(Some(chain)).is_some());
    assert_eq!(
        mapped(&node, &first.join("snapshots").join("s1"), chain),
        Some(in_first)
    );
}

/// A decode of a previous life may still run in the remote process, which outlives this one: what
/// it writes to stays, and no other decode starts, until the remote process says it is over.
#[test]
fn what_a_previous_life_left_goes_once_nothing_writes_to_it() {
    let node = FakeNode::new();
    serving(&node);
    let chain = seed_chain(&node, true);
    let engine = node.engine();
    let left = engine.core.flat.roots()[0]
        .join(crate::flat::STAGING_DIR)
        .join(crate::flat::ImageId::new().to_string());
    fs::create_dir_all(&left).unwrap();
    engine.core.flat_builds.note(chain, tenant());
    node.remote
        .refuses_flatten_cancels
        .store(1, Ordering::SeqCst);
    assert_eq!(engine.build_flat(&|| false).built, 0);
    assert!(left.exists());
    assert!(node.remote.flattens.lock().is_empty());
    assert_eq!(engine.build_flat(&|| false).built, 1);
    assert!(!left.exists());
    let cancels = node.remote.flatten_cancels.lock().clone();
    assert_eq!(cancels.len(), 2);
    assert_eq!(cancels[0], super::job_key(&left));
}

/// A decode that gave no answer is over once the remote process says so, and its room and its files
/// are given back only then. A node that stops before leaves them to its next life.
#[test]
fn a_decode_that_gave_no_answer_is_stopped_before_its_files_go() {
    let node = FakeNode::new();
    serving(&node);
    let chain = seed_chain(&node, true);
    let engine = node.engine();
    let staged = || {
        fs::read_dir(engine.core.flat.roots()[0].join(crate::flat::STAGING_DIR))
            .map(|names| names.count())
            .unwrap_or(0)
    };
    node.remote.loses_flattens.store(true, Ordering::SeqCst);
    node.remote
        .refuses_flatten_cancels
        .store(1, Ordering::SeqCst);
    engine.core.flat_builds.note(chain, tenant());
    assert_eq!(engine.build_flat(&|| false).failed, 1);
    let key = node.remote.flattens.lock()[0].key.clone();
    assert_eq!(*node.remote.flatten_cancels.lock(), [key.clone(), key]);
    assert_eq!(staged(), 0);

    // The node stops while the remote process does not say that nothing runs.
    let job = node.remote.flattens.lock()[0].clone();
    node.remote
        .refuses_flatten_cancels
        .store(usize::MAX, Ordering::SeqCst);
    let marks = engine.core.settings.disk_watermarks;
    let root = engine.core.settings.data_dir.clone();
    let left = super::flatten_watched(&engine.core, &job, &root, marks, &|| true);
    assert!(!left.unwrap_err().is_over());
}
