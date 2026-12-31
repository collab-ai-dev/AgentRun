//! The node's configuration: the one file (`/etc/agentrun/config.toml`) the control, remote and
//! network processes read.
//!
//! - [`NodeConfiguration`]: every section of the node file, parsed from TOML with unknown keys
//!   refused, every default, every bound and every combination rule a file can be checked for
//!   without its host. Nothing degrades silently: every violation is named.
//! - [`ControlSection`], [`RemoteSection`], [`NetSection`]: the view each process reads; the
//!   network process's holds no secret.
//! - [`StandaloneTenant`]: the tenants a standalone node serves.
//! - [`CapacityComponents`]: the node's own processes' requests and the units' memory protection.
//! - [`DevProfile`]: the development profile.

#![forbid(unsafe_code)]

mod capacity;
mod config;
mod cpu;
mod error;
mod lifecycle;
mod metrics;
mod network;
mod node;
mod remote;
mod storage;
mod values;
mod vmm;

pub use agentrun_artifact_format::Compression;
pub use capacity::{
    CapacityComponents, CapacitySettings, ComponentRequest, CpuSettings, DISK_FORMAT_MAX_MIB,
    DiagnosticsSettings, DiskSettings, MACHINE_MEM_MIB_FLOOR, MACHINE_VCPUS_LIMIT, MachineSettings,
    MemoryProtection, MemorySettings, OverheadSettings, VolumeRole, VolumeSettings,
};
pub use config::{
    ControlSection, DEFAULT_PATH, DevProfile, NetSection, NodeConfiguration, RemoteSection,
    SUN_PATH_MAX, StandaloneTenant, TokenSource, VM_SOCKET_SUFFIX_MAX,
};
pub use cpu::{CPU_TEMPLATES_MAX, CpuTemplateSettings};
pub use error::{NodeConfigError, Result, Violation, Violations};
pub use lifecycle::{
    BEST_EFFORT_RECLAIM_MIN_AGE_MS, ClassLimits, ClassSettings, ClassesSettings, DAY_SECS,
    HydrationSettings, LATENCY_SENSITIVE_RECLAIM_MIN_AGE_MS, LifecycleSettings, LocalCowSettings,
    PublicationSettings, RECLAIM_MIN_AGE_MAX_MS, ReclaimSettings, SnapshotMode, SnapshotSettings,
    WarmSettings,
};
pub use metrics::{METRICS_INTERVAL_MIN_SECS, MetricsSettings, PeriodicMetricsSettings};
pub use network::{
    AGENT_KEEPALIVE_SECS, AuditSettings, GuestProfile, HubSettings, IngressSettings, IngressTls,
    MTU_MAX, MTU_MIN, NativeSettings, NetworkSettings, PoolSettings, ProbeSettings,
    ProcessPoolSettings, SlotPoolSettings, UBLK_MARK_DIRECTORY, UblkDiskPool, UblkMemoryPool,
    UblkPoolSettings, WORKER_FLOW_KIB, WorkerSettings,
};
pub use node::{
    AdmissionSettings, ApiSettings, AuthSettings, CPU_SIZED_MAX, CPU_SIZED_MIN, LaneSettings,
    MAX_NETWORK_SLOTS_LIMIT, NodeSettings, PlacementSettings, TICKET_TTL_MAX_SECS, TenantEntry,
    TicketKey, TlsSettings,
};
pub use remote::{
    BlockDeviceSettings, CHUNK_BYTES, ENDPOINT_ID_LEN, HedgeSettings, LowerDeviceSettings,
    Playback, READ_AHEAD_MAX_KIB, REMOTE_THREADS_MAX, RangeProviderLimits, RangeProviderSettings,
    Realization, RemoteBlockSettings, RemoteMemorySettings, RemoteReadSettings, RemoteSettings,
    StreamSettings, Switch,
};
pub use storage::{
    Addressing, ArtifactStorageSettings, ConditionalCreate, ConfiguredTemplate, Credentials,
    Migration, MigrationSettings, MountProvider, MountsSettings, Origin, ProviderKind,
    RemoteRootfs, ReplicaSettings, S3_PART_MIN_BYTES, S3Origin, StartupReclaim, StartupSettle,
    TemplateSettings,
};
pub use values::{Choice, Listen, TextDuration, Transport};
pub use vmm::{
    ACCOUNT_BASE_MAX, Backend, BootSettings, CLOUD_HV_DISK_QUEUES_MAX, CaptureWrites,
    CloudHvSettings, DEFAULT_ACCOUNT_BASE, DEFAULT_ACCOUNT_GROUP, DISK_QUEUES_MAX,
    FirecrackerSettings, FirmwareSettings, GuestOs, HOST_ARCHITECTURE, KernelFeatures,
    MACOS_MEMORY_MIB_MAX, MACOS_MEMORY_MIB_MIN, MACOS_VCPUS_MAX, PID_MAX, PlatformSettings,
    RuntimeSettings, SectorSettings, VmShapeSettings, VmmAccount, VmmSettings,
};
