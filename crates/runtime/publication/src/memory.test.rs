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
        // The empty generation of its length, then one over the image's data extents.
        assert_eq!(document.generations.len(), 2);
        assert!(document.generations[0].is_empty_of(PAGES));
        let generation = &document.generations[1];
        assert!(generation.owned_pages <= PAGES);
        // Four pages hold data; a page written with zeros is owned as zero.
        assert_eq!(generation.owned_pages - generation.zero_pages, 4);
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
        // The empty generation's one bitmap, then the data generation's two and its index. A
        // filesystem that seeks no holes gives the data generation every page: its owned
        // bitmap is then the empty generation's, one object the store holds once.
        let empty = &document.generations[0];
        assert_eq!(empty.owned.name, empty.zero.name);
        let owns_every_page = generation.owned_pages == PAGES;
        assert_eq!(generation.owned.name == empty.owned.name, owns_every_page);
        assert_ne!(generation.zero.name, empty.zero.name);
        let bundled = memory.bitmaps_and_indexes();
        let expected = if compression != Compression::None {
            4
        } else {
            3
        };
        assert_eq!(bundled.len(), expected - usize::from(owns_every_page));
    }
}

#[test]
fn an_object_named_while_it_was_written_has_the_name_of_its_bytes() {
    for compression in [
        Compression::MEMORY_DEFAULT,
        Compression::Lz4,
        Compression::None,
    ] {
        let root = tempfile::tempdir().unwrap();
        let checkpoint = Checkpoint::new(root.path());
        let store = PublicationStore::open(&root.path().join("published")).unwrap();
        let memory = seed(&checkpoint, &store, compression).unwrap();
        assert!(!data_objects(memory.document.document()).is_empty());
        for object in document_objects(memory.document.document()) {
            let path = store.object_path(&object.name);
            assert_eq!(fs::metadata(&path).unwrap().len(), object.size);
            assert_eq!(object.name.content(), Some(hash_file(&path).unwrap()));
        }
    }
}

#[test]
fn a_generation_of_other_pages_than_it_was_given_is_refused() {
    let page = vec![7u8; PAGE_SIZE as usize];
    let crc = agentrun_artifact_format::crc32c(&page.repeat(3));
    let mut reads = |_: u64, out: &mut [u8]| {
        out.fill(7);
        Ok(())
    };
    verify_packed(3, crc, &mut reads).unwrap();
    assert!(verify_packed(2, crc, &mut reads).is_err());
    let mut other = |at: u64, out: &mut [u8]| {
        out.fill(7);
        if at == 0 {
            out[5] = 8;
        }
        Ok(())
    };
    assert!(verify_packed(3, crc, &mut other).is_err());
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

/// A chain that references its data at the origin is sealed without it, and without nothing else:
/// what a restore reads before its guest runs is held.
#[test]
fn a_chain_over_the_origin_s_data_is_sealed_without_that_data() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let memory = seed(&checkpoint, &store, Compression::Lz4).unwrap();
    let chain = memory.identity();
    let data = data_objects(&memory.document);
    assert_eq!(data.len(), 1);
    let named: Vec<GrantedCopy> = (memory.objects.iter())
        .map(|object| GrantedCopy {
            name: object.name,
            copy: agentrun_identity::CopyId::new_v7(),
        })
        .collect();
    let sealed = || extended_chain(&store, chain, checkpoint.artifact, &named);
    // The store's own copy makes no difference to what the chain references.
    let whole = sealed().unwrap();
    fs::remove_file(store.object_path(&data[0].name)).unwrap();
    let encoded = sealed().unwrap();
    assert_eq!(encoded.referenced, data);
    assert_eq!(encoded.referenced, whole.referenced);
    assert_eq!(encoded.objects, whole.objects);
    assert_eq!(encoded.objects.len(), memory.objects.len() - 1);
    assert!(sealed_chain(&store, chain, checkpoint.artifact).is_err());
    let index = memory.bitmaps_and_indexes().pop().unwrap();
    fs::remove_file(store.object_path(&index.name)).unwrap();
    let error = sealed().unwrap_err();
    assert!(
        matches!(error, crate::PublicationError::Gone { .. }),
        "{error}"
    );
}

