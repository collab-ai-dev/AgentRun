//! A Firecracker checkpoint's `manifest.json` (schema 4). It refuses an unknown field, and its
//! restore format is a format key, never a version string compared for containment.
//!
//! A device root's spec names the sentinel `__agentrun_device_base__` for its device path, so no
//! host path of the device enters the checkpoint; a description read back carries the sentinel
//! under `/`.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use agentrun_vmm_ir::{GuestArch, IoEngine, RestoreFormatKey, VmDescription};
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::error::{FirecrackerError, JsonSnafu, Result};

/// The manifest's schema.
pub const SCHEMA_VERSION: u32 = 4;
/// The manifest's file name in a checkpoint directory.
pub const MANIFEST_FILE: &str = "manifest.json";
/// The state file a capture writes.
pub const STATE_FILE: &str = "snapshot.vmstate";
/// The memory a capture writes when the checkpoint holds its own file.
pub const MEMORY_FILE: &str = "memory.diff";
/// The restore format of a Firecracker checkpoint.
pub const SNAPSHOT_FORMAT: &str = "firecracker-native-v5";
/// The capture mode a Firecracker node writes: the dirty log or pagemap, never a full dump.
pub const SNAPSHOT_MODE: &str = "soft-dirty";
/// The path a device root's spec names in a manifest.
pub const DEVICE_BASE_SENTINEL: &str = "__agentrun_device_base__";
/// The backend's name in a manifest.
pub const BACKEND: &str = "firecracker";

/// How the checkpoint holds the guest's memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryForm {
    /// Every page.
    Image,
    /// The pages written since the guest was paged in, restored only through its encoded chain.
    Diff,
    /// `memory_path` is the base; the pages are in the layers.
    Layered,
}

impl From<agentrun_vmm_driver::MemoryForm> for MemoryForm {
    fn from(form: agentrun_vmm_driver::MemoryForm) -> Self {
        match form {
            agentrun_vmm_driver::MemoryForm::Image => MemoryForm::Image,
            agentrun_vmm_driver::MemoryForm::Diff => MemoryForm::Diff,
            agentrun_vmm_driver::MemoryForm::Layered => MemoryForm::Layered,
        }
    }
}

/// The writable root at the capture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WritableRootfs {
    /// A local delta: the sealed file the checkpoint names.
    File {
        path: String,
        size: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        node_local: Option<String>,
    },
    /// A writer over a device base.
    Device {
        size: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        node_local: Option<String>,
    },
}

/// A writable data disk at the capture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WritableDisk {
    pub index: usize,
    pub path: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_local: Option<String>,
}

/// What became of a scratch disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScratchFate {
    /// The checkpoint keeps it.
    Kept,
    /// The checkpoint drops it; it is not among the writable disks.
    Dropped,
}

/// A scratch disk at the capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scratch {
    pub index: usize,
    pub fate: ScratchFate,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// A checkpoint's manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointManifest {
    pub schema_version: u32,
    pub backend: String,
    pub format_key: RestoreFormatKey,
    pub snapshot_format: String,
    pub snapshot_mode: String,
    pub architecture: GuestArch,
    pub page_size: u64,
    pub template: String,
    pub agent_version: String,
    pub network_adapter_profile_version: u32,
    pub io_engine: IoEngine,
    pub track_dirty_pages: bool,
    pub state_path: String,
    pub state_size: u64,
    pub memory_path: String,
    pub memory_size: u64,
    pub memory_form: MemoryForm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_local: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub remote_base: bool,
    pub discarded: Vec<[u64; 2]>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rounds: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writable_rootfs: Option<WritableRootfs>,
    pub writable_disks: Vec<WritableDisk>,
    pub scratch: Vec<Scratch>,
    /// The VM's specification, with a device root's path the sentinel.
    pub spec: serde_json::Value,
}

