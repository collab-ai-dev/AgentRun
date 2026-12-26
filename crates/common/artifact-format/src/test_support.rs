//! Images for the tests of the crates that check or keep them: documents and manifests that decode,
//! over objects that nobody stored.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{ArtifactId, ObjectDigest};

use crate::disk_chain::{BootstrapExtent, DiskChainDocument, DiskLayer};
use crate::frozen::Frozen;
use crate::manifest::{ArtifactKind, Blob, Manifest};
use crate::names::{Extent, ObjectName};
use crate::roles::{
    Architecture, Boot, FilesystemProfile, Firmware, Os, Platform, RootRole, Runtime,
    SectorGeometry,
};

/// A manifest's blob.
pub fn blob(name: &str, digest: ObjectDigest, size: u64) -> Blob {
    Blob {
        name: name.to_owned(),
        digest,
        size,
        media_type: "application/octet-stream".to_owned(),
    }
}

/// A manifest of `blobs`.
pub fn manifest(kind: ArtifactKind, blobs: Vec<Blob>) -> Frozen<Manifest> {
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
pub fn image(seed: &str, root: RootRole) -> (Frozen<Manifest>, Frozen<DiskChainDocument>) {
    image_of(ObjectDigest::of_bytes(seed.as_bytes()), 1 << 22, root)
}

/// An image of one layer of `size` bytes, 8 KiB at least.
pub fn image_of(
    content: ObjectDigest,
    size: u64,
    root: RootRole,
) -> (Frozen<Manifest>, Frozen<DiskChainDocument>) {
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
            encoded_size: size,
            payload: Extent {
                offset: 512,
                length: 1024,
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
        blob("layers/0", content, size),
    ];
    (manifest(ArtifactKind::Rootfs, blobs), chain)
}

/// The images of one template version: an overlay's upper over one layer.
#[derive(Clone, Debug)]
pub struct Overlay {
    /// The upper's manifest: the version's.
    pub root: Frozen<Manifest>,
    /// The upper's disk chain document.
    pub chain: Frozen<DiskChainDocument>,
    /// The layer's manifest.
    pub layer: Frozen<Manifest>,
}

/// A version whose content `seed` names.
pub fn overlay(seed: &str) -> Overlay {
    let (layer, _) = image(&format!("{seed}-layer"), RootRole::OverlayLower);
    let (root, chain) = image(
        seed,
        RootRole::OverlayUpper {
            layers: vec![layer.digest()],
            metadata: None,
            direct: Vec::new(),
            runtime: None,
        },
    );
    Overlay { root, chain, layer }
}

/// A frozen document as a JSON body carries it.
pub fn json<T>(document: &Frozen<T>) -> serde_json::Value {
    serde_json::from_slice(document.bytes()).unwrap()
}

/// The runtime of a guest that brings its own firmware, and so has one shape.
pub fn windows() -> Runtime {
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
