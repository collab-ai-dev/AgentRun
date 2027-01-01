//! A template published from a running sandbox (`publish-template`): the sandbox's disk cut
//! with its filesystems frozen, what it wrote over its overlay root encoded as the next
//! version's layer, the version's images built and uploaded to the durable origin.
//!
//! - **The frozen cut**, under the sandbox lock: the node writes a cut row that records the
//!   obligation to resume and thaw this guest, has the agent freeze the guest's filesystems,
//!   pauses the vCPUs, seals the root's writer and switches the guest to a new one, resumes the
//!   vCPUs and thaws the guest, then discharges the row. A freeze that fails thaws what froze,
//!   drops the row and refuses the publication; a crash between the row and its discharge is
//!   mended by the next start, which resumes and thaws the guest before it serves. Nothing of
//!   the journal, the encode or the upload runs inside the freeze. Every backend that cuts a
//!   running root (Firecracker, Cloud Hypervisor, the simulated one) takes it.
//! - **The pin**: the cut's chain is linked under `pins/publish-<operation>/` of the node's delta
//!   root with its base retained, so the encode reads it whole whatever the sandbox does next.
//!   A root served from a device is read through the realization the decoded store holds of the
//!   device's chain, retained as a file base; else through the device itself, which the pin
//!   keeps by a link of its descriptor while the remote process serves it. The publication
//!   drops the pin once it has read the cut; the pin stands over a restart until then.
//! - **The encode**: the confined child reads the pinned chain and the version's layers and
//!   writes the layer's tar stream and the direct subtrees' stream.
//! - **The images**: the next layer (or the top layer folded with the change over a version of
//!   four), the image of metadata over every layer, checked against them, and the writable disk
//!   built from the direct stream, each encoded as a remote image and uploaded under a copy of
//!   its own, each before what names it. While one image is uploaded the next is encoded, and the
//!   writable disk, which names the others, is uploaded once all of them are stored. A layer the
//!   version keeps keeps its manifest and copy.
//!
//! A publication runs on a thread of the control process, which nothing but its caller starts;
//! its outcome is journaled as a `template_publish` operation of the source sandbox. What it has
//! done stands on the disk beside its files ([`super::publish_work`]): asked again after a
//! restart, it goes on behind its last whole step, with no second cut and no second copy of an
//! object. At most [`PUBLICATIONS_AT_ONCE`] run at once: the interface that starts them keeps the
//! count.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use agentrun_artifact_format::{DiskChainDocument, Manifest, RootRole};
use agentrun_chains::{DataDirectory, DiskChain, Pin};
use agentrun_cow::delta::ParentKind;
use agentrun_error::{BoxError, Disposition};
use agentrun_identity::{ArtifactId, ExecutionGeneration, OperationId, SandboxId, Uuid};
use agentrun_image_builder::{
    ContentStore, EncodeOptions, EncodedImage, ImageRole, NextLayer, NextVersion,
    ObjectCompression, Recipe, RemoteImage, StoredObject,
};
use agentrun_internal_api::models as internal;
use agentrun_node_store::{BodyCodec, RootfsCutRow, WriterUse};
use agentrun_vmm_driver::{Driver, RootCut};
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::{
    Access, Core, Engine, ErrorRecord, ObjectRead, OperationRequest, OriginRead, SandboxGuard,
    applied, begin, failed,
};
use crate::entry::publish_work::{Copies, MadeCut, Work, pin_name};
use crate::entry::registered::{RegisteredRoot, decoded_path, held_path};
use crate::entry::rootfs_cut::read_descriptor;
use crate::entry::{Command, Mutation, check_accepts, check_run, decoded, live_row, pull};
use crate::error::{ChainSnafu, EngineError, Result, StoreSnafu, SubsystemSnafu};
use crate::kp;
use crate::subsystems::{GuestTarget, chain_documents};
use snafu::IntoError;

/// The table a cut's record is encoded for.
pub(crate) const CUTS: &str = "rootfs_cuts";

/// A cut row's phase while the node owes its guest a resume and a thaw.
pub(crate) const GUEST_PENDING: &str = "guest_pending";

/// The kind of cut a publication writes.
const CUT_KIND: &str = "template_publish";

/// The publications a node runs at once; one more is refused, retryable.
pub const PUBLICATIONS_AT_ONCE: usize = 2;

/// The longest the guest takes to freeze its filesystems: the freeze writes back every dirty
/// page of each filesystem first.
const FREEZE_BOUND: Duration = Duration::from_secs(30);

/// The bound of a thaw.
const THAW_BOUND: Duration = Duration::from_secs(5);

/// The stream of the version's next layer, in the publication's directory.
const LAYER: &str = "layer.tar";

/// The stream of the direct subtrees.
const DIRECT: &str = "direct.tar";

/// The bytes of a ZFile block of the uploaded images.
const ZFILE_BLOCK_KIB: u32 = 16;

/// What a cut row records: the guest the node owes a resume and a thaw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CutRecord {
    /// What cut it.
    pub kind: String,
    /// The VMM of the guest.
    pub backend_id: String,
    /// The row's execution generation of the run.
    pub generation: u64,
}

/// What the confined child reads: the cut's chain and base, and the version's images.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerPlan {
    /// The cut.
    pub disk: CutDisk,
    /// The EROFS image that the guest mounts under its overlay: the image of metadata over the
    /// version's layers, or the only layer.
    pub lower: PathBuf,
    /// The layers under the image of metadata, the base first, as its device table has them.
    pub devices: Vec<PathBuf>,
    /// The most entries of both streams.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_entries: Option<u64>,
}

/// A disk cut a plan names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CutDisk {
    /// The chain directory.
    pub dir: PathBuf,
    /// The newest sealed delta of the cut; none reads the base alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// The image under the chain.
    pub base: PathBuf,
}

