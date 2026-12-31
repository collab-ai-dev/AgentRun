use std::fs;

use agentrun_artifact_format::{
    Architecture, Boot, DiskChainDocument, Firmware, Os, Platform, Runtime, SectorGeometry,
};
use agentrun_identity::TenantId;

use super::*;
use crate::testkit::{Checkpoint, DISK, TENANT, from_store, read_disk};

fn encoder<'a>(
    store: &'a PublicationStore,
    compression: Compression,
    stop: &'a Stop,
) -> DiskEncoder<'a> {
    DiskEncoder {
        store,
        compression,
        tenant: TenantId::parse(TENANT).unwrap(),
        producer: "agentrun-test 1",
        stop,
        reserve: 0,
    }
}

#[test]
fn a_chain_of_deltas_over_an_image_reads_back_as_the_nodes_chain() {
    for compression in [Compression::Lz4, Compression::Zstd(3), Compression::None] {
        let root = tempfile::tempdir().unwrap();
        let checkpoint = Checkpoint::new(root.path());
        let store = PublicationStore::open(&root.path().join("published")).unwrap();
        let stop = Stop::new();
        let disk = encoder(&store, compression, &stop)
            .local(LocalBase::Image(&checkpoint.base), &checkpoint.deltas)
            .unwrap();
        let document = disk.document.document();
        assert_eq!(document.lowers.len(), 3);
        assert_eq!(document.virtual_size, DISK);
        assert_eq!(disk.layers.len(), 3);
        // The image's layer is named by its content, each delta's by an assigned name.
        assert!(document.lowers[0].name.content().is_some());
        assert!(matches!(document.lowers[1].name, ObjectName::Assigned(_)));
        assert!(matches!(document.lowers[2].name, ObjectName::Assigned(_)));
        assert_eq!(
            read_disk(document, &from_store(&store)),
            checkpoint.disk_bytes()
        );
        // The document is in the store under the chain's identity.
        let stored = fs::read(store.object_path(&disk.document_object.name)).unwrap();
        assert_eq!(stored, disk.document.bytes());
        assert_eq!(
            DiskChainDocument::decode(&stored).unwrap().identity(),
            disk.document.identity()
        );
        // A small chain carries its bootstrap bytes inline, each the object's own.
        for extent in &document.bootstrap {
            let bytes = extent.bytes.as_ref().unwrap();
            let object = fs::read(store.object_path(&extent.object)).unwrap();
            let at = extent.extent.offset as usize;
            assert_eq!(&object[at..at + bytes.len()], bytes.as_slice());
        }
    }
}

#[test]
fn deltas_a_peer_serves_are_named_by_their_content_and_indexed_apart() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let assigned = encoder(&store, Compression::Lz4, &stop)
        .local(LocalBase::Image(&checkpoint.base), &checkpoint.deltas)
        .unwrap();
    let named = encoder(&store, Compression::Lz4, &stop)
        .local_named(LocalBase::Image(&checkpoint.base), &checkpoint.deltas, true)
        .unwrap();
    let document = named.document.document();
    assert_eq!(document.lowers.len(), 3);
    // Every layer is named by the digest of its object, so the store holds it under that name.
    for layer in &document.lowers {
        let digest = layer.name.content().expect("a content name");
        let bytes = fs::read(store.object_path(&layer.name)).unwrap();
        assert_eq!(ObjectDigest::of_bytes(&bytes), digest);
    }
    assert_eq!(
        read_disk(document, &from_store(&store)),
        checkpoint.disk_bytes()
    );
    // The assigned layers encoded before are not what the content-named chain reuses, and the
    // other way round.
    assert!(matches!(
        assigned.document.document().lowers[1].name,
        ObjectName::Assigned(_)
    ));
    let again = encoder(&store, Compression::Lz4, &stop)
        .local(LocalBase::Image(&checkpoint.base), &checkpoint.deltas)
        .unwrap();
    assert_eq!(
        again.document.document().lowers,
        assigned.document.document().lowers
    );
}

