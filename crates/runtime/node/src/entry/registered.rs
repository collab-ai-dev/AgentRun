//! A registered template's start on a node that does not hold it: the documents its reference
//! names, and the VM built from them.
//!
//! - **Documents.** The root's disk chain document is read at the template's durable location
//!   (`origin://<origin>/objects/<name>.<copy>`) and checked against its name. An overlay upper
//!   names its images (the image of metadata, then each layer, in attach order) by manifest
//!   digest: each is taken from the reference's manifests by that digest, and its chain document
//!   is read at the copy the reference binds and checked against the manifest. A whole disk names
//!   no image.
//! - **VM.** The node's guest base (its kernel, base command line, size and disk modes) with the
//!   tools image the version pins and, where it pins one, its kernel. An overlay root boots a
//!   guest of the node's own architecture on a tools drive, its runtime the root's where it names
//!   one; a whole disk boots its own firmware on an agent disk, with no kernel. The driver checks
//!   the description: a backend that boots no such guest refuses it as unsupported.
//! - **Files.** The root and each image are decoded into the decoded store by their assembly; the
//!   tools image and the kernel are held in the tools pool by digest, fetched at the copy the
//!   release names and hashed before the pool takes them. A pin with no copy is booted only from
//!   the pool.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use agentrun_artifact_format::{AgentVersion, Boot, DiskChainDocument, Manifest, RootRole};
use agentrun_domain::{BootShape, SandboxClass, SandboxLimits};
use agentrun_error::BoxError;
use agentrun_identity::{ContentDigest, ObjectDigest};
use agentrun_internal_api::models as internal;
use agentrun_vmm_driver::Driver;
use agentrun_vmm_driver::validate::check_description;
use agentrun_vmm_ir::{
    BlockSize, EnvdRelease, GuestArch, GuestBoot, GuestOs, GuestRuntime, HostPath, HostProofs,
    ImageFile, OverlayStack, OverlayTransport, Root, RootBacking, RootLayout, ToolsDrive,
    VmDescription, VmSpec,
};

use crate::engine::Engine;
use crate::entry::pull::{TemplateDisk, TemplatePull};
use crate::error::{EngineError, Result};
use crate::subsystems::{PublicationReads, ResolvedTemplate, TemplateHooks};

/// The most images a root names besides itself: 4 layers and an image of metadata.
const MAX_IMAGES: usize = 5;

/// How a template's VM attaches its overlay root's images: as pmem devices where the node
/// decided `lower_dax`, otherwise as read-only drives. A node lays a template out only over
/// images it holds decoded, so the decision alone chooses.
pub(crate) fn image_transport(settings: &crate::settings::EngineSettings) -> OverlayTransport {
    if settings.lower_dax {
        OverlayTransport::Pmem
    } else {
        OverlayTransport::Block
    }
}

/// A file of the tools pool a version pins: a tools image or a kernel, by digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolPin {
    /// The file's SHA-256.
    pub digest: ObjectDigest,
    /// Its size in bytes.
    pub size: u64,
    /// The copy the release's upload wrote at the durable origin, where the release names it.
    pub copy: Option<String>,
}

impl PoolPin {
    /// Where the pool holds the file under `data_dir`.
    pub fn path(&self, data_dir: &Path) -> PathBuf {
        let text = self.digest.to_string();
        let hex = text.strip_prefix("sha256:").unwrap_or(&text);
        data_dir.join("tools").join(format!("{hex}.img"))
    }

    /// The key the file is fetched by: its copy at the origin, else its name alone.
    pub fn key(&self) -> String {
        match &self.copy {
            Some(copy) => format!("objects/{}.{copy}", self.digest),
            None => self.digest.to_string(),
        }
    }
}