impl CheckpointManifest {
    /// The spec of a description as a manifest names it: a device root's path is the sentinel.
    pub fn spec_of(description: &VmDescription) -> Result<serde_json::Value> {
        let mut spec = serde_json::to_value(description).context(JsonSnafu {
            what: "the VM's specification",
        })?;
        if let Some(backing) = spec.pointer_mut("/root/backing")
            && backing.get("kind").and_then(serde_json::Value::as_str)
                == Some("device_under_writer")
            && let Some(device) = backing.get_mut("device")
        {
            *device = serde_json::Value::String(DEVICE_BASE_SENTINEL.into());
        }
        Ok(spec)
    }

    /// The description the manifest names; a device root's path reads as the sentinel under `/`.
    pub fn description(&self) -> Result<VmDescription> {
        let mut spec = self.spec.clone();
        if let Some(device) = spec.pointer_mut("/root/backing/device")
            && device.as_str() == Some(DEVICE_BASE_SENTINEL)
        {
            *device = serde_json::Value::String(format!("/{DEVICE_BASE_SENTINEL}"));
        }
        serde_json::from_value(spec).context(JsonSnafu {
            what: "a checkpoint's specification",
        })
    }

    /// Decodes and checks a manifest's bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let manifest: CheckpointManifest = serde_json::from_slice(bytes).context(JsonSnafu {
            what: "a checkpoint manifest",
        })?;
        manifest.check()?;
        Ok(manifest)
    }

    /// The manifest's JSON.
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.check()?;
        serde_json::to_vec_pretty(self).context(JsonSnafu {
            what: "a checkpoint manifest",
        })
    }

    /// Checks the fields that depend on one another.
    pub fn check(&self) -> Result<()> {
        let refuse = |reason: &str| {
            Err(FirecrackerError::refused(format!(
                "a checkpoint manifest: {reason}"
            )))
        };
        if self.schema_version != SCHEMA_VERSION {
            return refuse(&format!(
                "schema {} is not {SCHEMA_VERSION}",
                self.schema_version
            ));
        }
        if self.backend != BACKEND {
            return refuse(&format!("backend `{}` is not {BACKEND}", self.backend));
        }
        if self.snapshot_format != SNAPSHOT_FORMAT {
            return refuse(&format!("snapshot format `{}`", self.snapshot_format));
        }
        if !self.page_size.is_power_of_two() {
            return refuse("a page size that is not a power of two");
        }
        if self.template.is_empty() {
            return refuse("no template");
        }
        if self.remote_base && self.memory_form != MemoryForm::Layered {
            return refuse("a remote base of a memory that is not layered");
        }
        if self.discarded.iter().any(|[start, end]| {
            start >= end || start % self.page_size != 0 || end % self.page_size != 0
        }) {
            return refuse("a discarded range that is empty or not whole pages");
        }
        if self
            .discarded
            .windows(2)
            .any(|pair| pair[0][1] > pair[1][0])
        {
            return refuse("discarded ranges out of order");
        }
        for name in [&self.state_path, &self.memory_path] {
            if name.is_empty() {
                return refuse("an empty file name");
            }
        }
        Ok(())
    }

    /// Reads the manifest of a checkpoint directory; none where the directory holds none.
    pub fn read(dir: &Path) -> Result<Option<Self>> {
        match fs::read(dir.join(MANIFEST_FILE)) {
            Ok(bytes) => CheckpointManifest::decode(&bytes).map(Some),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(FirecrackerError::host(
                format!("read the manifest of {}", dir.display()),
                error,
            )),
        }
    }

    /// Writes the manifest into a checkpoint directory: a temporary file renamed into place.
    pub fn write(&self, dir: &Path) -> Result<()> {
        let bytes = self.encode()?;
        let temporary = dir.join(format!("{MANIFEST_FILE}.tmp"));
        let write = || -> io::Result<()> {
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o640)
                .open(&temporary)?;
            file.write_all(&bytes)?;
            fs::rename(&temporary, dir.join(MANIFEST_FILE))
        };
        write().map_err(|error| {
            FirecrackerError::host(format!("write the manifest of {}", dir.display()), error)
        })
    }

    /// The memory file's path: in the checkpoint directory, or absolute where the manifest names
    /// a base the checkpoint does not hold.
    pub fn memory_file(&self, dir: &Path) -> std::path::PathBuf {
        dir.join(&self.memory_path)
    }
}

