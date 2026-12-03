use std::fs;

use agentrun_artifact_format::Region;

use super::*;
use crate::testkit::{Checkpoint, PAGE, PAGES, artifact, from_store, read_memory};

fn seed(
    checkpoint: &Checkpoint,
    store: &PublicationStore,
    compression: Compression,
) -> Result<EncodedMemory> {
    let regions = [Region {
        guest_base: 0,
        len: PAGES * PAGE,
    }];
    encode_seed(
        store,
        &SeedInput {
            image: &checkpoint.dir.join("memory.bin"),
            state: &checkpoint.dir.join("vmstate.bin"),
            regions: &regions,
            vmm: VmmIdentity {
                backend: "firecracker".to_owned(),
                snapshot_format: "firecracker-14".to_owned(),
                cpu_template: "T2S".to_owned(),
            },
            compression,
            subject: checkpoint.artifact,
            producer: "agentrun-test 1",
        },
        &Stop::new(),
    )
}

#[test]
fn a_seed_reads_back_as_its_image() {
    for compression in [
        Compression::MEMORY_DEFAULT,
        Compression::Zstd(9),
        Compression::Lz4,
        Compression::None,
    ] {
        let root = tempfile::tempdir().unwrap();
        let checkpoint = Checkpoint::new(root.path());
        let store = PublicationStore::open(&root.path().join("published")).unwrap();
        let memory = seed(&checkpoint, &store, compression).unwrap();
        let document = memory.document.document();
        assert_eq!(document.generations.len(), 1);
        let generation = &document.generations[0];
        assert_eq!(generation.owned_pages, PAGES);
        // Four pages hold data; the page written with zeros reads as zero.
        assert_eq!(generation.zero_pages, PAGES - 4);
        match (&generation.data, compression) {
            (GenerationData::Zfile { index, codec, .. }, Compression::Lz4) => {
                assert_eq!(index.size, 1024 + 4);
                assert_eq!(*codec, agentrun_artifact_format::FrameCodec::Lz4);
            }
            (GenerationData::Zfile { index, codec, .. }, Compression::Zstd(_)) => {
                assert_eq!(index.size, 1024 + 4);
                assert_eq!(*codec, agentrun_artifact_format::FrameCodec::Zstd);
            }
            (GenerationData::Raw { object }, Compression::None) => {
                assert_eq!(object.size, 4 * PAGE);
            }
            (other, _) => panic!("{other:?} for {compression:?}"),
        }
        assert_eq!(document.subject, checkpoint.artifact);
        assert_eq!(
            read_memory(document, &from_store(&store)),
            checkpoint.memory_bytes()
        );
        // Every object it names is in the store, the state among them.
        assert!(memory.objects.iter().all(|o| store.holds(&o.name, o.size)));
        assert!(memory.objects.iter().any(|o| o.name == document.state.name));
        assert_eq!(
            fs::read(store.object_path(&memory.document_object.name)).unwrap(),
            memory.document.bytes()
        );
        let bundled = memory.bitmaps_and_indexes();
        let expected = if compression != Compression::None {
            3
        } else {
            2
        };
        assert_eq!(bundled.len(), expected);
    }
}

#[test]
fn a_seed_encoded_again_names_the_same_chain() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let first = seed(&checkpoint, &store, Compression::Lz4).unwrap();
    let second = seed(&checkpoint, &store, Compression::Lz4).unwrap();
    assert_eq!(first.identity(), second.identity());
    assert_eq!(first.objects, second.objects);
}

#[test]
fn an_image_of_zeros_has_no_data_object() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let file = fs::File::create(checkpoint.dir.join("memory.bin")).unwrap();
    file.set_len(PAGES * PAGE).unwrap();
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let memory = seed(&checkpoint, &store, Compression::Lz4).unwrap();
    let generation = &memory.document.generations[0];
    assert_eq!(generation.data, GenerationData::Empty);
    assert_eq!(generation.zero_pages, PAGES);
    assert_eq!(
        read_memory(memory.document.document(), &from_store(&store)),
        vec![0u8; (PAGES * PAGE) as usize]
    );
}

#[test]
fn regions_that_disagree_with_the_image_are_refused() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let regions = [Region {
        guest_base: 0,
        len: 2 * PAGES * PAGE,
    }];
    let error = encode_seed(
        &store,
        &SeedInput {
            image: &checkpoint.dir.join("memory.bin"),
            state: &checkpoint.dir.join("vmstate.bin"),
            regions: &regions,
            vmm: VmmIdentity {
                backend: "b".to_owned(),
                snapshot_format: "s".to_owned(),
                cpu_template: "c".to_owned(),
            },
            compression: Compression::Lz4,
            subject: checkpoint.artifact,
            producer: "p",
        },
        &Stop::new(),
    )
    .unwrap_err();
    assert_eq!(error.class(), crate::FailureClass::Blocked, "{error}");
}