#[test]
fn a_delta_encoded_once_is_reused_under_its_name() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let first = encoder(&store, Compression::Lz4, &stop)
        .local(LocalBase::Image(&checkpoint.base), &checkpoint.deltas)
        .unwrap();
    let reused = crate::METRICS.layers_reused_total.value();
    let second = encoder(&store, Compression::Lz4, &stop)
        .local(LocalBase::Image(&checkpoint.base), &checkpoint.deltas)
        .unwrap();
    assert_eq!(first.document.identity(), second.document.identity());
    assert!(crate::METRICS.layers_reused_total.value() >= reused + 3);
    // Another compression is another index: the deltas get new names.
    let raw = encoder(&store, Compression::None, &stop)
        .local(LocalBase::Image(&checkpoint.base), &checkpoint.deltas)
        .unwrap();
    assert_ne!(raw.document.lowers[1].name, first.document.lowers[1].name);
}

#[test]
fn deltas_that_are_not_their_heads_chain_are_refused() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let head_only = vec![checkpoint.deltas[0].clone()];
    let error = encoder(&store, Compression::Lz4, &stop)
        .local(LocalBase::Image(&checkpoint.base), &head_only)
        .unwrap_err();
    assert_eq!(error.class(), crate::FailureClass::Blocked, "{error}");
    let reversed: Vec<_> = checkpoint.deltas.iter().rev().cloned().collect();
    assert!(
        encoder(&store, Compression::Lz4, &stop)
            .local(LocalBase::Image(&checkpoint.base), &reversed)
            .is_err()
    );
    assert!(
        encoder(&store, Compression::Lz4, &stop)
            .local(LocalBase::Image(&checkpoint.base), &[])
            .is_err()
    );
}

#[test]
fn deltas_over_a_registered_chain_reference_its_layers() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let base = encoder(&store, Compression::Lz4, &stop)
        .flat(&checkpoint.base, None)
        .unwrap();
    let disk = encoder(&store, Compression::Lz4, &stop)
        .local(LocalBase::Chain(&base.document), &checkpoint.deltas)
        .unwrap();
    let document = disk.document.document();
    assert_eq!(document.lowers.len(), 3);
    assert_eq!(document.lowers[0], base.document.lowers[0]);
    // Only the deltas' layers are the chain's own objects.
    assert_eq!(disk.layers.len(), 2);
    assert_eq!(
        document.subject.as_bytes(),
        base.document.identity().as_bytes()
    );
    assert_eq!(document.filesystem, base.document.filesystem);
    assert_eq!(
        read_disk(document, &from_store(&store)),
        checkpoint.disk_bytes()
    );
}

#[test]
fn deltas_over_a_held_chain_carry_its_layers() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let base = encoder(&store, Compression::Lz4, &stop)
        .flat(&checkpoint.base, None)
        .unwrap();
    let over = || {
        encoder(&store, Compression::Lz4, &stop)
            .local(LocalBase::Held(&base.document), &checkpoint.deltas)
    };
    let disk = over().unwrap();
    // Every layer the document names is the closure's, base first.
    let named: Vec<_> = disk.document.lowers.iter().map(|l| l.name).collect();
    assert_eq!(
        disk.layers.iter().map(|l| l.name).collect::<Vec<_>>(),
        named
    );
    assert_eq!(named.len(), 3);
    // A base layer the store lost is refused: nothing would send it.
    std::fs::remove_file(store.object_path(&named[0])).unwrap();
    let error = over().unwrap_err();
    assert!(error.to_string().contains("not whole"), "{error}");
}

#[test]
fn a_chain_past_its_bases_depth_folds_its_tail() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let base = encoder(&store, Compression::Lz4, &stop)
        .flat(&checkpoint.base, None)
        .unwrap();
    // One lower and two deltas over a base qualified to two: the layers from position 0 fold
    // into one, so the chain keeps one slot.
    let mut shallow = base.document.document().clone();
    shallow.max_layer_depth = 2;
    let shallow = shallow.freeze().unwrap();
    let disk = encoder(&store, Compression::Lz4, &stop)
        .local(LocalBase::Chain(&shallow), &checkpoint.deltas)
        .unwrap();
    let document = disk.document.document();
    assert_eq!(document.lowers.len(), 1);
    assert!(matches!(document.lowers[0].name, ObjectName::Assigned(_)));
    assert_eq!(disk.layers.len(), 1, "the folded layer is the chain's own");
    assert!(
        document
            .bootstrap
            .iter()
            .all(|extent| extent.object == document.lowers[0].name)
    );
    assert_eq!(
        read_disk(document, &from_store(&store)),
        checkpoint.disk_bytes()
    );
    // Qualified to three, the base's lower stays and the two deltas fold over it.
    let mut three = base.document.document().clone();
    three.max_layer_depth = 2 + 1;
    let three = three.freeze().unwrap();
    let mut deeper = checkpoint.deltas.clone();
    deeper.truncate(2);
    let disk = encoder(&store, Compression::Lz4, &stop)
        .local(LocalBase::Chain(&three), &deeper)
        .unwrap();
    let document = disk.document.document();
    assert_eq!(document.lowers.len(), 3, "it fits: nothing folds");
    assert_eq!(document.lowers[0], base.document.lowers[0]);
}