/// The layout of a checkpoint's memory where the checkpoint holds every page in its own
/// memory file, named in its directory: the regions back to back as the layout of its
/// description places them. None for a diff or layers, a file named outside the directory, or a
/// description no layout covers.
pub fn memory_image_of(
    manifest: &CheckpointManifest,
) -> Option<agentrun_vmm_driver::MemoryImageLayout> {
    if manifest.memory_form != MemoryForm::Image || !in_dir(&manifest.memory_path) {
        return None;
    }
    layout_of(manifest)
}

/// The layout of a checkpoint's memory where the checkpoint keeps it as layers over a base: the
/// regions back to back as an image of the manifest's size would hold them, `image` the base as
/// the manifest names it. None for an image or a diff, or a description no layout covers.
pub fn memory_layers_of(
    manifest: &CheckpointManifest,
) -> Option<agentrun_vmm_driver::MemoryImageLayout> {
    if manifest.memory_form != MemoryForm::Layered {
        return None;
    }
    layout_of(manifest)
}

/// The layout of a checkpoint's memory where the checkpoint holds a diff in its own file, named
/// in its directory: the regions back to back as an image of the manifest's size would hold
/// them. None for an image or layers, a file named outside the directory, or a description no
/// layout covers.
pub fn memory_diff_of(
    manifest: &CheckpointManifest,
) -> Option<agentrun_vmm_driver::MemoryImageLayout> {
    if manifest.memory_form != MemoryForm::Diff || !in_dir(&manifest.memory_path) {
        return None;
    }
    layout_of(manifest)
}

/// Whether `path`, asked as a restore's memory image or as its base, is the diff the checkpoint
/// in `dir` holds in its own file: the same name, or the same file by device and inode. A diff
/// holds only the pages its rounds left; it is whole only over its encoded chain and is never
/// mapped as an image or a base.
pub fn maps_own_diff(manifest: &CheckpointManifest, dir: &Path, path: &Path) -> bool {
    if manifest.memory_form != MemoryForm::Diff || manifest.memory_path.is_empty() {
        return false;
    }
    let own = dir.join(&manifest.memory_path);
    if own == path {
        return true;
    }
    match (fs::metadata(&own), fs::metadata(path)) {
        (Ok(own), Ok(asked)) => {
            use std::os::unix::fs::MetadataExt;
            own.dev() == asked.dev() && own.ino() == asked.ino()
        }
        _ => false,
    }
}

fn in_dir(name: &str) -> bool {
    !name.is_empty() && !name.contains('/')
}

/// The regions of the manifest's description back to back over its memory size, its state
/// file in the checkpoint's directory.
fn layout_of(manifest: &CheckpointManifest) -> Option<agentrun_vmm_driver::MemoryImageLayout> {
    if !in_dir(&manifest.state_path) {
        return None;
    }
    let description = manifest.description().ok()?;
    let layout = crate::memory_layout::MemoryLayout::of(&description)?;
    let mut regions = layout.regions.clone();
    regions.sort_by_key(|region| region.file_offset);
    let mut at = 0u64;
    for region in &regions {
        if region.file_offset != at {
            return None;
        }
        at = at.checked_add(region.size)?;
    }
    if at != manifest.memory_size {
        return None;
    }
    Some(agentrun_vmm_driver::MemoryImageLayout {
        image: manifest.memory_path.clone(),
        state: manifest.state_path.clone(),
        page_size: manifest.page_size,
        regions: regions
            .iter()
            .map(|region| (region.guest_address, region.size))
            .collect(),
        backend: manifest.backend.clone(),
        snapshot_format: manifest.snapshot_format.clone(),
    })
}

#[cfg(test)]
#[path = "manifest.test.rs"]
mod tests;
