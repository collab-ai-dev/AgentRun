#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::Path;

use agentrun_artifact_format::{
    BootstrapExtent, DiskChainDocument, DiskLayer, Extent, FilesystemProfile, ObjectName, RootRole,
};
use agentrun_identity::ObjectDigest;

use super::{assembly_text, decoded_assembly, entry_path, record, told};

/// A document of one layer named `layer`, produced by `producer`.
fn document(layer: &[u8], producer: &str) -> Vec<u8> {
    let layer = DiskLayer {
        media_type: "application/vnd.oci.image.layer.v1.tar".into(),
        name: ObjectName::Content(ObjectDigest::of_bytes(layer)),
        encoded_size: 1 << 22,
        payload: Extent {
            offset: 512,
            length: (1 << 22) - 1024,
        },
        layer_size: 1 << 30,
        index: Extent {
            offset: 4096,
            length: 16 * 256,
        },
        index_entries: 256,
    };
    DiskChainDocument {
        minimum_reader_major: 2,
        subject: ObjectDigest::of_bytes(b"image"),
        logical_block_size: 4096,
        virtual_size: 1 << 30,
        filesystem: FilesystemProfile::Ext4 {
            block_size: 4096,
            incompat_features: 0x2c2,
            ro_compat_features: 0x46b,
        },
        root: RootRole::Disk,
        bootstrap: vec![BootstrapExtent {
            object: layer.name,
            extent: Extent {
                offset: 0,
                length: 4,
            },
            bytes: None,
        }],
        lowers: vec![layer],
        writable_upper_alignment: 4096,
        max_layer_depth: 16,
        producer: producer.into(),
        prefetch: Vec::new(),
    }
    .freeze()
    .unwrap()
    .bytes()
    .to_vec()
}

fn assembly_of(bytes: &[u8]) -> [u8; 32] {
    *DiskChainDocument::decode(bytes)
        .unwrap()
        .assembly_digest()
        .as_bytes()
}

#[test]
fn a_recorded_chain_is_told_back_by_its_assembly() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = document(b"layer", "agentrun 1");
    let assembly = record(dir.path(), &bytes).unwrap();
    assert_eq!(assembly, assembly_of(&bytes));
    let found = told(dir.path(), &assembly).unwrap();
    assert_eq!(found.bytes(), bytes.as_slice());
    // Nothing staged stays beside the entry.
    let names: Vec<_> = fs::read_dir(entry_path(dir.path(), &assembly).parent().unwrap())
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(names.len(), 1, "{names:?}");
    // Another assembly is not told.
    let other = assembly_of(&document(b"other", "agentrun 1"));
    assert!(told(dir.path(), &other).is_none());
}

#[test]
fn an_entry_is_written_once_for_its_assembly() {
    let dir = tempfile::tempdir().unwrap();
    let first = document(b"layer", "agentrun 1");
    let second = document(b"layer", "agentrun 2");
    assert_ne!(first, second);
    let assembly = record(dir.path(), &first).unwrap();
    // A second document of the same assembly names the same layers: the first stays.
    assert_eq!(record(dir.path(), &second).unwrap(), assembly);
    assert_eq!(
        told(dir.path(), &assembly).unwrap().bytes(),
        first.as_slice()
    );
}

#[test]
fn an_entry_of_another_assembly_or_that_does_not_decode_is_not_told() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = document(b"layer", "agentrun 1");
    let assembly = record(dir.path(), &bytes).unwrap();
    let other = assembly_of(&document(b"other", "agentrun 1"));
    // A file filed under another assembly than its document's.
    fs::copy(
        entry_path(dir.path(), &assembly),
        entry_path(dir.path(), &other),
    )
    .unwrap();
    assert!(told(dir.path(), &other).is_none());
    fs::write(entry_path(dir.path(), &assembly), b"{}").unwrap();
    assert!(told(dir.path(), &assembly).is_none());
    // A document that does not decode is not recorded.
    assert!(record(dir.path(), b"not a document").is_err());
}

#[test]
fn a_decoded_image_names_its_assembly() {
    let assembly = assembly_of(&document(b"layer", "agentrun 1"));
    let name = format!("{}.img", assembly_text(&assembly).replace(':', "-"));
    let data = Path::new("/data");
    assert_eq!(
        decoded_assembly(&data.join("decoded").join(&name)),
        Some(assembly)
    );
    assert_eq!(decoded_assembly(&data.join("tools").join(&name)), None);
    assert_eq!(
        decoded_assembly(&data.join("decoded").join("holes-1073741824.img")),
        None
    );
    assert_eq!(
        decoded_assembly(&data.join("decoded").join("sha256-00.img")),
        None
    );
}