#[test]
fn a_sealed_chain_is_checked_against_its_identity_subject_and_objects() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let memory = seed(&checkpoint, &store, Compression::Lz4).unwrap();
    let chain = memory.identity();
    let sealed = sealed_chain(&store, chain, checkpoint.artifact).unwrap();
    assert_eq!(sealed.objects, memory.objects);
    // Another artifact's chain is refused.
    let error = sealed_chain(&store, chain, artifact()).unwrap_err();
    assert_eq!(error.class(), crate::FailureClass::Blocked);
    // A chain whose object went is gone.
    let data = memory
        .objects
        .iter()
        .find(|o| o.media_type == DATA_MEDIA_TYPE && o.size != 8192)
        .unwrap();
    fs::remove_file(store.object_path(&data.name)).unwrap();
    let error = sealed_chain(&store, chain, checkpoint.artifact).unwrap_err();
    assert!(
        matches!(error, crate::PublicationError::Gone { .. }),
        "{error}"
    );
    // A chain the store never held is gone.
    let unknown = ChainIdentity::from_bytes([9; 32]);
    let error = sealed_chain(&store, unknown, checkpoint.artifact).unwrap_err();
    assert!(
        matches!(error, crate::PublicationError::Gone { .. }),
        "{error}"
    );
}

#[test]
fn a_memory_image_names_zstd_level_1_unless_it_names_another() {
    assert_eq!(Compression::MEMORY_DEFAULT, Compression::Zstd(1));
    for (text, compression) in [
        ("\"lz4\"", Compression::Lz4),
        ("\"none\"", Compression::None),
        ("\"zstd:1\"", Compression::Zstd(1)),
        ("\"zstd:22\"", Compression::Zstd(22)),
    ] {
        assert_eq!(
            serde_json::from_str::<Compression>(text).unwrap(),
            compression
        );
        assert_eq!(serde_json::to_string(&compression).unwrap(), text);
    }
    for bad in ["\"zstd:0\"", "\"zstd:23\"", "\"gzip\""] {
        assert!(serde_json::from_str::<Compression>(bad).is_err(), "{bad}");
    }
}

fn lineage(
    checkpoint: &Checkpoint,
    store: &PublicationStore,
    len: u64,
    compression: Compression,
) -> Result<EncodedMemory> {
    let regions = [Region { guest_base: 0, len }];
    encode_lineage(
        store,
        &LineageInput {
            seed: SeedInput {
                image: &checkpoint.base,
                state: &checkpoint.dir.join("vmstate.bin"),
                regions: &regions,
                vmm: VmmIdentity {
                    backend: "firecracker".to_owned(),
                    snapshot_format: "firecracker-14".to_owned(),
                    cpu_template: "T2S".to_owned(),
                },
                compression,
                subject: checkpoint.artifact,
                producer: "agentrun-test 1",
            },
            dir: &checkpoint.hold,
            head: "d1.cow",
        },
        &Stop::new(),
    )
}

#[test]
fn a_lineage_reads_back_as_its_layers_over_their_base() {
    for compression in [Compression::MEMORY_DEFAULT, Compression::None] {
        let root = tempfile::tempdir().unwrap();
        let checkpoint = Checkpoint::new(root.path());
        let store = PublicationStore::open(&root.path().join("published")).unwrap();
        let disk = crate::testkit::DISK;
        let memory = lineage(&checkpoint, &store, disk, compression).unwrap();
        let document = memory.document.document();
        // One generation, owning every page: what each page reads as through the layers.
        assert_eq!(document.generations.len(), 1);
        assert_eq!(document.generations[0].owned_pages, disk / PAGE);
        assert_eq!(
            read_memory(document, &from_store(&store)),
            checkpoint.disk_bytes()
        );
        assert!(memory.objects.iter().all(|o| store.holds(&o.name, o.size)));
        // Encoded again, it names the same chain.
        let again = lineage(&checkpoint, &store, disk, compression).unwrap();
        assert_eq!(again.identity(), memory.identity());
    }
}

#[test]
fn a_lineage_whose_regions_disagree_with_its_size_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let error = lineage(
        &checkpoint,
        &store,
        crate::testkit::DISK / 2,
        Compression::Lz4,
    )
    .unwrap_err();
    assert!(
        matches!(error, crate::PublicationError::Refused { .. }),
        "{error:?}"
    );
}
