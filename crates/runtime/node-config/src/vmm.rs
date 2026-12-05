//! The `vmm` section: the backend, its binaries and kernels, and its tunables.

use std::path::PathBuf;

use serde::Deserialize;

use crate::values::{Check, Choice};

/// The most virtio disk queues a VMM is given: a Firecracker VM has at most 31 virtio devices.
pub const DISK_QUEUES_MAX: u32 = 31;

/// The default first account of the VMM accounts: above every range systemd gives people,
/// dynamic users and containers.
pub const DEFAULT_ACCOUNT_BASE: u32 = 1_879_048_192;

/// The largest process ID a Linux host gives (`kernel.pid_max` at most 2^22).
pub const PID_MAX: u32 = 1 << 22;

/// The highest account base: every VMM's account (the base plus its process ID) stays below
/// the invalid account `u32::MAX`.
pub const ACCOUNT_BASE_MAX: u32 = u32::MAX - PID_MAX - 1;

/// The default group of every VMM account.
pub const DEFAULT_ACCOUNT_GROUP: &str = "agentrun-vmm";

/// How every VMM of a backend is run: its account and whether it may dump core
/// (`vmm.<backend>.account_base`, `account_group`, `core_dumps`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VmmAccount {
    /// The first account: each VMM runs as this plus its process ID.
    pub account_base: u32,
    /// The group every VMM account joins.
    pub account_group: String,
    /// Whether a VMM may dump core; off sets a core limit of one byte (a core holds the
    /// guest's memory).
    pub core_dumps: bool,
}

impl Default for VmmAccount {
    fn default() -> Self {
        VmmAccount {
            account_base: DEFAULT_ACCOUNT_BASE,
            account_group: DEFAULT_ACCOUNT_GROUP.to_owned(),
            core_dumps: true,
        }
    }
}

impl VmmAccount {
    fn check(&self, backend: &str, check: &mut Check) {
        check.range(
            &format!("vmm.{backend}.account_base"),
            self.account_base,
            DEFAULT_ACCOUNT_BASE,
            ACCOUNT_BASE_MAX,
        );
        let group = &self.account_group;
        let name = !group.is_empty()
            && group.len() <= 32
            && group
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_lowercase() || b == b'_')
            && group
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
        check.rule(
            name,
            &format!("vmm.{backend}.account_group"),
            "a group name: 1 to 32 of a-z, 0-9, _ and -, starting with a letter or _",
        );
    }
}

/// The VMM backend a node runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Backend {
    /// Firecracker.
    Firecracker,
    /// Cloud Hypervisor.
    CloudHv,
    /// The simulated backend: no KVM, no isolation.
    Simulated,
    /// The first real backend the host qualifies.
    Auto,
}

/// How a capture writes its pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptureWrites {
    /// Direct I/O.
    #[default]
    Direct,
    /// Through the page cache.
    Buffered,
}

/// The `[vmm]` section.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VmmSettings {
    /// The backend. Required.
    pub backend: Option<Backend>,
    /// The virtiofsd binary; absent, no exporter, and a host directory fails closed.
    pub virtiofsd: Option<PathBuf>,
    /// The plain tools drive the node's own templates boot from, its attestation beside it as
    /// `<drive>.manifest`; a node file that names templates on a real backend names it.
    pub tools_drive: Option<PathBuf>,
    /// The tools drive that carries the SDK daemon; absent, a cold boot that runs it is refused.
    pub tools_drive_envd: Option<PathBuf>,
    /// How a capture writes its pages.
    pub capture_writes: CaptureWrites,
    /// The io controller on VMM leaves.
    pub cgroup_io: Choice,
    /// The pids controller on VMM leaves.
    pub cgroup_pids: Choice,
    /// Firecracker.
    pub firecracker: FirecrackerSettings,
    /// Cloud Hypervisor.
    pub cloud_hv: CloudHvSettings,
}

