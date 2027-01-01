//! The driver's settings, checked together at the node's start.

use std::path::PathBuf;
use std::time::Duration;

use agentrun_capability::{HostCapabilities, HostCapability};
use agentrun_identity::ProcessEpoch;
use agentrun_vmm_driver::jail::account::AccountConfig;
use agentrun_vmm_driver::jail::cgroup::{CgroupTree, DEFAULT_READY_LEAVES, MemoryOverhead};
use agentrun_vmm_driver::jail::empty_namespace_name;
use agentrun_vmm_driver::pool::PoolConfig;
use agentrun_vmm_driver::timeouts::{Timeouts, UNPLUG_STALL};
use agentrun_vmm_driver::{DriverError, Result};
use agentrun_vmm_ir::{HostProofs, KvmAbiClass, OwnerKey};

use crate::features::BinaryVersion;
use crate::spawn::RulesetSettings;

/// The default `vmm.cloud_hv.disk_queues`.
pub const DEFAULT_DISK_QUEUES: u32 = 4;
/// The depth of every queue of a drive.
pub const QUEUE_SIZE: u16 = 128;
/// The default `vmm.cloud_hv.guest_disk_read_ahead_kib`.
pub const DEFAULT_READ_AHEAD_KIB: u32 = 1024;
/// The default `vmm.cloud_hv.burst_restores_at`.
pub const DEFAULT_BURST_RESTORES_AT: u32 = 10;
/// The default `vmm.cloud_hv.api_ready_timeout_ms`.
pub const DEFAULT_API_READY: Duration = Duration::from_secs(15);

/// A desktop guest's devices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopSettings {
    /// The framebuffer's size: a power of two from 1 MiB to 256 MiB.
    pub framebuffer_bytes: u64,
    /// The directory of each VM's framebuffer file (`<dir>/<backend id>.fb`).
    pub display_dir: PathBuf,
}

/// The driver's settings.
#[derive(Clone)]
pub struct CloudHypervisorConfig {
    /// The node's system directory: `vms/` is under it.
    pub system_dir: PathBuf,
    /// `vmm.cloud_hv.binary`.
    pub binary: PathBuf,
    /// What the binary says of itself.
    pub binary_version: BinaryVersion,
    /// `vmm.cloud_hv.kernel`: what a kernel-booted guest boots when the create names none.
    pub kernel: Option<PathBuf>,
    /// The UEFI firmware a Windows or macOS guest boots.
    pub firmware: Option<PathBuf>,
    /// The node's owner key, which verifies the claims discovery reads.
    pub owner_key: OwnerKey,
    /// The host's KVM ABI class.
    pub kvm_abi: KvmAbiClass,
    /// What the state of the node's guests is marked with beside the VMM's format; none for
    /// Linux guests.
    pub guest_mark: Option<String>,
    /// The host's CPU identity, which names the derived CPU template.
    pub host_cpu_identity: Vec<u8>,
    /// What the host's KVM offers a guest, where a test states it: by default a catalog is
    /// qualified on what `/dev/kvm` answers at the node's start.
    pub host_cpu: Option<crate::cpu_profile::HostCpu>,
    /// The directory of the CPU profile files, each named by its template's digest: set on a
    /// node with a catalog (`<node.run_dir>/cpu-profiles`), and made before any VMM is spawned.
    pub cpu_profile_dir: Option<PathBuf>,
    /// What each VM is checked against until the node's start-up proofs answer
    /// (`CloudHypervisorDriver::set_proofs`), which then replace it: by default nothing is
    /// proved, so a VM that needs a proved feature is refused.
    pub proofs: HostProofs,
    /// `KVM_CAP_TSC_CONTROL`: a macOS guest needs it.
    pub tsc_control: bool,
    pub cgroups: CgroupTree,
    pub account: AccountConfig,
    pub ruleset: RulesetSettings,
    pub overhead: MemoryOverhead,
    /// `network.ingress.max_sandbox_connections`.
    pub max_sandbox_connections: u64,
    /// `vmm.cloud_hv.disk_queues`.
    pub disk_queues: u32,
    /// `vmm.cloud_hv.guest_disk_read_ahead_kib`.
    pub guest_disk_read_ahead_kib: u32,
    /// `vmm.cloud_hv.guest_flush`: a Linux guest's disks offer it a flush.
    pub guest_flush: bool,
    /// `local_cow.settle_wait_ms`: how long the VMM waits for a drive's own requests before it
    /// refuses a cut. A request that hangs in the host's disk holds the VMM's thread for no
    /// longer, and the cut is tried again.
    pub settle_wait: Duration,
    /// `vmm.cloud_hv.burst_restores_at`; 0 turns the read advice off.
    pub burst_restores_at: u32,
    pub timeouts: Timeouts,
    pub pool: PoolConfig,
    /// `machine.balloon_free_page_reporting`.
    pub balloon_free_page_reporting: bool,
    /// `machine.given_back_huge_pages`.
    pub given_back_huge_pages: bool,
    /// The physical address bits the guests see, where set.
    pub max_phys_bits: Option<u8>,
    /// The devices of desktop guests, on a node that runs them.
    pub desktop: Option<DesktopSettings>,
    /// How long a shrink waits once the guest unplugged nothing more.
    pub unplug_stall: Duration,
    /// The random u64 of this control process's start, which its backend IDs carry: drawn per
    /// settings from a new process epoch, so no start names its VMMs as another did.
    pub backend_start: u64,
    /// The empty leaves kept ready for inline spawns (`pool.process.ready_leaves`).
    pub ready_leaves: usize,
    /// The node's empty network namespace, bound under `/run/netns`: every VMM runs in it.
    pub netns_path: PathBuf,
}