/// What the confined child reports of an encode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerReport {
    /// The layer's entries.
    pub layer_entries: u64,
    /// Its whiteouts.
    pub whiteouts: u64,
    /// Its opaque directories.
    pub opaque_dirs: u64,
    /// Its files whose data came from the version.
    pub metacopies: u64,
    /// The bytes of file data of the layer.
    pub layer_bytes: u64,
    /// The entries of the direct subtrees' stream.
    pub direct_entries: u64,
    /// The sockets left out of both streams.
    pub sockets: u64,
}

/// What a publication's disk work asks of its host: the confined child, the writable disk's
/// builder and the durable origin.
pub trait PublishTools: Send + Sync {
    /// Whether these tools can build a version's writable disk on this host, proven with files
    /// under `dir`. Asked before the guest is frozen: a host that cannot is the publication's
    /// refusal, and costs the guest nothing. Tools that need no proof answer yes.
    fn check_disk_builder(&self, _dir: &Path) -> std::result::Result<(), BoxError> {
        Ok(())
    }

    /// Encodes the cut `plan` names: the layer's tar stream at `out` and the direct subtrees'
    /// stream at `direct_out`, both new files, before `deadline`.
    fn encode_layer(
        &self,
        plan: &LayerPlan,
        out: &Path,
        direct_out: &Path,
        deadline: Instant,
    ) -> std::result::Result<LayerReport, BoxError>;

    /// Builds a writable disk of `size` bytes at `out` (a new file) from the direct stream at
    /// `stream`, its filesystem UUID `uuid` and its times `time`.
    fn build_disk(
        &self,
        stream: &Path,
        out: &Path,
        size: u64,
        uuid: &[u8; 16],
        time: i64,
    ) -> std::result::Result<(), BoxError>;

    /// Stores the file at `path`, `size` bytes, in the durable origin as the physical copy that
    /// `key` names, within `bound`. What uploads it checks it against a content name.
    fn store(
        &self,
        key: &str,
        path: &Path,
        size: u64,
        bound: Duration,
    ) -> std::result::Result<(), BoxError>;
}

/// A publication the node is asked for.
#[derive(Clone, Debug)]
pub struct TemplateOrder {
    /// The sandbox published.
    pub sandbox: SandboxId,
    /// The operation and its digest.
    pub mutation: Mutation,
    /// The durable origin the images are uploaded to: the source version's.
    pub origin: String,
    /// How each image's layer object is stored.
    pub compression: internal::ObjectCompression,
    /// The version's artifact, which its manifests name.
    pub version: ArtifactId,
    /// The version the sandbox booted: its documents and what its reference names.
    pub source: RegisteredRoot,
    /// The version's startup checkpoint is a capture of the sandbox itself, with its memory: the
    /// version is of the images the sandbox runs over, and the caller captures it next.
    pub source_memory: bool,
    /// When the publication gives up.
    pub deadline: Instant,
}

/// A cut held for a publication: what the encode reads of its pinned chain. The pin is the
/// publication's work's to let go.
#[derive(Debug)]
struct PinnedCut {
    made: MadeCut,
    /// The chain of the served device the encode reads, which may outlive the sandbox it was cut
    /// from.
    reading: Option<OriginRead>,
    /// That device, kept so long too.
    _device: Option<crate::subsystems::KeptDevice>,
}

/// The source version's root, as its documents name it.
struct SourceRoot {
    layers: Vec<agentrun_identity::ContentDigest>,
    direct: Vec<String>,
    runtime: Option<agentrun_artifact_format::Runtime>,
    layer_paths: Vec<PathBuf>,
    /// The image of metadata over the layers.
    metadata_path: Option<PathBuf>,
    virtual_size: u64,
}

impl SourceRoot {
    /// The image the guest mounts, and the devices of it.
    fn mounted(&self) -> Result<(PathBuf, Vec<PathBuf>)> {
        match (&self.metadata_path, self.layer_paths.as_slice()) {
            (Some(metadata), layers) => Ok((metadata.clone(), layers.to_vec())),
            (None, [only]) => Ok((only.clone(), Vec::new())),
            (None, _) => Err(unavailable(
                "the source's documents name no image of metadata over its layers",
            )),
        }
    }
}

fn unsupported(what: impl Into<String>) -> EngineError {
    EngineError::Unsupported {
        what: what.into(),
        location: snafu::location!(),
    }
}

fn unavailable(what: impl Into<String>) -> EngineError {
    EngineError::ArtifactUnavailable {
        what: what.into(),
        location: snafu::location!(),
    }
}

fn io<'a>(what: &'static str, path: &'a Path) -> impl FnOnce(std::io::Error) -> EngineError + 'a {
    move |error| EngineError::Io {
        what,
        path: path.to_path_buf(),
        error,
        location: snafu::location!(),
    }
}

fn builder(what: &'static str) -> impl FnOnce(agentrun_image_builder::BuildError) -> EngineError {
    move |error| {
        SubsystemSnafu {
            subsystem: "image builder",
            what,
        }
        .into_error(BoxError::new(error))
    }
}

fn tooling(what: &'static str) -> impl FnOnce(BoxError) -> EngineError {
    move |error| {
        SubsystemSnafu {
            subsystem: "publication's tools",
            what,
        }
        .into_error(error)
    }
}

fn decode_document(bytes: &[u8]) -> Result<DiskChainDocument> {
    DiskChainDocument::decode(bytes)
        .map(|frozen| frozen.into_parts().0)
        .map_err(|error| unavailable(format!("a source chain document does not decode: {error}")))
}

/// Whether the sandbox of `record` booted the version `source` names: its row names the
/// version's artifact, or the template identity it froze at its create has the version's root.
/// A node-configured template is named by its own name on its node, so a sandbox of one names
/// no artifact: the root it booted is what says which version it is.
fn booted(record: &agentrun_node_store::SandboxRecord, source: &RegisteredRoot) -> bool {
    if record.start.template_version.as_deref() == Some(source.template.artifact.as_str()) {
        return true;
    }
    let root = source.template.manifest.to_string();
    record
        .template_identity
        .as_ref()
        .and_then(|identity| identity.value().get("root"))
        .and_then(serde_json::Value::as_str)
        == Some(root.as_str())
}