#[test]
fn a_fold_at_the_ceiling_is_made_once_and_leaves_a_place_for_the_stop() {
    for content_names in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let checkpoint = Checkpoint::new(root.path());
        let store = PublicationStore::open(&root.path().join("published")).unwrap();
        let stop = Stop::new();
        let base = encoder(&store, Compression::Lz4, &stop)
            .flat(&checkpoint.base, None)
            .unwrap();
        // A round, whose chain is as deep as its base allows: the stop will add a layer.
        let mut two = base.document.document().clone();
        two.max_layer_depth = 2;
        let two = two.freeze().unwrap();
        let round = DiskEncoder {
            reserve: 1,
            ..encoder(&store, Compression::Lz4, &stop)
        };
        let older = &checkpoint.deltas[1..];
        let of_round = round
            .local_named(LocalBase::Chain(&two), older, content_names)
            .unwrap();
        let prepared = of_round.document.lowers.clone();
        assert_eq!(prepared.len(), 1, "it is folded while the guest runs");

        // The stop, and what comes after it with nothing written since, take that fold.
        let objects = || fs::read_dir(store.objects()).unwrap().count();
        let mut stood = None;
        for _ in 0..3 {
            let disk = encoder(&store, Compression::Lz4, &stop)
                .local_named(LocalBase::Chain(&two), &checkpoint.deltas, content_names)
                .unwrap();
            let lowers = &disk.document.lowers;
            assert_eq!(lowers.len(), 2);
            assert_eq!(lowers[0], prepared[0]);
            assert_eq!(lowers[1].name.content().is_some(), content_names);
            assert_eq!(
                read_disk(disk.document.document(), &from_store(&store)),
                checkpoint.disk_bytes()
            );
            let now = objects();
            assert_eq!(*stood.get_or_insert(now), now, "nothing is encoded again");
        }

        // A fold whose object is gone is made again.
        fs::remove_file(store.object_path(&prepared[0].name)).unwrap();
        let again = round
            .local_named(LocalBase::Chain(&two), older, content_names)
            .unwrap();
        assert!(store.holds(&again.layers[0].name, again.layers[0].size));
    }
}

#[test]
fn an_image_written_while_it_is_encoded_is_refused_and_not_indexed() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("image");
    fs::write(&path, vec![1; 64 << 10]).unwrap();
    let file = File::open(&path).unwrap();
    let key = crate::store::file_key(&file, &path).unwrap();
    check_unchanged(&file, &path, &key).unwrap();
    // Another file under the same name is not the one that is read.
    let other = root.path().join("other");
    fs::write(&other, vec![2; 64 << 10]).unwrap();
    fs::rename(&path, root.path().join("moved")).unwrap();
    fs::rename(&other, &path).unwrap();
    check_unchanged(&file, &path, &key).unwrap();
    let written = File::options()
        .write(true)
        .open(root.path().join("moved"))
        .unwrap();
    written.set_len(32 << 10).unwrap();
    let error = check_unchanged(&file, &path, &key).unwrap_err();
    assert!(error.to_string().contains("written while"), "{error}");
}

#[test]
fn an_entry_of_the_encode_cache_lives_on_from_its_use() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let layer = || image_layer(&store, &checkpoint.base, Compression::Lz4, &stop).unwrap();
    let encoded = layer();
    let entry = || cache_entries(&store).unwrap().remove(0);
    let aged = |age: Duration| {
        let file = File::open(entry().path).unwrap();
        file.set_modified(SystemTime::now() - age).unwrap();
        entry().used
    };
    // One used a moment ago is not written again.
    let young = aged(RENEW_AFTER / 2);
    layer();
    assert_eq!(entry().used, young);
    let old = aged(RENEW_AFTER * 10);
    assert_eq!(layer(), encoded);
    assert!(entry().used > old + RENEW_AFTER);
    // An entry that names nothing is known as such.
    assert!(entry().held);
    fs::remove_file(store.object_path(&encoded.name)).unwrap();
    assert!(!entry().held);
}