/// The tools image a version pins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedTools {
    /// The image.
    pub file: PoolPin,
    /// The architecture of the guests it serves.
    pub architecture: GuestArch,
    /// Whether it is a firmware guest's agent disk rather than a Linux tools drive.
    pub agent_disk: bool,
    /// Its agent's wire.
    pub agent_wire: AgentVersion,
    /// The SDK daemon it holds, as its release names it.
    pub envd: Option<EnvdRelease>,
}

/// The SDK daemon that a tools release says `image` holds.
pub fn daemon_of(image: &internal::ToolsImage) -> Option<EnvdRelease> {
    image.envd_version.as_ref().map(|version| EnvdRelease {
        version: version.clone(),
        commit: image.envd_commit.clone().unwrap_or_default(),
    })
}

/// What a registered template's reference names, as the control plane resolved it.
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredTemplate {
    /// The version's artifact: the start's template reference.
    pub artifact: String,
    /// The root's manifest digest.
    pub manifest: ContentDigest,
    /// The origin the template is published to.
    pub origin: String,
    /// The key of the root's disk chain document at the origin, `objects/<name>.<copy>`.
    pub root_key: String,
    /// The copy of each object the manifests name, by object name.
    pub copies: BTreeMap<String, String>,
    /// The manifests of the images the root names.
    pub lower_manifests: Vec<serde_json::Value>,
    /// The tools image the version pins.
    pub tools: Option<PinnedTools>,
    /// The kernels the version pins, each for one kind of node.
    pub kernels: Vec<(internal::Virt, PoolPin)>,
    /// What the version's start asks of the VM, whichever start or push the version is pulled for.
    pub start_vm: Option<internal::TemplateStartVm>,
}