/// The source's root as its documents name it, and where one of the data directories `shards`
/// holds each layer decoded.
fn source_root(shards: &[PathBuf], source: &RegisteredRoot) -> Result<SourceRoot> {
    let root = decode_document(&source.root)?;
    let RootRole::OverlayUpper {
        layers,
        metadata,
        direct,
        runtime,
    } = &root.root
    else {
        return Err(unsupported(format!(
            "a publication of a sandbox whose root is a `{}`, not an overlay root",
            root.root.kind()
        )));
    };
    // The reference's images come in attach order: the image of metadata first, then each
    // layer, base first.
    let skip = usize::from(metadata.is_some());
    if source.images.len() != skip + layers.len() {
        return Err(unavailable(
            "the source's documents do not name each of its images",
        ));
    }
    let mut paths = Vec::with_capacity(source.images.len());
    for bytes in &source.images {
        let document = decode_document(bytes)?;
        let path = held_path(shards, &document).ok_or_else(|| {
            unavailable(format!(
                "the source's image {} is not decoded on this node",
                document.subject
            ))
        })?;
        paths.push(path);
    }
    let layer_paths = paths.split_off(skip);
    Ok(SourceRoot {
        layers: layers.clone(),
        direct: direct.clone(),
        runtime: *runtime,
        layer_paths,
        metadata_path: paths.pop(),
        virtual_size: root.virtual_size,
    })
}