#[test]
fn a_recorded_order_is_a_document_of_its_own_over_the_same_objects() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let memory = seed(&checkpoint, &store, Compression::Lz4).unwrap();
    assert!(memory.document.prefetch.is_empty());
    let order = vec![
        PageRun {
            first_page: 3,
            pages: 2,
        },
        PageRun {
            first_page: 0,
            pages: 1,
        },
    ];
    let recorded = with_prefetch(&store, memory.identity(), order.clone()).unwrap();
    assert_ne!(recorded.identity(), memory.identity());
    assert_eq!(recorded.document.prefetch, order);
    assert_eq!(recorded.objects, memory.objects);
    // The store holds it as a sealed chain of the same subject.
    let sealed = sealed_chain(&store, recorded.identity(), checkpoint.artifact).unwrap();
    assert_eq!(sealed.document.prefetch, order);
    // Runs past the image, or that overlap, are refused.
    let past = vec![PageRun {
        first_page: PAGES,
        pages: 1,
    }];
    assert!(with_prefetch(&store, memory.identity(), past).is_err());
    let overlapping = vec![
        PageRun {
            first_page: 0,
            pages: 2,
        },
        PageRun {
            first_page: 1,
            pages: 1,
        },
    ];
    assert!(with_prefetch(&store, memory.identity(), overlapping).is_err());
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

