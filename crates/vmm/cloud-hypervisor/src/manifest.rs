//! A Cloud Hypervisor checkpoint's manifest, `sandbox-manifest.json` (schema 12): its restore
//! format, its template, its compatibility shape (no host path), its disks and its memory.
//!
//! The manifest refuses an unknown field. Its restore format is a format key, never a version
//! string compared for containment. Beside the schema's fields it records the VM's description
//! (`spec`), the one place `describe_snapshot` reads the VM from.

use std::fs;
use std::io;
use std::path::Path;

use agentrun_artifact_format::AgentVersion;
use agentrun_domain::BootShape;
use agentrun_error::Disposition;
use agentrun_identity::ObjectDigest;
use agentrun_vmm_driver::{DriverError, MemoryForm, Result};
use agentrun_vmm_ir::{
    BlockSize, DiskAtime, GuestRuntime, NicLink, OverlayTransport, RestoreFormatKey, Root,
    RootBacking, RootLayout, VmDescription,
};
use serde::{Deserialize, Serialize};

use crate::api::model::InputKind;
use crate::desktop::POINTERS;
use crate::restore::{SANDBOX_MANIFEST_FILE, write_atomically};

/// The manifest's schema.
pub const SCHEMA_VERSION: u32 = 12;
/// The backend's name in the manifest.
pub const BACKEND: &str = "cloud-hypervisor";

/// What the root is, without its path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootShape {
    pub layout: RootLayout,
    pub kind: RootKind,
    pub size_bytes: u64,
    pub block_size: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<ObjectDigest>,
}

/// The root's backing kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RootKind {
    Image,
    LocalChain,
    Device,
    Pmem,
}

/// One image of the shape: its digest and size.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageShape {
    pub digest: ObjectDigest,
    pub size_bytes: u64,
}

/// The overlay stack, without paths.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LowerShape {
    pub images: Vec<ImageShape>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub direct: Vec<String>,
    pub transport: OverlayTransport,
}

/// A data disk, without its path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskShape {
    pub size_bytes: u64,
    pub read_only: bool,
    pub scratch: bool,
    pub block_size: u32,
}

/// A NIC as the guest sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NicShape {
    pub mac: String,
    pub queue_pairs: u16,
    /// What the guest configured it with, where it keeps that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<NicLink>,
}

/// A filesystem device, without its socket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsShape {
    pub tag: String,
    pub num_queues: u16,
    pub queue_size: u16,
}

/// The tools drive, without its path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolsShape {
    pub digest: ObjectDigest,
    pub size_bytes: u64,
    pub agent_wire: String,
}

/// The devices of a desktop, without their paths. The display's size and format are the product's
/// and never differ.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesktopShape {
    /// The pointers in the order of their slots.
    pub inputs: Vec<InputKind>,
}

/// A checkpoint's compatibility shape: what a restoring VM must equal, with no host path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompatibilityShape {
    pub runtime: GuestRuntime,
    pub cpu_template: ObjectDigest,
    pub boot: BootShape,
    pub rootfs: RootShape,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lower: Option<LowerShape>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disks: Vec<DiskShape>,
    pub metadata_service: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nics: Vec<NicShape>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filesystems: Vec<FsShape>,
    pub tools: ToolsShape,
    pub disk_atime: DiskAtime,
    /// Absent for a VM with no display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop: Option<DesktopShape>,
}

fn block(size: BlockSize) -> u32 {
    size.bytes()
}