impl<D: Driver + 'static> Engine<D> {
    /// Publishes the running sandbox `order` names as a template version's images: the frozen
    /// cut, the encode of its change, the images built and uploaded; for a version with its
    /// source's memory, the images that the sandbox runs over, and no cut. Answers the version as
    /// the cell registers it, with no startup checkpoint. Asked again after a restart of the node,
    /// it goes on where it stopped. The outcome is journaled by [`Engine::record_publication`].
    pub fn publish_template(
        &self,
        order: &TemplateOrder,
        tools: &dyn PublishTools,
    ) -> Result<internal::NodeTemplatePublished> {
        let core = &self.core;
        core.check_alive()?;
        core.admit_operation(agentrun_artifact_format::GuestOperation::DiskSnapshot)?;
        if order.source_memory {
            self.check_publishable(order)?;
            return crate::entry::publish_memory::version_of_source(core, order);
        }
        // What an earlier process left of the publication was checked before its cut, and the
        // sandbox may have ended since.
        let mut work = Work::take(core, order, || Ok(self.check_publishable(order)?.size))?;
        let published = self.publish_images(order, tools, &mut work);
        if published.is_err() {
            work.end(core);
        }
        published
    }

    /// Refuses a publication of what its sandbox is not, or may not publish; answers the
    /// sandbox's record.
    fn check_publishable(
        &self,
        order: &TemplateOrder,
    ) -> Result<agentrun_node_store::SandboxRecord> {
        let core = &self.core;
        let sandbox = order.sandbox;
        let entry = live_row(core, sandbox)?;
        check_accepts(core, &entry, Command::Snapshot)?;
        check_run(&entry, order.mutation.run)?;
        if !booted(&entry.record, &order.source) {
            return Err(EngineError::invalid(format!(
                "sandbox {sandbox} did not boot version {}",
                order.source.template.artifact
            )));
        }
        if order.origin != order.source.template.origin {
            return Err(EngineError::invalid(format!(
                "origin {} does not hold the source version, which is published to {}",
                order.origin, order.source.template.origin
            )));
        }
        if entry.record.toolkits.is_some() || entry.record.exports.is_some() {
            return Err(EngineError::invalid(
                "a sandbox with a toolkit mount or an export path publishes no template",
            ));
        }
        // A checkpoint with the source's memory carries its disks: a scratch disk would hand
        // the publisher's files to every reader of the version.
        if order.source_memory
            && crate::entry::slots::mounts_of(&entry).is_some_and(|mounts| {
                mounts
                    .mounts
                    .iter()
                    .any(|mount| mount.kind() == agentrun_mounts::SourceKind::Ephemeral)
            })
        {
            return Err(unsupported(
                "a publication with its source's memory of a sandbox with a scratch disk",
            ));
        }
        Ok(entry.record.clone())
    }

    /// The steps of a publication from the last one that `work` has whole.
    fn publish_images(
        &self,
        order: &TemplateOrder,
        tools: &dyn PublishTools,
        work: &mut Work,
    ) -> Result<internal::NodeTemplatePublished> {
        let core = &self.core;
        let operation = order.mutation.operation_id;
        if let Some(published) = &work.done.published {
            return Ok(published.clone());
        }
        // A sandbox restored over served images may run on a node that holds none of them. They
        // are read while its guest runs, before anything is cut.
        let data_dir = &core.settings.data_dir;
        let shards = core.settings.shard_dirs();
        pull::hold_registered_images(core, &shards, &order.source, order.deadline)?;
        let source = source_root(&shards, &order.source)?;
        let compression = ObjectCompression::parse(&order.compression.to_string(), ZFILE_BLOCK_KIB)
            .map_err(builder("read the object compression"))?;
        tools.check_disk_builder(work.dir()).map_err(|error| {
            unsupported(format!(
                "a template publication on this node, which cannot build the version's writable disk: {error}"
            ))
        })?;
        let (layer, direct) = (work.dir().join(LAYER), work.dir().join(DIRECT));
        let size = match work.done.streams_of {
            Some(size) => size,
            None => self.encode_change(order, tools, work, &source)?,
        };
        // The streams hold all that the version takes of the cut.
        if let Err(error) = work.release_pin(core) {
            tracing::warn!(%operation, %error, "a publication's pin stays until the publication ends");
        }
        let version = order.version.to_string();
        let images = work.fresh_dir("images")?;
        let mut store = ContentStore::create(&work.fresh_file("spill")?)
            .map_err(builder("open the content store"))?;
        let mut stream =
            std::fs::File::open(&layer).map_err(io("open the layer's stream", &layer))?;
        let next = NextVersion {
            input: &version,
            layers: &source.layer_paths,
            direct: &source.direct,
        }
        .build(&mut stream, &mut store, &images)
        .map_err(builder("build the next version's images"))?;
        drop(store);
        let upper = images.join("upper.ext4");
        let recipe = Recipe::new(version.clone(), ImageRole::Upper, &source.direct);
        let root_time = upper_time(&direct)?;
        tools
            .build_disk(&direct, &upper, size, &recipe.uuid(), root_time)
            .map_err(tooling("build the writable disk"))?;
        let objects = work.fresh_dir("objects")?;
        let options = EncodeOptions {
            compression,
            ..EncodeOptions::default()
        };
        let mut uploads = Uploads::new(order, tools, work.copies());
        for (layer, digest) in next.layers.iter().zip(&source.layers) {
            if let NextLayer::Kept(_) = layer {
                uploads.keep(&manifest_by_digest(&order.source, digest)?)?;
            }
        }
        let mut layer_digests = Vec::with_capacity(next.layers.len());
        let mut lower_manifests: Vec<serde_json::Value> = Vec::new();
        let mut published_images = Vec::new();
        let mut built = Vec::new();
        let encode_options = options.clone();
        let encode = |path: &Path, role: RootRole| -> Result<EncodedImage> {
            let profile = RemoteImage::profile(path).map_err(builder("read an image's profile"))?;
            let metadata = match role {
                RootRole::OverlayUpper { .. } => None,
                _ => Some(
                    RemoteImage::erofs_metadata(path)
                        .map_err(builder("read an image's metadata extents"))?,
                ),
            };
            // A directory of its own: two images may hold the same objects, and an upload removes
            // what it stored.
            let out = objects.join(path.file_name().unwrap_or_default());
            std::fs::create_dir(&out).map_err(io("create an image's directory", &out))?;
            RemoteImage::encode(
                path,
                role,
                profile,
                metadata,
                order.version,
                &out,
                &encode_options,
            )
            .map_err(builder("encode an image"))
        };
        let (mut uploads, (metadata, root)) = uploads.beside(|upload| {
            for (index, layer) in next.layers.iter().enumerate() {
                match layer {
                    NextLayer::Kept(_) => {
                        let digest = source.layers[index];
                        lower_manifests.push(manifest_by_digest(&order.source, &digest)?);
                        // A kept layer's objects are its source's, written under whatever its own
                        // publication asked: this one states no compression for it.
                        published_images.push(published_image(
                            internal::PublishedImageRole::Lower,
                            &digest.to_string(),
                            internal::TemplateFilesystem::Erofs,
                            None,
                        ));
                        layer_digests.push(digest);
                    }
                    NextLayer::Built(image) => {
                        let encoded = encode(&image.path, RootRole::OverlayLower)?;
                        upload(objects_of(&encoded))?;
                        let digest = encoded.manifest.digest();
                        lower_manifests.push(manifest_json(&encoded)?);
                        published_images.push(published_image(
                            internal::PublishedImageRole::Lower,
                            &digest.to_string(),
                            internal::TemplateFilesystem::Erofs,
                            Some(order.compression),
                        ));
                        layer_digests.push(digest);
                        built.push((image.path.as_path(), encoded));
                    }
                }
            }
            let metadata = encode(
                &next.metadata.path,
                RootRole::OverlayMetadata {
                    layers: layer_digests.clone(),
                },
            )?;
            upload(objects_of(&metadata))?;
            let root = encode(
                &upper,
                RootRole::OverlayUpper {
                    layers: layer_digests,
                    metadata: Some(metadata.manifest.digest()),
                    direct: source.direct.clone(),
                    runtime: source.runtime,
                },
            )?;
            Ok((metadata, root))
        })?;
        // The root names the other images, which are all stored by now.
        let root_copy = uploads.put(&objects_of(&root))?;
        lower_manifests.insert(0, manifest_json(&metadata)?);
        published_images.insert(
            0,
            published_image(
                internal::PublishedImageRole::Metadata,
                &metadata.manifest.digest().to_string(),
                internal::TemplateFilesystem::Erofs,
                Some(order.compression),
            ),
        );
        for (image, encoded) in &built {
            uploads.adopt(data_dir, image, encoded);
        }
        uploads.adopt(data_dir, &next.metadata.path, &metadata);
        uploads.adopt(data_dir, &upper, &root);
        published_images.push(published_image(
            internal::PublishedImageRole::Upper,
            &root.manifest.digest().to_string(),
            internal::TemplateFilesystem::Ext4,
            Some(order.compression),
        ));
        kp::kp_tp5(&operation);
        let manifest = manifest_json(&root)?;
        let serde_json::Value::Object(manifest) = manifest else {
            return Err(EngineError::invalid("a manifest that is no object"));
        };
        let published = internal::NodeTemplatePublished {
            manifest_digest: root.manifest.digest().to_string(),
            manifest: manifest.into_iter().collect(),
            lower_manifests: lower_manifests
                .into_iter()
                .filter_map(|value| match value {
                    serde_json::Value::Object(map) => Some(map.into_iter().collect()),
                    _ => None,
                })
                .collect(),
            images: published_images,
            tools_drive_digest: order
                .source
                .template
                .tools
                .as_ref()
                .map(|tools| tools.file.digest.to_string()),
            copies: uploads.copies(),
            durable_location: format!(
                "origin://{}/objects/{}.{root_copy}",
                order.origin, root.chain.name
            ),
            virtual_size: source.virtual_size,
            startup: None,
            source_disk_swept: None,
        };
        work.published(&published)?;
        Ok(published)
    }

    /// The cut of the sandbox, where none stands, and its change as the two streams of `work`;
    /// answers the size of the disk.
    fn encode_change(
        &self,
        order: &TemplateOrder,
        tools: &dyn PublishTools,
        work: &mut Work,
        source: &SourceRoot,
    ) -> Result<u64> {
        let core = &self.core;
        let sandbox = order.sandbox;
        let operation = order.mutation.operation_id;
        let cut = match work.done.cut.clone() {
            Some(made) => self.standing_cut(sandbox, made, source)?,
            None => {
                // A process that ended inside its cut left a pin that no record names.
                work.release_pin(core)?;
                // Every sandbox of the version stands on this layer for as long as the version
                // lives.
                crate::entry::trim::trim_whole_before_capture(core, sandbox, operation);
                let cut = self.frozen_cut(sandbox, operation, work.dir(), source)?;
                work.cut(cut.made.clone())?;
                cut
            }
        };
        kp::kp_tp4(&operation);
        let (layer, direct) = (work.fresh_file(LAYER)?, work.fresh_file(DIRECT)?);
        let report = tools
            .encode_layer(&cut.made.plan, &layer, &direct, order.deadline)
            .map_err(tooling("encode the sandbox's change"))?;
        tracing::info!(
            %sandbox,
            %operation,
            disk = cut.made.plan.disk.head.as_deref(),
            over = if cut.reading.is_some() { "device" } else { "file" },
            ?report,
            "a sandbox's change encoded"
        );
        work.encoded(cut.made.size)?;
        Ok(cut.made.size)
    }

    /// The cut `made` of an earlier process, whose pin stands, over the version's images as this
    /// node holds them now.
    fn standing_cut(
        &self,
        sandbox: SandboxId,
        mut made: MadeCut,
        source: &SourceRoot,
    ) -> Result<PinnedCut> {
        let core = &self.core;
        (made.plan.lower, made.plan.devices) = source.mounted()?;
        let (reading, device) = match &made.device {
            None => (None, None),
            Some(descriptor) => {
                let reading = device_read(core, &made.plan.disk.dir.join(descriptor))?;
                let filed = core.live.filed(&sandbox).map(|(_, generation)| generation);
                let device = filed
                    .filter(|generation| generation.0 == made.generation)
                    .and_then(|generation| core.assembly.keep_device(sandbox, generation));
                (Some(reading), device)
            }
        };
        Ok(PinnedCut {
            made,
            reading,
            _device: device,
        })
    }

    /// The frozen cut of the sandbox's root and its pin, under the sandbox lock: the cut row,
    /// the freeze, the paused cut, the resume and thaw, the row discharged.
    fn frozen_cut(
        &self,
        sandbox: SandboxId,
        operation: OperationId,
        owner: &Path,
        source: &SourceRoot,
    ) -> Result<PinnedCut> {
        let core = &self.core;
        let lock = core.lock(sandbox, Access::Mutate)?;
        let entry = live_row(core, sandbox)?;
        check_accepts(core, &entry, Command::Snapshot)?;
        let Some((backend, generation)) = core.live.filed(&sandbox) else {
            return Err(EngineError::recovering(format!(
                "sandbox {sandbox}: the node does not hold its VM"
            )));
        };
        let target = core
            .target(&entry, backend, generation)
            .ok_or_else(|| EngineError::invalid("a running row names no execution"))?;
        // The row, the sealed files and the guest's freeze go by an identity of this cut alone: a
        // publication whose process ended inside its cut makes another one.
        let cut_id = OperationId::from_uuid(Uuid::now_v7());
        let record = CutRecord {
            kind: CUT_KIND.to_owned(),
            backend_id: backend.to_string(),
            generation: generation.0,
        };
        let row = RootfsCutRow {
            operation_id: cut_id,
            sandbox_id: sandbox,
            phase: GUEST_PENDING.to_owned(),
            body: BodyCodec::json(CUTS, &record).context(StoreSnafu)?,
        };
        core.store
            .node()
            .write(WriterUse::DiskRecords, |txn| txn.put_rootfs_cut(&row))
            .context(StoreSnafu)?;
        kp::kp_tp1(&operation);
        let switched = frozen_switch(core, sandbox, operation, cut_id, &target);
        if switched.runs {
            discharge(core, cut_id);
        } else {
            tracing::warn!(%sandbox, %operation, %cut_id, "a frozen cut left its guest owed a resume and a thaw; the next start mends it");
        }
        let cut = switched.cut?;
        index_cut(core, sandbox, cut_id);
        let pin = (pin_name(operation), owner);
        self.pin_cut(&lock, (sandbox, generation), pin, &cut, source)
    }

    /// Links the cut's chain and its base under the pin `name`, owned by the directory `owner`,
    /// and the encode's plan over them. The sandbox's lock is held until every name is linked: the
    /// next capture's fold, a rollback or a kill takes names of the chain away.
    fn pin_cut(
        &self,
        _held: &SandboxGuard,
        (sandbox, generation): (SandboxId, ExecutionGeneration),
        (name, owner): (String, &Path),
        cut: &RootCut,
        source: &SourceRoot,
    ) -> Result<PinnedCut> {
        let core = &self.core;
        let sealed = cut.sealed.as_path();
        let (Some(dir), Some(head)) = (
            sealed.parent(),
            sealed.file_name().map(|n| n.to_string_lossy().into_owned()),
        ) else {
            return Err(EngineError::invalid("a cut names no sealed delta"));
        };
        // The pin goes to the shard of the cut's chain: its links are of the chain's files.
        let root = core.root_of_path(dir);
        let pin = Pin::create(root, &name, owner).context(ChainSnafu {
            what: "create a publication's pin",
        })?;
        let (lower, devices) = source.mounted()?;
        let (mut reading, mut device) = (None, None);
        let chain = DiskChain::from_head(dir, &head).context(ChainSnafu {
            what: "walk the cut's chain",
        })?;
        let (kind, base) = chain.base();
        let base = base.to_owned();
        pin.link_chain(dir, &head).context(ChainSnafu {
            what: "link the cut's chain into its pin",
        })?;
        // The base the encode reads: a file base retained; a served device's chain where the
        // decoded store holds its realization, retained as a file base; else the device itself,
        // kept by its descriptor.
        let retained = match kind {
            ParentKind::RawFile => Some(dir.join(&base)),
            ParentKind::DeviceDescriptor => {
                let descriptor = read_descriptor(&dir.join(&base))?;
                let shards = core.settings.shard_dirs();
                let image = chain_documents::held_image(&shards, &descriptor.content);
                image.filter(|image| {
                    crate::entry::image_uses::uses(image);
                    std::fs::metadata(image)
                        .is_ok_and(|meta| meta.is_file() && meta.len() == descriptor.size)
                })
            }
            ParentKind::SealedDelta => {
                return Err(EngineError::invalid("a chain whose base is a delta"));
            }
        };
        let is_device = retained.is_none();
        let read = match retained {
            Some(file) => {
                // The base is retained in its own shard's store: linked, never copied.
                let shard = core
                    .shards
                    .of_path(&file)
                    .and_then(|root| core.shards.data_dir_of(root))
                    .unwrap_or(&core.settings.data_dir);
                let data = DataDirectory::open(shard).context(ChainSnafu {
                    what: "open the base's data directory",
                })?;
                pin.retain_base(&data, &file, &base).context(ChainSnafu {
                    what: "retain the cut's base",
                })?;
                pin.dir().join(&base)
            }
            None => {
                reading = Some(device_read(core, &dir.join(&base))?);
                // The sandbox may end while the encode reads.
                device = core.assembly.keep_device(sandbox, generation);
                pin.keep_device(dir, &base).context(ChainSnafu {
                    what: "keep the cut's served device",
                })?
            }
        };
        Ok(PinnedCut {
            made: MadeCut {
                plan: LayerPlan {
                    disk: CutDisk {
                        dir: pin.dir().to_path_buf(),
                        head: Some(head),
                        base: read,
                    },
                    lower,
                    devices,
                    max_entries: None,
                },
                size: chain.size(),
                generation: generation.0,
                device: is_device.then_some(base),
            },
            reading,
            _device: device,
        })
    }

    /// Journals a publication's outcome as a `template_publish` operation of its source
    /// sandbox: its result, or its failure. Its work on the disk goes then.
    pub fn record_publication(
        &self,
        sandbox: SandboxId,
        mutation: Mutation,
        outcome: std::result::Result<&internal::NodeTemplatePublished, &EngineError>,
    ) -> Result<()> {
        let core = &self.core;
        let draft = begin(
            mutation.operation_id,
            sandbox,
            &OperationRequest::TemplatePublish,
            Some(mutation.digest),
        )?;
        let now = core.now_ms();
        let ended = match outcome {
            Ok(published) => applied(
                &draft,
                Some(
                    serde_json::to_value(published).map_err(|error| EngineError::Record {
                        what: "a publication's result",
                        error,
                        location: snafu::location!(),
                    })?,
                ),
                now,
            ),
            Err(error) => failed(&draft, error.disposition(), &ErrorRecord::of(error), now)?,
        };
        core.commit(
            &mutation.operation_id,
            WriterUse::Step,
            sandbox,
            None,
            &[ended],
            None,
        )?;
        self.forget_publication(mutation.operation_id);
        Ok(())
    }

    /// The outcome of a publication the journal recorded: its result, or its failure.
    pub fn publication_outcome(
        &self,
        entry: &agentrun_node_store::OperationEntry,
    ) -> Option<internal::NodeTemplatePublished> {
        if entry.record.kind != agentrun_node_store::OperationKind::TemplatePublish {
            return None;
        }
        let result = entry.record.result.as_ref()?;
        serde_json::from_value(result.value().clone()).ok()
    }

    /// Resumes and thaws every guest a frozen cut left owed, and drops each row: a start runs it
    /// after the inventory, before the guests are asked. A row whose VM the node does not hold
    /// any more owes nothing; one whose VM it does not hold yet waits for that.
    pub(crate) fn mend_cuts(&self) {
        self.mend_cuts_of(None);
    }

    /// [`Engine::mend_cuts`] of `only`, whose lock the caller holds, or of every sandbox.
    pub(crate) fn mend_cuts_of(&self, only: Option<SandboxId>) {
        let core = &self.core;
        let rows = match core
            .store
            .node()
            .read(|view| view.rootfs_cuts_in(GUEST_PENDING))
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%error, "the cut rows were not read; their guests are mended at the next start");
                return;
            }
        };
        for row in rows {
            if only.is_some_and(|only| only != row.sandbox_id) {
                continue;
            }
            let Ok(record) = row.body.decode::<CutRecord>(CUTS) else {
                tracing::warn!(operation = %row.operation_id, "a cut row does not decode; it is dropped");
                discharge(core, row.operation_id);
                continue;
            };
            if record.kind != CUT_KIND {
                continue;
            }
            let sandbox = row.sandbox_id;
            if core.is_unheld(&sandbox) {
                continue;
            }
            let held = core
                .live
                .filed(&sandbox)
                .filter(|(backend, _)| backend.to_string() == record.backend_id);
            if let Some((backend, generation)) = held {
                let resumed = core
                    .live
                    .with(&sandbox, |live| {
                        core.driver.unsuspend(row.operation_id, &live.vm)
                    })
                    .unwrap_or(Ok(()));
                if let Err(error) = resumed {
                    tracing::warn!(%sandbox, %error, "a guest a frozen cut left paused did not resume; asked again at the next start");
                    continue;
                }
                if let Some(target) = core
                    .row(&sandbox)
                    .and_then(|entry| core.target(&entry, backend, generation))
                {
                    thaw(core, &target, row.operation_id);
                }
            }
            tracing::info!(%sandbox, operation = %row.operation_id, "a guest a frozen cut left owed is resumed and thawed");
            discharge(core, row.operation_id);
        }
        self.mend_rootfs_cuts(only, false);
    }
}

