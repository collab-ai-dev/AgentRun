use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest};

use super::VersionImages;
use crate::disk_chain::{BootstrapExtent, DiskChainDocument, DiskLayer};
use crate::error::{FormatError, Result};
use crate::frozen::Frozen;
use crate::manifest::{ArtifactKind, Blob, Manifest};
use crate::names::{Extent, ObjectName};
use crate::roles::{
    Architecture, Boot, FilesystemProfile, Firmware, Os, Platform, RootRole, Runtime,
    SectorGeometry,
};

fn blob(name: &str, digest: ObjectDigest, size: u64) -> Blob {
    Blob {
        name: name.to_owned(),
        digest,
        size,
        media_type: "application/octet-stream".to_owned(),
    }
}

fn manifest(kind: ArtifactKind, blobs: Vec<Blob>) -> Frozen<Manifest> {
    Manifest {
        artifact_id: ArtifactId::parse("art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap(),
        kind,
        parent: None,
        blobs,
    }
    .freeze()
    .unwrap()
}

fn erofs(extra_devices: usize) -> FilesystemProfile {
    FilesystemProfile::Erofs {
        block_size: 4096,
        inline_data: false,
        incompat_features: 0,
        extra_devices: u16::try_from(extra_devices).unwrap(),
    }
}

/// An image of one layer, whose content `seed` names.
fn image(seed: &str, root: RootRole) -> (Frozen<Manifest>, Frozen<DiskChainDocument>) {
    let content = ObjectDigest::of_bytes(seed.as_bytes());
    let chain = DiskChainDocument {
        minimum_reader_major: 2,
        subject: content,
        logical_block_size: 4096,
        virtual_size: 64 << 30,
        filesystem: match root {
            RootRole::WholeDisk { .. } => FilesystemProfile::WholeDisk {
                logical_sector_bytes: 512,
                physical_sector_bytes: 4096,
            },
            RootRole::OverlayLower => erofs(0),
            RootRole::OverlayMetadata { ref layers } => erofs(layers.len()),
            _ => FilesystemProfile::Ext4 {
                block_size: 4096,
                incompat_features: 0x2c2,
                ro_compat_features: 0x46b,
            },
        },
        root,
        lowers: vec![DiskLayer {
            media_type: "application/octet-stream".to_owned(),
            name: ObjectName::Content(content),
            encoded_size: 1 << 22,
            payload: Extent {
                offset: 512,
                length: 1 << 20,
            },
            layer_size: 1 << 30,
            index: Extent {
                offset: 4096,
                length: 16,
            },
            index_entries: 1,
        }],
        writable_upper_alignment: 4096,
        max_layer_depth: 16,
        producer: "agentrun".to_owned(),
        bootstrap: vec![BootstrapExtent {
            object: ObjectName::Content(content),
            extent: Extent {
                offset: 0,
                length: 4,
            },
            bytes: None,
        }],
        prefetch: Vec::new(),
    }
    .freeze()
    .unwrap();
    let blobs = vec![
        blob(
            "chain",
            ObjectDigest::of_bytes(chain.bytes()),
            chain.bytes().len() as u64,
        ),
        blob("layers/0", content, 1 << 22),
    ];
    (manifest(ArtifactKind::Rootfs, blobs), chain)
}

fn windows() -> Runtime {
    Runtime {
        platform: Platform {
            os: Os::Windows,
            architecture: Architecture::X86_64,
        },
        boot: Boot::Uefi {
            firmware: Firmware {
                sha256: ObjectDigest::of_bytes(b"fw"),
                size_bytes: 4 << 20,
            },
            disk: SectorGeometry {
                logical_sector_bytes: 512,
                physical_sector_bytes: 4096,
            },
            vm_shape: None,
        },
    }
}

fn upper(layers: &[&Frozen<Manifest>], metadata: Option<&Frozen<Manifest>>) -> RootRole {
    RootRole::OverlayUpper {
        layers: layers.iter().map(|layer| layer.digest()).collect(),
        metadata: metadata.map(|image| image.digest()),
        direct: Vec::new(),
        runtime: None,
    }
}

/// The refusal's text.
fn why(checked: Result<VersionImages>) -> String {
    let refused: FormatError = checked.unwrap_err();
    refused.to_string()
}

#[test]
fn an_overlay_is_accepted_with_exactly_the_layers_its_document_names() {
    let (one, _) = image("one", RootRole::OverlayLower);
    let (two, _) = image("two", RootRole::OverlayLower);
    let digests = vec![one.digest(), two.digest()];
    let (metadata, _) = image("both", RootRole::OverlayMetadata { layers: digests });
    let (root, chain) = image("top", upper(&[&one, &two], Some(&metadata)));
    let check =
        |lowers: Vec<Frozen<Manifest>>| VersionImages::check(root.clone(), chain.bytes(), lowers);

    let checked = check(vec![one.clone(), metadata.clone(), two.clone()]).unwrap();
    assert_eq!(checked.digest(), root.digest());
    assert_eq!(checked.virtual_size(), 64 << 30);
    assert_eq!(checked.runtime(), None);
    // In a node's order, whatever the caller's: the metadata, then the layers.
    let lowers: Vec<ContentDigest> = checked
        .lowers()
        .iter()
        .map(|lower| lower.digest())
        .collect();
    assert_eq!(lowers, [metadata.digest(), one.digest(), two.digest()]);
    // Each image's content and its document.
    assert_eq!(checked.objects().len(), 8);

    let missing = why(check(vec![one.clone(), metadata.clone()]));
    assert!(missing.contains(&two.digest().to_string()), "{missing}");
    let (stray, _) = image("stray", RootRole::OverlayLower);
    let named = why(check(vec![
        one.clone(),
        two.clone(),
        metadata.clone(),
        stray.clone(),
    ]));
    assert!(named.contains(&stray.digest().to_string()), "{named}");
    let twice = why(check(vec![one.clone(), one, two, metadata]));
    assert!(twice.contains("twice"), "{twice}");
}

#[test]
fn a_whole_disk_states_its_runtime_and_has_no_layer() {
    let (root, chain) = image("disk", RootRole::WholeDisk { runtime: windows() });
    let checked = VersionImages::check(root.clone(), chain.bytes(), Vec::new()).unwrap();
    assert_eq!(checked.runtime(), Some(&windows()));
    assert!(checked.lowers().is_empty());

    let (stray, _) = image("stray", RootRole::OverlayLower);
    let refused = why(VersionImages::check(root, chain.bytes(), vec![stray]));
    assert!(refused.contains("names not"), "{refused}");
}

#[test]
fn a_root_that_does_not_boot_is_refused() {
    let (layer, _) = image("one", RootRole::OverlayLower);
    let layers = vec![layer.digest(), ContentDigest::of_bytes(b"other")];
    for role in [
        RootRole::Disk,
        RootRole::OverlayLower,
        RootRole::OverlayMetadata { layers },
    ] {
        let kind = role.kind();
        let (root, chain) = image("top", role);
        let refused = why(VersionImages::check(root, chain.bytes(), Vec::new()));
        assert!(refused.contains(kind), "{refused}");
    }
}

#[test]
fn a_document_is_the_one_that_its_manifest_names() {
    let (layer, _) = image("one", RootRole::OverlayLower);
    let (root, _) = image("top", upper(&[&layer], None));
    let (_, other) = image("another", upper(&[&layer], None));
    let refused = why(VersionImages::check(
        root,
        other.bytes(),
        vec![layer.clone()],
    ));
    assert!(refused.contains("is not the"), "{refused}");

    let bare = manifest(
        ArtifactKind::Rootfs,
        vec![blob("layers/0", ObjectDigest::of_bytes(b"x"), 1)],
    );
    let refused = why(VersionImages::check(bare, other.bytes(), vec![layer]));
    assert!(refused.contains("no disk chain document"), "{refused}");
}

#[test]
fn a_checkpoint_is_no_image_of_a_version() {
    let (layer, _) = image("one", RootRole::OverlayLower);
    let (root, chain) = image("top", upper(&[&layer], None));
    let blobs = root.document().blobs.clone();
    let checkpoint = manifest(ArtifactKind::Snapshot, blobs.clone());
    let refused = why(VersionImages::check(
        checkpoint,
        chain.bytes(),
        vec![layer.clone()],
    ));
    assert!(refused.contains("snapshot"), "{refused}");
    let toolkit = manifest(ArtifactKind::Toolkit, blobs);
    let refused = why(VersionImages::check(root, chain.bytes(), vec![toolkit]));
    assert!(refused.contains("toolkit"), "{refused}");
}
