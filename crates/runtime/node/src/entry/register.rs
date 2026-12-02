//! Templates on the node: a node-configured template's registration.
//!
//! A name is an alias for one identity, the backend and the root's manifest digest: registering
//! other content under a held name is a conflict, the same content is idempotent. A name is 1 to
//! 128 bytes of `[A-Za-z0-9_.-]`. A registration checks that the backend is the linked one, the
//! guest runtime the node's, the root an overlay upper, the start's argv not empty and with no
//! empty argument, no mount declared, the root's size above zero, and that a device-only VM
//! specification (1 vCPU, 1 MiB) passes the driver. The manifest is read at registration only,
//! from an absolute path within its size bound, and the lowers' manifests from the files their
//! digests name beside it, in attach order. Each image is decoded once into the decoded store
//! from the objects the manifests name in the same directory (a complete-local origin, as
//! `agentrun-remote-image encode-overlay` writes it). The registration saves the row, then holds
//! the template, whose record survives a restart.
//!
//! The VM is the node's guest kit: its runtime, its tools drive, its kernel and base command
//! line, its default size; the template contributes its root and its overlay stack.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use agentrun_artifact_format::{
    ArtifactKind, DiskChainDocument, MAX_CHAIN_DOCUMENT_BYTES, MAX_MANIFEST_BYTES, Manifest,
    RootRole,
};
use agentrun_domain::{BootShape, SandboxClass, SandboxLimits, Size};
use agentrun_identity::{ContentDigest, ObjectDigest};
use agentrun_node_store::{BodyCodec, TemplateRow, WriterUse};
use agentrun_vmm_driver::Driver;
use agentrun_vmm_driver::validate::check_description;
use agentrun_vmm_ir::{
    BlockSize, DiskAtime, GuestRuntime, HostPath, HostProofs, ImageFile, OverlayStack,
    OverlayTransport, Root, RootBacking, RootLayout, ToolsDrive, VmDescription, VmSpec,
};
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::{Core, Engine};
use crate::error::{EngineError, Result, StoreSnafu};
use crate::subsystems::{ResolvedTemplate, TemplateHooks};

/// The longest template name.
const NAME_MAX_BYTES: usize = 128;

/// The node's guest kit: what every VM of a node-configured template boots with besides its
/// root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestKit {
    /// The one guest runtime the node boots.
    pub runtime: GuestRuntime,
    /// The tools drive: the image a Linux guest boots from, and its agent's wire.
    pub tools: ToolsDrive,
    /// The guest kernel of a kernel-booted guest.
    pub kernel: Option<HostPath>,
    /// The node's base command line.
    pub boot_args: String,
    /// The size a boot that names none runs at.
    pub default_size: Size,
    /// The access-time mode of the guest's writable disks.
    pub disk_atime: DiskAtime,
    /// Whether the guest reports its free pages.
    pub free_page_hinting: bool,
    /// The guest's network profile.
    pub network_adapter_profile_version: u32,
}