/// The read of the chain that the served device of the descriptor at `path` stands on.
fn device_read<D: Driver + 'static>(core: &Core<D>, path: &Path) -> Result<OriginRead> {
    let descriptor = read_descriptor(path)?;
    let chain = chain_documents::told(&core.settings.data_dir, &descriptor.content);
    let layers = chain.iter().flat_map(|chain| &chain.lowers);
    let objects = layers.map(|layer| ObjectRead::of_key(&layer.name.to_string()));
    core.reads.admit(objects.collect())
}

/// The time the writable disk's root takes: the guest's `/` in the direct stream.
fn upper_time(direct: &Path) -> Result<i64> {
    let file = std::fs::File::open(direct).map_err(io("open the direct stream", direct))?;
    let mut archive = tar::Archive::new(file);
    let entries = archive
        .entries()
        .map_err(io("read the direct stream", direct))?;
    for entry in entries {
        let entry = entry.map_err(io("read the direct stream", direct))?;
        let path = entry.path_bytes();
        if path.as_ref() == b"upper/" || path.as_ref() == b"upper" {
            return Ok(entry
                .header()
                .mtime()
                .ok()
                .and_then(|time| i64::try_from(time).ok())
                .unwrap_or(0));
        }
    }
    Ok(0)
}

/// What a frozen switch left: the cut, and whether the guest runs (none paused its vCPUs, or
/// they resumed).
pub(crate) struct FrozenSwitch {
    /// The cut, or why there is none.
    pub cut: Result<RootCut>,
    /// The guest's vCPUs run: nothing is owed to it but what the caller's row records.
    pub runs: bool,
}

