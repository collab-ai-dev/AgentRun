//! The host capabilities, the processes that use them, and how each is decided.

use std::fmt;

use agentrun_metrics::LabelSet;
use serde::{Serialize, Serializer};

use crate::decision::Setting;

/// A feature a process uses of its host, its kernel, a driver or a binary: every feature of the
/// host's feature matrix, and the kernel interfaces a node requires besides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, LabelSet)]
#[label(name = "capability")]
pub enum HostCapability {
    /// `/dev/kvm` opens and exactly one KVM module kind serves it.
    Kvm,
    /// `/dev/vhost-vsock` opens.
    VhostVsock,
    /// A VMM account can use the binary, the kernel, `/dev/kvm` and each node directory, and the
    /// kernel protects hard and symbolic links.
    VmmAccounts,
    /// The Firecracker binary: its version and its snapshot state format.
    Firecracker,
    /// The Cloud Hypervisor binary: its release line and its feature list.
    CloudHypervisor,
    /// A Firecracker VM starts with an inherited TAP.
    FirecrackerTapQueue,
    /// Firecracker's `--help` names `--create-vm-ahead`.
    FirecrackerVmAhead,
    /// Firecracker's `--help` names `--threads-ahead`.
    FirecrackerThreadsAhead,
    /// Firecracker refuses a missing state file and not its `mem_runs` field.
    FirecrackerMemoryRuns,
    /// The cgroup v2 unified hierarchy with `cpu` and `memory` delegated.
    CgroupV2,
    /// A process is made in a cgroup leaf (`clone3` with `CLONE_INTO_CGROUP`).
    CloneIntoCgroup,
    /// `mkfs.erofs` from erofs-utils 1.9.4 or later.
    ErofsUtils,
    /// `nft` and `ss` are installed.
    NetworkTools,
    /// `nf_tables` with set element destroy.
    NfTablesDestroy,
    /// The connection tracking table.
    Conntrack,
    /// The forwarding sysctls of the profile's families are on.
    IpForwarding,
    /// The neighbour tables' hard limits hold the host's entries and the stock.
    NeighbourLimits,
    /// `/dev/net/tun` opens.
    Tun,
    /// The native network's namespace, TAP, steer device and hub tables can be built.
    NativeNetwork,
    /// `ip_nonlocal_bind` is off for the profile's families, so a bind answers whether the node
    /// holds an address.
    LocalBindDetection,
    /// The ublk control device and its feature word.
    Ublk,
    /// Firecracker's asynchronous drive engine: `io_uring` rings.
    FirecrackerIoUring,
    /// A loop drive opens `O_DIRECT`.
    FirecrackerDirectIo,
    /// A writable asynchronous drive offers discard.
    FirecrackerDiscard,
    /// A snapshot loads with its memory file on a block device.
    FirecrackerMemoryDevice,
    /// Pmem over a loop device.
    FirecrackerPmemDevice,
    /// The vCPU cgroup proof.
    FirecrackerVcpuResize,
    /// A VM plugs a 128 MiB memory step.
    FirecrackerMemoryHotplug,
    /// A VM unplugs a 128 MiB memory step.
    FirecrackerMemoryUnplug,
    /// One harvest of written pages on a probe VM.
    FirecrackerRounds,
    /// The rounds proof with `PAGEMAP_SCAN`, and a paused VM's start of the dirty log.
    FirecrackerPagemap,
    /// A VMM keeps read advice for a load.
    FirecrackerReadAdvice,
    /// Landlock ABI 4 or later.
    Landlock,
    /// Landlock for the network, remote and egress processes.
    ProcessLandlock,
    /// The root delegates the `io` controller.
    CgroupIo,
    /// The root delegates the `pids` controller.
    CgroupPids,
    /// `/dev/userfaultfd` with missing faults.
    Userfaultfd,
    /// The VMM attaches pmem for a lower layer.
    LowerDax,
    /// `UBLK_F_USER_RECOVERY` with `UBLK_F_USER_RECOVERY_REISSUE`.
    UblkWorkerRecovery,
    /// `UBLK_F_USER_COPY`.
    UblkUserCopy,
    /// `UBLK_F_UPDATE_SIZE`.
    UblkUpdateSize,
    /// `UBLK_F_BATCH_IO`, which needs user copy.
    UblkBatchIo,
    /// The `cachestat` system call.
    Cachestat,
    /// The in-kernel irqchip (`KVM_CAP_IRQCHIP`).
    KvmIrqchip,
    /// `KVM_CAP_MAX_VCPU_ID`: vCPU IDs limited to the count.
    KvmMaxVcpuId,
    /// `KVM_CAP_TSC_CONTROL`: the TSC scaled on a restore across hosts.
    KvmTscControl,
    /// `openat2` with `RESOLVE_BENEATH` and `RESOLVE_NO_SYMLINKS`.
    Openat2,
    /// `pidfd_open` and `pidfd_getfd`.
    Pidfd,
    /// `clone3`.
    Clone3,
    /// `close_range`.
    CloseRange,
    /// `fsopen`, `fsconfig` and `fsmount`.
    Fsmount,
}

