//! A backing's records: its specification (what the control process opened it with), its owner
//! (who serves it), the device it presents, its liveness, and the records of the devices it
//! shares. A replacement process reads them to take the backing back.

use std::path::PathBuf;

use agentrun_identity::{ArtifactId, CopyId, SandboxId, TenantId};
use serde::{Deserialize, Serialize};

use super::RecordVersion;

/// A memory backing's specification.
pub const MEMORY_SPEC: &str = "pager.spec.json";
/// A memory backing's owner.
pub const MEMORY_OWNER: &str = "pager.owner.json";
/// A pager's armed receipt.
pub const MEMORY_ARMED: &str = "pager.armed.json";
/// A memory backing's presented device.
pub const MEMORY_DEVICE: &str = "pager.device.json";
/// A part device's descriptor, beside the record that presents it: a sealed delta naming the
/// part, with the part's map and no payload, whose parent is the base the part is mapped over.
pub const PART_DESCRIPTOR: &str = "part.m.cow";
/// A memory backing's liveness.
pub const MEMORY_PROGRESS: &str = "pager.progress.json";
/// A memory backing's failure.
pub const MEMORY_ERROR: &str = "pager.error";
/// A memory backing's read record.
pub const MEMORY_READS: &str = "pager.reads";
/// A root backing's specification.
pub const ROOT_SPEC: &str = "worker.spec.json";
/// A root backing's record, written before its device exists.
pub const ROOT_BACKING: &str = "worker.backing.json";
/// A root backing's owner.
pub const ROOT_OWNER: &str = "owner.json";
/// A root backing's liveness.
pub const ROOT_PROGRESS: &str = "worker.progress.json";
/// A root backing's failure.
pub const ROOT_ERROR: &str = "worker.error";
/// A root backing's read record.
pub const ROOT_READS: &str = "worker.reads";
/// The devices that a backing uses ([`BackingDevices`]).
pub const DEVICES: &str = "devices.json";

/// The read record of a root backing's recording lower image `index` (attach order): a
/// [`DiskReadRecord`] of at most 16,384 runs.
pub fn lower_reads(index: usize) -> String {
    format!("worker.image-{index}.reads")
}

/// What one object of a backing may be read as: the blob it is, and its physical copy on the
/// durable origin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub blob: String,
    pub copy: CopyId,
}

/// The VMM a replacement pager takes a running guest over from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeOver {
    pub pid: i32,
    pub start_time: u64,
    pub uid: u32,
}

/// What a memory restore plays back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Playback {
    Off,
    NewestGeneration,
    Recorded,
    #[default]
    RecordedOrNewest,
    #[serde(other)]
    Unknown,
}

/// The part of a memory chain a part device serves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicePart {
    /// The chain document's digest.
    pub chain: String,
    pub first: u32,
    pub last: u32,
}

/// A memory device a memory backing is served by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryDeviceSpec {
    pub queues: u16,
    pub queue_depth: u16,
    pub max_io_bytes: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<DevicePart>,
    /// The base a part is mapped over (a part only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<PathBuf>,
}

/// `pager.spec.json`: how the control process opened a memory backing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryBackingSpec {
    #[serde(default)]
    pub version: RecordVersion,
    /// The read admission, which the remote process writes itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_admission: Option<serde_json::Value>,
    pub sandbox: SandboxId,
    pub execution: u64,
    /// The control incarnation that opened it.
    pub incarnation: String,
    /// The frozen memory chain document, as its canonical text.
    pub manifest: String,
    /// The pinned source.
    pub source: String,
    /// The reader.
    pub tenant_id: TenantId,
    /// The checkpoint read, where the opener knows it: the peers its reads find are those
    /// that bind it to the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<ArtifactId>,
    pub grants: Vec<Grant>,
    /// Inside `state_dir`, mode 0600, one-shot.
    pub listener_path: PathBuf,
    pub state_dir: PathBuf,
    pub prefetch_pages: u32,
    pub fault_deadline_ms: u64,
    /// A replacement's only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take_over: Option<TakeOver>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<MemoryDeviceSpec>,
    #[serde(default)]
    pub playback: Playback,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playback_install: Option<bool>,
    #[serde(default)]
    pub playback_budget_pages: u64,
    /// The first reads, in image pages, that are played back in place of the chain's recorded
    /// order: those of the run that a checkpoint of this node was captured from, which no
    /// published chain names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub first_reads: Vec<[u64; 2]>,
}

/// `pager.owner.json`: the process serving a memory backing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryBackingOwner {
    #[serde(default)]
    pub version: RecordVersion,
    pub backing: u64,
    pub pid: i32,
    pub start_time: u64,
    pub sandbox: SandboxId,
    pub execution: u64,
    pub incarnation: String,
    pub listener_path: PathBuf,
    #[serde(default)]
    pub ended: bool,
}

/// `pager.armed.json`: a pager armed by its VMM.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmedPagerReceipt {
    #[serde(default)]
    pub version: RecordVersion,
    pub sandbox: SandboxId,
    pub execution: u64,
    pub vmm: i32,
    pub image_bytes: u64,
    pub generations: u32,
}

/// `pager.device.json`: the memory device a backing presents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresentedMemoryDevice {
    #[serde(default)]
    pub version: RecordVersion,
    pub backing: u64,
    pub device_id: u32,
    pub block_device: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<DevicePart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<PathBuf>,
}

/// `pager.reads`: the read record of a memory backing's device, as a flush published it: the
/// image's pages its guests read first, in first-read order, each page once, adjacent runs joined.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryReadRecord {
    #[serde(default)]
    pub version: RecordVersion,
    /// The reads the device recorded, every slot of a full record included; it grows as the
    /// guests read, and a reader measures the record's growth by it.
    pub reads: u64,
    /// Whether the record had no slot left: a later first read was not recorded.
    pub full: bool,
    /// `[first_page, pages]` runs.
    pub runs: Vec<[u64; 2]>,
}

