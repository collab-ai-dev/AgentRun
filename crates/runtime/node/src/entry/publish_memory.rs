//! A version published with its source's memory, whose one startup checkpoint is a capture of the
//! running sandbox itself.
//!
//! The guest in that checkpoint has the images of the source version mounted, and no other image
//! can take their place under its memory. The version therefore names those images and the
//! source's writable disk, object for object, under copies that the source already has: nothing is
//! cut, encoded, built or uploaded. What the guest wrote is in the checkpoint, which carries its
//! disk of the same moment as its memory. Such a version is never booted, so no start reads its
//! writable disk without the checkpoint.

use agentrun_artifact_format::{
    ArtifactKind, Blob, CHAIN_BLOB, DiskChainDocument, Manifest, RootRole, VersionImages,
};
use agentrun_identity::{ArtifactId, ObjectDigest};
use agentrun_image_builder::DISK_CHAIN_MEDIA_TYPE;
use agentrun_internal_api::models as internal;
use agentrun_vmm_driver::Driver;
use agentrun_vmm_ir::VmDescription;

use crate::engine::Core;
use crate::entry::disk_pause::vm_description;
use crate::entry::publish_template::TemplateOrder;
use crate::entry::registered::RegisteredRoot;
use crate::error::{EngineError, Result};

fn unavailable(what: impl Into<String>) -> EngineError {
    EngineError::ArtifactUnavailable {
        what: what.into(),
        location: snafu::location!(),
    }
}

fn unread(what: &'static str) -> impl Fn(agentrun_artifact_format::FormatError) -> EngineError {
    move |error| unavailable(format!("{what} of the source version: {error}"))
}

/// The version of `order`, over the images that its running source has mounted.
pub(super) fn version_of_source<D: Driver + 'static>(
    core: &Core<D>,
    order: &TemplateOrder,
) -> Result<internal::NodeTemplatePublished> {
    let sandbox = order.sandbox;
    let running = core
        .live
        .with(&sandbox, |live| vm_description(core, &live.vm))
        .ok_or_else(|| {
            EngineError::recovering(format!("sandbox {sandbox}: the node does not hold its VM"))
        })??;
    check_mounted(&running, &order.source)?;
    let source = &order.source.template;
    let root = root_manifest(order.version, &order.source.root)?;
    let lowers = (source.lower_manifests.iter())
        .map(|lower| Manifest::from_json(lower).map_err(unread("a layer's manifest")))
        .collect::<Result<Vec<_>>>()?;
    let manifest = object_of(root.bytes())?;
    let version =
        VersionImages::check(root, &order.source.root, lowers).map_err(unread("the images"))?;
    let copy_of = |object: &ObjectDigest| {
        let name = object.to_string();
        source.copies.get(&name).cloned().ok_or_else(|| {
            unavailable(format!(
                "the source names object {name}, whose copy its reference does not bind"
            ))
        })
    };
    let copies = (version.objects().iter())
        .map(|object| {
            Ok(internal::ObjectCopyRef {
                name: object.to_string(),
                copy: copy_of(object)?,
                new: Some(false),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let lower_manifests = (version.lowers().iter())
        .map(|lower| object_of(lower.bytes()))
        .collect::<Result<Vec<_>>>()?;
    let chain = version.chain();
    Ok(internal::NodeTemplatePublished {
        manifest_digest: version.digest().to_string(),
        manifest,
        images: images_of(&order.source.root, &version)?,
        lower_manifests,
        tools_drive_digest: (source.tools.as_ref()).map(|tools| tools.file.digest.to_string()),
        copies,
        durable_location: format!(
            "origin://{}/objects/{chain}.{}",
            order.origin,
            copy_of(&chain)?
        ),
        virtual_size: version.virtual_size(),
        startup: None,
        source_disk_swept: None,
    })
}

/// Refuses a source whose VM runs over other images than the version's: a node that starts the
/// version holds its images, and would refuse the checkpoint at its first start.
fn check_mounted(running: &VmDescription, source: &RegisteredRoot) -> Result<()> {
    let Some(overlay) = &running.spec().overlay else {
        return Err(EngineError::Unsupported {
            what: "a publication of a sandbox whose root is no overlay root".to_owned(),
            location: snafu::location!(),
        });
    };
    let named = (source.images.iter())
        .map(|bytes| {
            let document = DiskChainDocument::decode(bytes).map_err(unread("an image's chain"))?;
            Ok(document.document().subject)
        })
        .collect::<Result<Vec<_>>>()?;
    let mounted: Vec<_> = (overlay.images.iter()).map(|image| image.digest).collect();
    if mounted == named {
        return Ok(());
    }
    let listed = |images: &[ObjectDigest]| {
        let images: Vec<_> = images.iter().map(ObjectDigest::to_string).collect();
        images.join(", ")
    };
    Err(EngineError::invalid(format!(
        "the sandbox runs over the images {}, and version {} is of {}",
        listed(&mounted),
        source.template.artifact,
        listed(&named)
    )))
}

/// The manifest of the version's root, whose disk is the chain document `chain`.
fn root_manifest(
    version: ArtifactId,
    chain: &[u8],
) -> Result<agentrun_artifact_format::Frozen<Manifest>> {
    let document = DiskChainDocument::decode(chain).map_err(unread("the root's chain"))?;
    let mut blobs = vec![Blob {
        name: CHAIN_BLOB.to_owned(),
        digest: ObjectDigest::of_bytes(chain),
        size: chain.len() as u64,
        media_type: DISK_CHAIN_MEDIA_TYPE.to_owned(),
    }];
    for (index, layer) in document.document().lowers.iter().enumerate() {
        let digest = layer.name.content().ok_or_else(|| {
            unavailable(format!(
                "layer {index} of the source's writable disk is not named by its content"
            ))
        })?;
        blobs.push(Blob {
            name: format!("layers/{index}"),
            digest,
            size: layer.encoded_size,
            media_type: layer.media_type.clone(),
        });
    }
    Manifest {
        artifact_id: version,
        kind: ArtifactKind::Rootfs,
        parent: None,
        blobs,
    }
    .freeze()
    .map_err(unread("the root"))
}

/// The version's images in attach order, the writable disk last. Each keeps its source's objects,
/// written under whatever that publication asked: none states a compression.
fn images_of(chain: &[u8], version: &VersionImages) -> Result<Vec<internal::PublishedImage>> {
    let document = DiskChainDocument::decode(chain).map_err(unread("the root's chain"))?;
    let metadata = matches!(
        &document.document().root,
        RootRole::OverlayUpper {
            metadata: Some(_),
            ..
        }
    );
    let image = |role, digest: String, filesystem| internal::PublishedImage {
        role,
        manifest_digest: digest,
        filesystem,
        object_compression: None,
    };
    let mut images: Vec<_> = (version.lowers().iter().enumerate())
        .map(|(index, lower)| {
            let role = if metadata && index == 0 {
                internal::PublishedImageRole::Metadata
            } else {
                internal::PublishedImageRole::Lower
            };
            let digest = lower.digest().to_string();
            image(role, digest, internal::TemplateFilesystem::Erofs)
        })
        .collect();
    images.push(image(
        internal::PublishedImageRole::Upper,
        version.digest().to_string(),
        internal::TemplateFilesystem::Ext4,
    ));
    Ok(images)
}

/// The JSON object that the canonical `bytes` of a manifest are.
fn object_of<M: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<M> {
    serde_json::from_slice(bytes).map_err(|error| EngineError::Record {
        what: "an image's manifest",
        error,
        location: snafu::location!(),
    })
}