impl CompatibilityShape {
    /// The shape of a VM.
    pub fn of(description: &VmDescription) -> Self {
        let spec = description.spec();
        let rootfs = match &spec.root {
            Root::Block {
                layout,
                backing,
                block_size,
            } => RootShape {
                layout: *layout,
                kind: match backing {
                    RootBacking::Image { .. } => RootKind::Image,
                    RootBacking::LocalChain { .. } => RootKind::LocalChain,
                    RootBacking::DeviceUnderWriter { .. } => RootKind::Device,
                },
                size_bytes: backing.size_bytes(),
                block_size: block(*block_size),
                digest: match backing {
                    RootBacking::Image { image } => Some(image.digest),
                    _ => None,
                },
            },
            Root::Pmem { image } => RootShape {
                layout: RootLayout::OverlayUpper,
                kind: RootKind::Pmem,
                size_bytes: image.size_bytes,
                block_size: 4096,
                digest: Some(image.digest),
            },
        };
        CompatibilityShape {
            runtime: spec.runtime,
            cpu_template: spec.cpu_template,
            boot: spec.boot,
            rootfs,
            lower: spec.overlay.as_ref().map(|overlay| LowerShape {
                images: overlay
                    .images
                    .iter()
                    .map(|image| ImageShape {
                        digest: image.digest,
                        size_bytes: image.size_bytes,
                    })
                    .collect(),
                direct: overlay.direct.clone(),
                transport: overlay.transport,
            }),
            disks: spec
                .data_disks
                .iter()
                .map(|disk| DiskShape {
                    size_bytes: disk.size_bytes,
                    read_only: disk.read_only,
                    scratch: disk.scratch,
                    block_size: block(disk.block_size),
                })
                .collect(),
            metadata_service: spec.metadata_service,
            nics: spec
                .nics
                .iter()
                .map(|nic| NicShape {
                    mac: nic.mac.to_string(),
                    queue_pairs: nic.queue_pairs,
                    link: nic.link,
                })
                .collect(),
            filesystems: spec
                .filesystems
                .iter()
                .map(|fs| FsShape {
                    tag: fs.tag.clone(),
                    num_queues: fs.num_queues,
                    queue_size: fs.queue_size,
                })
                .collect(),
            tools: ToolsShape {
                digest: spec.tools.image.digest,
                size_bytes: spec.tools.image.size_bytes,
                agent_wire: spec.tools.agent_wire.to_string(),
            },
            disk_atime: spec.disk_atime,
            desktop: spec.runtime.profile().desktop.then(|| DesktopShape {
                inputs: POINTERS.iter().map(|pointer| pointer.kind).collect(),
            }),
        }
    }

    /// The first axis on which `other` differs from this shape, where one does. The filesystems
    /// are not compared: a restore attaches its own after the load.
    pub fn first_difference(&self, other: &CompatibilityShape) -> Option<&'static str> {
        let axes: [(&'static str, bool); 11] = [
            ("runtime", self.runtime == other.runtime),
            ("cpu_template", self.cpu_template == other.cpu_template),
            ("boot", self.boot == other.boot),
            ("rootfs", self.rootfs == other.rootfs),
            ("lower", self.lower == other.lower),
            ("disks", self.disks == other.disks),
            (
                "metadata_service",
                self.metadata_service == other.metadata_service,
            ),
            ("nics", self.nics == other.nics),
            ("tools", self.tools == other.tools),
            ("disk_atime", self.disk_atime == other.disk_atime),
            ("desktop", self.desktop == other.desktop),
        ];
        axes.into_iter()
            .find(|(_, same)| !same)
            .map(|(axis, _)| axis)
    }
}

/// The root's backing in a checkpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RootfsBacking {
    /// A file: the sealed writer of the root's chain, by name in the checkpoint's hold.
    Block {
        path: String,
        size_bytes: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        node_local: Option<String>,
    },
    /// A read-only device base under the chain.
    Device {
        digest: Option<ObjectDigest>,
        size_bytes: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        node_local: Option<String>,
    },
    /// No writable root: an image or a pmem root.
    Image,
}

/// One writable disk a checkpoint sealed or cut.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WritableDisk {
    pub index: usize,
    pub path: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_local: Option<String>,
}

/// A scratch disk's fate at the checkpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScratchDisk {
    pub index: usize,
    pub fate: String,
}

/// How the memory was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryFormText {
    Image,
    Diff,
    Layered,
}

impl From<MemoryForm> for MemoryFormText {
    fn from(form: MemoryForm) -> Self {
        match form {
            MemoryForm::Image => MemoryFormText::Image,
            MemoryForm::Diff => MemoryFormText::Diff,
            MemoryForm::Layered => MemoryFormText::Layered,
        }
    }
}

impl From<MemoryFormText> for MemoryForm {
    fn from(form: MemoryFormText) -> Self {
        match form {
            MemoryFormText::Image => MemoryForm::Image,
            MemoryFormText::Diff => MemoryForm::Diff,
            MemoryFormText::Layered => MemoryForm::Layered,
        }
    }
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// `sandbox-manifest.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxManifest {
    pub schema_version: u32,
    pub backend: String,
    pub cloud_hypervisor_major: u64,
    /// For an operator only.
    pub cloud_hypervisor_build: String,
    pub format_key: RestoreFormatKey,
    pub template: String,
    pub agent_version: String,
    /// The checkpoint's directory name.
    pub snapshot_dir: String,
    pub shape: CompatibilityShape,
    pub rootfs_backing: RootfsBacking,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub writable_disks: Vec<WritableDisk>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scratch: Vec<ScratchDisk>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rounds: u32,
    pub memory_form: MemoryFormText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_local: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub remote_base: bool,
    pub network_adapter_profile_version: u32,
    /// The VM's description at the capture, its size included.
    pub spec: VmDescription,
}

