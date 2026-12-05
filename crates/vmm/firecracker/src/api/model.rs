//! The bodies of the Firecracker API: upstream's, and the fields and endpoints AgentRun's changes
//! add. Every body the driver sends is a type here, so a request is data a test can compare.

use serde::{Deserialize, Serialize};

/// `PUT /machine-config`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MachineConfig {
    pub vcpu_count: u32,
    pub mem_size_mib: u64,
    pub smt: bool,
    pub track_dirty_pages: bool,
}

/// One token bucket of a rate limiter: `size` tokens, refilled whole every `refill_time` ms. A
/// bucket of size 0 is no bucket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenBucket {
    pub size: u64,
    pub refill_time: u64,
}

impl TokenBucket {
    /// The bucket that limits nothing: what a restore writes where the sandbox has no bucket.
    pub const EMPTY: TokenBucket = TokenBucket {
        size: 0,
        refill_time: 0,
    };
}

/// A rate limiter: a bytes bucket and an operations bucket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RateLimiter {
    pub bandwidth: TokenBucket,
    pub ops: TokenBucket,
}

impl RateLimiter {
    /// The limiter that limits nothing.
    pub const EMPTY: RateLimiter = RateLimiter {
        bandwidth: TokenBucket::EMPTY,
        ops: TokenBucket::EMPTY,
    };
}

/// `PUT /boot-source`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BootSource {
    pub kernel_image_path: String,
    pub boot_args: String,
}

/// The engine a drive runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DriveEngine {
    /// Upstream's synchronous engine.
    Sync,
    /// Upstream's `io_uring` engine.
    Async,
    /// The local COW engine over a delta writer.
    LocalCow,
}

/// The block topology a drive tells the guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Topology {
    pub physical_block_exp: u8,
    pub alignment_offset: u8,
    pub min_io_size: u16,
    pub opt_io_size: u32,
}

/// `PUT /drives/{id}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drive {
    pub drive_id: String,
    pub path_on_host: String,
    pub is_root_device: bool,
    pub is_read_only: bool,
    pub io_engine: DriveEngine,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limiter: Option<RateLimiter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_queues: Option<u16>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub discard: bool,
    pub blk_size: u32,
    pub topology: Topology,
}

/// `PUT /pmem/{id}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pmem {
    pub id: String,
    pub path_on_host: String,
    pub root_device: bool,
    pub read_only: bool,
}

/// `PUT /vsock`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vsock {
    pub guest_cid: u32,
    pub uds_path: String,
}

/// `PUT /network-interfaces/{id}`: `host_dev_name` is `fd:<N>`, an inherited TAP queue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkInterface {
    pub iface_id: String,
    pub host_dev_name: String,
    pub guest_mac: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_rate_limiter: Option<RateLimiter>,
}

/// `PUT /balloon`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Balloon {
    pub amount_mib: u64,
    pub deflate_on_oom: bool,
    pub stats_polling_interval_s: u32,
    pub free_page_reporting: bool,
    pub free_page_hinting: bool,
}

/// `PATCH /balloon`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BalloonUpdate {
    pub amount_mib: u64,
}

/// `PATCH /balloon/hinting/start`: one free page hinting run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HintingStart {
    /// The VMM acknowledges the guest's stop itself, so the guest takes its hinted pages back
    /// without a second request.
    pub acknowledge_on_stop: bool,
}

/// `GET /balloon/hinting/status`'s answer; other fields are ignored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HintingStatus {
    /// The command the VMM last gave the guest: the run's own while it runs, `1` (done) once
    /// the VMM acknowledged the guest's stop.
    pub host_cmd: u32,
    /// The command the guest last answered, where it answered one.
    #[serde(default)]
    pub guest_cmd: Option<u32>,
}

/// `PUT /hotplug/memory`: the region of unplugged memory a resize plugs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HotplugMemory {
    pub total_size_mib: u64,
    pub block_size_mib: u64,
    pub slot_size_mib: u64,
}