/// The checkpoint's base image encoded as a guest's memory of that size.
fn chain_of_base(
    checkpoint: &Checkpoint,
    store: &PublicationStore,
    compression: Compression,
) -> Result<EncodedMemory> {
    let regions = [Region {
        guest_base: 0,
        len: crate::testkit::DISK,
    }];
    encode_seed(
        store,
        &SeedInput {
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
        &Stop::new(),
    )
}

#[test]
fn layers_over_the_image_of_a_chain_read_back_as_the_guest_s_memory() {
    for compression in [Compression::MEMORY_DEFAULT, Compression::None] {
        let root = tempfile::tempdir().unwrap();
        let checkpoint = Checkpoint::new(root.path());
        let store = PublicationStore::open(&root.path().join("published")).unwrap();
        let parent = chain_of_base(&checkpoint, &store, compression).unwrap();
        let regions = [Region {
            guest_base: 0,
            len: crate::testkit::DISK,
        }];
        let encode = || {
            encode_layers_over(
                &store,
                &LayersOver {
                    parent: parent.identity(),
                    dir: &checkpoint.hold,
                    head: "d1.cow",
                    base: &checkpoint.base,
                    beneath: Some(&checkpoint.base),
                    regions: &regions,
                    vmm: parent.document.document().vmm.clone(),
                    state: &checkpoint.dir.join("vmstate.bin"),
                    compression,
                    subject: checkpoint.artifact,
                    producer: "agentrun-test 1",
                },
                &Stop::new(),
            )
            .unwrap()
        };
        let memory = encode();
        let document = memory.document.document();
        // The base's generations as they are, then one of the pages that the layers own alone:
        // 12, 20 and 40 of the older, 10, 11, 30 and 31 of the newer.
        let of_base = &parent.document.document().generations;
        assert_eq!(document.generations[..of_base.len()], of_base[..]);
        assert_eq!(document.generations.len(), of_base.len() + 1);
        assert_eq!(document.generations[of_base.len()].owned_pages, 7);
        assert_eq!(
            read_memory(document, &from_store(&store)),
            checkpoint.disk_bytes()
        );
        assert!(memory.objects.iter().all(|o| store.holds(&o.name, o.size)));
        // Encoded again, it names the same chain.
        assert_eq!(encode().identity(), memory.identity());
    }
}

#[test]
fn a_run_kept_whole_leaves_out_only_what_lies_before_its_first_page_that_stays_and_after_its_last()
{
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let parent = chain_of_base(&checkpoint, &store, Compression::MEMORY_DEFAULT).unwrap();
    // The base holds 0x02 in page 2, 0x10 in 10, 0x11 in 11, 0x40 in 40, and zeros beside them.
    crate::testkit::sealed_delta(
        &checkpoint.hold,
        "e0.cow",
        agentrun_cow::delta::ParentKind::RawFile,
        "base.img",
        crate::testkit::DISK,
        &[
            // A run whose first page is the base's, and whose zero page is given back.
            (2, Some(0x02)),
            (3, Some(0xC3)),
            (4, None),
            // A run with the base's pages between two of its own.
            (9, Some(0xC9)),
            (10, Some(0x10)),
            (11, Some(0x11)),
            (12, Some(0xCC)),
            // A run that is the base's.
            (40, Some(0x40)),
        ],
    );
    let regions = [Region {
        guest_base: 0,
        len: crate::testkit::DISK,
    }];
    let encode = |beneath: Option<&std::path::Path>| {
        let over = LayersOver {
            parent: parent.identity(),
            dir: &checkpoint.hold,
            head: "e0.cow",
            base: &checkpoint.base,
            beneath,
            regions: &regions,
            vmm: parent.document.document().vmm.clone(),
            state: &checkpoint.dir.join("vmstate.bin"),
            compression: Compression::MEMORY_DEFAULT,
            subject: checkpoint.artifact,
            producer: "agentrun-test 1",
        };
        encode_layers_over(&store, &over, &Stop::new()).unwrap()
    };
    let (compared, whole) = (encode(Some(&checkpoint.base)), encode(None));
    let owned = |memory: &EncodedMemory| {
        let newest = memory.document.document().generations.last().unwrap();
        (newest.owned_pages, newest.zero_pages)
    };
    assert_eq!(owned(&whole), (8, 1));
    // Without 2 and 40.
    assert_eq!(owned(&compared), (6, 1));
    assert_eq!(
        read_memory(compared.document.document(), &from_store(&store)),
        read_memory(whole.document.document(), &from_store(&store))
    );
}

/// Two layers a guest wrote over its memory device, newest `m1.cow`: pages 3 and 7 and one
/// given back (9) in the older, 7 again and 100 in the newer.
fn lay_served_layers(hold: &std::path::Path) {
    use agentrun_cow::delta::ParentKind;
    crate::testkit::sealed_delta(
        hold,
        "m0.cow",
        ParentKind::DeviceDescriptor,
        "memory.base",
        crate::testkit::DISK,
        &[(3, Some(0xC3)), (7, Some(0xC7)), (9, None)],
    );
    crate::testkit::sealed_delta(
        hold,
        "m1.cow",
        ParentKind::SealedDelta,
        "m0.cow",
        crate::testkit::DISK,
        &[(7, Some(0xD7)), (100, Some(0xE4))],
    );
}

/// The layers of [`lay_served_layers`], laid once under `root`, encoded over `parent`.
fn layers_over(
    root: &std::path::Path,
    store: &PublicationStore,
    parent: ChainIdentity,
    len: u64,
    subject: ArtifactId,
) -> Result<EncodedMemory> {
    let hold = root.join("served-hold");
    if !hold.exists() {
        fs::create_dir_all(&hold).unwrap();
        lay_served_layers(&hold);
    }
    encode_hold(root, store, parent, &hold, len, subject)
}

/// The layers `m1.cow` heads in `hold`, encoded over `parent`.
fn encode_hold(
    root: &std::path::Path,
    store: &PublicationStore,
    parent: ChainIdentity,
    hold: &std::path::Path,
    len: u64,
    subject: ArtifactId,
) -> Result<EncodedMemory> {
    let base = root.join("memory.base");
    fs::File::create(&base)
        .unwrap()
        .set_len(crate::testkit::DISK)
        .unwrap();
    let state = root.join("served.vmstate");
    fs::write(&state, vec![0x77; 4096]).unwrap();
    let regions = [Region { guest_base: 0, len }];
    encode_layers_over(
        store,
        &LayersOver {
            parent,
            dir: hold,
            head: "m1.cow",
            base: &base,
            beneath: None,
            regions: &regions,
            vmm: VmmIdentity {
                backend: "firecracker".to_owned(),
                snapshot_format: "firecracker-14".to_owned(),
                cpu_template: "T2S".to_owned(),
            },
            state: &state,
            compression: Compression::MEMORY_DEFAULT,
            subject,
            producer: "agentrun-test 1",
        },
        &Stop::new(),
    )
}

#[test]
fn layers_over_a_served_chain_are_one_generation_over_it() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let disk = crate::testkit::DISK;
    let parent = chain_of_base(&checkpoint, &store, Compression::Lz4).unwrap();
    let before = read_memory(parent.document.document(), &from_store(&store));
    let subject = artifact();
    let memory = layers_over(root.path(), &store, parent.identity(), disk, subject).unwrap();
    let document = memory.document.document();
    // The parent's generations, then one owning the four pages the layers own.
    assert_eq!(document.generations.len(), 3);
    assert_eq!(document.generations[2].owned_pages, 4);
    assert_eq!(document.generations[2].zero_pages, 1);
    assert_eq!(document.subject, subject);
    assert_eq!(document.vmm.backend, "firecracker");
    let mut expected = before;
    for (page, byte) in [(3u64, 0xC3u8), (7, 0xD7), (100, 0xE4)] {
        let at = (page * PAGE) as usize;
        expected[at..at + PAGE as usize].fill(byte);
    }
    let at = (9 * PAGE) as usize;
    expected[at..at + PAGE as usize].fill(0);
    assert_eq!(read_memory(document, &from_store(&store)), expected);
    assert!(memory.objects.iter().all(|o| store.holds(&o.name, o.size)));
    assert!(holds_whole(&store, memory.identity()).unwrap());
}