impl std::fmt::Debug for CloudHypervisorConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CloudHypervisorConfig")
            .field("system_dir", &self.system_dir)
            .field("binary", &self.binary)
            .field("kvm_abi", &self.kvm_abi)
            .field("disk_queues", &self.disk_queues)
            .finish_non_exhaustive()
    }
}

/// The random u64 of a control process start, drawn from a new process epoch as the other
/// backends draw theirs.
pub fn draw_backend_start() -> u64 {
    let epoch = ProcessEpoch::new_v7();
    let mut start = [0u8; 8];
    start.copy_from_slice(&epoch.as_bytes()[8..]);
    u64::from_be_bytes(start)
}

impl CloudHypervisorConfig {
    /// Settings at their defaults.
    pub fn new(
        system_dir: impl Into<PathBuf>,
        binary: impl Into<PathBuf>,
        binary_version: BinaryVersion,
        owner_key: OwnerKey,
        kvm_abi: KvmAbiClass,
        cgroups: CgroupTree,
        account: AccountConfig,
    ) -> Self {
        let binary = binary.into();
        CloudHypervisorConfig {
            system_dir: system_dir.into(),
            ruleset: RulesetSettings {
                landlock_abi: 6,
                vmm_binary: binary.clone(),
                ..RulesetSettings::default()
            },
            binary,
            binary_version,
            kernel: None,
            firmware: None,
            owner_key,
            kvm_abi,
            guest_mark: None,
            host_cpu_identity: Vec::new(),
            host_cpu: None,
            cpu_profile_dir: None,
            proofs: HostProofs::default(),
            tsc_control: false,
            cgroups,
            account,
            overhead: MemoryOverhead::default(),
            max_sandbox_connections: 1024,
            disk_queues: DEFAULT_DISK_QUEUES,
            guest_disk_read_ahead_kib: DEFAULT_READ_AHEAD_KIB,
            guest_flush: false,
            settle_wait: Duration::from_millis(150),
            burst_restores_at: DEFAULT_BURST_RESTORES_AT,
            timeouts: Timeouts::cloud_hypervisor(DEFAULT_API_READY),
            pool: PoolConfig::default(),
            balloon_free_page_reporting: true,
            given_back_huge_pages: false,
            max_phys_bits: None,
            desktop: None,
            unplug_stall: UNPLUG_STALL,
            backend_start: draw_backend_start(),
            ready_leaves: DEFAULT_READY_LEAVES,
            netns_path: PathBuf::from("/run/netns").join(empty_namespace_name("node")),
        }
    }

    /// Takes what the process's decided capabilities say: the binary must be qualified, and a
    /// macOS guest needs TSC scaling.
    pub fn apply_capabilities(&mut self, capabilities: &HostCapabilities) -> Result<()> {
        if !capabilities.is_enabled(HostCapability::CloudHypervisor) {
            return Err(DriverError::unsupported(
                "the Cloud Hypervisor driver",
                "the process did not qualify the Cloud Hypervisor binary",
            ));
        }
        self.tsc_control = capabilities.is_enabled(HostCapability::KvmTscControl);
        Ok(())
    }

    /// Checks the settings together. A PVM host is refused `host.virt`: Cloud Hypervisor is not
    /// qualified there.
    pub fn check(&self) -> Result<()> {
        let refuse = |reason: String| {
            Err(DriverError::unsupported(
                "the Cloud Hypervisor settings",
                reason,
            ))
        };
        if let KvmAbiClass::Linux { pvm: true, .. } = self.kvm_abi {
            return Err(DriverError::unsupported(
                "host.virt",
                "Cloud Hypervisor is not qualified on a PVM host",
            ));
        }
        if self.kvm_abi == KvmAbiClass::None {
            return refuse("a Cloud Hypervisor node needs a KVM ABI class".to_string());
        }
        if !(1..=31).contains(&self.disk_queues) {
            return refuse(format!("disk_queues {} is not 1 to 31", self.disk_queues));
        }
        let kib = self.guest_disk_read_ahead_kib;
        if !(128..=8192).contains(&kib) || !kib.is_multiple_of(8) {
            return refuse(format!(
                "guest_disk_read_ahead_kib {kib} is not a multiple of 8 from 128 to 8192"
            ));
        }
        if let Some(desktop) = &self.desktop {
            let size = desktop.framebuffer_bytes;
            if !size.is_power_of_two() || !((1 << 20)..=(256 << 20)).contains(&size) {
                return refuse(format!(
                    "a framebuffer of {size} bytes is not a power of two from 1 MiB to 256 MiB"
                ));
            }
        }
        if self.timeouts.api_ready.is_zero() || self.timeouts.control.is_zero() {
            return refuse("a request bound of zero".to_string());
        }
        self.pool.check()?;
        self.binary_version.check(self.desktop.is_some())
    }

    /// The optimal I/O size every drive reports: half the read-ahead the node wants, in bytes.
    pub fn optimal_io_bytes(&self) -> u64 {
        u64::from(self.guest_disk_read_ahead_kib) * 1024 / 2
    }
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
