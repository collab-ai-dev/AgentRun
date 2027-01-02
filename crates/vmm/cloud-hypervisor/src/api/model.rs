//! The bodies the driver sends and the answers it reads.
//!
//! Each request body names only the fields the node sets; the VMM fills the rest with its
//! defaults. Each answer is read leniently: a field the driver does not read is ignored.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

fn is_false(value: &bool) -> bool {
    !*value
}

/// `vm.create`'s body.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VmConfig {
    pub cpus: CpusConfig,
    pub memory: MemoryConfig,
    pub payload: PayloadConfig,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub disks: Vec<DiskConfig>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pmem: Vec<PmemConfig>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fs: Vec<FsConfig>,
    pub rng: RngConfig,
    pub serial: ConsoleConfig,
    pub console: ConsoleConfig,
    pub vsock: VsockConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balloon: Option<BalloonConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<DisplayConfig>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub input: Vec<InputConfig>,
}

/// The vCPUs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CpusConfig {
    pub boot_vcpus: u32,
    pub max_vcpus: u32,
    pub kvm_hyperv: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_phys_bits: Option<u8>,
    /// The CPU profile file of the VM's template, where one applies: sent as `{"File": <path>}`;
    /// none leaves the VMM on the host's own profile.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "profile_file"
    )]
    pub profile: Option<PathBuf>,
    /// Off: a core-scheduling cookie would keep the node's processes from sharing a core.
    pub core_scheduling: CoreScheduling,
    /// What the guest reads in place of the host's CPUID. The VMM drops a field that it does not
    /// know without a word, so the name is its own.
    #[serde(rename = "x-cpuid-overrides", skip_serializing_if = "Vec::is_empty")]
    pub cpuid_overrides: Vec<CpuidOverride>,
}

/// The four registers of one CPUID leaf and subleaf, each as the VMM reads them: `0x`, then
/// hexadecimal digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct CpuidOverride {
    pub leaf: &'static str,
    pub subleaf: &'static str,
    pub eax: &'static str,
    pub ebx: &'static str,
    pub ecx: &'static str,
    pub edx: &'static str,
}

impl CpuidOverride {
    /// The leaf of the performance counters, saying that there are none.
    pub const NO_PERFORMANCE_COUNTERS: CpuidOverride = CpuidOverride {
        leaf: "0xa",
        subleaf: "0x0",
        eax: "0x0",
        ebx: "0x0",
        ecx: "0x0",
        edx: "0x0",
    };
}

/// Core scheduling of the vCPU threads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum CoreScheduling {
    Off,
}

/// The guest's memory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MemoryConfig {
    /// The boot memory in bytes.
    pub size: u64,
    pub mergeable: bool,
    pub shared: bool,
    pub hugepages: bool,
    pub prefault: bool,
    pub thp: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hotplug_method: Option<HotplugMethod>,
    /// The region a resize plugs, in bytes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hotplug_size: Option<u64>,
    /// The part of the region plugged at boot, in bytes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hotplugged_size: Option<u64>,
}

/// How memory is plugged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum HotplugMethod {
    VirtioMem,
}

/// What the guest boots.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PayloadConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kernel: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub firmware: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cmdline: Option<String>,
}

/// A drive's engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageType {
    /// A raw image.
    Raw,
    /// The local COW engine over a delta chain.
    LocalCow,
}

/// One virtio-blk drive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DiskConfig {
    pub id: String,
    pub path: PathBuf,
    pub readonly: bool,
    pub direct: bool,
    pub num_queues: u32,
    pub queue_size: u16,
    pub image_type: ImageType,
    #[serde(skip_serializing_if = "is_false")]
    pub backing_files: bool,
    /// Whether the guest's discards punch holes in the image. Always sent: a read-only raw image
    /// takes no discard (`false`), and the VMM's probe of it would only warn.
    pub sparse: bool,
    pub guest_block_size: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guest_optimal_io_size: Option<u64>,
    /// The drive offers its guest no flush.
    #[serde(skip_serializing_if = "is_false")]
    pub no_guest_flush: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate_limiter_config: Option<RateLimiterConfig>,
}

/// A persistent-memory device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PmemConfig {
    pub id: String,
    pub file: PathBuf,
    pub size: u64,
    /// Writes stay in the VMM's private copy: the image is never written.
    pub discard_writes: bool,
}

/// A vhost-user-fs device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsConfig {
    pub id: String,
    pub tag: String,
    pub socket: PathBuf,
    pub num_queues: u16,
    pub queue_size: u16,
}

