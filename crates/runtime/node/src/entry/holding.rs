//! What the node holds of a template, as its holdings state it.
//!
//! - **The root.** A registered template's root and each image of its overlay stand on files of the
//!   decoded store, named by their assembly. Each is *realized* where that file is there, and
//!   *encoded* where the node was told its chain and the remote plane's stores hold each of the
//!   chain's layers whole. The root's *head* is held where a start reads its first bytes without
//!   the origin: each image is encoded or realized, its document carries its bootstrap inline,
//!   or the head job of a template held at its head warmed it within the span it counts as held.
//!   A root that stands on any file outside the decoded store (one assembled from a local
//!   directory) holds nothing.
//! - **Its shape** is what never changes of one root: each image's assembly, its layers and whether
//!   its bootstrap is inline, read from the chain documents the node was told. A shape every image
//!   of which has its chain is complete and may be kept for the template's life.
//! - **A startup checkpoint** laid out here holds its flat disk where it has no disk chain to lay
//!   out, its flat memory where it has no memory chain or the chain is decoded here, and is
//!   *warmed* where what its level fills ahead of a start is held: at `hot` each hot entry it wants
//!   in the ledger, at `full` each of its chains whole. One at `head` or `disk` is not warmed.

use std::path::Path;

use agentrun_artifact_format::DiskChainDocument;
use agentrun_vmm_driver::Driver;
use agentrun_vmm_ir::{Root, RootBacking, VmSpec};

use crate::engine::Engine;
use crate::subsystems::chain_documents;

/// One image of a template's root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootImage {
    /// Its assembly: the decoded store names its file by it.
    pub assembly: [u8; 32],
    /// Its chain's layers, by store name and size; none where the node was not told its chain.
    pub layers: Option<Vec<(String, u64)>>,
    /// Its document carries every bootstrap extent inline.
    pub inline_bootstrap: bool,
}

impl RootImage {
    /// The image of `assembly` whose chain the node was told as `document`, where it was.
    pub fn of(assembly: [u8; 32], document: Option<&DiskChainDocument>) -> Self {
        RootImage {
            assembly,
            layers: document.map(|document| {
                document
                    .lowers
                    .iter()
                    .map(|layer| (layer.name.to_string(), layer.encoded_size))
                    .collect()
            }),
            inline_bootstrap: document.is_some_and(|document| {
                document
                    .bootstrap
                    .iter()
                    .all(|extent| extent.bytes.is_some())
            }),
        }
    }
}

/// The images of a template's root: the root first, then its overlay's images in attach order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RootShape {
    /// The images.
    pub images: Vec<RootImage>,
}

impl RootShape {
    /// Whether the node was told every image's chain: the shape is then the root's for good.
    pub fn complete(&self) -> bool {
        self.images.iter().all(|image| image.layers.is_some())
    }
}

/// What the node holds of a template's root now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RootHolding {
    /// Every image's head is held: the image is encoded or realized, carries its bootstrap
    /// inline, or its head job is held.
    pub head: bool,
    /// The remote plane's stores hold every layer of every image whole.
    pub encoded: bool,
    /// The decoded store holds every image.
    pub realized: bool,
}

/// What the node holds of one startup checkpoint laid out here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StartupHolding {
    /// What its level fills ahead of a start is held.
    pub warmed: bool,
    /// It has no disk chain to lay out.
    pub flat_disk: bool,
    /// It has no memory chain, or the chain is decoded here.
    pub flat_memory: bool,
}

/// The files a root stands on: the root's own, then its overlay's images; none where one is not a
/// file.
fn root_files(spec: &VmSpec) -> Option<Vec<&Path>> {
    let root = match &spec.root {
        Root::Block {
            backing: RootBacking::LocalChain { writer, .. },
            ..
        } => writer.as_path(),
        Root::Block {
            backing: RootBacking::Image { image },
            ..
        }
        | Root::Pmem { image } => image.path.as_path(),
        Root::Block {
            backing: RootBacking::DeviceUnderWriter { .. },
            ..
        } => return None,
    };
    let mut files = vec![root];
    if let Some(overlay) = &spec.overlay {
        files.extend(overlay.images.iter().map(|image| image.path.as_path()));
    }
    Some(files)
}

/// Whether one of `dirs` holds the object `name` of `size` bytes whole.
fn held_whole(dirs: &[std::path::PathBuf], name: &str, size: u64) -> bool {
    dirs.iter().any(|dir| {
        std::fs::symlink_metadata(dir.join(name))
            .is_ok_and(|meta| meta.is_file() && meta.len() == size)
    })
}

impl<D: Driver + 'static> Engine<D> {
    /// The shape of the root `spec` stands on; none where it stands on a file outside the decoded
    /// store.
    pub fn root_shape(&self, spec: &VmSpec) -> Option<RootShape> {
        let data_dir = &self.core.settings.data_dir;
        let images = root_files(spec)?
            .into_iter()
            .map(|file| {
                let assembly = chain_documents::decoded_assembly(file)?;
                let document = chain_documents::told(data_dir, &assembly);
                Some(RootImage::of(assembly, document.as_deref()))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(RootShape { images })
    }

    /// What the node holds now of the root `shape` names.
    pub fn root_holding(&self, shape: &RootShape) -> RootHolding {
        if shape.images.is_empty() {
            return RootHolding::default();
        }
        let data_dir = &self.core.settings.data_dir;
        let image_realized = |image: &RootImage| {
            std::fs::symlink_metadata(chain_documents::decoded_image(data_dir, &image.assembly))
                .is_ok_and(|meta| meta.is_file())
        };
        let dirs = self.core.chain_object_dirs();
        let image_encoded = |image: &RootImage| {
            image.layers.as_ref().is_some_and(|layers| {
                layers
                    .iter()
                    .all(|(name, size)| held_whole(&dirs, name, *size))
            })
        };
        let realized = shape.images.iter().all(image_realized);
        let encoded = shape.images.iter().all(image_encoded);
        // Each image's head: carried inline, or held decoded, encoded, or by its head job.
        let head = shape.images.iter().all(|image| {
            image.inline_bootstrap
                || image_realized(image)
                || image_encoded(image)
                || self.image_head_held(&image.assembly)
        });
        RootHolding {
            head,
            encoded,
            realized,
        }
    }
}

#[cfg(test)]
#[path = "holding.test.rs"]
mod tests;