use HostCapability as C;

impl HostCapability {
    /// Every capability, in order.
    pub const ALL: &'static [HostCapability] = &[
        C::Kvm,
        C::VhostVsock,
        C::VmmAccounts,
        C::Firecracker,
        C::CloudHypervisor,
        C::FirecrackerTapQueue,
        C::FirecrackerVmAhead,
        C::FirecrackerThreadsAhead,
        C::FirecrackerMemoryRuns,
        C::CgroupV2,
        C::CloneIntoCgroup,
        C::ErofsUtils,
        C::NetworkTools,
        C::NfTablesDestroy,
        C::Conntrack,
        C::IpForwarding,
        C::NeighbourLimits,
        C::Tun,
        C::NativeNetwork,
        C::LocalBindDetection,
        C::Ublk,
        C::FirecrackerIoUring,
        C::FirecrackerDirectIo,
        C::FirecrackerDiscard,
        C::FirecrackerMemoryDevice,
        C::FirecrackerPmemDevice,
        C::FirecrackerVcpuResize,
        C::FirecrackerMemoryHotplug,
        C::FirecrackerMemoryUnplug,
        C::FirecrackerRounds,
        C::FirecrackerPagemap,
        C::FirecrackerReadAdvice,
        C::Landlock,
        C::ProcessLandlock,
        C::CgroupIo,
        C::CgroupPids,
        C::Userfaultfd,
        C::LowerDax,
        C::UblkWorkerRecovery,
        C::UblkUserCopy,
        C::UblkUpdateSize,
        C::UblkBatchIo,
        C::Cachestat,
        C::KvmIrqchip,
        C::KvmMaxVcpuId,
        C::KvmTscControl,
        C::Openat2,
        C::Pidfd,
        C::Clone3,
        C::CloseRange,
        C::Fsmount,
    ];

    /// The capability's name, as the log, the metric and the doctor spell it.
    pub fn as_str(self) -> &'static str {
        Self::value(self.index(), 0)
    }

    /// The capability that `name` spells.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|capability| capability.as_str() == name)
    }

    /// The capabilities `process` uses, in order.
    pub fn used_by(process: Process) -> impl Iterator<Item = HostCapability> {
        Self::ALL
            .iter()
            .copied()
            .filter(move |capability| capability.spec().processes.contains(&process))
    }

    /// How the capability is decided.
    pub fn spec(self) -> FeatureSpec {
        const CONTROL: &[Process] = &[Process::Control];
        const NETWORK: &[Process] = &[Process::Network];
        const REMOTE: &[Process] = &[Process::Remote];
        const WORKERS: &[Process] = &[Process::Network, Process::Remote, Process::Egress];
        const NATIVE: Option<&str> = Some("with native networking");
        const DEVICES: Option<&str> = Some("where the node serves a device");
        let required = CapabilityKind::Required;
        let automatic = CapabilityKind::Automatic;
        let optional = |setting: Option<&'static str>, default: Setting| CapabilityKind::Optional {
            setting,
            default,
        };
        let auto = |setting: &'static str| optional(Some(setting), Setting::Auto);
        let spec = |processes, kind, condition, probe, without, source| FeatureSpec {
            capability: self,
            processes,
            kind,
            condition,
            probe,
            without,
            source,
        };
        use ProbeSource::{Binary, Kernel, KernelAndProof, Proof};
        match self {
            C::Kvm => spec(
                CONTROL,
                required,
                None,
                "/dev/kvm opens; exactly one KVM module kind: kvm_intel or kvm_amd, or kvm_pvm",
                "refused",
                Kernel,
            ),
            C::VhostVsock => spec(
                CONTROL,
                required,
                None,
                "/dev/vhost-vsock opens",
                "refused",
                Kernel,
            ),
            C::VmmAccounts => spec(
                CONTROL,
                required,
                None,
                "a VMM account can use the binary, the kernel, /dev/kvm and each node directory; fs.protected_hardlinks and fs.protected_symlinks are on",
                "refused",
                Kernel,
            ),
            C::Firecracker => spec(
                CONTROL,
                required,
                None,
                "the binary reports version 1.17.0 or later, snapshot state format 14 and the direct-I/O flag",
                "refused",
                Binary,
            ),
            C::CloudHypervisor => spec(
                CONTROL,
                required,
                None,
                "the binary's release line is 55 and its feature list names every required feature",
                "refused",
                Binary,
            ),
            C::FirecrackerTapQueue => spec(
                CONTROL,
                required,
                None,
                "a VM starts with an inherited TAP",
                "refused",
                KernelAndProof,
            ),
            C::FirecrackerVmAhead => spec(
                CONTROL,
                required,
                None,
                "the binary's --help names --create-vm-ahead",
                "refused",
                Binary,
            ),
            C::FirecrackerThreadsAhead => spec(
                CONTROL,
                required,
                None,
                "the binary's --help names --threads-ahead",
                "refused",
                Binary,
            ),
            C::FirecrackerMemoryRuns => spec(
                CONTROL,
                required,
                None,
                "a VMM asked to load a missing state file with mem_runs: [] refuses the file and not the field",
                "refused",
                Proof,
            ),
            C::CgroupV2 => spec(
                CONTROL,
                required,
                None,
                "the cgroup v2 tree is established with cpu and memory delegated",
                "refused",
                KernelAndProof,
            ),
            C::CloneIntoCgroup => spec(
                CONTROL,
                required,
                None,
                "a process is made in a cgroup leaf",
                "refused",
                KernelAndProof,
            ),
            C::ErofsUtils => spec(
                CONTROL,
                required,
                Some("outside the simulated backend"),
                "mkfs.erofs from erofs-utils 1.9.4 or later",
                "refused",
                Binary,
            ),
            C::NetworkTools => spec(
                CONTROL,
                required,
                NATIVE,
                "nft and ss are installed",
                "refused",
                Kernel,
            ),
            C::NfTablesDestroy => spec(
                CONTROL,
                required,
                NATIVE,
                "nf_tables deletes a set element with destroy",
                "refused",
                Proof,
            ),
            C::Conntrack => spec(
                CONTROL,
                required,
                NATIVE,
                "the connection tracking table is present",
                "refused",
                Kernel,
            ),
            C::IpForwarding => spec(
                CONTROL,
                required,
                NATIVE,
                "the forwarding sysctls of the profile's families are on",
                "refused",
                Kernel,
            ),
            C::NeighbourLimits => spec(
                CONTROL,
                required,
                NATIVE,
                "gc_thresh3 holds 1,024 entries of the host's own per family plus the stock",
                "refused",
                Kernel,
            ),
            C::Tun => spec(
                CONTROL,
                required,
                NATIVE,
                "/dev/net/tun opens",
                "refused",
                Kernel,
            ),
            C::NativeNetwork => spec(
                CONTROL,
                required,
                NATIVE,
                "a namespace with a TAP, a steer device and the hub's base tables is built and removed",
                "refused",
                Proof,
            ),
            C::LocalBindDetection => spec(
                NETWORK,
                required,
                None,
                "net.ipv4.ip_nonlocal_bind and net.ipv6.ip_nonlocal_bind are 0 for the profile's families",
                "refused",
                Kernel,
            ),
            C::Ublk => spec(
                REMOTE,
                required,
                DEVICES,
                "the ublk control device answers its feature word",
                "refused",
                Kernel,
            ),
            C::FirecrackerIoUring => spec(
                CONTROL,
                optional(None, Setting::Auto),
                None,
                "an io_uring ring sets up",
                "drives run synchronously",
                Kernel,
            ),
            C::FirecrackerDirectIo => spec(
                CONTROL,
                optional(None, Setting::On),
                None,
                "a loop drive opens O_DIRECT",
                "host block devices use the page cache",
                Proof,
            ),
            C::FirecrackerDiscard => spec(
                CONTROL,
                optional(Some("vmm.firecracker.discard_writable_drives"), Setting::On),
                None,
                "a writable Async drive with discard",
                "no drive offers discard",
                Proof,
            ),
            C::FirecrackerMemoryDevice => spec(
                CONTROL,
                auto("vmm.firecracker.memory_device"),
                None,
                "a snapshot loads with its memory file on a block device",
                "no restore takes remote memory on this node",
                Proof,
            ),
            C::FirecrackerPmemDevice => spec(
                CONTROL,
                optional(None, Setting::Auto),
                None,
                "pmem over a loop device",
                "no served image is a pmem device",
                Proof,
            ),
            C::FirecrackerVcpuResize => spec(
                CONTROL,
                optional(None, Setting::Auto),
                None,
                "the vCPU cgroup proof",
                "no resizable sandbox starts",
                Proof,
            ),
            C::FirecrackerMemoryHotplug => spec(
                CONTROL,
                optional(None, Setting::Auto),
                None,
                "one VM plugs one 128 MiB step within 5 s",
                "no sandbox whose memory grows starts",
                Proof,
            ),
            C::FirecrackerMemoryUnplug => spec(
                CONTROL,
                optional(None, Setting::Auto),
                None,
                "one VM unplugs one 128 MiB step within 5 s",
                "no sandbox whose memory shrinks starts",
                Proof,
            ),
            C::FirecrackerRounds => spec(
                CONTROL,
                optional(None, Setting::Auto),
                None,
                "one harvest on a probe VM",
                "a running migration stops its guest once, with no rounds",
                Proof,
            ),
            C::FirecrackerPagemap => spec(
                CONTROL,
                auto("vmm.firecracker.written_pages"),
                None,
                "PAGEMAP_SCAN, the rounds proof with pagemap, and a paused VM's start of the dirty log",
                "VMs restored from a file run on the dirty log",
                KernelAndProof,
            ),
            C::FirecrackerReadAdvice => spec(
                CONTROL,
                auto("vmm.firecracker.burst_restores_at"),
                None,
                "a VMM keeps advice for a load",
                "every restore reads around its faults",
                Proof,
            ),
            C::Landlock => spec(
                CONTROL,
                required,
                None,
                "the kernel's Landlock ABI is 4 or later",
                "the host fails qualification host.landlock",
                Kernel,
            ),
            C::ProcessLandlock => spec(
                WORKERS,
                optional(Some("node.landlock"), Setting::Off),
                None,
                "the kernel's Landlock ABI is 4 or later",
                "the process holds no ruleset",
                Kernel,
            ),
            C::CgroupIo => spec(
                CONTROL,
                auto("vmm.cgroup_io"),
                None,
                "the root delegates the io controller",
                "the controller is not enabled",
                Kernel,
            ),
            C::CgroupPids => spec(
                CONTROL,
                auto("vmm.cgroup_pids"),
                None,
                "the root delegates the pids controller",
                "the controller is not enabled",
                Kernel,
            ),
            C::Userfaultfd => spec(
                CONTROL,
                optional(Some("remote_memory.userfaultfd"), Setting::Off),
                None,
                "/dev/userfaultfd and missing-fault support",
                "no pager",
                Kernel,
            ),
            C::LowerDax => spec(
                CONTROL,
                auto("remote_block.lower_dax"),
                None,
                "the VMM attaches pmem",
                "overlay images are block devices",
                Proof,
            ),
            C::UblkWorkerRecovery => spec(
                REMOTE,
                auto("remote_block.device.worker_recovery"),
                None,
                "UBLK_F_USER_RECOVERY with UBLK_F_USER_RECOVERY_REISSUE",
                "a device whose worker dies fails its I/O",
                Kernel,
            ),
            C::UblkUserCopy => spec(
                REMOTE,
                optional(None, Setting::Auto),
                None,
                "UBLK_F_USER_COPY",
                "the process serves no device",
                Kernel,
            ),
            C::UblkUpdateSize => spec(
                REMOTE,
                auto("pool.ublk.update_size"),
                None,
                "UBLK_F_UPDATE_SIZE",
                "a kept disk device serves only a disk of its own size",
                Kernel,
            ),
            C::UblkBatchIo => spec(
                REMOTE,
                optional(None, Setting::Off),
                None,
                "UBLK_F_BATCH_IO with UBLK_F_USER_COPY",
                "one command per tag",
                Kernel,
            ),
            C::Cachestat => spec(
                REMOTE,
                auto("pool.ublk.cachestat"),
                None,
                "the cachestat system call",
                "no disk device is kept started",
                Kernel,
            ),
            C::KvmIrqchip => spec(
                CONTROL,
                required,
                None,
                "KVM_CHECK_EXTENSION answers the in-kernel irqchip",
                "refused",
                Kernel,
            ),
            C::KvmMaxVcpuId => spec(
                CONTROL,
                automatic,
                None,
                "KVM_CHECK_EXTENSION answers KVM_CAP_MAX_VCPU_ID",
                "the VM pays the larger tables",
                Kernel,
            ),
            C::KvmTscControl => spec(
                CONTROL,
                automatic,
                None,
                "KVM_CHECK_EXTENSION answers KVM_CAP_TSC_CONTROL",
                "the host's TSC rate is kept on a restore",
                Kernel,
            ),
            C::Openat2 => spec(
                CONTROL,
                required,
                None,
                "openat2 resolves beneath a directory without symbolic links",
                "refused",
                Kernel,
            ),
            C::Pidfd => spec(
                CONTROL,
                required,
                None,
                "pidfd_open and pidfd_getfd",
                "refused",
                Kernel,
            ),
            C::Clone3 => spec(CONTROL, required, None, "clone3", "refused", Kernel),
            C::CloseRange => spec(CONTROL, required, None, "close_range", "refused", Kernel),
            C::Fsmount => spec(
                CONTROL,
                required,
                NATIVE,
                "fsopen, fsconfig and fsmount",
                "refused",
                Kernel,
            ),
        }
    }
}