impl GuestKit {
    /// The kit the node file gives a node of `backend` whose guests are of `architecture`,
    /// booting `tools`: the backend's runtime, kernel and base command line, the machine's
    /// default size and free page reporting, the template section's access-time mode (`noatime`
    /// where it names none).
    pub fn of_node_file(
        control: &agentrun_node_config::ControlSection<'_>,
        backend: agentrun_node_config::Backend,
        architecture: agentrun_vmm_ir::GuestArch,
        tools: ToolsDrive,
    ) -> Result<GuestKit> {
        let vmm = control.vmm;
        // Only Firecracker's section names another guest system than Linux.
        let (os, kernel, boot_args) = match backend {
            agentrun_node_config::Backend::CloudHv => (
                agentrun_vmm_ir::GuestOs::Linux,
                vmm.cloud_hv.kernel.as_ref(),
                vmm.cloud_hv.boot_args.clone(),
            ),
            _ => (
                match vmm.firecracker.runtime.platform.os {
                    agentrun_node_config::GuestOs::Linux => agentrun_vmm_ir::GuestOs::Linux,
                    agentrun_node_config::GuestOs::Android => agentrun_vmm_ir::GuestOs::Android,
                },
                vmm.firecracker.kernel.as_ref(),
                vmm.firecracker.boot_args.clone(),
            ),
        };
        let machine = control.machine;
        let default_size = Size::new(machine.default_vcpus, machine.default_mem_mib)
            .map_err(|error| invalid(error.to_string()))?;
        let disk_atime = match control.template.disk_atime.as_deref() {
            None | Some("noatime") => DiskAtime::Noatime,
            Some("relatime") => DiskAtime::Relatime,
            Some(other) => return Err(invalid(format!("template.disk_atime {other}"))),
        };
        Ok(GuestKit {
            runtime: GuestRuntime {
                os,
                architecture,
                boot: agentrun_vmm_ir::GuestBoot::LinuxKernel,
            },
            tools,
            kernel: kernel.map(|path| host_path(path)).transpose()?,
            boot_args: boot_args.unwrap_or_default(),
            default_size,
            disk_atime,
            free_page_hinting: machine.balloon_free_page_reporting,
            network_adapter_profile_version: 1,
        })
    }
}

/// A registration of a node-configured template.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateRegistration {
    /// The template's name.
    pub name: String,
    /// The backend it runs on, as the node's capabilities spell it.
    pub backend: String,
    /// The absolute path of its root's manifest.
    pub manifest: PathBuf,
    /// Its mount slots.
    pub mounts: Vec<serde_json::Value>,
    /// Its start, in the public start's shape.
    pub start: Option<serde_json::Value>,
}

/// What names a template's content: its backend and its root's manifest digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateIdentity {
    /// The backend.
    pub backend: String,
    /// The root's manifest digest.
    pub root: ContentDigest,
}

/// What a registration answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegisterOutcome {
    /// The name now holds the template.
    Registered(TemplateIdentity),
    /// The name held the same content already.
    Held(TemplateIdentity),
    /// The name holds other content.
    Conflict {
        /// What the name holds.
        held: TemplateIdentity,
    },
}

/// The row a registration saves.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct RegisteredRow {
    identity: TemplateIdentity,
    manifest: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start: Option<serde_json::Value>,
}

/// One image of the root, decoded into the decoded store.
#[derive(Clone, Debug)]
struct Decoded {
    path: PathBuf,
    digest: ObjectDigest,
    size: u64,
}

/// The root a manifest names: its upper and its lowers in attach order, and its direct subtrees.
#[derive(Clone, Debug)]
struct ConfiguredRoot {
    upper: (Manifest, DiskChainDocument),
    lowers: Vec<(Manifest, DiskChainDocument)>,
    direct: Vec<String>,
    runtime: Option<agentrun_artifact_format::Runtime>,
}

fn invalid(what: impl Into<String>) -> EngineError {
    EngineError::invalid(what)
}