#[test]
fn a_fold_past_a_layer_the_store_does_not_hold_does_not_fit() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let base = encoder(&store, Compression::Lz4, &stop)
        .flat(&checkpoint.base, None)
        .unwrap();
    fs::remove_file(store.object_path(&base.document.lowers[0].name)).unwrap();
    let mut shallow = base.document.document().clone();
    shallow.max_layer_depth = 2;
    let shallow = shallow.freeze().unwrap();
    assert!(
        encoder(&store, Compression::Lz4, &stop)
            .local(LocalBase::Chain(&shallow), &checkpoint.deltas)
            .is_err()
    );
}

#[test]
fn a_compaction_rewrites_a_window_and_keeps_the_layers_around_it() {
    for compression in [Compression::Lz4, Compression::None] {
        let root = tempfile::tempdir().unwrap();
        let checkpoint = Checkpoint::new(root.path());
        let store = PublicationStore::open(&root.path().join("published")).unwrap();
        let stop = Stop::new();
        let chain = encoder(&store, compression, &stop)
            .local(LocalBase::Image(&checkpoint.base), &checkpoint.deltas)
            .unwrap();
        let bytes = checkpoint.disk_bytes();
        // The two deltas into one: the image's layer stays the exact object below.
        let compacted = encoder(&store, compression, &stop)
            .compact(&chain.document, 1..3)
            .unwrap();
        let document = compacted.document.document();
        assert_eq!(document.lowers.len(), 2);
        assert_eq!(document.lowers[0], chain.document.lowers[0]);
        assert_eq!(compacted.layers.len(), 1);
        assert_eq!(compacted.layers[0].name, document.lowers[1].name);
        assert_eq!(document.subject, chain.document.subject);
        assert!(document.bootstrap.iter().all(|extent| {
            extent.object == document.lowers[0].name || extent.object == document.lowers[1].name
        }));
        assert_eq!(read_disk(document, &from_store(&store)), bytes);
        // The whole chain into one.
        let whole = encoder(&store, compression, &stop)
            .compact(&chain.document, 0..3)
            .unwrap();
        assert_eq!(whole.document.lowers.len(), 1);
        assert_eq!(
            read_disk(whole.document.document(), &from_store(&store)),
            bytes
        );
        // A window of one compacts nothing.
        assert!(
            encoder(&store, compression, &stop)
                .compact(&chain.document, 1..2)
                .is_err()
        );
    }
}

#[test]
fn a_flat_image_is_one_layer_of_its_own_content() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let disk = encoder(&store, Compression::None, &stop)
        .flat(&checkpoint.base, None)
        .unwrap();
    let document = disk.document.document();
    assert_eq!(document.lowers.len(), 1);
    assert_eq!(document.root, RootRole::Disk);
    assert_eq!(
        document.filesystem,
        FilesystemProfile::Ext4 {
            block_size: 4096,
            incompat_features: 2,
            ro_compat_features: 0
        }
    );
    assert_eq!(
        read_disk(document, &from_store(&store)),
        fs::read(&checkpoint.base).unwrap()
    );
}

#[test]
fn an_image_that_is_not_ext4_needs_a_base_document() {
    let root = tempfile::tempdir().unwrap();
    let image = root.path().join("raw.img");
    fs::write(&image, vec![7u8; 8192]).unwrap();
    assert!(ext4_profile(&image).is_err());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    assert!(
        encoder(&store, Compression::Lz4, &stop)
            .flat(&image, None)
            .is_err()
    );
}

