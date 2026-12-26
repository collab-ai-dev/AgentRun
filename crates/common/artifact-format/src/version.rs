//! The images of a template version, checked together before the version is written.
//!
//! A version never changes, so one whose root no node boots would stay a version whose every
//! create fails. What a create and its placement need of the disk is read from the documents, and
//! never taken from whoever registers the version.

use std::collections::BTreeMap;

use agentrun_identity::{ContentDigest, ObjectDigest};

use crate::disk_chain::DiskChainDocument;
use crate::error::{Result, invalid};
use crate::frozen::Frozen;
use crate::manifest::{ArtifactKind, Blob, Manifest};
use crate::roles::{FilesystemProfile, RootRole, Runtime};

const WHAT: &str = "a template version";

/// The block size of the drives that a root and its layers are attached as. A guest mounts no
/// filesystem of smaller blocks on them, and none of blocks larger than its page.
const DRIVE_BLOCK: u32 = 4096;

/// The blob of a root image's manifest that is its disk chain document.
pub const CHAIN_BLOB: &str = "chain";

/// A template version's images, which belong together and make a root that boots.
#[derive(Clone, Debug)]
pub struct VersionImages {
    root: Frozen<Manifest>,
    chain: Frozen<DiskChainDocument>,
    lowers: Vec<Frozen<Manifest>>,
}

impl VersionImages {
    /// Checks the images of a version: `root`, the manifest of its root image; `chain`, the bytes
    /// of the disk chain document that manifest names; `lowers`, the manifests of the images the
    /// document names, in any order.
    ///
    /// The root is an overlay over its layers, or a whole disk that brings its own firmware. A
    /// layer that is missing, and one that nothing names, are refused by their digests.
    pub fn check(
        root: Frozen<Manifest>,
        chain: &[u8],
        lowers: Vec<Frozen<Manifest>>,
    ) -> Result<Self> {
        let is_image = |manifest: &Frozen<Manifest>, which: &str| {
            let kind = manifest.document().kind;
            match kind {
                ArtifactKind::Rootfs => Ok(()),
                _ => invalid(WHAT, format!("{which} of kind {kind}, not a disk image")),
            }
        };
        is_image(&root, "a manifest")?;
        let named = root
            .document()
            .blobs
            .iter()
            .find(|blob| blob.name == CHAIN_BLOB);
        let Some(named) = named else {
            return invalid(WHAT, "a manifest that names no disk chain document");
        };
        if ObjectDigest::of_bytes(chain) != named.digest {
            return invalid(
                WHAT,
                format!(
                    "a disk chain document that is not the {} its manifest names",
                    named.digest
                ),
            );
        }
        let chain = DiskChainDocument::decode(chain)?;

        let mut given = BTreeMap::new();
        for lower in lowers {
            is_image(&lower, "a layer's manifest")?;
            let digest = lower.digest();
            if given.insert(digest, lower).is_some() {
                return invalid(WHAT, format!("the layer {digest} given twice"));
            }
        }
        let names: Vec<ContentDigest> = match &chain.document().root {
            // In the order in which a node attaches them.
            RootRole::OverlayUpper {
                layers, metadata, ..
            } => metadata.iter().chain(layers).copied().collect(),
            RootRole::WholeDisk { .. } => Vec::new(),
            other => {
                return invalid(
                    WHAT,
                    format!(
                        "a root of the role {}, not an overlay's upper or a whole disk",
                        other.kind()
                    ),
                );
            }
        };
        if let FilesystemProfile::Ext4 { block_size, .. }
        | FilesystemProfile::Erofs { block_size, .. } = chain.document().filesystem
            && block_size != DRIVE_BLOCK
        {
            return invalid(
                WHAT,
                format!("a filesystem of {block_size}-byte blocks, not of {DRIVE_BLOCK}"),
            );
        }
        let mut lowers = Vec::with_capacity(names.len());
        for name in names {
            match given.remove(&name) {
                Some(lower) => lowers.push(lower),
                None => {
                    return invalid(WHAT, format!("no manifest of the layer {name} it names"));
                }
            }
        }
        if let Some(stray) = given.keys().next() {
            return invalid(WHAT, format!("the layer {stray}, which its root names not"));
        }
        Ok(VersionImages {
            root,
            chain,
            lowers,
        })
    }

    /// The digest of the version's manifest.
    pub fn digest(&self) -> ContentDigest {
        self.root.digest()
    }

    /// What its guest needs of its host; none for a Linux guest that boots its node's kernel.
    pub fn runtime(&self) -> Option<&Runtime> {
        match &self.chain.document().root {
            RootRole::OverlayUpper { runtime, .. } => runtime.as_ref(),
            RootRole::WholeDisk { runtime } => Some(runtime),
            _ => None,
        }
    }

    /// The size of its root disk in bytes.
    pub fn virtual_size(&self) -> u64 {
        self.chain.document().virtual_size
    }

    /// The digest of its root's disk chain document.
    pub fn chain(&self) -> ObjectDigest {
        ObjectDigest::of_bytes(self.chain.bytes())
    }

    /// The images its root is over, in the order in which a node attaches them: the image of
    /// metadata, where it has one, then the layers.
    pub fn lowers(&self) -> &[Frozen<Manifest>] {
        &self.lowers
    }

    /// The blobs of its images. Two images may name one object.
    pub fn blobs(&self) -> impl Iterator<Item = &Blob> {
        std::iter::once(&self.root)
            .chain(&self.lowers)
            .flat_map(|manifest| manifest.document().blobs.iter())
    }

    /// Every object a node reads of the version, each once, in the order of their digests.
    pub fn objects(&self) -> Vec<ObjectDigest> {
        let mut objects: Vec<ObjectDigest> = self.blobs().map(|blob| blob.digest).collect();
        objects.sort_unstable();
        objects.dedup();
        objects
    }
}

#[cfg(test)]
#[path = "version.test.rs"]
mod tests;
