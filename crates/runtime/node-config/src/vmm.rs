//! The `vmm` section: the backend, its binaries and kernels, and its tunables.

use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;

use crate::values::{Check, Choice};

/// The most virtio disk queues a VMM is given: a Firecracker VM has at most 31 virtio devices.
pub const DISK_QUEUES_MAX: u32 = 31;

/// The most queues of a Cloud Hypervisor disk: the drive itself shares its image beside them.
pub const CLOUD_HV_DISK_QUEUES_MAX: u32 = DISK_QUEUES_MAX - 1;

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

/// The host's architecture, as a runtime names it.
pub const HOST_ARCHITECTURE: &str = if cfg!(target_arch = "aarch64") {
    "aarch64"
} else {
    "x86_64"
};

/// The most vCPUs of a macOS runtime's shape.
pub const MACOS_VCPUS_MAX: u32 = 64;

/// The fewest MiB of a macOS runtime's shape.
pub const MACOS_MEMORY_MIB_MIN: u64 = 4_096;

/// How long a Windows guest's boot may take where the node file does not say.
pub const WINDOWS_BOOT_TIMEOUT_SECS: u64 = 300;

/// How long a macOS guest's boot may take where the node file does not say.
pub const MACOS_BOOT_TIMEOUT_SECS: u64 = 600;

/// The least limit of a firmware guest's boot: on a quiet host its agent answers after 30 s.
const BOOT_TIMEOUT_MIN_SECS: u64 = 120;

/// The longest limit of a firmware guest's boot.
const BOOT_TIMEOUT_MAX_SECS: u64 = 3_600;

/// The most MiB of a macOS runtime's shape: 1 TiB, what its firmware tables fit.
pub const MACOS_MEMORY_MIB_MAX: u64 = 1 << 20;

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

/// The one guest runtime a node boots, spelled as a root's runtime is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RuntimeSettings {
    /// The guest platform.
    pub platform: PlatformSettings,
    /// How the guest boots.
    pub boot: BootSettings,
}

impl RuntimeSettings {
    /// Whether the guest boots UEFI firmware (`boot.kind = "uefi"`).
    pub fn is_uefi(&self) -> bool {
        self.boot.kind == "uefi"
    }

    /// The guest's architecture: the one the runtime names, else the host's.
    pub fn architecture(&self) -> &str {
        self.platform
            .architecture
            .as_deref()
            .unwrap_or(HOST_ARCHITECTURE)
    }

    /// Checks a kernel-booted runtime of `backend` (`vmm.<backend>.runtime`) that boots one of
    /// `systems`: a kernel boot kind, the host's architecture, and no key of a UEFI boot.
    fn check_kernel(&self, backend: &str, systems: &[GuestOs], check: &mut Check) {
        let key = |name: &str| format!("vmm.{backend}.runtime.{name}");
        check.rule(
            systems.contains(&self.platform.os),
            &key("platform.os"),
            &format!(
                "{}: the systems this backend boots on a Linux kernel",
                systems
                    .iter()
                    .map(|os| os.as_str())
                    .collect::<Vec<_>>()
                    .join(" or ")
            ),
        );
        check.rule(
            matches!(self.boot.kind.as_str(), "linux" | "linux_kernel"),
            &key("boot.kind"),
            "linux or linux_kernel; uefi only on Cloud Hypervisor",
        );
        check.rule(
            self.architecture() == HOST_ARCHITECTURE,
            &key("platform.architecture"),
            "the host's architecture",
        );
        check.rule(
            self.platform.os != GuestOs::Android || self.architecture() == "x86_64",
            &key("platform.architecture"),
            "x86_64: the one architecture an Android kernel is built for",
        );
        let boot = &self.boot;
        for (named, name) in [
            (boot.firmware.is_some(), "boot.firmware"),
            (boot.firmware_state.is_some(), "boot.firmware_state"),
            (boot.disk.is_some(), "boot.disk"),
            (boot.vm_shape.is_some(), "boot.vm_shape"),
        ] {
            check.rule(!named, &key(name), "named only by a uefi boot");
        }
    }