#[test]
fn a_disk_derived_from_a_known_chain_keeps_its_kind_and_reads_no_superblock() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let encoder = encoder(&store, Compression::Lz4, &stop);
    let known = |change: &dyn Fn(&mut DiskChainDocument)| {
        let flat = encoder.flat(&checkpoint.base, None).unwrap();
        let mut document = flat.document.into_parts().0;
        change(&mut document);
        document.freeze().unwrap()
    };
    let whole_disk = known(&|document| {
        document.logical_block_size = 512;
        document.root = RootRole::WholeDisk {
            runtime: Runtime {
                platform: Platform {
                    os: Os::Windows,
                    architecture: Architecture::X86_64,
                },
                boot: Boot::Uefi {
                    firmware: Firmware {
                        sha256: ObjectDigest::of_bytes(b"firmware"),
                        size_bytes: 4 << 20,
                    },
                    disk: SectorGeometry {
                        logical_sector_bytes: 512,
                        physical_sector_bytes: 512,
                    },
                    vm_shape: None,
                },
            },
        };
        document.filesystem = FilesystemProfile::WholeDisk {
            logical_sector_bytes: 512,
            physical_sector_bytes: 512,
        };
    });
    // The guest's writes took the filesystem away: a probe has nothing to read.
    let image = root.path().join("no-filesystem.img");
    let len = fs::metadata(&checkpoint.base).unwrap().len();
    fs::File::create(&image).unwrap().set_len(len).unwrap();
    let head = std::slice::from_ref(&checkpoint.deltas[1]);
    assert!(encoder.local(LocalBase::Image(&image), head).is_err());
    let derived = encoder
        .local(LocalBase::Realized(&image, &whole_disk), head)
        .unwrap();
    let document = derived.document.document();
    assert_eq!(document.filesystem, whole_disk.filesystem);
    assert_eq!(document.root, whole_disk.root);
    assert_eq!(document.logical_block_size, 512);
    assert_eq!(
        document.subject.as_bytes(),
        whole_disk.identity().as_bytes()
    );
    // The chain reads as the delta over the image, and names no layer of the known one.
    let chain = agentrun_chains::DiskChain::from_head(&checkpoint.hold, "d0.cow").unwrap();
    let reader = agentrun_chains::ChainReader::open(&chain, &image).unwrap();
    let mut expected = vec![0u8; len as usize];
    reader.read(0, &mut expected).unwrap();
    assert_eq!(read_disk(document, &from_store(&store)), expected);
    assert!(
        (document.lowers.iter())
            .all(|layer| whole_disk.lowers.iter().all(|l| l.name != layer.name))
    );
    // A document of another size is not of this disk.
    let other = known(&|document| document.virtual_size *= 2);
    assert!(
        encoder
            .local(LocalBase::Realized(&image, &other), head)
            .is_err()
    );
}

#[test]
fn a_stopped_encode_stops() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    stop.stop();
    let error = encoder(&store, Compression::Lz4, &stop)
        .local(LocalBase::Image(&checkpoint.base), &checkpoint.deltas)
        .unwrap_err();
    assert!(
        matches!(error, crate::PublicationError::Stopped { .. }),
        "{error}"
    );
}

#[test]
fn a_view_maps_a_range_only_whole_and_as_one_kind() {
    let view = vec![
        SegmentMapping::new(0, 8, 0, true).unwrap(),
        SegmentMapping::new(8, 8, 0, true).unwrap(),
        SegmentMapping::new(16, 8, 0, false).unwrap(),
    ];
    assert!(maps_all(&view, 0, 16, true));
    assert!(maps_all(&view, 4, 12, true));
    assert!(!maps_all(&view, 4, 20, true));
    assert!(!maps_all(&view, 24, 32, true));
    assert!(maps_all(&view, 16, 24, false));
    assert!(!maps_all(&view, 12, 24, false));
    assert!(!maps_all(&view, 16, 25, false));
    assert!(maps_any(&view, 23, 40));
    assert!(!maps_any(&view, 24, 40));
    assert!(!maps_any(&view, 8, 8));
}