/// A layer over a remote part of `part`'s generation 0 in `hold`: the part's descriptor
/// `p.cow`, owning every page, and `m1.cow` over it, owning pages 7 and 100.
fn lay_over_a_part(hold: &std::path::Path, part: ChainIdentity) {
    use agentrun_cow::delta::{
        DeltaHeader, FlushPolicy, ParentKind, PartKind, PayloadCache, RemotePart,
    };
    let disk = crate::testkit::DISK;
    let header = DeltaHeader {
        size: disk,
        sealed: true,
        parent_kind: ParentKind::RawFile,
        parent_name: "memory.base".to_owned(),
        flush_policy: FlushPolicy::Order,
        payload_cache: PayloadCache::PageCache,
        level: 0,
        part_kind: PartKind::RemoteDescriptor,
        allocate_ahead: 0,
        rebase: false,
        remote: Some(RemotePart {
            digest: *part.as_bytes(),
            first: 1,
            last: 1,
        }),
    };
    let mut map = agentrun_cow::OwnershipMap::new(disk).unwrap();
    map.set_range(0..disk / PAGE, agentrun_cow::Ownership::Data)
        .unwrap();
    agentrun_cow::file::write_descriptor(&hold.join("p.cow"), &header, &map).unwrap();
    crate::testkit::sealed_delta(
        hold,
        "m1.cow",
        ParentKind::SealedDelta,
        "p.cow",
        disk,
        &[(7, Some(0xD7)), (100, Some(0xE4))],
    );
}

/// A layer over a filled copy of `part`'s generation 1 in `hold`: the copy `p.cow`, holding pages
/// 1, 2 and 3, and `m1.cow` over it, owning pages 7 and 100.
fn lay_over_a_filled_copy(hold: &std::path::Path, part: ChainIdentity) {
    use agentrun_cow::delta::{ParentKind, RemotePart};
    let disk = crate::testkit::DISK;
    let copy = crate::testkit::sealed_delta(
        hold,
        "p.cow",
        ParentKind::RawFile,
        "memory.base",
        disk,
        &[1, 2, 3].map(|page| (page, Some(0x11))),
    );
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(copy)
        .unwrap();
    let io = agentrun_cow::PositionalIo::new(file.try_clone().unwrap());
    let mut header = agentrun_cow::file::read_header(&io).unwrap();
    header.remote = Some(RemotePart {
        digest: *part.as_bytes(),
        first: 1,
        last: 1,
    });
    let bytes = header.encode().unwrap();
    file.write_all_at(&bytes[..], 0).unwrap();
    crate::testkit::sealed_delta(
        hold,
        "m1.cow",
        ParentKind::SealedDelta,
        "p.cow",
        disk,
        &[(7, Some(0xD7)), (100, Some(0xE4))],
    );
}

#[test]
fn layers_over_a_part_of_the_parent_s_newest_generations_stop_at_the_part() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let disk = crate::testkit::DISK;
    let parent = chain_of_base(&checkpoint, &store, Compression::Lz4).unwrap();
    let before = read_memory(parent.document.document(), &from_store(&store));
    let hold = root.path().join("part-hold");
    fs::create_dir_all(&hold).unwrap();
    lay_over_a_part(&hold, parent.identity());
    let memory = encode_hold(
        root.path(),
        &store,
        parent.identity(),
        &hold,
        disk,
        artifact(),
    )
    .unwrap();
    // The part's pages are the parent's: the new generation owns only the layer's two.
    let document = memory.document.document();
    assert_eq!(document.generations.len(), 3);
    assert_eq!(document.generations[2].owned_pages, 2);
    let mut expected = before;
    for (page, byte) in [(7u64, 0xD7u8), (100, 0xE4)] {
        let at = (page * PAGE) as usize;
        expected[at..at + PAGE as usize].fill(byte);
    }
    assert_eq!(read_memory(document, &from_store(&store)), expected);

    // A part of another chain is no part of the parent: the layers are refused.
    let other = root.path().join("other-hold");
    fs::create_dir_all(&other).unwrap();
    lay_over_a_part(&other, ChainIdentity::of_bytes(b"another chain"));
    let error = encode_hold(
        root.path(),
        &store,
        parent.identity(),
        &other,
        disk,
        artifact(),
    )
    .unwrap_err();
    assert!(
        matches!(error, crate::PublicationError::Refused { .. }),
        "{error:?}"
    );
}

/// A restore that filled the part it was served from holds the part's pages in a layer of its own.
/// They are the parent's all the same.
#[test]
fn layers_over_a_filled_copy_of_the_parent_s_part_stop_at_the_copy() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let parent = chain_of_base(&checkpoint, &store, Compression::Lz4).unwrap();
    let of_parent = parent.document.document().generations.len();
    let encoded = |hold: &str, part: ChainIdentity| {
        let hold = root.path().join(hold);
        fs::create_dir_all(&hold).unwrap();
        lay_over_a_filled_copy(&hold, part);
        let disk = crate::testkit::DISK;
        encode_hold(
            root.path(),
            &store,
            parent.identity(),
            &hold,
            disk,
            artifact(),
        )
        .unwrap()
    };
    let memory = encoded("filled", parent.identity());
    let generations = &memory.document.document().generations;
    assert_eq!(generations.len(), of_parent + 1);
    assert_eq!(generations[of_parent].owned_pages, 2);

    // A copy of another chain's part holds pages that the parent does not.
    let memory = encoded("others", ChainIdentity::of_bytes(b"another chain"));
    let generations = &memory.document.document().generations;
    assert_eq!(generations[of_parent].owned_pages, 5);
}