/// The guest steps of a frozen cut, under the sandbox lock its caller holds: the freeze, the
/// vCPUs paused for the seal and switch of the root's writer, the resume and the thaw. A freeze
/// that fails thaws what froze and touches nothing else. No journal write runs inside. The cut is
/// a step of `operation`; the driver and the guest know it as `cut_id`, which no other cut of the
/// sandbox has.
pub(crate) fn frozen_switch<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    operation: OperationId,
    cut_id: OperationId,
    target: &GuestTarget,
) -> FrozenSwitch {
    let key = cut_id.to_string();
    if let Err(error) = core.guest.freeze_filesystems(target, &key, FREEZE_BOUND) {
        thaw(core, target, cut_id);
        return FrozenSwitch {
            cut: Err(EngineError::Unsupported {
                what: format!("a frozen cut: the guest did not freeze its filesystems: {error}"),
                location: snafu::location!(),
            }),
            runs: true,
        };
    }
    // What the cut left: its outcome, and whether the vCPUs run (none paused them, or they
    // resumed).
    let (cut, runs) = core
        .live
        .with(&sandbox, |live| {
            if let Err(source) = core.driver.suspend(cut_id, &live.vm) {
                let runs = source.disposition() == Disposition::NotApplied;
                let error = EngineError::Driver {
                    operation: "pause the vCPUs",
                    source,
                    location: snafu::location!(),
                };
                return (Err(error), runs);
            }
            kp::kp_tp2(&operation);
            let cut =
                core.driver
                    .cut_root(cut_id, &live.vm)
                    .map_err(|source| EngineError::Driver {
                        operation: "cut the root",
                        source,
                        location: snafu::location!(),
                    });
            kp::kp_tp3(&operation);
            match core.driver.unsuspend(cut_id, &live.vm) {
                Ok(()) => (cut, true),
                Err(source) => {
                    let error = EngineError::Driver {
                        operation: "resume the vCPUs",
                        source,
                        location: snafu::location!(),
                    };
                    (cut.and(Err(error)), false)
                }
            }
        })
        .unwrap_or_else(|| {
            let error = EngineError::recovering(format!(
                "sandbox {sandbox}: the node does not hold its VM"
            ));
            (Err(error), true)
        });
    thaw(core, target, cut_id);
    FrozenSwitch { cut, runs }
}