/// Kernel features of a guest kernel, each off unless `true`; an Android guest keeps SELinux
/// and debugfs unless they are `false`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct KernelFeatures {
    /// CPU mitigations, for guests outside the sentry.
    pub cpu_mitigations: bool,
    /// The lockup detector.
    pub lockup_detector: bool,
    /// SELinux; unset follows the guest (off for Linux, kept for Android).
    pub selinux: Option<bool>,
    /// debugfs; unset follows the guest (off for Linux, kept for Android).
    pub debugfs: Option<bool>,
    /// Paravirtual spinlocks, on an x86_64 node.
    pub pv_spinlocks: bool,
}

/// The one guest runtime a node boots.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RuntimeSettings {
    /// The guest platform.
    pub platform: PlatformSettings,
    /// How the guest boots.
    pub boot: BootSettings,
}

/// The guest platform.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlatformSettings {
    /// `linux` or `android`.
    pub os: GuestOs,
    /// The guest's architecture; the host's where unset.
    pub architecture: Option<String>,
}

impl Default for PlatformSettings {
    fn default() -> Self {
        PlatformSettings {
            os: GuestOs::Linux,
            architecture: None,
        }
    }
}

/// A guest operating system Firecracker boots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GuestOs {
    /// Linux.
    #[default]
    Linux,
    /// Android.
    Android,
}

/// How the guest boots.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BootSettings {
    /// The boot kind.
    pub kind: String,
}

impl Default for BootSettings {
    fn default() -> Self {
        BootSettings {
            kind: "linux".into(),
        }
    }
}

/// `[vmm.firecracker]`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FirecrackerSettings {
    /// The VMM binary (a content-addressed path).
    pub binary: Option<PathBuf>,
    /// The guest kernel.
    pub kernel: Option<PathBuf>,
    /// Extra kernel boot arguments.
    pub boot_args: Option<String>,
    /// `cpu-template-helper` of the same release.
    pub cpu_template_helper: Option<PathBuf>,
    /// Kernel features.
    pub kernel_features: KernelFeatures,
    /// The guest runtime.
    pub runtime: RuntimeSettings,
    /// Virtio disk queues.
    pub disk_queues: u32,
    /// The guest's disk read-ahead, in KiB.
    pub guest_disk_read_ahead_kib: u32,
    /// Unanswered restores of a device at which read advice turns on; 0 is off.
    pub burst_restores_at: u32,
    /// Pagemap for written pages.
    pub written_pages: Choice,
    /// The memory file on a block device.
    pub memory_device: Choice,
    /// Discard on writable drives.
    pub discard_writable_drives: Choice,
    /// The first account: each VMM runs as this plus its process ID.
    pub account_base: u32,
    /// The group every VMM account joins.
    pub account_group: String,
    /// Whether a VMM may dump core.
    pub core_dumps: bool,
}

impl Default for FirecrackerSettings {
    fn default() -> Self {
        FirecrackerSettings {
            binary: None,
            kernel: None,
            boot_args: None,
            cpu_template_helper: None,
            kernel_features: KernelFeatures::default(),
            runtime: RuntimeSettings::default(),
            disk_queues: 4,
            guest_disk_read_ahead_kib: 1_024,
            burst_restores_at: 10,
            written_pages: Choice::Auto,
            memory_device: Choice::Auto,
            discard_writable_drives: Choice::On,
            account_base: DEFAULT_ACCOUNT_BASE,
            account_group: DEFAULT_ACCOUNT_GROUP.to_owned(),
            core_dumps: true,
        }
    }
}

/// `[vmm.cloud_hv]`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CloudHvSettings {
    /// The VMM binary (a content-addressed path).
    pub binary: Option<PathBuf>,
    /// The guest kernel.
    pub kernel: Option<PathBuf>,
    /// Extra kernel boot arguments.
    pub boot_args: Option<String>,
    /// Kernel features.
    pub kernel_features: KernelFeatures,
    /// Virtio disk queues.
    pub disk_queues: u32,
    /// The guest's disk read-ahead, in KiB.
    pub guest_disk_read_ahead_kib: u32,
    /// Unanswered restores of a device at which read advice turns on; 0 is off.
    pub burst_restores_at: u32,
    /// How long the VMM's API may take to answer, in milliseconds.
    pub api_ready_timeout_ms: u64,
    /// How long a guest may take to boot, in seconds.
    pub guest_boot_timeout_secs: u64,
    /// The first account: each VMM runs as this plus its process ID.
    pub account_base: u32,
    /// The group every VMM account joins.
    pub account_group: String,
    /// Whether a VMM may dump core.
    pub core_dumps: bool,
}