/// `PATCH /hotplug/memory`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HotplugMemoryUpdate {
    pub requested_size_mib: u64,
}

/// `GET /hotplug/memory`'s answer; other fields are ignored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotplugMemoryStatus {
    #[serde(default)]
    pub total_size_mib: u64,
    pub plugged_size_mib: u64,
    #[serde(default)]
    pub requested_size_mib: u64,
}

/// `PUT /vcpu-cgroup`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VcpuCgroup {
    pub confine: bool,
}

/// Where a VMM learns the pages its guest wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WrittenPagesSource {
    /// `PAGEMAP_SCAN` over the descriptor the request lends.
    Pagemap,
    /// KVM's dirty log.
    DirtyLog,
}

/// `PUT /written-pages`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WrittenPages {
    pub source: WrittenPagesSource,
}

/// `PUT /memory-layers`: the run table and `layers` layers ride as descriptors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemoryLayers {
    pub layers: u32,
}

/// How the kernel reads a restored guest's memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadAdvice {
    /// A page at a time.
    Random,
    /// Around each fault.
    Normal,
}

/// `PUT /memory-read-advice`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemoryReadAdvice {
    pub advice: ReadAdvice,
}

/// The memory backend of a load.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MemBackendType {
    File,
    Uffd,
}

/// `mem_backend` of a load.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemBackend {
    pub backend_type: MemBackendType,
    pub backend_path: String,
}

/// `vsock_override` of a load.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VsockOverride {
    pub uds_path: String,
}

/// One of a load's `network_overrides`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkOverride {
    pub iface_id: String,
    pub host_dev_name: String,
}

/// The huge pages a load maps the memory with: always none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HugePages {
    None,
}

/// `PUT /snapshot/load`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotLoad {
    pub snapshot_path: String,
    pub mem_backend: MemBackend,
    pub track_dirty_pages: bool,
    pub resume_vm: bool,
    pub huge_pages: HugePages,
    pub vsock_override: VsockOverride,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub network_overrides: Vec<NetworkOverride>,
    /// The data runs of the memory file, `[offset, length]` in order; absent, the VMM seeks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mem_runs: Option<Vec<[u64; 2]>>,
}

/// A snapshot's type: only `Diff` is ever asked; a full dump is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SnapshotType {
    Diff,
}

/// `PUT /snapshot/create`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotCreate {
    pub snapshot_type: SnapshotType,
    pub snapshot_path: String,
    pub mem_file_path: String,
    pub sync_snapshot_files: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mem_file_offset: Option<u64>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mem_file_direct: bool,
    /// The memory file is new, so its holes read as zero: the VMM leaves each page that reads as
    /// zero a hole.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mem_file_skip_zero: bool,
}

/// `PATCH /drives/{id}`: a seal (the writer's own path), a switch (a child's path), or the
/// limiter written whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DriveUpdate {
    pub drive_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_on_host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limiter: Option<RateLimiter>,
}

/// `PATCH /network-interfaces/{id}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkInterfaceUpdate {
    pub iface_id: String,
    pub tx_rate_limiter: RateLimiter,
}

/// A VM's run state, as `PATCH /vm` asks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VmRunState {
    Paused,
    Resumed,
}

/// `PATCH /vm`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VmState {
    pub state: VmRunState,
}

/// `PUT /dirty-pages/harvest` and `PUT /dirty-pages/restore`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirtyBitmap {
    pub bitmap_path: String,
}

/// `PUT /actions`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub action_type: ActionType,
}

/// The actions the driver asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActionType {
    InstanceStart,
}

/// `GET /`'s answer; other fields are ignored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceInfo {
    pub state: String,
}

impl InstanceInfo {
    /// The state a paused VM reports.
    pub const PAUSED: &'static str = "Paused";
    /// The state a running VM reports.
    pub const RUNNING: &'static str = "Running";
}

/// An error answer's body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaultBody {
    pub fault_message: String,
}

fn is_false(value: &bool) -> bool {
    !*value
}
