use std::fs;

use agentrun_artifact_format::DiskChainDocument;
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
fn a_chain_past_its_bases_depth_does_not_fit() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let stop = Stop::new();
    let base = encoder(&store, Compression::Lz4, &stop)
        .flat(&checkpoint.base, None)
        .unwrap();
    let mut shallow = base.document.document().clone();
    shallow.max_layer_depth = 2;
    let shallow = shallow.freeze().unwrap();
    let error = encoder(&store, Compression::Lz4, &stop)
        .local(LocalBase::Chain(&shallow), &checkpoint.deltas)
        .unwrap_err();
    assert_eq!(error.class(), crate::FailureClass::Terminal, "{error}");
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
fn a_zeroed_view_covers_only_whole_zeroed_runs() {
    use agentrun_layer_codec::SegmentMapping;
    let view = vec![
        SegmentMapping::new(0, 8, 0, true).unwrap(),
        SegmentMapping::new(8, 8, 0, true).unwrap(),
        SegmentMapping::new(16, 8, 0, false).unwrap(),
    ];
    assert!(zeroed(&view, 0, 16));
    assert!(zeroed(&view, 4, 12));
    assert!(!zeroed(&view, 4, 20));
    assert!(!zeroed(&view, 24, 32));
}