    /// Checks a UEFI runtime (`vmm.cloud_hv.runtime`): Windows or macOS on x86_64, its
    /// firmware by content, its firmware state volatile, equal sectors of 512 or 4,096 bytes,
    /// and the one shape macOS names (Windows names none).
    fn check_uefi(&self, check: &mut Check) {
        const KEY: &str = "vmm.cloud_hv.runtime";
        check.rule(
            matches!(self.platform.os, GuestOs::Windows | GuestOs::Macos),
            &format!("{KEY}.platform.os"),
            "windows or macos: the systems that boot UEFI firmware",
        );
        check.rule(
            self.architecture() == "x86_64",
            &format!("{KEY}.platform.architecture"),
            "x86_64: a UEFI guest's architecture",
        );
        let boot = &self.boot;
        match &boot.firmware {
            None => check.fail(
                format!("{KEY}.boot.firmware"),
                "required by a uefi boot: its sha256 and size_bytes",
            ),
            Some(firmware) => {
                check.rule(
                    is_digest(&firmware.sha256),
                    &format!("{KEY}.boot.firmware.sha256"),
                    "64 lowercase hex digits",
                );
                check.at_least(
                    &format!("{KEY}.boot.firmware.size_bytes"),
                    firmware.size_bytes,
                    1,
                );
            }
        }
        check.rule(
            boot.firmware_state
                .as_deref()
                .is_none_or(|state| state == "volatile"),
            &format!("{KEY}.boot.firmware_state"),
            "volatile, the only firmware state",
        );
        match &boot.disk {
            None => check.fail(
                format!("{KEY}.boot.disk"),
                "required by a uefi boot: its logical and physical sector bytes",
            ),
            Some(disk) => check.rule(
                disk.logical_sector_bytes == disk.physical_sector_bytes
                    && matches!(disk.logical_sector_bytes, 512 | 4_096),
                &format!("{KEY}.boot.disk"),
                "equal logical and physical sectors of 512 or 4,096 bytes",
            ),
        }
        match (self.platform.os, &boot.vm_shape) {
            (GuestOs::Macos, None) => check.fail(
                format!("{KEY}.boot.vm_shape"),
                "required by macOS: the one shape its firmware tables fit",
            ),
            (GuestOs::Macos, Some(shape)) => {
                check.range(
                    &format!("{KEY}.boot.vm_shape.vcpus"),
                    shape.vcpus,
                    1,
                    MACOS_VCPUS_MAX,
                );
                check.range(
                    &format!("{KEY}.boot.vm_shape.memory_mib"),
                    shape.memory_mib,
                    MACOS_MEMORY_MIB_MIN,
                    MACOS_MEMORY_MIB_MAX,
                );
            }
            (_, shape) => check.rule(
                shape.is_none(),
                &format!("{KEY}.boot.vm_shape"),
                "named only by macOS",
            ),
        }
    }
}

/// Whether `text` is 64 lowercase hex digits.
fn is_digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The guest platform.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlatformSettings {
    /// `linux` or `android` on Firecracker; `linux`, or `windows` or `macos` booting UEFI, on
    /// Cloud Hypervisor.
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

/// A guest operating system.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GuestOs {
    /// Linux.
    #[default]
    Linux,
    /// Android.
    Android,
    /// Windows, booting UEFI firmware.
    Windows,
    /// macOS, booting UEFI firmware.
    Macos,
}

impl GuestOs {
    /// The system's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            GuestOs::Linux => "linux",
            GuestOs::Android => "android",
            GuestOs::Windows => "windows",
            GuestOs::Macos => "macos",
        }
    }
}