#[test]
fn a_layer_that_owns_more_or_less_than_its_source_fails_its_check() {
    let root = tempfile::tempdir().unwrap();
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let block = |seed: u8| vec![seed; BLOCK as usize];
    let size = 64 * BLOCK;
    for compression in [Compression::None, Compression::Lz4] {
        let layer = write_layer(&store, size, compression, Naming::Content, &mut |sink| {
            sink.data(4 * BLOCK, &block(1))?;
            sink.zero(5 * BLOCK, 3 * BLOCK)?;
            sink.data(20 * BLOCK, &block(2))
        })
        .unwrap();
        let path = store.object_path(&layer.name);
        assert_eq!(
            layer.name.content(),
            Some(hash_file(&path).unwrap()),
            "a content name is the hash of the object"
        );
        let run = |first: u64, blocks: u64, data: Option<u8>| Checked {
            offset: first * BLOCK,
            length: blocks * BLOCK,
            data: data.map(|seed| agentrun_artifact_format::crc32c(&block(seed))),
        };
        let fails = |checks: &[Checked], what: &str| {
            let error = verify_layer(&path, layer.payload.into(), size, checks).unwrap_err();
            assert!(error.to_string().contains(what), "{error}");
        };
        let (first, zeros, last) = (run(4, 1, Some(1)), run(5, 3, None), run(20, 1, Some(2)));
        verify_layer(&path, layer.payload.into(), size, &[first, zeros, last]).unwrap();
        // The layer owns what its source did not: before, between and after the source's runs.
        fails(&[zeros, last], "absent range at 0");
        fails(&[first, last], "absent range at 20480");
        fails(&[first, zeros], "absent range at 32768");
        fails(&[first, run(5, 2, None), last], "absent range at 28672");
        // It lost a run, a part of one, or holds another byte.
        fails(&[first, zeros, last, run(30, 1, Some(0))], "data at 122880");
        fails(&[first, run(5, 4, None), last], "zero at 20480");
        fails(&[first, zeros, run(20, 1, Some(3))], "data at 81920");
        // A zero that stands as data, and data of zeros that stands as a zero.
        fails(&[run(4, 4, None), last], "zero at 16384");
        fails(
            &[first, run(5, 1, Some(0)), run(6, 2, None), last],
            "data at 20480",
        );
    }
}

#[test]
fn a_delta_the_guest_wrote_nothing_to_is_no_layer() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let head = &checkpoint.deltas[0];
    let dir = head.parent().unwrap();
    let parent = head.file_name().unwrap().to_string_lossy().into_owned();
    agentrun_chains::Writer::create_child(dir, "empty", &parent, false).unwrap();
    agentrun_chains::writer::seal(&dir.join("empty")).unwrap();
    let mut deltas = vec![dir.join("empty")];
    deltas.extend(checkpoint.deltas.iter().cloned());
    let disk = encoder(&store, Compression::Lz4, &stop)
        .local(LocalBase::Image(&checkpoint.base), &deltas)
        .unwrap();
    let document = disk.document.document();
    assert_eq!(document.lowers.len(), 3, "the empty delta adds no layer");
    assert_eq!(
        read_disk(document, &from_store(&store)),
        checkpoint.disk_bytes()
    );
}

/// A disk of a base of holes: the sealed delta over it holds an ext4 superblock in its first
/// block. Answers the base and the delta.
fn a_filesystem_over_holes(root: &Path) -> (PathBuf, PathBuf) {
    use agentrun_cow::PositionalIo;
    use agentrun_cow::delta::{DeltaHeader, FlushPolicy, ParentKind, PartKind, PayloadCache};
    use std::os::unix::fs::FileExt;

    let hold = root.join("holes");
    fs::create_dir_all(&hold).unwrap();
    let base = hold.join("holes.img");
    fs::File::create(&base).unwrap().set_len(DISK).unwrap();
    let header = DeltaHeader {
        size: DISK,
        sealed: false,
        parent_kind: ParentKind::RawFile,
        parent_name: "holes.img".to_owned(),
        flush_policy: FlushPolicy::Order,
        payload_cache: PayloadCache::PageCache,
        level: 0,
        part_kind: PartKind::Payload,
        allocate_ahead: 0,
        rebase: false,
        remote: None,
    };
    let delta = hold.join("d0.cow");
    let file = agentrun_cow::file::create_delta(&delta, &header).unwrap();
    let layout = header.layout();
    let mut block = vec![0u8; 4096];
    block[1024 + 0x18] = 2;
    block[1024 + 0x38..1024 + 0x3a].copy_from_slice(&0xEF53u16.to_le_bytes());
    file.write_all_at(&block, layout.block_offset(0)).unwrap();
    file.write_all_at(&[1], layout.map_offset()).unwrap();
    let io = PositionalIo::new(file.try_clone().unwrap());
    agentrun_cow::file::seal_file(&file, &io).unwrap();
    (base, delta)
}