impl SandboxManifest {
    /// Checks the fields that depend on one another.
    pub fn check(&self) -> Result<()> {
        let refuse = |reason: &str| {
            Err(DriverError::unsupported(
                "a Cloud Hypervisor checkpoint",
                reason.to_string(),
            ))
        };
        if self.schema_version != SCHEMA_VERSION {
            return refuse("its manifest schema is not this node's");
        }
        if self.backend != BACKEND {
            return refuse("it is another backend's");
        }
        if self.template.is_empty() {
            return refuse("it names no template");
        }
        if AgentVersion::parse(&self.agent_version).is_err() {
            return refuse("its agent version is not major.minor");
        }
        if CompatibilityShape::of(&self.spec) != self.shape {
            return refuse("its shape is not its VM's");
        }
        Ok(())
    }

    /// The agent wire version.
    pub fn agent(&self) -> Option<AgentVersion> {
        AgentVersion::parse(&self.agent_version).ok()
    }

    /// Reads the manifest of a checkpoint; none where the directory holds none.
    pub fn read(dir: &Path) -> Result<Option<Self>> {
        let bytes = match fs::read(dir.join(SANDBOX_MANIFEST_FILE)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(DriverError::io(
                    "a Cloud Hypervisor checkpoint",
                    Disposition::NotApplied,
                    error,
                ));
            }
        };
        let manifest: SandboxManifest = serde_json::from_slice(&bytes).map_err(|error| {
            DriverError::unsupported(
                "a Cloud Hypervisor checkpoint",
                format!("its manifest: {error}"),
            )
        })?;
        manifest.check()?;
        Ok(Some(manifest))
    }

    /// Writes the manifest into a checkpoint, under a temporary name renamed in place.
    pub fn write(&self, dir: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        write_atomically(&dir.join(SANDBOX_MANIFEST_FILE), &bytes)
    }
}

/// The VMM's state file in a checkpoint.
pub const STATE_FILE: &str = "state.json";
/// The page size of a checkpoint's memory.
pub const PAGE_SIZE: u64 = 4096;

/// The ranges a snapshot saved, in the memory file's order: each range's first guest address
/// and length, read from the memory manager's section of the VMM's `state.json`. None where the
/// state names no range or does not parse.
pub fn saved_ranges(state: &[u8]) -> Option<Vec<(u64, u64)>> {
    let vm: serde_json::Value = serde_json::from_slice(state).ok()?;
    let section = vm
        .get("snapshots")?
        .get("memory-manager")?
        .get("snapshot_data")?
        .get("state")?
        .as_str()?;
    let manager: serde_json::Value = serde_json::from_str(section).ok()?;
    let ranges = manager.get("memory_ranges")?.get("data")?.as_array()?;
    let mut out = Vec::with_capacity(ranges.len());
    for range in ranges {
        let gpa = range.get("gpa")?.as_u64()?;
        let length = range.get("length")?.as_u64()?;
        if length == 0 || length % PAGE_SIZE != 0 || gpa % PAGE_SIZE != 0 {
            return None;
        }
        out.push((gpa, length));
    }
    (!out.is_empty()).then_some(out)
}

/// The layout of a checkpoint's memory, `form` as its manifest records it, in `dir`: the saved
/// ranges back to back, the state file, the backend and its state format. An image, or the diff
/// of a held capture after rounds (only the pages written since their last set, whole only over
/// their chain), must be the checkpoint's own `memory-ranges` and hold exactly the ranges; a
/// layered checkpoint names the base the restore stages under that name. None for any other
/// form, or a checkpoint whose state or file does not agree.
pub fn memory_layout_of(
    manifest: &SandboxManifest,
    dir: &Path,
    form: MemoryForm,
) -> Option<agentrun_vmm_driver::MemoryImageLayout> {
    if MemoryForm::from(manifest.memory_form) != form {
        return None;
    }
    let regions = saved_ranges(&fs::read(dir.join(STATE_FILE)).ok()?)?;
    let total = regions
        .iter()
        .try_fold(0u64, |total, (_, length)| total.checked_add(*length))?;
    if matches!(form, MemoryForm::Image | MemoryForm::Diff) {
        let image = fs::metadata(dir.join(crate::restore::MEMORY_FILE)).ok()?;
        if !image.is_file() || image.len() != total {
            return None;
        }
    }
    Some(agentrun_vmm_driver::MemoryImageLayout {
        image: crate::restore::MEMORY_FILE.to_string(),
        state: STATE_FILE.to_string(),
        page_size: PAGE_SIZE,
        regions,
        backend: manifest.backend.clone(),
        snapshot_format: format!("{BACKEND}-{}", manifest.cloud_hypervisor_major),
    })
}

#[cfg(test)]
#[path = "manifest.test.rs"]
mod tests;