/// `worker.reads`: the read record of a root backing's device, as a flush published it: the
/// disk's blocks its guest read first, in first-read order, each block once, adjacent runs
/// joined, at most a disk chain's prefetch bound of runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskReadRecord {
    #[serde(default)]
    pub version: RecordVersion,
    /// The reads the device recorded, every slot of a full record included.
    pub reads: u64,
    /// Whether the record had no slot left: a later first read was not recorded.
    pub full: bool,
    /// The bytes of one block of the runs: the disk's logical block, at least 4 KiB.
    pub block_bytes: u64,
    /// `[first_block, blocks]` runs.
    pub runs: Vec<[u64; 2]>,
}

impl DiskReadRecord {
    /// The runs as byte extents of the disk: `(offset, length)`.
    pub fn extents(&self) -> Vec<(u64, u64)> {
        self.runs
            .iter()
            .map(|[first, blocks]| {
                (
                    first.saturating_mul(self.block_bytes),
                    blocks.saturating_mul(self.block_bytes),
                )
            })
            .collect()
    }
}

/// One lower image of an overlay root, in attach order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LowerSpec {
    /// The frozen chain document of the image, as its canonical text.
    pub manifest: String,
    pub grants: Vec<Grant>,
    /// Whether the image's device records the guest's first reads of it: a device of the
    /// backing's own, which plays nothing back and no replacement takes back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recording: bool,
    /// The image's decoded flat file on the node, which its device reads in place of its chain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decoded: Option<PathBuf>,
}

/// The image-reads document a root backing's images play back: its content name
/// (`sha256:<hex>`) and its size.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageReadsRef {
    pub digest: String,
    pub size: u64,
}

/// A logical extent of a disk: bytes `[offset, offset + length)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogicalExtent {
    pub offset: u64,
    pub length: u64,
}

/// A decoded image on this node that the lowest layers of a disk's chain assemble to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldBase {
    /// The flat file, which nothing writes.
    pub image: PathBuf,
    /// How many of the chain's layers it stands for.
    pub layers: u32,
}

/// `worker.spec.json`: how the control process opened a root backing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootfsBackingSpec {
    #[serde(default)]
    pub version: RecordVersion,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_admission: Option<serde_json::Value>,
    pub sandbox: SandboxId,
    pub execution: u64,
    pub incarnation: String,
    /// The frozen disk chain document, as its canonical text.
    pub manifest: String,
    pub source: String,
    pub tenant_id: TenantId,
    /// The checkpoint read, where the opener knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<ArtifactId>,
    pub grants: Vec<Grant>,
    /// Inside the state directory.
    pub owner_path: PathBuf,
    /// Attach order; empty for a whole disk. With an empty `manifest`, a backing of the images
    /// alone: no root device and no `worker.reads`.
    #[serde(default)]
    pub lowers: Vec<LowerSpec>,
    /// The image-reads document the images' shared devices play back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_reads: Option<ImageReadsRef>,
    /// What the disk's chain is read over instead of its lowest layers. Where the file is gone or
    /// is no disk of the chain's size, the whole chain is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_base: Option<HeldBase>,
    /// The delta root the device base must be in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_root: Option<PathBuf>,
}

/// `worker.backing.json`: a root backing, written before its device exists.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootfsBacking {
    #[serde(default)]
    pub version: RecordVersion,
    pub backing: u64,
    pub pid: i32,
    pub start_time: u64,
    pub sandbox: SandboxId,
    pub execution: u64,
    pub incarnation: String,
    #[serde(default)]
    pub ended: bool,
}

/// `owner.json`: a root backing and the device it presents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootfsBackingOwner {
    #[serde(default)]
    pub version: RecordVersion,
    pub backing: u64,
    pub pid: i32,
    pub start_time: u64,
    pub sandbox: SandboxId,
    pub execution: u64,
    pub incarnation: String,
    #[serde(default)]
    pub ended: bool,
    pub device_id: u32,
    pub block_device: PathBuf,
    /// The device's descriptor file.
    pub base: PathBuf,
    /// Each lower image's block device, in attach order.
    #[serde(default)]
    pub lower_bases: Vec<PathBuf>,
    /// One for each lower, in order.
    #[serde(default)]
    pub lower_devices: Vec<u32>,
}

/// `devices.json`: the devices a backing uses, each by the name of its directory of records under
/// `<run_dir>/shared`. A replacement gives a backing these devices and no other of the same bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackingDevices {
    #[serde(default)]
    pub version: RecordVersion,
    /// A memory backing's device, or the device of a root backing's disk; none for a root of
    /// images alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// The device of the generations below a part, where the part's device presents its base.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// The device of each lower image, in attach order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
}

/// The liveness record: one count that grows only while a serving unit answers its guest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    #[serde(default)]
    pub version: RecordVersion,
    pub count: u64,
}

/// The device a device record names, and the shape it was created with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceShapeRecord {
    pub queues: u16,
    pub queue_depth: u16,
    pub max_io_bytes: u32,
}

/// A started device's record, `device.json` in the device's own directory under
/// `<run_dir>/shared`: what a replacement needs to know it again and to take it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceRecord {
    #[serde(default)]
    pub version: RecordVersion,
    pub device_id: u32,
    pub shape: DeviceShapeRecord,
    /// The disk's bytes.
    pub size: u64,
    /// The mark the device was added under: its own, which is a gone process's where this one
    /// took the device over.
    pub mark: u64,
    /// Its disk's sequence number, which the kernel gives no other disk: a device with the same
    /// ID and another number is somebody else's.
    pub disk_sequence: u64,
}