/// Writes a CPU profile file as the VMM's API names one.
fn profile_file<S: serde::Serializer>(
    profile: &Option<PathBuf>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap as _;
    let mut map = serializer.serialize_map(Some(1))?;
    map.serialize_entry("File", profile)?;
    map.end()
}

/// The entropy device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RngConfig {
    pub src: PathBuf,
}

/// A serial port's or console's output.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum ConsoleMode {
    Null,
    Off,
}

/// The serial port or the console.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ConsoleConfig {
    pub mode: ConsoleMode,
}

/// The hybrid vsock device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VsockConfig {
    pub cid: u32,
    pub socket: PathBuf,
}

/// The balloon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct BalloonConfig {
    pub size: u64,
    pub deflate_on_oom: bool,
    pub free_page_reporting: bool,
}

/// A desktop guest's framebuffer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DisplayConfig {
    pub id: String,
    pub path: PathBuf,
    pub size: u64,
}

/// A desktop guest's pointer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct InputConfig {
    pub id: String,
    pub kind: InputKind,
    pub socket: PathBuf,
}

/// What an input device is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputKind {
    /// Absolute axes, buttons and touch: moves, taps and drags at display pixels.
    Tablet,
    /// Relative moves, buttons and a wheel.
    Mouse,
}

/// A token bucket: `size` tokens, refilled whole every `refill_time` ms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenBucket {
    pub size: u64,
    pub refill_time: u64,
}

/// A device's limiter: a bucket of bytes, a bucket of operations. Both absent frees the device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateLimiterConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bandwidth: Option<TokenBucket>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ops: Option<TokenBucket>,
}

impl RateLimiterConfig {
    /// Whether the limiter limits nothing.
    pub fn is_empty(&self) -> bool {
        self.bandwidth.is_none() && self.ops.is_none()
    }
}

/// `vm.add-net`'s body; the TAP queues travel as descriptors.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NetConfig {
    pub id: String,
    pub mac: String,
    pub num_queues: u32,
    pub offload_tso: bool,
    pub offload_ufo: bool,
    pub offload_csum: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate_limiter_config: Option<RateLimiterConfig>,
    #[serde(skip_serializing_if = "is_false")]
    pub tx_rate_limit_only: bool,
}

/// How a restore reads the guest's memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MemoryRestoreMode {
    /// The memory file mapped privately in pieces.
    CopyOnWrite,
    /// The memory copied in.
    Copy,
    /// The memory faulted in on demand.
    OnDemand,
}

/// One NIC of a restore: its ID and how many queue descriptors it takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RestoredNet {
    pub id: String,
    pub num_fds: u32,
}

/// `vm.restore`'s body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RestoreBody {
    pub source_url: String,
    pub memory_restore_mode: MemoryRestoreMode,
    pub resume: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub memory_chained: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_runs: Option<Vec<[u64; 2]>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub net_fds: Vec<RestoredNet>,
    #[serde(skip_serializing_if = "is_false")]
    pub net_queues_owned: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub clock_continues: bool,
    pub irq_routes_at_once: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_layers: Option<u32>,
    #[serde(skip_serializing_if = "is_false")]
    pub pagemap: bool,
}

/// `vm.snapshot`'s body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SnapshotBody {
    pub destination_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_layer_offset: Option<u64>,
    #[serde(skip_serializing_if = "is_false")]
    pub memory_zero_base: bool,
    /// The layer is a new image whose holes read as zero: a page that reads as zero stays a
    /// hole. Only with `memory_zero_base` at offset 0.
    #[serde(skip_serializing_if = "is_false")]
    pub memory_skip_zero: bool,
}

/// `vm.pause-settled`'s body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PauseSettled {
    /// How long the requests of the VM's drives have to end, with the vCPUs running, before the
    /// VMM refuses the pause.
    pub settle_ms: u64,
}

/// `vm.local-cow-update`'s body: exactly one verb.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocalCowUpdate {
    pub id: String,
    #[serde(skip_serializing_if = "is_false")]
    pub seal: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub switch: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    /// How long the update waits for the drive's requests before the VMM refuses it; without
    /// it, as long as a pause of the VM does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settle_ms: Option<u64>,
}

impl LocalCowUpdate {
    /// Seals the drive's writer where it is.
    pub fn seal(id: impl Into<String>) -> Self {
        LocalCowUpdate {
            id: id.into(),
            seal: true,
            switch: false,
            path: None,
            settle_ms: None,
        }
    }