#[test]
fn layers_over_a_chain_the_store_lacks_or_of_another_size_are_refused() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let disk = crate::testkit::DISK;
    let parent = chain_of_base(&checkpoint, &store, Compression::Lz4).unwrap();
    let missing = ChainIdentity::of_bytes(b"a chain no store holds");
    let error = layers_over(root.path(), &store, missing, disk, artifact()).unwrap_err();
    assert!(
        matches!(error, crate::PublicationError::Gone { .. }),
        "{error:?}"
    );
    let error =
        layers_over(root.path(), &store, parent.identity(), disk / 2, artifact()).unwrap_err();
    assert!(
        matches!(error, crate::PublicationError::Refused { .. }),
        "{error:?}"
    );
}

/// A file of `pages` pages at their offsets: each `(page, byte)` written whole, the rest holes.
fn round_file(path: &std::path::Path, pages: u64, written: &[(u64, u8)]) {
    use std::os::unix::fs::FileExt;
    let file = File::create(path).unwrap();
    file.set_len(pages * PAGE).unwrap();
    for (page, byte) in written {
        file.write_all_at(&vec![*byte; PAGE as usize], page * PAGE)
            .unwrap();
    }
}

fn over<'a>(
    file: &'a std::path::Path,
    parent: Option<ChainIdentity>,
    subject: ArtifactId,
) -> GenerationOver<'a> {
    GenerationOver {
        file,
        parent,
        regions: None,
        vmm: None,
        compression: Compression::Lz4,
        subject,
        producer: "agentrun-test 1",
        reserve: 1,
        owned: None,
        lineage: false,
    }
}

#[test]
fn rounds_are_generations_over_the_round_before_and_the_stop_names_the_vmm() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let subject = checkpoint.artifact;
    // Round 1 of a booted guest: a seed, every page it did not copy zero.
    let first = root.path().join("1.memory");
    round_file(&first, PAGES, &[(1, 0x11), (2, 0x12), (3, 0x13)]);
    let one = encode_over(&store, &over(&first, None, subject), &Stop::new()).unwrap();
    let document = one.document.document();
    assert_eq!(document.generations.len(), 1);
    assert!(document.vmm.is_rounds());
    assert_eq!(document.state.size, 0);
    let mut expected = vec![0u8; (PAGES * PAGE) as usize];
    for (page, byte) in [(1u64, 0x11u8), (2, 0x12), (3, 0x13)] {
        expected[(page * PAGE) as usize..((page + 1) * PAGE) as usize].fill(byte);
    }
    assert_eq!(read_memory(document, &from_store(&store)), expected);

    // Round 2 owns only what it copied: a page rewritten, and a page written with zeros.
    let second = root.path().join("2.memory");
    round_file(&second, PAGES, &[(2, 0x22), (3, 0)]);
    // Where the filesystem shows no holes page by page, the round's pages are named.
    let named: Vec<std::ops::Range<u64>> = std::iter::once(2 * PAGE..4 * PAGE).collect();
    let holes = shows_holes(root.path()).unwrap();
    if !holes {
        assert!(matches!(
            encode_over(
                &store,
                &over(&second, Some(one.identity()), subject),
                &Stop::new()
            ),
            Err(crate::PublicationError::Refused { .. })
        ));
    }
    let two = encode_over(
        &store,
        &GenerationOver {
            owned: (!holes).then_some(&named[..]),
            ..over(&second, Some(one.identity()), subject)
        },
        &Stop::new(),
    )
    .unwrap();
    let document = two.document.document();
    assert_eq!(document.generations.len(), 2);
    assert_eq!(document.generations[1].owned_pages, 2);
    assert_eq!(document.generations[1].zero_pages, 1);
    expected[(2 * PAGE) as usize..(3 * PAGE) as usize].fill(0x22);
    expected[(3 * PAGE) as usize..(4 * PAGE) as usize].fill(0);
    assert_eq!(read_memory(document, &from_store(&store)), expected);

    // The stop names the regions, the VMM and its state.
    let stop = root.path().join("diff.memory");
    round_file(&stop, PAGES, &[(9, 0x99)]);
    let named: Vec<std::ops::Range<u64>> = std::iter::once(9 * PAGE..10 * PAGE).collect();
    let regions = [Region {
        guest_base: 0,
        len: PAGES * PAGE,
    }];
    let last = encode_over(
        &store,
        &GenerationOver {
            regions: Some(&regions),
            vmm: Some((
                VmmIdentity {
                    backend: "firecracker".to_owned(),
                    snapshot_format: "firecracker-14".to_owned(),
                    cpu_template: "T2S".to_owned(),
                },
                &checkpoint.dir.join("vmstate.bin"),
            )),
            reserve: 0,
            owned: (!holes).then_some(&named[..]),
            ..over(&stop, Some(two.identity()), subject)
        },
        &Stop::new(),
    )
    .unwrap();
    let document = last.document.document();
    assert_eq!(document.generations.len(), 3);
    assert_eq!(document.vmm.backend, "firecracker");
    assert_eq!(document.state.size, 8192);
    expected[(9 * PAGE) as usize..(10 * PAGE) as usize].fill(0x99);
    assert_eq!(read_memory(document, &from_store(&store)), expected);
    assert!(last.objects.iter().all(|o| store.holds(&o.name, o.size)));
}