/// Builds the cut chain's index once the guest runs; a failure is a warning only: the next
/// capture indexes the chain from every delta.
pub(crate) fn index_cut<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    operation: OperationId,
) {
    if let Some(Err(error)) = core.live.with(&sandbox, |live| {
        core.driver.index_disks(operation, &live.vm)
    }) {
        tracing::debug!(%sandbox, %error, "the cut's chain is not indexed; the next capture indexes it");
    }
}

/// Thaws what a freeze of `operation` froze, where the guest runs on.
pub(crate) fn thaw<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    operation: OperationId,
) {
    if let Err(error) = core
        .guest
        .thaw_filesystems(target, &operation.to_string(), THAW_BOUND)
    {
        tracing::debug!(sandbox = %target.sandbox_id, %error, "a thaw had no answer");
    }
}

/// Drops a cut row: the node owes its guest nothing more.
fn discharge<D: Driver + 'static>(core: &Core<D>, operation: OperationId) {
    let dropped = core.store.node().write(WriterUse::DiskRecords, |txn| {
        txn.delete_rootfs_cut(&operation)
    });
    if let Err(error) = dropped {
        tracing::warn!(%operation, %error, "a cut row was not dropped; the next start drops it");
    }
}

/// A manifest's frozen encoding as a JSON value.
fn manifest_json(encoded: &EncodedImage) -> Result<serde_json::Value> {
    serde_json::from_slice(encoded.manifest.bytes()).map_err(|error| EngineError::Record {
        what: "an image's manifest",
        error,
        location: snafu::location!(),
    })
}

/// The source's manifest whose digest is `digest`.
fn manifest_by_digest(
    source: &RegisteredRoot,
    digest: &agentrun_identity::ContentDigest,
) -> Result<serde_json::Value> {
    for value in &source.template.lower_manifests {
        if let Ok(frozen) = Manifest::from_json(value)
            && frozen.digest() == *digest
        {
            return Ok(value.clone());
        }
    }
    Err(unavailable(format!(
        "the source names layer {digest}, whose manifest its reference does not hold"
    )))
}