impl Default for CloudHvSettings {
    fn default() -> Self {
        CloudHvSettings {
            binary: None,
            kernel: None,
            boot_args: None,
            kernel_features: KernelFeatures::default(),
            disk_queues: 4,
            guest_disk_read_ahead_kib: 1_024,
            burst_restores_at: 10,
            api_ready_timeout_ms: 15_000,
            guest_boot_timeout_secs: 30,
            account_base: DEFAULT_ACCOUNT_BASE,
            account_group: DEFAULT_ACCOUNT_GROUP.to_owned(),
            core_dumps: true,
        }
    }
}

impl FirecrackerSettings {
    /// Each Firecracker VMM's account and core dumps.
    pub fn account(&self) -> VmmAccount {
        VmmAccount {
            account_base: self.account_base,
            account_group: self.account_group.clone(),
            core_dumps: self.core_dumps,
        }
    }
}

impl CloudHvSettings {
    /// Each Cloud Hypervisor VMM's account and core dumps.
    pub fn account(&self) -> VmmAccount {
        VmmAccount {
            account_base: self.account_base,
            account_group: self.account_group.clone(),
            core_dumps: self.core_dumps,
        }
    }
}

impl VmmSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        let Some(backend) = self.backend else {
            check.fail(
                "vmm.backend",
                "required: firecracker, cloud-hv, simulated or auto",
            );
            return;
        };
        check.range(
            "vmm.firecracker.disk_queues",
            self.firecracker.disk_queues,
            1,
            DISK_QUEUES_MAX,
        );
        check.range(
            "vmm.cloud_hv.disk_queues",
            self.cloud_hv.disk_queues,
            1,
            DISK_QUEUES_MAX,
        );
        check.range(
            "vmm.cloud_hv.guest_boot_timeout_secs",
            self.cloud_hv.guest_boot_timeout_secs,
            1,
            3_600,
        );
        check.at_least(
            "vmm.cloud_hv.api_ready_timeout_ms",
            self.cloud_hv.api_ready_timeout_ms,
            1,
        );
        self.firecracker.account().check("firecracker", check);
        self.cloud_hv.account().check("cloud_hv", check);
        let firecracker = matches!(backend, Backend::Firecracker);
        let cloud_hv = matches!(backend, Backend::CloudHv);
        for (needed, key, path) in [
            (
                firecracker,
                "vmm.firecracker.binary",
                &self.firecracker.binary,
            ),
            (
                firecracker,
                "vmm.firecracker.kernel",
                &self.firecracker.kernel,
            ),
            (cloud_hv, "vmm.cloud_hv.binary", &self.cloud_hv.binary),
            (cloud_hv, "vmm.cloud_hv.kernel", &self.cloud_hv.kernel),
        ] {
            match path {
                Some(path) => check.absolute(key, path),
                None if needed => check.fail(key, "required by the backend"),
                None => {}
            }
        }
        for (key, path) in [
            (
                "vmm.firecracker.cpu_template_helper",
                &self.firecracker.cpu_template_helper,
            ),
            ("vmm.virtiofsd", &self.virtiofsd),
            ("vmm.tools_drive", &self.tools_drive),
            ("vmm.tools_drive_envd", &self.tools_drive_envd),
        ] {
            if let Some(path) = path {
                check.absolute(key, path);
            }
        }
        check.not_empty(
            "vmm.firecracker.runtime.boot.kind",
            &self.firecracker.runtime.boot.kind,
        );
    }
}

#[cfg(test)]
#[path = "vmm.test.rs"]
mod tests;