#[test]
fn a_generation_past_the_deepest_or_of_another_checkpoint_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let file = root.path().join("1.memory");
    round_file(&file, PAGES, &[(1, 0x11)]);
    let one = encode_over(
        &store,
        &over(&file, None, checkpoint.artifact),
        &Stop::new(),
    )
    .unwrap();
    // A chain of one generation has none to fold.
    let deep = GenerationOver {
        reserve: usize::from(MAX_GENERATION_DEPTH) - 1,
        ..over(&file, Some(one.identity()), checkpoint.artifact)
    };
    assert!(matches!(
        encode_over(&store, &deep, &Stop::new()),
        Err(crate::PublicationError::TooLarge { .. })
    ));
    let named: Vec<std::ops::Range<u64>> = std::iter::once(PAGE..2 * PAGE).collect();
    let other = GenerationOver {
        owned: Some(&named[..]),
        ..over(&file, Some(one.identity()), crate::testkit::artifact())
    };
    assert!(matches!(
        encode_over(&store, &other, &Stop::new()),
        Err(crate::PublicationError::Refused { .. })
    ));
}

#[test]
fn a_first_round_lies_over_the_chain_of_another_checkpoint_whoever_owns_it() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    // The chain the guest was restored from, named for its own checkpoint.
    let restored = seed(&checkpoint, &store, Compression::Lz4).unwrap();
    let parent = restored.identity();
    let mut expected = read_memory(restored.document.document(), &from_store(&store));
    // The handoff's checkpoint, of the same tenant.
    let subject = artifact();
    let file = root.path().join("1.memory");
    round_file(&file, PAGES, &[(1, 0x11), (6, 0x66)]);
    let named: Vec<std::ops::Range<u64>> = vec![
        std::ops::Range {
            start: PAGE,
            end: 2 * PAGE,
        },
        std::ops::Range {
            start: 6 * PAGE,
            end: 7 * PAGE,
        },
    ];
    let first = GenerationOver {
        owned: Some(&named[..]),
        ..over(&file, Some(parent), subject)
    };
    assert!(
        matches!(
            encode_over(&store, &first, &Stop::new()),
            Err(crate::PublicationError::Refused { .. })
        ),
        "another checkpoint's chain is a parent only as the lineage"
    );
    let one = encode_over(
        &store,
        &GenerationOver {
            lineage: true,
            ..first.clone()
        },
        &Stop::new(),
    )
    .unwrap();
    let document = one.document.document();
    assert_eq!(document.subject, subject);
    assert_eq!(document.generations.len(), 3);
    assert!(
        document.vmm.is_rounds(),
        "the parent's saved registers are not those of these pages"
    );
    assert_eq!(document.state.size, 0);
    expected[PAGE as usize..(2 * PAGE) as usize].fill(0x11);
    expected[(6 * PAGE) as usize..(7 * PAGE) as usize].fill(0x66);
    assert_eq!(read_memory(document, &from_store(&store)), expected);

    // A guest restored from a template of another tenant is one of its own: the generations of
    // the template keep their names, and the new one belongs to the guest's checkpoint.
    let elsewhere = ArtifactId::new_v7(
        false,
        agentrun_identity::TenantId::parse("t9z8y7x6").unwrap(),
    );
    let other = encode_over(
        &store,
        &GenerationOver {
            lineage: true,
            subject: elsewhere,
            ..first
        },
        &Stop::new(),
    )
    .unwrap();
    let theirs = other.document.document();
    assert_eq!(theirs.subject, elsewhere);
    let inherited = &restored.document.document().generations;
    assert_eq!(theirs.generations[..inherited.len()], inherited[..]);
    assert_eq!(read_memory(theirs, &from_store(&store)), expected);
}

