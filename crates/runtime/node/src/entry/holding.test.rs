#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

use agentrun_artifact_format::{
    BootstrapExtent, DiskLayer, Extent, FilesystemProfile, ObjectName, RootRole,
};
use agentrun_identity::ObjectDigest;
use agentrun_vmm_ir::{BlockSize, HostPath, ImageFile, OverlayStack, OverlayTransport, RootLayout};

use super::*;
use crate::testing::FakeNode;

/// The document of a disk of one layer named after `seed`, its bootstrap carried inline where
/// `inline` says so.
fn document(seed: &[u8], inline: bool) -> DiskChainDocument {
    let layer = DiskLayer {
        media_type: "application/vnd.oci.image.layer.v1.tar".into(),
        name: ObjectName::Content(ObjectDigest::of_bytes(seed)),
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
        subject: ObjectDigest::of_bytes(seed),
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
            bytes: inline.then(|| vec![1, 2, 3, 4]),
        }],
        lowers: vec![layer],
        writable_upper_alignment: 4096,
        max_layer_depth: 16,
        producer: "holding-test".into(),
        prefetch: Vec::new(),
    }
}

fn assembly(document: &DiskChainDocument) -> [u8; 32] {
    *document.assembly_digest().as_bytes()
}

/// A spec whose root stands on `root` and whose overlay stands on `images`.
fn spec(root: &Path, images: &[PathBuf]) -> VmSpec {
    let mut spec = agentrun_vmm_ir::test_support::linux_spec("/tmp/holding").unwrap();
    spec.root = Root::Block {
        layout: RootLayout::OverlayUpper,
        backing: RootBacking::LocalChain {
            writer: HostPath::from_path(root).unwrap(),
            size_bytes: 1 << 30,
        },
        block_size: BlockSize::B4096,
    };
    spec.overlay = Some(OverlayStack {
        images: images
            .iter()
            .map(|path| ImageFile {
                path: HostPath::from_path(path).unwrap(),
                digest: ObjectDigest::of_bytes(b"image"),
                size_bytes: 1 << 30,
            })
            .collect(),
        direct: Vec::new(),
        transport: OverlayTransport::Block,
        served: std::collections::BTreeMap::new(),
    });
    spec
}

/// Records `document` as told and answers where the decoded store holds its file.
fn told(data_dir: &Path, document: &DiskChainDocument) -> PathBuf {
    let bytes = document.clone().freeze().unwrap().bytes().to_vec();
    chain_documents::record(data_dir, &bytes).unwrap();
    chain_documents::decoded_image(data_dir, &assembly(document))
}

/// Puts `document`'s layer whole into the publication store.
fn store_layer(data_dir: &Path, document: &DiskChainDocument) {
    let dir = data_dir.join("published").join("objects");
    fs::create_dir_all(&dir).unwrap();
    let layer = &document.lowers[0];
    let file = fs::File::create(dir.join(layer.name.to_string())).unwrap();
    file.set_len(layer.encoded_size).unwrap();
}

#[test]
fn a_root_assembled_from_a_local_directory_holds_nothing() {
    let node = FakeNode::new();
    let engine = node.engine();
    let local = node.settings.data_dir.join("templates").join("base.img");
    assert_eq!(engine.root_shape(&spec(&local, &[])), None);
}

#[test]
fn a_root_is_realized_by_its_decoded_files_and_encoded_by_its_layers_whole() {
    let node = FakeNode::new();
    let engine = node.engine();
    let data_dir = node.settings.data_dir.clone();
    let (upper, image) = (document(b"upper", false), document(b"image", false));
    let upper_file = chain_documents::decoded_image(&data_dir, &assembly(&upper));
    let image_file = chain_documents::decoded_image(&data_dir, &assembly(&image));
    let spec = spec(&upper_file, std::slice::from_ref(&image_file));

    // Not told the chains yet: the shape is incomplete and nothing is held.
    let shape = engine.root_shape(&spec).unwrap();
    assert_eq!(shape.images.len(), 2);
    assert!(!shape.complete());
    assert_eq!(engine.root_holding(&shape), RootHolding::default());

    told(&data_dir, &upper);
    told(&data_dir, &image);
    let shape = engine.root_shape(&spec).unwrap();
    assert!(shape.complete());
    assert_eq!(engine.root_holding(&shape), RootHolding::default());

    // Every image decoded: realized, and a start reads its first bytes from the decoded files.
    fs::create_dir_all(upper_file.parent().unwrap()).unwrap();
    fs::write(&upper_file, b"flat").unwrap();
    assert!(!engine.root_holding(&shape).realized, "one image is not");
    fs::write(&image_file, b"flat").unwrap();
    assert_eq!(
        engine.root_holding(&shape),
        RootHolding {
            head: true,
            encoded: false,
            realized: true,
        }
    );

    // Every layer whole in the remote plane's stores: encoded too.
    store_layer(&data_dir, &upper);
    assert!(!engine.root_holding(&shape).encoded, "one layer is missing");
    store_layer(&data_dir, &image);
    assert_eq!(
        engine.root_holding(&shape),
        RootHolding {
            head: true,
            encoded: true,
            realized: true,
        }
    );
    // A layer cut short is not whole.
    let layer = data_dir
        .join("published")
        .join("objects")
        .join(image.lowers[0].name.to_string());
    fs::File::options()
        .write(true)
        .open(&layer)
        .unwrap()
        .set_len(4)
        .unwrap();
    assert!(!engine.root_holding(&shape).encoded);
}

#[test]
fn a_root_whose_every_image_carries_its_bootstrap_inline_holds_its_head() {
    let node = FakeNode::new();
    let engine = node.engine();
    let data_dir = node.settings.data_dir.clone();
    let (upper, image) = (document(b"upper", true), document(b"image", false));
    let upper_file = told(&data_dir, &upper);
    let image_file = told(&data_dir, &image);
    let shape = engine
        .root_shape(&spec(&upper_file, std::slice::from_ref(&image_file)))
        .unwrap();
    assert!(
        !engine.root_holding(&shape).head,
        "one image's is not inline"
    );
    // A document of one assembly is told once: an inline one is of another layer.
    let image = document(b"inline", true);
    let image_file = told(&data_dir, &image);
    let shape = engine
        .root_shape(&spec(&upper_file, &[image_file]))
        .unwrap();
    assert_eq!(
        engine.root_holding(&shape),
        RootHolding {
            head: true,
            encoded: false,
            realized: false,
        }
    );
}