#[test]
fn a_base_of_holes_is_no_layer() {
    let root = tempfile::tempdir().unwrap();
    let (base, delta) = a_filesystem_over_holes(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let disk = encoder(&store, Compression::Lz4, &stop)
        .local(LocalBase::Image(&base), std::slice::from_ref(&delta))
        .unwrap();
    let document = disk.document.document();
    assert_eq!(document.lowers.len(), 1, "the base's holes add no layer");
    assert_eq!(document.virtual_size, DISK);
    let mut bytes = vec![0u8; DISK as usize];
    bytes[1024 + 0x18] = 2;
    bytes[1024 + 0x38..1024 + 0x3a].copy_from_slice(&0xEF53u16.to_le_bytes());
    assert!(read_disk(document, &from_store(&store)) == bytes);
}

#[test]
fn a_local_disk_s_filesystem_is_read_through_its_chain() {
    // Over an ext4 base the chain states the base's filesystem.
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    assert_eq!(
        chain_ext4_profile(&checkpoint.base, &checkpoint.deltas).unwrap(),
        ext4_profile(&checkpoint.base).unwrap()
    );

    // Over a base of holes, the filesystem the guest made in a delta is the disk's.
    let (base, delta) = a_filesystem_over_holes(root.path());
    assert!(chain_ext4_profile(&base, &[]).is_err());
    assert!(ext4_profile(&base).is_err());
    assert!(matches!(
        chain_ext4_profile(&base, std::slice::from_ref(&delta)).unwrap(),
        FilesystemProfile::Ext4 {
            block_size: 4096,
            ..
        }
    ));
}

fn extent(offset: u64, length: u64) -> Extent {
    Extent { offset, length }
}

#[test]
fn a_recorded_read_is_widened_to_whole_blocks_clipped_to_the_disk_and_bounded() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let disk = encoder(&store, Compression::Lz4, &stop)
        .local(LocalBase::Image(&checkpoint.base), &checkpoint.deltas)
        .unwrap();
    let document = disk.document.document();
    let block = u64::from(document.logical_block_size);
    let recorded = [
        extent(block + 1, 10),
        extent(0, 0),
        extent(DISK - block, 3 * block),
        extent(DISK, block),
    ];
    assert_eq!(
        recorded_prefetch(document, &recorded),
        vec![extent(block, block), extent(DISK - block, block)],
        "a read past the disk or of no byte is left out"
    );
    // More reads than the bound, each of one byte inside the disk.
    let blocks = DISK / block;
    let many: Vec<Extent> = (0..MAX_DISK_PREFETCH as u64 + 10)
        .map(|n| extent((blocks - 1 - n % blocks) * block, 1))
        .collect();
    let bounded = recorded_prefetch(document, &many);
    assert_eq!(bounded.len(), MAX_DISK_PREFETCH);
    assert_eq!(
        bounded[0],
        extent(DISK - block, block),
        "in the record's order"
    );
    assert_eq!(bounded[1], extent(DISK - 2 * block, block));
}

#[test]
fn a_recorded_read_replaces_the_bases_hint_and_none_keeps_it() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let flat = encoder(&store, Compression::Lz4, &stop)
        .flat(&checkpoint.base, None)
        .unwrap();
    // A base whose document names a hint of its own.
    let hinted = DiskChainDocument {
        prefetch: vec![extent(0, 4096)],
        ..flat.document.document().clone()
    }
    .freeze()
    .unwrap();
    let kept = encoder(&store, Compression::Lz4, &stop)
        .local(LocalBase::Chain(&hinted), &checkpoint.deltas)
        .unwrap();
    assert_eq!(kept.document.prefetch, vec![extent(0, 4096)]);
    let recorded = [extent(8192, 4096), extent(0, 4096)];
    let replaced = encoder(&store, Compression::Lz4, &stop)
        .local_recorded(
            LocalBase::Chain(&hinted),
            &checkpoint.deltas,
            false,
            Some(&recorded),
        )
        .unwrap();
    assert_eq!(replaced.document.prefetch, recorded.to_vec());
    assert_eq!(replaced.document.lowers, kept.document.lowers);
    // Over an image, which has no hint, the record is the list.
    let over_image = encoder(&store, Compression::Lz4, &stop)
        .local_recorded(
            LocalBase::Image(&checkpoint.base),
            &checkpoint.deltas,
            true,
            Some(&recorded),
        )
        .unwrap();
    assert_eq!(over_image.document.prefetch, recorded.to_vec());
}

/// What a sector of the model shows: nothing, a zero that a layer owns, or data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    Absent,
    Zero,
    Data(u8),
}