#[test]
fn a_chain_is_held_whole_only_with_every_object() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let encoded = seed(&checkpoint, &store, Compression::Lz4).unwrap();
    let chain = encoded.identity();
    assert!(holds_whole(&store, chain).unwrap());
    let unknown = ChainIdentity::from_bytes([7; 32]);
    assert!(!holds_whole(&store, unknown).unwrap());
    let document = ObjectName::Content(ObjectDigest::from_bytes(*chain.as_bytes()));
    let object = encoded
        .objects
        .iter()
        .find(|o| o.size > 0 && o.name != document)
        .unwrap();
    fs::remove_file(store.object_path(&object.name)).unwrap();
    assert!(!holds_whole(&store, chain).unwrap());
}

#[test]
fn a_seed_of_the_empty_base_is_its_empty_generation_and_one_length_shares_one_bitmap() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let with_data = seed(&checkpoint, &store, Compression::Lz4).unwrap();
    // The same guest with no page written: holes only.
    let image = checkpoint.dir.join("memory.bin");
    fs::remove_file(&image).unwrap();
    fs::File::create(&image)
        .unwrap()
        .set_len(PAGES * PAGE)
        .unwrap();
    let empty = seed(&checkpoint, &store, Compression::Lz4).unwrap();
    let document = empty.document.document();
    assert_eq!(document.generations.len(), 1, "the empty generation alone");
    assert!(document.generations[0].is_empty_of(PAGES));
    assert_eq!(
        read_memory(document, &from_store(&store)),
        vec![0u8; (PAGES * PAGE) as usize]
    );
    // One bitmap object for both bitmaps, the same for every chain of the length.
    let first = &with_data.document.document().generations[0];
    assert_eq!(first.owned.name, document.generations[0].owned.name);
    assert_eq!(first.owned.name, first.zero.name);
    assert_eq!(
        first.owned.name,
        agentrun_artifact_format::empty_bitmap_name(PAGES)
    );
    assert!(
        !first.is_empty_of(PAGES + 1),
        "another length's is another bitmap"
    );
    assert_eq!(empty.bitmaps_and_indexes().len(), 1);
}

#[test]
fn a_round_carries_the_recorded_order_of_the_chain_it_extends() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let restored = seed(&checkpoint, &store, Compression::Lz4).unwrap();
    let order = vec![
        PageRun {
            first_page: 2,
            pages: 3,
        },
        PageRun {
            first_page: 9,
            pages: 1,
        },
    ];
    let parent = with_prefetch(&store, restored.identity(), order.clone()).unwrap();
    let file = root.path().join("1.memory");
    round_file(&file, PAGES, &[(1, 0x11)]);
    let named: Vec<std::ops::Range<u64>> = std::iter::once(PAGE..2 * PAGE).collect();
    let round = encode_over(
        &store,
        &GenerationOver {
            owned: Some(&named[..]),
            ..over(&file, Some(parent.identity()), checkpoint.artifact)
        },
        &Stop::new(),
    )
    .unwrap();
    assert_eq!(round.document.document().prefetch, order);
}

#[test]
fn layers_over_carry_the_recorded_order_of_the_chain_they_extend() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let disk = crate::testkit::DISK;
    let parent = chain_of_base(&checkpoint, &store, Compression::Lz4).unwrap();
    let order = vec![
        PageRun {
            first_page: 2,
            pages: 3,
        },
        PageRun {
            first_page: 9,
            pages: 1,
        },
    ];
    let parent = with_prefetch(&store, parent.identity(), order.clone()).unwrap();
    let memory = layers_over(root.path(), &store, parent.identity(), disk, artifact()).unwrap();
    assert_eq!(memory.document.document().prefetch, order);
}

/// A chain that gets a generation again and again, as a guest's does that is archived and resumed
/// for months: each takes the pages `write` says, a page of zeros where the byte is 0. Answers
/// the newest chain and what its guest reads.
fn grown(
    root: &std::path::Path,
    store: &PublicationStore,
    subject: ArtifactId,
    compression: Compression,
    generations: u64,
) -> (EncodedMemory, Vec<u8>, usize) {
    let file = root.join("round.memory");
    let mut expected = vec![0u8; (PAGES * PAGE) as usize];
    let mut chain: Option<EncodedMemory> = None;
    let mut deepest = 0;
    for number in 0..generations {
        // Two pages of sixteen, so that some generation of every depth stays in view, and every
        // seventh write gives its page back as zeros.
        let byte = if number % 7 == 6 {
            0
        } else {
            (number % 250) as u8 + 1
        };
        let written = [(number % PAGES, byte), ((number * 5 + 3) % PAGES, byte)];
        round_file(&file, PAGES, &written);
        let named: Vec<std::ops::Range<u64>> = {
            let mut pages = written.map(|(page, _)| page);
            pages.sort_unstable();
            pages
                .iter()
                .map(|page| page * PAGE..(page + 1) * PAGE)
                .collect()
        };
        let encoded = encode_over(
            store,
            &GenerationOver {
                compression,
                owned: Some(&named[..]),
                ..over(&file, chain.as_ref().map(EncodedMemory::identity), subject)
            },
            &Stop::new(),
        )
        .unwrap();
        for (page, byte) in written {
            expected[(page * PAGE) as usize..((page + 1) * PAGE) as usize].fill(byte);
        }
        let document = encoded.document.document();
        assert_eq!(
            read_memory(document, &from_store(store)),
            expected,
            "generation {number} of {compression:?}"
        );
        deepest = deepest.max(document.generations.len());
        chain = Some(encoded);
    }
    (chain.unwrap(), expected, deepest)
}