/// How the guest boots.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BootSettings {
    /// The boot kind: `linux` (or `linux_kernel`), or `uefi`.
    pub kind: String,
    /// A UEFI boot's firmware, by content.
    pub firmware: Option<FirmwareSettings>,
    /// A UEFI boot's firmware state: `volatile`, the only one, where unset.
    pub firmware_state: Option<String>,
    /// A UEFI boot's disk sectors.
    pub disk: Option<SectorSettings>,
    /// The one shape a macOS guest runs at.
    pub vm_shape: Option<VmShapeSettings>,
}

impl Default for BootSettings {
    fn default() -> Self {
        BootSettings {
            kind: "linux".into(),
            firmware: None,
            firmware_state: None,
            disk: None,
            vm_shape: None,
        }
    }
}

/// A UEFI boot's firmware, by content (`boot.firmware`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirmwareSettings {
    /// Its SHA-256, in lowercase hex.
    pub sha256: String,
    /// Its size.
    pub size_bytes: u64,
}

/// A UEFI boot's disk sectors (`boot.disk`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SectorSettings {
    /// The logical sector's bytes.
    pub logical_sector_bytes: u32,
    /// The physical sector's bytes.
    pub physical_sector_bytes: u32,
}

/// A macOS runtime's one shape (`boot.vm_shape`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VmShapeSettings {
    /// Its vCPUs.
    pub vcpus: u32,
    /// Its memory, in MiB.
    pub memory_mib: u64,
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
    /// The guest kernel; a UEFI runtime boots none.
    pub kernel: Option<PathBuf>,
    /// The guest runtime: a Linux guest on the node's kernel, or a Windows or macOS guest on
    /// UEFI firmware.
    pub runtime: RuntimeSettings,
    /// The UEFI firmware a UEFI runtime boots: absolute, read only to everyone, of the
    /// runtime's size and SHA-256.
    pub firmware: Option<PathBuf>,
    /// How long the boot of a UEFI runtime's guest may take until its agent answers, in seconds;
    /// [`CloudHvSettings::guest_boot_timeout`] where unset.
    pub guest_boot_timeout_secs: Option<u64>,
    /// Extra kernel boot arguments.
    pub boot_args: Option<String>,
    /// Kernel features.
    pub kernel_features: KernelFeatures,
    /// Virtio disk queues.
    pub disk_queues: u32,
    /// The guest's disk read-ahead, in KiB.
    pub guest_disk_read_ahead_kib: u32,
    /// Whether a Linux guest's disks offer it a flush. The host promises nothing past a loss of
    /// its power, so the flush only costs the guest's syncs their time.
    pub guest_flush: bool,
    /// Unanswered restores of a device at which read advice turns on; 0 is off.
    pub burst_restores_at: u32,
    /// How long the VMM's API may take to answer, in milliseconds.
    pub api_ready_timeout_ms: u64,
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
            runtime: RuntimeSettings::default(),
            firmware: None,
            guest_boot_timeout_secs: None,
            boot_args: None,
            kernel_features: KernelFeatures::default(),
            disk_queues: 4,
            guest_disk_read_ahead_kib: 1_024,
            guest_flush: false,
            burst_restores_at: 10,
            api_ready_timeout_ms: 15_000,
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
    /// How long a guest's boot may take until its agent answers: a UEFI runtime's, whose system
    /// boots for tens of seconds, by its system where the file names none. None for a guest on the
    /// node's kernel, whose limit is `lifecycle.guest_answer_timeout_secs`.
    pub fn guest_boot_timeout(&self) -> Option<Duration> {
        let secs = self
            .guest_boot_timeout_secs
            .unwrap_or(match self.runtime.platform.os {
                GuestOs::Macos => MACOS_BOOT_TIMEOUT_SECS,
                _ => WINDOWS_BOOT_TIMEOUT_SECS,
            });
        self.runtime.is_uefi().then(|| Duration::from_secs(secs))
    }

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
    /// Whether the node's guests run Android, which Firecracker alone boots.
    pub fn boots_android(&self) -> bool {
        self.backend != Some(Backend::CloudHv)
            && self.firecracker.runtime.platform.os == GuestOs::Android
    }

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
            CLOUD_HV_DISK_QUEUES_MAX,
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
        if cloud_hv && self.capture_writes == CaptureWrites::Buffered {
            check.fail(
                "vmm.capture_writes",
                "the Cloud Hypervisor adapter writes its captures by direct I/O alone",
            );
        }
        // A UEFI runtime boots firmware, not the node's kernel.
        let uefi = self.cloud_hv.runtime.is_uefi();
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
            (
                cloud_hv && !uefi,
                "vmm.cloud_hv.kernel",
                &self.cloud_hv.kernel,
            ),
            (
                cloud_hv && uefi,
                "vmm.cloud_hv.firmware",
                &self.cloud_hv.firmware,
            ),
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
        self.firecracker.runtime.check_kernel(
            "firecracker",
            &[GuestOs::Linux, GuestOs::Android],
            check,
        );
        self.check_cloud_hv_runtime(backend, check);
    }

    /// Checks `vmm.cloud_hv.runtime`: a Linux guest on the node's kernel, or a UEFI runtime on a
    /// node of the Cloud Hypervisor backend alone, its firmware named, with no base command line
    /// and no tools drive of the SDK daemon (its `vmm.tools_drive` is its system's agent disk).
    fn check_cloud_hv_runtime(&self, backend: Backend, check: &mut Check) {
        let runtime = &self.cloud_hv.runtime;
        if !runtime.is_uefi() {
            runtime.check_kernel("cloud_hv", &[GuestOs::Linux], check);
            check.rule(
                self.cloud_hv.firmware.is_none(),
                "vmm.cloud_hv.firmware",
                "named only with a uefi runtime",
            );
            check.rule(
                self.cloud_hv.guest_boot_timeout_secs.is_none(),
                "vmm.cloud_hv.guest_boot_timeout_secs",
                "named only with a uefi runtime: another guest's boot ends with its start",
            );
            return;
        }
        if let Some(secs) = self.cloud_hv.guest_boot_timeout_secs {
            check.range(
                "vmm.cloud_hv.guest_boot_timeout_secs",
                secs,
                BOOT_TIMEOUT_MIN_SECS,
                BOOT_TIMEOUT_MAX_SECS,
            );
        }
        runtime.check_uefi(check);
        check.rule(
            backend == Backend::CloudHv,
            "vmm.cloud_hv.runtime.boot.kind",
            "a uefi runtime runs on Cloud Hypervisor alone: vmm.backend = \"cloud-hv\"",
        );
        check.rule(
            self.cloud_hv.boot_args.is_none(),
            "vmm.cloud_hv.boot_args",
            "a uefi runtime boots no kernel command line",
        );
        check.rule(
            self.tools_drive_envd.is_none(),
            "vmm.tools_drive_envd",
            "a uefi runtime boots its system's agent disk, not a tools drive",
        );
    }

    /// Checks the machine's default size against a macOS runtime's one shape: equal.
    pub(crate) fn check_machine(&self, machine: &crate::MachineSettings, check: &mut Check) {
        let runtime = &self.cloud_hv.runtime;
        if !runtime.is_uefi() || runtime.platform.os != GuestOs::Macos {
            return;
        }
        let Some(shape) = runtime.boot.vm_shape else {
            return;
        };
        check.rule(
            machine.default_vcpus == shape.vcpus,
            "machine.default_vcpus",
            "a macOS runtime's vm_shape.vcpus",
        );
        check.rule(
            machine.default_mem_mib == shape.memory_mib,
            "machine.default_mem_mib",
            "a macOS runtime's vm_shape.memory_mib",
        );
    }
}

#[cfg(test)]
#[path = "vmm.test.rs"]
mod tests;