impl fmt::Display for HostCapability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for HostCapability {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// A node process that decides capabilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, LabelSet)]
#[label(name = "process")]
pub enum Process {
    /// The control process.
    Control,
    /// The network process.
    Network,
    /// The remote process.
    Remote,
    /// An egress worker.
    Egress,
}

impl Process {
    /// The process's name.
    pub fn as_str(self) -> &'static str {
        Self::value(self.index(), 0)
    }
}

impl fmt::Display for Process {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for Process {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// How a capability is decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilityKind {
    /// One code path: a host without it is refused at the process's start.
    Required,
    /// A second code path, chosen by a setting.
    Optional {
        /// The setting's key in the node file, in full; none where the node file has none.
        setting: Option<&'static str>,
        /// The choice where the configuration names none.
        default: Setting,
    },
    /// The process adapts with no setting.
    Automatic,
}

impl CapabilityKind {
    /// The kind's name.
    pub const fn as_str(self) -> &'static str {
        match self {
            CapabilityKind::Required => "required",
            CapabilityKind::Optional { .. } => "optional",
            CapabilityKind::Automatic => "automatic",
        }
    }
}

/// Where a capability's answer comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeSource {
    /// The running kernel, its devices, `/proc` and `/sys`, and the files on the host: this crate
    /// probes it whole.
    Kernel,
    /// A binary's own report (its version, its help, its feature list): this crate runs it.
    Binary,
    /// A proof of the crate that uses the feature (a VMM booted, a namespace built), handed to
    /// the prober.
    Proof,
    /// A kernel precondition this crate probes, then the proof of the crate that uses it.
    KernelAndProof,
}

/// The declaration of one capability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeatureSpec {
    /// The capability.
    pub capability: HostCapability,
    /// The processes that use it.
    pub processes: &'static [Process],
    /// How it is decided.
    pub kind: CapabilityKind,
    /// When a required capability applies, where not always.
    pub condition: Option<&'static str>,
    /// What its probe checks.
    pub probe: &'static str,
    /// What the process does without it.
    pub without: &'static str,
    /// Where its answer comes from.
    pub source: ProbeSource,
}

impl FeatureSpec {
    /// The setting's default for an optional capability; `None` otherwise.
    pub const fn default_setting(&self) -> Option<Setting> {
        match self.kind {
            CapabilityKind::Optional { default, .. } => Some(default),
            CapabilityKind::Required | CapabilityKind::Automatic => None,
        }
    }
}

#[cfg(test)]
#[path = "capability.test.rs"]
mod tests;