fn invalid(what: impl Into<String>) -> EngineError {
    EngineError::invalid(what.into())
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

fn pool_pin(digest: &str, size: u64, copy: Option<&String>) -> Result<PoolPin> {
    Ok(PoolPin {
        digest: ObjectDigest::parse(digest)
            .map_err(|error| invalid(format!("a pinned file's digest: {error}")))?,
        size,
        copy: copy.cloned(),
    })
}

/// The kind of node whose guests' state `key` names; none where no KVM runs them.
pub fn virt_of(key: &agentrun_vmm_ir::RestoreFormatKey) -> Option<internal::Virt> {
    match key.projected().virt()?.as_str() {
        "hardware" => Some(internal::Virt::Hardware),
        "pvm" => Some(internal::Virt::Pvm),
        _ => None,
    }
}

/// The restore format of `key`, as the control plane places a restore by it.
pub fn restore_format_of(key: &agentrun_vmm_ir::RestoreFormatKey) -> internal::RestoreFormat {
    let projected = key.projected();
    internal::RestoreFormat {
        family: projected.family().to_owned(),
        revision: projected.revision(),
        virt: virt_of(key),
        guest_link: None,
    }
}

/// The restore format of `checkpoint`, with the guest link its memory holds.
pub fn checkpoint_format_of(checkpoint: &crate::CheckpointRecord) -> internal::RestoreFormat {
    internal::RestoreFormat {
        guest_link: checkpoint.guest_link.clone(),
        ..restore_format_of(&checkpoint.restore_format)
    }
}

/// Whether a node of the kind `own` boots a kernel built for `kernel` nodes. The guests of a node
/// with no KVM run no kernel, and it takes any.
pub fn boots_kernel_of(own: Option<internal::Virt>, kernel: internal::Virt) -> bool {
    own.is_none_or(|own| own == kernel)
}

/// The files of the tools pool a boot of the registered template `reference` names opens on a node
/// of the kind `own`: the tools image its version pins, and the kernel it pins for the kind beside
/// a tools drive (a firmware guest boots its agent disk with none).
pub(crate) fn pinned_files(
    reference: &internal::RegisteredTemplateRef,
    own: Option<internal::Virt>,
) -> Result<Vec<PoolPin>> {
    let tools = reference.tools.as_ref();
    let firmware =
        tools.is_some_and(|image| image.format == internal::tools_image::Format::AgentDiskFat32);
    let tools = tools.map(|image| pool_pin(&image.digest, image.size_bytes, image.copy.as_ref()));
    let kernel = (reference.kernels.iter().flatten())
        .find(|kernel| boots_kernel_of(own, kernel.virt))
        .filter(|_| !firmware)
        .map(|kernel| pool_pin(&kernel.digest, kernel.size_bytes, kernel.copy.as_ref()));
    tools.into_iter().chain(kernel).collect()
}

impl RegisteredTemplate {
    /// The template a reference names. A reference without a durable location names nothing
    /// a node can read.
    pub fn from_reference(reference: &internal::RegisteredTemplateRef) -> Result<Self> {
        let location = reference
            .durable_location
            .as_deref()
            .ok_or_else(|| invalid("the reference names no durable location"))?;
        let prefix = format!("origin://{}/", reference.origin);
        let root_key = location
            .strip_prefix(&prefix)
            .filter(|key| key.starts_with("objects/"))
            .ok_or_else(|| {
                invalid(format!(
                    "the durable location {location} is not an object of origin {}",
                    reference.origin
                ))
            })?
            .to_owned();
        let copies = reference
            .copies
            .iter()
            .flatten()
            .map(|copy| (copy.name.clone(), copy.copy.clone()))
            .collect();
        let lower_manifests: Vec<serde_json::Value> = reference
            .lower_manifests
            .iter()
            .flatten()
            .map(|manifest| serde_json::Value::Object(manifest.clone().into_iter().collect()))
            .collect();
        if lower_manifests.len() > MAX_IMAGES {
            return Err(invalid("a root names at most 5 images"));
        }
        let tools = reference
            .tools
            .as_ref()
            .map(|image| -> Result<PinnedTools> {
                Ok(PinnedTools {
                    file: pool_pin(&image.digest, image.size_bytes, image.copy.as_ref())?,
                    architecture: match image.architecture {
                        internal::tools_image::Architecture::X8664 => GuestArch::X86_64,
                        internal::tools_image::Architecture::Aarch64 => GuestArch::Aarch64,
                    },
                    agent_disk: image.format == internal::tools_image::Format::AgentDiskFat32,
                    agent_wire: AgentVersion::parse(&image.agent_wire)
                        .map_err(|error| invalid(format!("the tools' agent wire: {error}")))?,
                    envd: daemon_of(image),
                })
            })
            .transpose()?;
        let kernels = (reference.kernels.iter().flatten())
            .map(|kernel| {
                let file = pool_pin(&kernel.digest, kernel.size_bytes, kernel.copy.as_ref())?;
                Ok((kernel.virt, file))
            })
            .collect::<Result<_>>()?;
        Ok(RegisteredTemplate {
            artifact: reference.artifact_id.clone(),
            manifest: ContentDigest::parse(&reference.manifest_digest)
                .map_err(|error| invalid(format!("the manifest digest: {error}")))?,
            origin: reference.origin.clone(),
            root_key,
            copies,
            lower_manifests,
            tools,
            kernels,
            start_vm: reference.start_vm.clone(),
        })
    }

    /// The kernel a boot of the version on a node of the kind `own` takes: the one pinned for the
    /// kind; none where the version pins no kernel at all, and the node's own boots it. A version
    /// that pins kernels for the other kind alone runs on no such node.
    fn kernel_of(&self, own: Option<internal::Virt>) -> Result<Option<&PoolPin>> {
        let found = (self.kernels.iter()).find(|(virt, _)| boots_kernel_of(own, *virt));
        match found {
            Some((_, pin)) => Ok(Some(pin)),
            None if self.kernels.is_empty() => Ok(None),
            None => Err(EngineError::refused(agentrun_launch::Refusal::new(
                agentrun_launch::RefusalCode::NodeInfeasible,
                "the template's version pins no kernel for this kind of node",
            ))),
        }
    }

    /// The key an object is read by: its copy, else its name alone.
    fn key_of(&self, name: &str) -> String {
        match self.copies.get(name) {
            Some(copy) => format!("objects/{name}.{copy}"),
            None => name.to_owned(),
        }
    }
}

/// A registered template's documents, read.
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredRoot {
    /// What the reference names.
    pub template: RegisteredTemplate,
    /// The root's disk chain document.
    pub root: Vec<u8>,
    /// The chain document of each image the root names, in attach order.
    pub images: Vec<Vec<u8>>,
}

/// Reads `key` and checks it is the object `name` names; decodes it as a disk chain document.
fn read_chain(
    reads: &dyn PublicationReads,
    key: &str,
    name: &ObjectDigest,
    deadline_unix_ms: u64,
) -> Result<(Vec<u8>, DiskChainDocument)> {
    let bytes = reads
        .fetch_document(key, deadline_unix_ms)
        .map_err(|error| EngineError::Subsystem {
            subsystem: "remote process",
            what: "fetch a template's disk chain document",
            error,
            location: snafu::location!(),
        })?;
    if ObjectDigest::of_bytes(&bytes) != *name {
        return Err(unavailable(format!("the document at {key} is not {name}")));
    }
    let document = DiskChainDocument::decode(&bytes)
        .map_err(|error| EngineError::undecoded(format!("the document at {key}"), &error))?
        .into_parts()
        .0;
    Ok((bytes, document))
}

/// The manifest among `manifests` whose digest is `digest`.
fn manifest_of(manifests: &[serde_json::Value], digest: &ContentDigest) -> Result<Manifest> {
    for value in manifests {
        let Ok(frozen) = Manifest::from_json(value) else {
            continue;
        };
        if frozen.digest() == *digest {
            return Ok(frozen.document().clone());
        }
    }
    Err(unavailable(format!(
        "the root names image {digest}, which the reference's {} manifests do not hold",
        manifests.len()
    )))
}

/// Reads the documents `template` names through `reads`, before `deadline_unix_ms`.
pub fn read_registered(
    reads: &dyn PublicationReads,
    template: RegisteredTemplate,
    deadline_unix_ms: u64,
) -> Result<RegisteredRoot> {
    let name = template
        .root_key
        .strip_prefix("objects/")
        .and_then(|rest| rest.rsplit_once('.'))
        .map(|(name, _)| name)
        .ok_or_else(|| invalid("the root's key names no object"))?;
    let name = ObjectDigest::parse(name)
        .map_err(|error| invalid(format!("the root's object name: {error}")))?;
    let (root, document) = read_chain(reads, &template.root_key, &name, deadline_unix_ms)?;
    let named: Vec<(ContentDigest, RootRole)> = match &document.root {
        RootRole::OverlayUpper {
            layers, metadata, ..
        } => metadata
            .iter()
            .map(|digest| {
                (
                    *digest,
                    RootRole::OverlayMetadata {
                        layers: layers.clone(),
                    },
                )
            })
            .chain(
                layers
                    .iter()
                    .map(|digest| (*digest, RootRole::OverlayLower)),
            )
            .collect(),
        RootRole::WholeDisk { .. } => Vec::new(),
        other => {
            return Err(invalid(format!(
                "a template root is an overlay upper or a whole disk, not `{}`",
                other.kind()
            )));
        }
    };
    let image_of = |(digest, role): &(ContentDigest, RootRole)| -> Result<Vec<u8>> {
        let manifest = manifest_of(&template.lower_manifests, digest)?;
        let chain = manifest
            .blobs
            .iter()
            .find(|blob| blob.name == "chain")
            .ok_or_else(|| unavailable(format!("the manifest {digest} names no chain")))?;
        let key = template.key_of(&chain.digest.to_string());
        let (bytes, image) = read_chain(reads, &key, &chain.digest, deadline_unix_ms)?;
        if image.root != *role {
            return Err(unavailable(format!(
                "the image {digest} is a `{}`, not the `{}` its root names",
                image.root.kind(),
                role.kind()
            )));
        }
        Ok(bytes)
    };
    // Every image is known once the root is read, so they are asked for at once: one after another,
    // each would add its round trips to a template's first start. A root names a few.
    let read: Vec<Result<Vec<u8>>> = std::thread::scope(|scope| {
        let asked: Vec<_> = (named.iter())
            .map(|named| scope.spawn(|| image_of(named)))
            .collect();
        (asked.into_iter())
            .map(|asked| {
                asked
                    .join()
                    .unwrap_or_else(|_| Err(unavailable("a read of an image's document ended")))
            })
            .collect()
    });
    let images = read.into_iter().collect::<Result<Vec<_>>>()?;
    Ok(RegisteredRoot {
        template,
        root,
        images,
    })
}

/// Where the decoded store holds the flat image of `document`.
pub(crate) fn decoded_path(data_dir: &Path, document: &DiskChainDocument) -> PathBuf {
    crate::subsystems::chain_documents::decoded_image(
        data_dir,
        document.assembly_digest().as_bytes(),
    )
}

/// The image of `document` in the decoded store of the first of the data directories `dirs` that
/// holds it whole.
pub(crate) fn held_path(dirs: &[PathBuf], document: &DiskChainDocument) -> Option<PathBuf> {
    dirs.iter()
        .map(|dir| decoded_path(dir, document))
        .find(|path| {
            crate::entry::image_uses::uses(path);
            std::fs::metadata(path)
                .is_ok_and(|meta| meta.is_file() && meta.len() == document.virtual_size)
        })
}

/// Points each overlay image of a restored run at this node's decoded store: a checkpoint names
/// the images where the node that captured it decoded them, and every node decodes a template's
/// images under its own data directory by the same name. An image this node does not hold is
/// left as named.
///
/// Every data directory `dirs` names is looked in, in order: a template's images are decoded in
/// its home, which may be any of them.
///
/// Answers the index of each image left in another node's decoded store: a file this node's VMM
/// is not let read. An image that this run opens through the device that serves it needs no file
/// here, and one a template names outside any decoded store is left as named.
pub(crate) fn localize_overlay(
    overlay: Option<&mut OverlayStack>,
    dirs: &[std::path::PathBuf],
) -> Vec<usize> {
    let Some(overlay) = overlay else {
        return Vec::new();
    };
    let mut left = Vec::new();
    for (index, image) in overlay.images.iter_mut().enumerate() {
        if overlay.served.contains_key(&index) {
            continue;
        }
        let path = image.path.as_path();
        crate::entry::image_uses::uses(path);
        if path.is_file() && dirs.iter().any(|dir| path.starts_with(dir.join("decoded"))) {
            continue;
        }
        let foreign = !dirs.iter().any(|dir| path.starts_with(dir))
            && path.parent().and_then(Path::file_name) == Some(std::ffi::OsStr::new("decoded"));
        let local = path.file_name().and_then(|name| {
            dirs.iter()
                .map(|dir| dir.join("decoded").join(name))
                .inspect(|local| crate::entry::image_uses::uses(local))
                .find(|local| local.is_file())
        });
        match local.as_deref().map(HostPath::from_path) {
            Some(Ok(local)) => image.path = local,
            _ if foreign => left.push(index),
            _ => {}
        }
    }
    left
}

/// Points a restored run's tools drive at this node's tools pool: a checkpoint names the image
/// where the node that captured it pooled it, and every node pools a tools image under its own
/// data directory by its digest. An image this node does not pool is left as named.
pub(crate) fn localize_tools(tools: &mut ToolsDrive, data_dir: &Path) {
    let pin = PoolPin {
        digest: tools.image.digest,
        size: tools.image.size_bytes,
        copy: None,
    };
    let local = pin.path(data_dir);
    let pooled = std::fs::metadata(&local)
        .is_ok_and(|meta| meta.is_file() && meta.len() == tools.image.size_bytes);
    if local.as_path() == tools.image.path.as_path() || !pooled {
        return;
    }
    if let Ok(path) = HostPath::from_path(&local) {
        tools.image.path = path;
    }
}

fn host_path(path: &Path) -> Result<HostPath> {
    HostPath::from_path(path).map_err(|error| invalid(error.to_string()))
}

fn decode(bytes: &[u8]) -> Result<DiskChainDocument> {
    DiskChainDocument::decode(bytes)
        .map(|frozen| frozen.into_parts().0)
        .map_err(|error| EngineError::undecoded("a template's chain", &error))
}

/// The guest and the root's sectors of a whole disk of `runtime` on a node of `own`: it boots only
/// under the node's exact runtime, its system, its firmware, its sectors and its shape.
pub(super) fn whole_disk_vm(
    runtime: &agentrun_artifact_format::Runtime,
    own: Option<&agentrun_artifact_format::Runtime>,
) -> Result<(GuestRuntime, BlockSize)> {
    if own != Some(runtime) {
        return Err(EngineError::refused(agentrun_launch::Refusal::new(
            agentrun_launch::RefusalCode::NodeInfeasible,
            "a whole disk boots only under this node's own runtime",
        )));
    }
    let Boot::Uefi { disk, .. } = &runtime.boot else {
        return Err(invalid("a whole disk's runtime boots UEFI firmware"));
    };
    // The guest sees the sectors its partition table was written in: at another size its firmware
    // finds none.
    let sectors = BlockSize::try_from(disk.logical_sector_bytes)
        .map_err(|error| invalid(format!("the root's sectors: {error}")))?;
    let guest = GuestRuntime {
        os: runtime.platform.os.into(),
        architecture: runtime.platform.architecture.into(),
        boot: GuestBoot::Uefi,
    };
    Ok((guest, sectors))
}

/// What a version's start makes of its VM: the sentry's boot line, the hooks a capture and a
/// restore run, the access-time mode of its writable disks, and the size of its `/dev/shm`.
struct StartShape {
    boot_args: Option<String>,
    hooks: TemplateHooks,
    disk_atime: agentrun_vmm_ir::DiskAtime,
    dev_shm_mib: Option<u32>,
}

impl StartShape {
    /// The shape `asked` makes of a VM of `runtime` over `base`; none keeps the base's.
    fn of(
        asked: Option<&internal::TemplateStartVm>,
        runtime: GuestRuntime,
        base: &crate::entry::GuestBase,
    ) -> Result<Self> {
        let Some(asked) = asked else {
            return Ok(StartShape {
                boot_args: None,
                hooks: TemplateHooks::default(),
                disk_atime: base.disk_atime,
                dev_shm_mib: None,
            });
        };
        let boot_args = match &asked.sentry {
            None => None,
            Some(options) => {
                if runtime.os != GuestOs::Linux || runtime.architecture != GuestArch::X86_64 {
                    return Err(EngineError::refused(agentrun_launch::Refusal::new(
                        agentrun_launch::RefusalCode::NodeInfeasible,
                        "a sentry guest is an x86_64 Linux guest",
                    )));
                }
                let sentry = crate::entry::register::sentry_arguments(options)?;
                Some(crate::entry::register::sentry_boot_line(
                    &base.boot_args,
                    &sentry,
                )?)
            }
        };
        Ok(StartShape {
            boot_args,
            hooks: TemplateHooks {
                before_checkpoint: asked.before_checkpoint,
                after_restore: asked.after_restore,
            },
            disk_atime: match asked.disk_atime {
                None => base.disk_atime,
                Some(internal::DiskAtime::Noatime) => agentrun_vmm_ir::DiskAtime::Noatime,
                Some(internal::DiskAtime::Relatime) => agentrun_vmm_ir::DiskAtime::Relatime,
            },
            dev_shm_mib: asked.dev_shm_mib,
        })
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// The pull of the registered template `root` names: its VM over the decoded root and
    /// images and the pinned tools, and what the pull fetches.
    pub fn registered_pull(&self, root: RegisteredRoot) -> Result<TemplatePull> {
        let core = &self.core;
        let base = core.settings.guest_base.as_ref().ok_or_else(|| {
            unsupported("a registered template: the node has no guest base to build its VM from")
        })?;
        let data_dir = &core.settings.data_dir;
        let template = &root.template;
        let tools = template
            .tools
            .as_ref()
            .ok_or_else(|| unsupported("a registered template that pins no tools image"))?;
        // No byte of an image is fetched for a daemon that this node was not tested with.
        if let Some(daemon) = &tools.envd {
            crate::envd::check_release(daemon, &format!("the tools image {}", tools.file.digest))?;
        }
        let upper = decode(&root.root)?;
        let upper_path = decoded_path(data_dir, &upper);
        let mut pool = vec![tools.file.clone()];
        let (runtime, layout, block_size, overlay, kernel) = match &upper.root {
            RootRole::OverlayUpper {
                direct, runtime, ..
            } => {
                // A node whose guests boot UEFI boots whole disks alone.
                if base.root_runtime.is_some() {
                    return Err(EngineError::refused(agentrun_launch::Refusal::new(
                        agentrun_launch::RefusalCode::NodeInfeasible,
                        "an overlay root boots a Linux kernel: this node's guests boot UEFI",
                    )));
                }
                let runtime = match runtime {
                    None => GuestRuntime::linux(base.runtime.architecture),
                    Some(runtime) => {
                        if !matches!(runtime.boot, Boot::LinuxKernel) {
                            return Err(invalid("an overlay root's runtime boots a Linux kernel"));
                        }
                        GuestRuntime {
                            os: runtime.platform.os.into(),
                            architecture: runtime.platform.architecture.into(),
                            boot: GuestBoot::LinuxKernel,
                        }
                    }
                };
                if tools.agent_disk {
                    return Err(invalid(
                        "an overlay root boots a tools drive, not an agent disk",
                    ));
                }
                let images = root
                    .images
                    .iter()
                    .map(|bytes| {
                        let document = decode(bytes)?;
                        Ok(ImageFile {
                            path: host_path(&decoded_path(data_dir, &document))?,
                            digest: document.subject,
                            size_bytes: document.virtual_size,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                let kernel = match template.kernel_of(self.virt())? {
                    Some(_) if runtime.os == GuestOs::Android => {
                        return Err(invalid(
                            "an Android guest boots its node's own kernel, and its version pins one",
                        ));
                    }
                    Some(pin) => {
                        pool.push(pin.clone());
                        Some(host_path(&pin.path(data_dir))?)
                    }
                    None => base.kernel.clone(),
                };
                let overlay = OverlayStack {
                    images,
                    direct: direct.clone(),
                    transport: image_transport(&core.settings),
                    served: std::collections::BTreeMap::new(),
                };
                let blocks = BlockSize::B4096;
                (
                    runtime,
                    RootLayout::OverlayUpper,
                    blocks,
                    Some(overlay),
                    kernel,
                )
            }
            RootRole::WholeDisk { runtime } => {
                let (runtime, sectors) = whole_disk_vm(runtime, base.root_runtime.as_ref())?;
                if !tools.agent_disk {
                    return Err(invalid(
                        "a whole disk boots an agent disk, not a tools drive",
                    ));
                }
                (runtime, RootLayout::WholeDisk, sectors, None, None)
            }
            other => {
                return Err(invalid(format!(
                    "a template root is an overlay upper or a whole disk, not `{}`",
                    other.kind()
                )));
            }
        };
        if runtime != base.runtime {
            let named = |runtime: &GuestRuntime| {
                format!("{} {}", runtime.architecture.as_str(), runtime.os.as_str())
            };
            return Err(EngineError::refused(agentrun_launch::Refusal::new(
                agentrun_launch::RefusalCode::NodeInfeasible,
                format!(
                    "the template's guests are {} ones, and this node boots {}",
                    named(&runtime),
                    named(&base.runtime)
                ),
            )));
        }
        if tools.architecture != runtime.architecture {
            return Err(invalid(
                "the pinned tools image serves another architecture than the root's",
            ));
        }
        let shape = StartShape::of(template.start_vm.as_ref(), runtime, base)?;
        let size = base.default_size;
        let boot =
            BootShape::at_create(size, None, None).map_err(|error| invalid(error.to_string()))?;
        let spec = VmSpec {
            runtime,
            boot,
            size,
            cpu_template: ObjectDigest::from_bytes([0; 32]),
            limits: SandboxLimits::UNLIMITED,
            priority: SandboxClass::LatencySensitive,
            root: Root::Block {
                layout,
                backing: RootBacking::LocalChain {
                    writer: host_path(&upper_path)?,
                    size_bytes: upper.virtual_size,
                },
                block_size,
            },
            tools: ToolsDrive {
                image: ImageFile {
                    path: host_path(&tools.file.path(data_dir))?,
                    digest: tools.file.digest,
                    size_bytes: tools.file.size,
                },
                agent_wire: tools.agent_wire,
                envd: tools.envd.clone(),
            },
            overlay,
            data_disks: Vec::new(),
            filesystems: Vec::new(),
            nics: Vec::new(),
            metadata_service: false,
            free_page_hinting: base.free_page_hinting,
            disk_atime: shape.disk_atime,
            dev_shm_mib: shape.dev_shm_mib,
            sentry: shape.boot_args.is_some(),
            root_keeps_versions: false,
        };
        let description = VmDescription::new(spec.clone())
            .map_err(|error| invalid(format!("the template's VM: {error}")))?;
        check_description(&description, core.driver.capabilities(), &HostProofs::ALL)
            .map_err(|error| unsupported(format!("the template's VM: {error}")))?;
        let identity = serde_json::json!({
            "artifact": template.artifact,
            "root": template.manifest.to_string(),
        });
        Ok(TemplatePull {
            origin: template.origin.clone(),
            source: template.manifest.to_string(),
            template: ResolvedTemplate {
                reference: template.artifact.clone(),
                identity: Some(identity),
                spec,
                disk_mib: upper.virtual_size.div_ceil(1 << 20),
                kernel,
                boot_args: shape.boot_args.unwrap_or_else(|| base.boot_args.clone()),
                hooks: shape.hooks,
                agent_wire: tools.agent_wire.major,
                network_adapter_profile_version: base.network_adapter_profile_version,
            },
            disk: TemplateDisk::Chain {
                document: root.root.clone(),
            },
            images: root.images.clone(),
            pool,
            copies: template.copies.clone(),
        })
    }

    /// The kind of node this is; none where no KVM runs its guests.
    pub fn virt(&self) -> Option<internal::Virt> {
        virt_of(&self.driver().restore_format_key())
    }

    /// Whether the node holds the template `reference` names: a start of it pulls nothing.
    pub fn holds_template(&self, reference: &str) -> bool {
        self.core.assembly.resolve_template(reference).is_ok()
    }
}

/// Reads the documents of a reference through `reads`: the engine's [`Engine::registered_pull`]
/// builds its VM.
pub fn read_reference(
    reads: &dyn PublicationReads,
    reference: &internal::RegisteredTemplateRef,
    deadline_unix_ms: u64,
) -> std::result::Result<RegisteredRoot, BoxError> {
    let template = RegisteredTemplate::from_reference(reference).map_err(BoxError::new)?;
    read_registered(reads, template, deadline_unix_ms).map_err(BoxError::new)
}

#[cfg(test)]
#[path = "registered.test.rs"]
mod tests;