#[test]
fn a_chain_at_its_deepest_folds_its_newest_generations_into_the_one_added() {
    for compression in [
        Compression::None,
        Compression::Lz4,
        Compression::MEMORY_DEFAULT,
    ] {
        let root = tempfile::tempdir().unwrap();
        let store = PublicationStore::open(&root.path().join("published")).unwrap();
        let subject = crate::testkit::artifact();
        let (chain, _, deepest) = grown(root.path(), &store, subject, compression, 150);
        // A round leaves a generation for the stop.
        assert_eq!(deepest, usize::from(MAX_GENERATION_DEPTH) - 1);
        assert!(chain.document.document().generations.len() < deepest);
        assert!(holds_whole(&store, chain.identity()).unwrap());
    }
}

/// Without the fold no checkpoint of such a guest could be published again, nor archived.
#[test]
fn layers_over_a_served_chain_at_its_deepest_fold_its_newest_generations() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let disk = crate::testkit::DISK;
    let pages = disk / PAGE;
    let mut parent = chain_of_base(&checkpoint, &store, Compression::Lz4).unwrap();
    let file = root.path().join("round.memory");
    while parent.document.document().generations.len() < usize::from(MAX_GENERATION_DEPTH) {
        let number = parent.document.document().generations.len() as u64;
        round_file(&file, pages, &[(number, number as u8)]);
        let named: Vec<std::ops::Range<u64>> =
            std::iter::once(number * PAGE..(number + 1) * PAGE).collect();
        parent = encode_over(
            &store,
            &GenerationOver {
                reserve: 0,
                owned: Some(&named[..]),
                ..over(
                    &file,
                    Some(parent.identity()),
                    parent.document.document().subject,
                )
            },
            &Stop::new(),
        )
        .unwrap();
    }
    let mut expected = read_memory(parent.document.document(), &from_store(&store));
    let memory = layers_over(root.path(), &store, parent.identity(), disk, artifact()).unwrap();
    let document = memory.document.document();
    assert_eq!(
        document.generations.len(),
        usize::from(MAX_GENERATION_DEPTH) - FOLDED + 1
    );
    assert_eq!(
        document.generations[..2],
        parent.document.document().generations[..2],
        "a template's pages stay where other chains name them"
    );
    for (page, byte) in [(3u64, 0xC3u8), (7, 0xD7), (100, 0xE4), (9, 0)] {
        let at = (page * PAGE) as usize;
        expected[at..at + PAGE as usize].fill(byte);
    }
    assert_eq!(read_memory(document, &from_store(&store)), expected);
}

#[test]
fn a_damaged_or_missing_generation_is_not_folded() {
    let root = tempfile::tempdir().unwrap();
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let subject = crate::testkit::artifact();
    let deepest = u64::from(MAX_GENERATION_DEPTH) - 1;
    let (chain, ..) = grown(root.path(), &store, subject, Compression::None, deepest);
    let file = root.path().join("next.memory");
    round_file(&file, PAGES, &[(1, 0x11)]);
    let named: Vec<std::ops::Range<u64>> = std::iter::once(PAGE..2 * PAGE).collect();
    let next = GenerationOver {
        owned: Some(&named[..]),
        ..over(&file, Some(chain.identity()), subject)
    };
    let object = chain
        .document
        .document()
        .generations
        .iter()
        .rev()
        .find_map(|generation| match &generation.data {
            GenerationData::Raw { object } => Some(object),
            _ => None,
        })
        .unwrap();
    let path = store.object_path(&object.name);
    let bytes = fs::read(&path).unwrap();
    let mut damaged = bytes.clone();
    damaged[100] ^= 1;
    fs::remove_file(&path).unwrap();
    fs::write(&path, &damaged).unwrap();
    assert!(matches!(
        encode_over(&store, &next, &Stop::new()),
        Err(crate::PublicationError::Verify { .. })
    ));
    fs::remove_file(&path).unwrap();
    assert!(matches!(
        encode_over(&store, &next, &Stop::new()),
        Err(crate::PublicationError::Gone { .. })
    ));
    fs::write(&path, &bytes).unwrap();
    encode_over(&store, &next, &Stop::new()).unwrap();
}