fn unsupported(what: impl Into<String>) -> EngineError {
    EngineError::Unsupported {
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

/// Checks a template name: 1 to 128 bytes of `[A-Za-z0-9_.-]`.
pub fn check_template_name(name: &str) -> Result<()> {
    let fits = !name.is_empty()
        && name.len() <= NAME_MAX_BYTES
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
    if fits {
        Ok(())
    } else {
        Err(invalid(
            "a template name is 1 to 128 bytes of [A-Za-z0-9_.-]",
        ))
    }
}

/// Checks a start's argv where it names one: not empty, and no argument empty.
fn check_start(start: Option<&serde_json::Value>) -> Result<()> {
    let Some(start) = start else {
        return Ok(());
    };
    let Some(argv) = start.get("argv") else {
        return Ok(());
    };
    let arguments = argv
        .as_array()
        .ok_or_else(|| invalid("a start's argv is a list of strings"))?;
    if arguments.is_empty() {
        return Err(invalid("a start's argv is not empty"));
    }
    if arguments
        .iter()
        .any(|argument| argument.as_str().is_none_or(str::is_empty))
    {
        return Err(invalid("a start's argv holds no empty argument"));
    }
    if start.get("sentry").and_then(serde_json::Value::as_bool) == Some(true) {
        return Err(unsupported(
            "a sentry start of a node-configured template on this node",
        ));
    }
    Ok(())
}

/// Reads at most `bound` bytes of `path`; a longer file is refused.
fn read_bounded(path: &Path, bound: usize, what: &str) -> Result<Vec<u8>> {
    let file = fs::File::open(path).map_err(io("open a template's file", path))?;
    let mut bytes = Vec::new();
    file.take(u64::try_from(bound).unwrap_or(u64::MAX).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(io("read a template's file", path))?;
    if bytes.len() > bound {
        return Err(invalid(format!("{what} is above {bound} bytes")));
    }
    Ok(bytes)
}

/// The manifest at `path`, which its directory names by its digest where `expected` says so.
fn read_manifest(path: &Path, expected: Option<ContentDigest>) -> Result<Manifest> {
    let bytes = read_bounded(path, MAX_MANIFEST_BYTES, "a manifest")?;
    let frozen = Manifest::decode(&bytes)
        .map_err(|error| invalid(format!("the manifest {}: {error}", path.display())))?;
    if expected.is_some_and(|digest| digest != frozen.digest()) {
        return Err(invalid(format!(
            "the manifest {} is not the content its name digests",
            path.display()
        )));
    }
    let manifest = frozen.document().clone();
    if manifest.kind != ArtifactKind::Rootfs {
        return Err(invalid(format!(
            "the manifest {} names no root image",
            path.display()
        )));
    }
    Ok(manifest)
}

/// The disk chain document a manifest's `chain` blob names, from `dir`.
fn read_chain(dir: &Path, manifest: &Manifest) -> Result<DiskChainDocument> {
    let blob = manifest
        .blobs
        .iter()
        .find(|blob| blob.name == "chain")
        .ok_or_else(|| invalid("a root image's manifest names no chain"))?;
    let path = dir.join(blob.digest.to_string());
    let bytes = read_bounded(&path, MAX_CHAIN_DOCUMENT_BYTES, "a disk chain document")?;
    if ObjectDigest::of_bytes(&bytes) != blob.digest {
        return Err(invalid(format!(
            "the chain {} is not the content its manifest names",
            path.display()
        )));
    }
    let document = DiskChainDocument::decode(&bytes)
        .map_err(|error| invalid(format!("the chain {}: {error}", path.display())))?;
    Ok(document.into_parts().0)
}

/// The root the manifest at `path` names: an overlay upper, its layers and, over two or more,
/// its image of metadata, each read from the file its digest names in the same directory.
fn read_root(path: &Path) -> Result<(ContentDigest, ConfiguredRoot)> {
    let dir = path
        .parent()
        .ok_or_else(|| invalid("a manifest path names its directory"))?;
    let bytes = read_bounded(path, MAX_MANIFEST_BYTES, "a manifest")?;
    let root_digest = Manifest::decode(&bytes)
        .map_err(|error| invalid(format!("the manifest {}: {error}", path.display())))?
        .digest();
    let upper = read_manifest(path, None)?;
    let upper_chain = read_chain(dir, &upper)?;
    let (layers, metadata, direct, runtime) = match &upper_chain.root {
        RootRole::OverlayUpper {
            layers,
            metadata,
            direct,
            runtime,
        } => (layers.clone(), *metadata, direct.clone(), *runtime),
        RootRole::WholeDisk { .. } => {
            return Err(unsupported(
                "a whole disk root: this node boots the Linux kernel of its guest kit",
            ));
        }
        other => {
            return Err(invalid(format!(
                "a template root is an overlay upper or a whole disk, not `{}`",
                other.kind()
            )));
        }
    };
    let mut lowers = Vec::with_capacity(layers.len() + 1);
    if let Some(metadata) = metadata {
        let manifest = read_manifest(&dir.join(metadata.to_string()), Some(metadata))?;
        let chain = read_chain(dir, &manifest)?;
        if chain.root
            != (RootRole::OverlayMetadata {
                layers: layers.clone(),
            })
        {
            return Err(invalid(
                "the image of metadata is not over the upper's layers",
            ));
        }
        lowers.push((manifest, chain));
    }
    for layer in &layers {
        let manifest = read_manifest(&dir.join(layer.to_string()), Some(*layer))?;
        let chain = read_chain(dir, &manifest)?;
        if chain.root != RootRole::OverlayLower {
            return Err(invalid("a layer the upper names is not an overlay lower"));
        }
        lowers.push((manifest, chain));
    }
    Ok((
        root_digest,
        ConfiguredRoot {
            upper: (upper, upper_chain),
            lowers,
            direct,
            runtime,
        },
    ))
}

/// Decodes `document` (its objects in `dir`) into the decoded store of `data_dir`, once.
fn decode_image(data_dir: &Path, dir: &Path, document: &DiskChainDocument) -> Result<Decoded> {
    let store = data_dir.join("decoded");
    fs::create_dir_all(&store).map_err(io("create the decoded store", &store))?;
    let path = store.join(format!("{}.img", document.assembly_digest()).replace(':', "-"));
    let held = fs::metadata(&path).is_ok_and(|meta| meta.len() == document.virtual_size);
    if !held {
        let layers: Vec<PathBuf> = document
            .lowers
            .iter()
            .map(|layer| dir.join(layer.name.to_string()))
            .collect();
        super::pull::decode_chain(document, &layers, &path)?;
    }
    Ok(Decoded {
        path,
        digest: document.subject,
        size: document.virtual_size,
    })
}

/// Whether every read-only image and the root's file a template's VM names is on disk.
fn images_present(spec: &VmSpec) -> bool {
    let root = match &spec.root {
        Root::Block { backing, .. } => backing.attach_path(),
        Root::Pmem { image } => &image.path,
    };
    std::iter::once(root)
        .chain(
            spec.overlay
                .iter()
                .flat_map(|o| o.images.iter().map(|i| &i.path)),
        )
        .all(|path| fs::metadata(path.as_path()).is_ok())
}

fn host_path(path: &Path) -> Result<HostPath> {
    HostPath::from_path(path).map_err(|error| invalid(error.to_string()))
}

/// The template's VM: the kit's runtime, tools drive and default size, its writable disk over
/// `upper` and its lowers as read-only drives.
fn template_spec(
    kit: &GuestKit,
    upper: &Decoded,
    lowers: &[Decoded],
    direct: Vec<String>,
    size: Size,
) -> Result<VmSpec> {
    let boot = BootShape::at_create(size, None, None).map_err(|e| invalid(e.to_string()))?;
    let images = lowers
        .iter()
        .map(|image| {
            Ok(ImageFile {
                path: host_path(&image.path)?,
                digest: image.digest,
                size_bytes: image.size,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(VmSpec {
        runtime: kit.runtime,
        boot,
        size,
        cpu_template: ObjectDigest::from_bytes([0; 32]),
        limits: SandboxLimits::UNLIMITED,
        priority: SandboxClass::LatencySensitive,
        root: Root::Block {
            layout: RootLayout::OverlayUpper,
            backing: RootBacking::LocalChain {
                writer: host_path(&upper.path)?,
                size_bytes: upper.size,
            },
            block_size: BlockSize::B4096,
        },
        tools: kit.tools.clone(),
        overlay: Some(OverlayStack {
            images,
            direct,
            transport: OverlayTransport::Block,
        }),
        data_disks: Vec::new(),
        filesystems: Vec::new(),
        nics: Vec::new(),
        metadata_service: false,
        free_page_hinting: kit.free_page_hinting,
        disk_atime: kit.disk_atime,
        sentry: false,
    })
}

/// The backend a node file's template names, as the node's capabilities spell it.
fn configured_backend(backend: agentrun_node_config::Backend) -> &'static str {
    match backend {
        agentrun_node_config::Backend::Firecracker => "firecracker",
        agentrun_node_config::Backend::CloudHv => "cloud-hypervisor",
        agentrun_node_config::Backend::Simulated => "simulated",
        agentrun_node_config::Backend::Auto => "auto",
    }
}

/// The registrations the node file's `[template.artifacts]` names, by name: each with its
/// remote root's manifest, its mount slots and its start.
pub fn configured_registrations(
    settings: &agentrun_node_config::TemplateSettings,
) -> Vec<std::result::Result<TemplateRegistration, String>> {
    settings
        .artifacts
        .iter()
        .map(|(name, template)| {
            let Some(root) = &template.remote_rootfs else {
                return Err(format!("template {name} names no remote root"));
            };
            let mounts = template
                .mounts
                .iter()
                .map(serde_json::to_value)
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|error| format!("template {name}'s mounts: {error}"))?;
            let start = template
                .start
                .as_ref()
                .map(serde_json::to_value)
                .transpose()
                .map_err(|error| format!("template {name}'s start: {error}"))?;
            Ok(TemplateRegistration {
                name: name.clone(),
                backend: configured_backend(template.backend).to_owned(),
                manifest: root.manifest_path.clone(),
                mounts,
                start,
            })
        })
        .collect()
}

impl<D: Driver + 'static> Engine<D> {
    /// Registers every template the node file's `[template.artifacts]` names, once its inventory
    /// ended: a template that does not register (its root gone, its name held by other content)
    /// is skipped with a warning, and the node serves on. Answers how many the node holds.
    pub fn register_configured(&self, settings: &agentrun_node_config::TemplateSettings) -> usize {
        let mut held = 0;
        for registration in configured_registrations(settings) {
            let registration = match registration {
                Ok(registration) => registration,
                Err(reason) => {
                    tracing::warn!(%reason, "a configured template is skipped");
                    continue;
                }
            };
            match self.register_template(&registration) {
                Ok(RegisterOutcome::Registered(_) | RegisterOutcome::Held(_)) => held += 1,
                Ok(RegisterOutcome::Conflict { held }) => tracing::warn!(
                    template = %registration.name,
                    held = %held.root,
                    "a configured template's name holds other content: it is skipped"
                ),
                Err(error) => tracing::warn!(
                    template = %registration.name,
                    %error,
                    "a configured template does not register: it is skipped"
                ),
            }
        }
        held
    }

    /// Registers a node-configured template: checked, its images decoded, its row saved, then
    /// held. The same content under its name answers what it holds; other content a conflict.
    pub fn register_template(
        &self,
        registration: &TemplateRegistration,
    ) -> Result<RegisterOutcome> {
        let core = &self.core;
        core.check_alive()?;
        check_template_name(&registration.name)?;
        let backend = core.driver.capabilities().backend.as_str();
        if registration.backend != backend {
            return Err(invalid(format!(
                "backend {} is not the node's linked backend {backend}",
                registration.backend
            )));
        }
        check_start(registration.start.as_ref())?;
        if !registration.mounts.is_empty() {
            return Err(unsupported(
                "mount slots of a node-configured template: a live mount is never declared, and this node prepares no scratch base",
            ));
        }
        if !registration.manifest.is_absolute() {
            return Err(invalid("a template's manifest path is absolute"));
        }
        let kit = core
            .settings
            .guest
            .as_ref()
            .ok_or_else(|| unsupported("a template registration: the node has no guest kit"))?;
        let (root_digest, root) = read_root(&registration.manifest)?;
        let identity = TemplateIdentity {
            backend: backend.to_owned(),
            root: root_digest,
        };
        let held = core
            .store
            .node()
            .read(|view| view.template(&registration.name))
            .context(StoreSnafu)?;
        if let Some(row) = &held {
            let saved: RegisteredRow = row.body.decode("templates").context(StoreSnafu)?;
            if saved.identity != identity {
                return Ok(RegisterOutcome::Conflict {
                    held: saved.identity,
                });
            }
            // A held template whose images are gone (a decoded store emptied) is decoded again.
            let whole = core
                .assembly
                .resolve_template(&registration.name)
                .is_ok_and(|template| images_present(&template.spec));
            if whole {
                return Ok(RegisterOutcome::Held(identity));
            }
        }
        if let Some(runtime) = &root.runtime {
            let wanted = GuestRuntime {
                os: runtime.platform.os.into(),
                architecture: runtime.platform.architecture.into(),
                boot: kit.runtime.boot,
            };
            if wanted != kit.runtime
                || !matches!(runtime.boot, agentrun_artifact_format::Boot::LinuxKernel)
            {
                return Err(EngineError::refused(agentrun_launch::Refusal::new(
                    agentrun_launch::RefusalCode::NodeInfeasible,
                    "the root's guest runtime is not the node's",
                )));
            }
        }
        let dir = registration
            .manifest
            .parent()
            .ok_or_else(|| invalid("a manifest path names its directory"))?;
        let data_dir = &core.settings.data_dir;
        let upper = decode_image(data_dir, dir, &root.upper.1)?;
        if upper.size == 0 {
            return Err(invalid("a template's writable disk is above 0 bytes"));
        }
        let lowers = root
            .lowers
            .iter()
            .map(|(_, document)| decode_image(data_dir, dir, document))
            .collect::<Result<Vec<_>>>()?;
        let device_only = Size::new(1, 1).map_err(|e| invalid(e.to_string()))?;
        let probe = template_spec(kit, &upper, &lowers, root.direct.clone(), device_only)?;
        let probe = VmDescription::new(probe).map_err(|error| invalid(error.to_string()))?;
        check_description(&probe, core.driver.capabilities(), &HostProofs::ALL)
            .map_err(|error| unsupported(error.to_string()))?;
        let spec = template_spec(kit, &upper, &lowers, root.direct, kit.default_size)?;
        VmDescription::new(spec.clone()).map_err(|error| invalid(error.to_string()))?;
        let identity_value =
            serde_json::to_value(&identity).map_err(|error| EngineError::Record {
                what: "a template's identity",
                error,
                location: snafu::location!(),
            })?;
        let template = ResolvedTemplate {
            reference: registration.name.clone(),
            identity: Some(identity_value),
            spec,
            disk_mib: upper.size.div_ceil(1 << 20),
            kernel: kit.kernel.clone(),
            boot_args: kit.boot_args.clone(),
            hooks: TemplateHooks::default(),
            agent_wire: kit.tools.agent_wire.major,
            network_adapter_profile_version: kit.network_adapter_profile_version,
        };
        let row = TemplateRow {
            name: registration.name.clone(),
            registered_at_ms: core.now_ms(),
            body: BodyCodec::json(
                "templates",
                &RegisteredRow {
                    identity: identity.clone(),
                    manifest: registration.manifest.clone(),
                    start: registration.start.clone(),
                },
            )
            .context(StoreSnafu)?,
        };
        // The name's row is read again in the writing transaction: a registration of other
        // content that saved first wins, and this one answers the conflict.
        let raced = core
            .store
            .node()
            .write(WriterUse::TemplatePulls, |txn| {
                if let Some(saved) = txn.template(&registration.name)? {
                    let saved: RegisteredRow = saved.body.decode("templates")?;
                    if saved.identity != identity {
                        return Ok(Some(saved.identity));
                    }
                }
                txn.put_template(&row)?;
                Ok(None)
            })
            .context(StoreSnafu)?;
        if let Some(held) = raced {
            return Ok(RegisterOutcome::Conflict { held });
        }
        core.assembly
            .install_pulled(&template, Some(&upper.path))
            .map_err(|error| Core::<D>::subsystem("start assembly", "hold a template", error))?;
        Ok(match held {
            Some(_) => RegisterOutcome::Held(identity),
            None => RegisterOutcome::Registered(identity),
        })
    }
}

#[cfg(test)]
#[path = "register.test.rs"]
mod tests;