    /// Moves the drive to the child at `path`.
    pub fn switch(id: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        LocalCowUpdate {
            id: id.into(),
            seal: false,
            switch: true,
            path: Some(path.into()),
            settle_ms: None,
        }
    }
}

/// `vm.written-pages`'s body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct WrittenPagesBody {
    pub source: WrittenPagesSource,
}

/// Where later captures find the written pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WrittenPagesSource {
    DirtyLog,
}

/// `vm.memory-round`'s verb.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RoundVerb {
    Take,
    GiveBack,
}

/// `vm.memory-round`'s body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct MemoryRoundBody {
    pub verb: RoundVerb,
    #[serde(skip_serializing_if = "is_false")]
    pub memory_zero_base: bool,
}

/// One saved range a round's take answers: its guest address, length, and the VMM's virtual
/// address of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedRange {
    pub gpa: u64,
    pub length: u64,
    pub host: u64,
}

/// `vm.resize`'s body.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ResizeBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desired_ram: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desired_balloon: Option<u64>,
}

/// `vm.rate-limit`'s body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RateLimitBody {
    pub id: String,
    pub rate_limiter_config: RateLimiterConfig,
}

/// `vm.remove-device`'s body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RemoveDeviceBody {
    pub id: String,
}

/// `vmm.create-vm-ahead`'s body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct CreateVmAheadBody {
    pub nested: bool,
    pub smt: bool,
}

/// `vmm.threads-ahead`'s body: the threads of each kind a stocked VMM starts ahead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ThreadsAhead {
    pub vcpus: u32,
    pub block: u32,
    pub net: u32,
    pub net_ctl: u32,
    pub vsock: u32,
    pub rng: u32,
    pub balloon: u32,
}

impl ThreadsAhead {
    /// The threads every guest has and none that its size or template decides: one vCPU, a
    /// block worker per drive every guest has (two with a tools drive), the NIC's worker and
    /// control thread, vsock and rng, and the balloon where the launch has a free-page-reporting
    /// balloon.
    pub fn every_guest(tools_drive: bool, balloon: bool) -> Self {
        ThreadsAhead {
            vcpus: 1,
            block: if tools_drive { 2 } else { 1 },
            net: 1,
            net_ctl: 1,
            vsock: 1,
            rng: 1,
            balloon: u32::from(balloon),
        }
    }

    /// The threads in all.
    pub fn total(&self) -> u32 {
        self.vcpus + self.block + self.net + self.net_ctl + self.vsock + self.rng + self.balloon
    }
}

/// How the guest's memory is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadAdvice {
    Random,
    Normal,
}

/// `vm.memory-read-advice`'s body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct MemoryReadAdviceBody {
    pub advice: ReadAdvice,
}

/// A VM's state as `vm.info` reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum VmState {
    Created,
    Running,
    Shutdown,
    Paused,
    BreakPoint,
}

/// `vm.info`'s answer, as far as the driver reads it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct VmInfo {
    pub state: VmState,
    /// The memory the VMM counts the guest as holding, in bytes.
    #[serde(default)]
    pub memory_actual_size: Option<u64>,
    #[serde(default)]
    pub config: Option<serde_json::Value>,
    #[serde(default)]
    pub device_tree: Option<serde_json::Map<String, serde_json::Value>>,
}

impl VmInfo {
    /// The memory the configuration asks to plug, in bytes.
    pub fn requested_plugged(&self) -> Option<u64> {
        self.config
            .as_ref()?
            .get("memory")?
            .get("hotplugged_size")?
            .as_u64()
    }

    /// Whether the VM has a device of this ID: in its device tree, or in its configuration's
    /// filesystem list.
    pub fn has_device(&self, id: &str) -> bool {
        if let Some(tree) = &self.device_tree
            && tree.contains_key(id)
        {
            return true;
        }
        self.config
            .as_ref()
            .and_then(|config| config.get("fs"))
            .and_then(serde_json::Value::as_array)
            .is_some_and(|fs| {
                fs.iter()
                    .any(|entry| entry.get("id").and_then(serde_json::Value::as_str) == Some(id))
            })
    }
}

/// `vmm.ping`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct VmmPing {
    #[serde(default)]
    pub build_version: String,
    pub version: String,
    #[serde(default)]
    pub pid: Option<i64>,
    #[serde(default)]
    pub features: Vec<String>,
}

/// A hot-plugged device's answer.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PciDeviceInfo {
    pub id: String,
    #[serde(default)]
    pub bdf: String,
}

#[cfg(test)]
#[path = "model.test.rs"]
mod tests;