fn published_image(
    role: internal::PublishedImageRole,
    digest: &str,
    filesystem: internal::TemplateFilesystem,
    compression: Option<internal::ObjectCompression>,
) -> internal::PublishedImage {
    internal::PublishedImage {
        role,
        manifest_digest: digest.to_owned(),
        filesystem,
        object_compression: compression,
    }
}

/// What an upload of an image stores: its layer object, then the chain document that names it.
type Objects = [StoredObject; 2];

fn objects_of(encoded: &EncodedImage) -> Objects {
    [encoded.layer.clone(), encoded.chain.clone()]
}

/// The objects a publication uploads, each under a copy of its own, and the copies it keeps.
struct Uploads<'a> {
    order: &'a TemplateOrder,
    tools: &'a dyn PublishTools,
    /// The copies on record, of an earlier process's uploads too.
    minted: Copies,
    copies: BTreeMap<String, (String, bool)>,
}

impl<'a> Uploads<'a> {
    fn new(order: &'a TemplateOrder, tools: &'a dyn PublishTools, minted: Copies) -> Self {
        Uploads {
            order,
            tools,
            minted,
            copies: BTreeMap::new(),
        }
    }

    /// Keeps the source's copy of each object `manifest` names.
    fn keep(&mut self, manifest: &serde_json::Value) -> Result<()> {
        let frozen = Manifest::from_json(manifest)
            .map_err(|error| unavailable(format!("a source manifest: {error}")))?;
        for blob in &frozen.document().blobs {
            let name = blob.digest.to_string();
            let copy = self
                .order
                .source
                .template
                .copies
                .get(&name)
                .ok_or_else(|| {
                    unavailable(format!(
                        "the source names object {name}, whose copy its reference does not bind"
                    ))
                })?;
            self.copies
                .entry(name)
                .or_insert_with(|| (copy.clone(), false));
        }
        Ok(())
    }

    /// Has `make` encode images, and uploads on a thread of its own each one that `make` hands over.
    /// A hand-over waits for the upload before it, so no more than two encoded images lie on the
    /// disk. Answers once all that was handed over is stored. The first upload that fails is the
    /// answer, and nothing is uploaded after it.
    fn beside<T>(
        mut self,
        make: impl FnOnce(&dyn Fn(Objects) -> Result<()>) -> Result<T>,
    ) -> Result<(Self, T)> {
        let (hand, handed) = mpsc::sync_channel::<Objects>(0);
        let ended = || EngineError::Io {
            what: "upload a publication's images",
            path: PathBuf::new(),
            error: std::io::Error::other("the uploading thread ended"),
            location: snafu::location!(),
        };
        std::thread::scope(|scope| {
            let uploader = std::thread::Builder::new()
                .name("template-upload".to_owned())
                .spawn_scoped(scope, move || -> Result<Self> {
                    for objects in handed {
                        self.put(&objects)?;
                    }
                    Ok(self)
                })
                .map_err(io("start a publication's uploads", Path::new("")))?;
            let made = make(&|objects| hand.send(objects).map_err(|_| ended()));
            drop(hand);
            // What ended the uploads says more than that a hand-over found them ended.
            let uploads = uploader.join().unwrap_or_else(|_| Err(ended()))?;
            Ok((uploads, made?))
        })
    }

    /// Uploads an image's objects in their order, each of which then leaves the disk; answers the
    /// copy of the chain document.
    fn put(&mut self, [layer, chain]: &Objects) -> Result<String> {
        self.upload(layer)?;
        self.upload(chain)
    }

    fn upload(&mut self, object: &StoredObject) -> Result<String> {
        let (path, name) = (&object.path, object.name.to_string());
        if let Some((copy, _)) = self.copies.get(&name) {
            return Ok(copy.clone());
        }
        let (copy, is_stored) = self.minted.of(&name)?;
        if !is_stored {
            let key = format!("objects/{name}.{copy}");
            let bound = self
                .order
                .deadline
                .saturating_duration_since(Instant::now());
            if bound.is_zero() {
                return Err(EngineError::BudgetExhausted {
                    what: "the publication ran past its deadline".to_owned(),
                    location: snafu::location!(),
                });
            }
            self.tools
                .store(&key, path, object.size, bound)
                .map_err(tooling("store an image object"))?;
            self.minted.stored(&name)?;
        }
        let _ = std::fs::remove_file(path);
        self.copies.insert(name, (copy.clone(), true));
        Ok(copy)
    }

    /// Moves the built `image` into the decoded store of `data_dir`, as what its uploaded document
    /// decodes to: the start that builds the version's checkpoint, and each after it on this node,
    /// does not read it from the origin. Where it cannot be moved, that start decodes it.
    fn adopt(&self, data_dir: &Path, image: &Path, encoded: &EncodedImage) {
        let copies = self.copies.iter();
        let copies: BTreeMap<String, String> = copies
            .map(|(name, (copy, _))| (name.clone(), copy.clone()))
            .collect();
        let held = chain_documents::HeldAt {
            origin: &self.order.origin,
            copies: &copies,
        };
        chain_documents::tell_or_warn(data_dir, encoded.document.bytes(), held);
        let document = encoded.document.document();
        let (path, size) = (decoded_path(data_dir, document), document.virtual_size);
        let placed = decoded::hold(&path, size, Some(self.order.deadline), || {
            decoded::place(image, &path, size)
        });
        if let Err(error) = placed {
            tracing::warn!(image = %image.display(), %error, "a built image is not kept decoded; the version's first start fetches it");
        }
    }

    fn copies(&self) -> Vec<internal::ObjectCopyRef> {
        self.copies
            .iter()
            .map(|(name, (copy, new))| internal::ObjectCopyRef {
                name: name.clone(),
                copy: copy.clone(),
                new: Some(*new),
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "publish_template.test.rs"]
mod tests;