#[test]
fn a_fold_of_any_window_reads_as_a_sector_by_sector_model_does() {
    const SECTORS: u64 = 1_024;
    const LAYERS: usize = 9;
    // A small generator with a fixed start.
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = |below: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % below
    };
    let root = tempfile::tempdir().unwrap();
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let size = SECTORS * SECTOR;
    let mut layers = Vec::new();
    let mut shown = Vec::new();
    for layer in 0..LAYERS {
        // Runs of 1 to 12 sectors, a third of them owned zeros; no byte of data is zero.
        let mut runs = Vec::new();
        let mut model = vec![Shown::Absent; SECTORS as usize];
        let mut at = next(20);
        while at < SECTORS {
            let length = (1 + next(12)).min(SECTORS - at);
            let is_zero = next(3) == 0;
            let bytes: Vec<u8> = (0..length)
                .map(|sector| ((layer as u64 * 37 + (at + sector) * 5) % 255) as u8 + 1)
                .collect();
            for (sector, byte) in (at..).zip(&bytes) {
                model[sector as usize] = if is_zero {
                    Shown::Zero
                } else {
                    Shown::Data(*byte)
                };
            }
            runs.push((at, is_zero, bytes));
            at += length + next(20);
        }
        let mut feed = |sink: &mut dyn RunSink| {
            for (at, is_zero, bytes) in &runs {
                let length = bytes.len() as u64 * SECTOR;
                if *is_zero {
                    sink.zero(at * SECTOR, length)?;
                    continue;
                }
                let data: Vec<u8> = (bytes.iter())
                    .flat_map(|byte| [*byte; SECTOR as usize])
                    .collect();
                sink.data(at * SECTOR, &data)?;
            }
            Ok(())
        };
        let encoded = write_noted_layer(&store, size, Compression::Lz4, Naming::Content, &mut feed);
        layers.push(encoded.unwrap().disk_layer());
        shown.push(model);
    }
    // The newest layer of `window` that owns a sector shows it.
    let modelled = |window: std::ops::Range<usize>| {
        let mut model = vec![Shown::Absent; SECTORS as usize];
        for layer in &shown[window] {
            for (over, under) in layer.iter().zip(&mut model) {
                if *over != Shown::Absent {
                    *under = *over;
                }
            }
        }
        model
    };
    let read = |layers: &[DiskLayer]| {
        let opened = layers.iter().map(|layer| open_held(&store, layer).unwrap());
        let reader = ChainReader::from_layers(size, opened.collect()).unwrap();
        let mut scratch = ReadScratch::new();
        let mut read = vec![Shown::Absent; SECTORS as usize];
        for mapping in reader.view() {
            for sector in mapping.offset()..mapping.end() {
                let mut bytes = [0u8; SECTOR as usize];
                reader
                    .read(sector * SECTOR, &mut bytes, &mut scratch)
                    .unwrap();
                assert!(bytes.iter().all(|byte| *byte == bytes[0]));
                read[sector as usize] = match mapping.zeroed() {
                    true => Shown::Zero,
                    false => Shown::Data(bytes[0]),
                };
            }
        }
        read
    };
    assert_eq!(read(&layers), modelled(0..LAYERS));
    for window in [0..LAYERS, 0..2, 3..7, 7..LAYERS] {
        let fold = |naming| {
            let tail = &layers[window.clone()];
            fold_layers(&store, tail, size, Compression::Lz4, naming, &stop).unwrap()
        };
        let folded = fold(Naming::Content);
        assert_eq!(
            folded.name,
            fold(Naming::Content).name,
            "{window:?}: the same bytes"
        );
        let folded = folded.disk_layer();
        // Alone it owns what its window owns; in the window's place the chain reads as before.
        assert_eq!(
            read(std::slice::from_ref(&folded)),
            modelled(window.clone()),
            "{window:?}"
        );
        let mut chain = layers[..window.start].to_vec();
        chain.push(folded);
        chain.extend_from_slice(&layers[window.end..]);
        assert_eq!(read(&chain), modelled(0..LAYERS), "{window:?}");
    }
}

#[test]
fn a_disk_over_a_plain_image_names_what_its_first_mount_reads() {
    let root = tempfile::tempdir().unwrap();
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let image = root.path().join("disk.img");
    fs::write(&image, crate::testkit::ext4_filesystem()).unwrap();
    let stop = Stop::new();
    let disk = encoder(&store, Compression::Lz4, &stop)
        .flat(&image, None)
        .unwrap();
    let blocks = |first: u64, blocks: u64| Extent {
        offset: first * 4096,
        length: blocks * 4096,
    };
    assert_eq!(disk.document.prefetch, vec![blocks(0, 5), blocks(6, 2)]);
}
