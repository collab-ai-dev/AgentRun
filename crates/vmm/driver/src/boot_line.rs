//! The words a cold boot's kernel command line takes from the node after the device layout's:
//! the guest's native network link (`agentrun_net_v1_*`, for a VM with a NIC on a node with a
//! native network), the guest's DAMON reclaim with its class's age (a guest whose memory grows
//! takes the age its agent's reclaim runs with instead), free page reporting's order, and the
//! kernel features the node turns off, in that order. Each word but the network's is left out
//! where the node's base names its parameter; a guest that boots firmware takes none.
//!
//! A parameter is named as the kernel matches it: the part before its `=`, with `-` and `_` the
//! same character.

use std::fmt;
use std::net::IpAddr;

use agentrun_vmm_ir::{GuestArch, GuestOs, GuestRuntime, VmDescription};

use crate::mappings::PageReporting;

/// The reclaim age of a class that sets none, in milliseconds.
pub const DEFAULT_RECLAIM_MIN_AGE_MS: u64 = 30_000;

/// DAMON reclaim's own settings after its age: the quotas and the watermarks, and anonymous
/// pages left alone.
const DAMON_RECLAIM_TAIL: [(&str, &str); 8] = [
    ("quota_ms", "20"),
    ("quota_sz", "1073741824"),
    ("quota_reset_interval_ms", "500"),
    ("wmarks_high", "990"),
    ("wmarks_mid", "990"),
    ("wmarks_low", "200"),
    ("wmarks_interval", "1000000"),
    ("skip_anon", "Y"),
];

const GIB: u64 = 1 << 30;

/// The guest kernel features a node keeps (`vmm.<backend>.kernel_features`): a feature not kept
/// is turned off on a cold boot's line. SELinux and debugfs where the node file says nothing
/// follow the guest: off for Linux, kept for Android.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct KernelFeatures {
    /// CPU mitigations of a guest outside the sentry (a sentry guest's start decides its own).
    pub cpu_mitigations: bool,
    /// The soft and hard lockup detectors.
    pub lockup_detector: bool,
    /// SELinux; unset follows the guest.
    pub selinux: Option<bool>,
    /// debugfs; unset follows the guest.
    pub debugfs: Option<bool>,
    /// Paravirtual spinlocks of an x86_64 guest.
    pub pv_spinlocks: bool,
}

/// One kernel feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KernelFeature {
    CpuMitigations,
    LockupDetector,
    Selinux,
    Debugfs,
    PvSpinlocks,
}

impl KernelFeature {
    /// Every feature, in the order a line takes their words.
    pub const ALL: [KernelFeature; 5] = [
        KernelFeature::CpuMitigations,
        KernelFeature::LockupDetector,
        KernelFeature::Selinux,
        KernelFeature::Debugfs,
        KernelFeature::PvSpinlocks,
    ];

    /// The feature's key in `kernel_features`.
    pub const fn name(self) -> &'static str {
        match self {
            KernelFeature::CpuMitigations => "cpu_mitigations",
            KernelFeature::LockupDetector => "lockup_detector",
            KernelFeature::Selinux => "selinux",
            KernelFeature::Debugfs => "debugfs",
            KernelFeature::PvSpinlocks => "pv_spinlocks",
        }
    }

    /// The word that turns the feature off.
    pub const fn word(self) -> &'static str {
        match self {
            KernelFeature::CpuMitigations => "mitigations=off",
            KernelFeature::LockupDetector => "nowatchdog",
            KernelFeature::Selinux => "selinux=0",
            KernelFeature::Debugfs => "debugfs=off",
            KernelFeature::PvSpinlocks => "nopvspin",
        }
    }

    /// The parameters that turn the feature on or off: a base that names one decides the
    /// feature itself.
    pub const fn arguments(self) -> &'static [&'static str] {
        match self {
            KernelFeature::CpuMitigations => &["mitigations"],
            KernelFeature::LockupDetector => &[
                "nowatchdog",
                "nosoftlockup",
                "nmi_watchdog",
                "watchdog_thresh",
            ],
            KernelFeature::Selinux => &["selinux"],
            KernelFeature::Debugfs => &["debugfs"],
            KernelFeature::PvSpinlocks => &["nopvspin"],
        }
    }
}

/// What a cold-booted guest keeps of a kernel feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kept {
    /// The node turns it off.
    Off,
    /// The node leaves it on.
    Kept,
    /// The node's base names one of its parameters, so the base decides it.
    NamedByBase,
    /// The guest's architecture has no such feature.
    Absent,
}

impl Kept {
    /// How the start's log names it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Kept::Off => "off",
            Kept::Kept => "kept",
            Kept::NamedByBase => "named by the base",
            Kept::Absent => "absent on this architecture",
        }
    }
}

impl KernelFeatures {
    /// What a cold-booted guest of `runtime` whose line stands on `base` keeps of `feature`. A
    /// guest that boots firmware keeps every feature; a feature of another architecture is
    /// absent; a feature whose parameter the base names is the base's.
    pub fn kept(&self, feature: KernelFeature, runtime: &GuestRuntime, base: &str) -> Kept {
        if !runtime.boots_kernel() {
            return Kept::Kept;
        }
        if feature == KernelFeature::PvSpinlocks && runtime.architecture != GuestArch::X86_64 {
            return Kept::Absent;
        }
        if feature
            .arguments()
            .iter()
            .any(|argument| names(base, argument))
        {
            return Kept::NamedByBase;
        }
        let android = runtime.os == GuestOs::Android;
        let keeps = match feature {
            KernelFeature::CpuMitigations => self.cpu_mitigations,
            KernelFeature::LockupDetector => self.lockup_detector,
            KernelFeature::Selinux => self.selinux.unwrap_or(android),
            KernelFeature::Debugfs => self.debugfs.unwrap_or(android),
            KernelFeature::PvSpinlocks => self.pv_spinlocks,
        };
        if keeps { Kept::Kept } else { Kept::Off }
    }

    /// What a cold-booted guest keeps of each feature, as the start logs it:
    /// `cpu_mitigations=off, lockup_detector=kept, ...`.
    pub fn summary(&self, runtime: &GuestRuntime, base: &str) -> String {
        KernelFeature::ALL
            .iter()
            .map(|&feature| {
                format!(
                    "{}={}",
                    feature.name(),
                    self.kept(feature, runtime, base).as_str()
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// One address family of a guest's link: the guest's address and prefix, and its gateway.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GuestFamily {
    pub address: IpAddr,
    pub prefix: u8,
    pub gateway: IpAddr,
}

impl fmt::Display for GuestFamily {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{},{}", self.address, self.prefix, self.gateway)
    }
}

/// The guest link of a node's native network: the same on every slot and node, so a checkpoint
/// stays valid wherever it is restored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GuestNetwork {
    /// The link's MTU.
    pub mtu: u32,
    /// The gateway's MAC, which the guest holds as a permanent neighbour.
    pub gateway_mac: [u8; 6],
    pub ipv4: Option<GuestFamily>,
    pub ipv6: Option<GuestFamily>,
    /// The guest's resolver.
    pub dns: Option<IpAddr>,
}

impl GuestNetwork {
    /// The link's words, in order: `agentrun_net_v1_mtu=`, `_gateway_mac=` (lowercase hex),
    /// `_ipv4=`, `_ipv6=`, `_dns=`.
    pub fn words(&self) -> Vec<String> {
        let mut words = vec![
            format!("agentrun_net_v1_mtu={}", self.mtu),
            format!(
                "agentrun_net_v1_gateway_mac={}",
                self.gateway_mac.map(|b| format!("{b:02x}")).join(":")
            ),
        ];
        if let Some(v4) = &self.ipv4 {
            words.push(format!("agentrun_net_v1_ipv4={v4}"));
        }
        if let Some(v6) = &self.ipv6 {
            words.push(format!("agentrun_net_v1_ipv6={v6}"));
        }
        if let Some(dns) = self.dns {
            words.push(format!("agentrun_net_v1_dns={dns}"));
        }
        words
    }
}

/// What a cold boot's line takes from the node besides its base and its device layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BootLine {
    /// The sandbox class's reclaim age, in milliseconds.
    pub reclaim_min_age_ms: u64,
    /// The node's kernel features.
    pub kernel_features: KernelFeatures,
    /// How the order of the free blocks the guest reports is picked.
    pub page_reporting: PageReporting,
    /// The guest link of the node's native network; none on a node with no native network.
    pub network: Option<GuestNetwork>,
}

impl Default for BootLine {
    fn default() -> Self {
        BootLine {
            reclaim_min_age_ms: DEFAULT_RECLAIM_MIN_AGE_MS,
            kernel_features: KernelFeatures::default(),
            page_reporting: PageReporting::default(),
            network: None,
        }
    }
}

/// The physical range DAMON reclaim monitors in a guest of `memory_bytes`, as `(start, end)`:
/// the guest's memory spelled out past the PCI holes of its architecture's layout. x86_64 starts
/// at 4096 and ends at the memory up to 3 GiB, the memory and 1 GiB up to 255 GiB, the memory and
/// 257 GiB above; aarch64 starts at 2 GiB and ends 2 GiB past the memory up to 254 GiB, at the
/// memory and 258 GiB above.
pub fn monitored_range(architecture: GuestArch, memory_bytes: u64) -> (u64, u64) {
    match architecture {
        GuestArch::X86_64 => {
            let past = if memory_bytes <= 3 * GIB {
                0
            } else if memory_bytes <= 255 * GIB {
                GIB
            } else {
                257 * GIB
            };
            (4096, memory_bytes.saturating_add(past))
        }
        GuestArch::Aarch64 => {
            let past = if memory_bytes <= 254 * GIB {
                2 * GIB
            } else {
                258 * GIB
            };
            (2 * GIB, memory_bytes.saturating_add(past))
        }
    }
}

/// The words the node adds to a cold boot's line after the device layout's, in order: the guest
/// link of the node's network (for a VM with a NIC, where the line names a network), DAMON
/// reclaim (`agentrun_reclaim_min_age_ms` for a guest whose memory grows), the page reporting
/// order, then each kernel feature the node turns off (`mitigations=off` for a guest outside the
/// sentry only). Each but the link's is left out where `base` names its parameter, the
/// monitored range's two ends together; a guest that boots firmware takes none.
pub fn node_words(description: &VmDescription, base: &str, line: &BootLine) -> Vec<String> {
    let spec = description.spec();
    if !spec.runtime.boots_kernel() {
        return Vec::new();
    }
    let mut words = Vec::new();
    // The guest's root overlay keeps its syncs, so that a cut of the disk holds its writes.
    if spec.root_keeps_versions {
        words.push("agentrun_root_syncs=1".to_owned());
    }
    if let Some(network) = &line.network
        && !spec.nics.is_empty()
    {
        words.extend(network.words());
    }
    if spec.boot.mem_max_mib().is_some() {
        words.push(format!(
            "agentrun_reclaim_min_age_ms={}",
            line.reclaim_min_age_ms
        ));
    } else {
        let mut damon = |parameter: &str, value: &str| {
            let key = format!("damon_reclaim.{parameter}");
            if !names(base, &key) {
                words.push(format!("{key}={value}"));
            }
        };
        damon("enabled", "Y");
        damon(
            "min_age",
            &line.reclaim_min_age_ms.saturating_mul(1_000).to_string(),
        );
        for (parameter, value) in DAMON_RECLAIM_TAIL {
            damon(parameter, value);
        }
        let memory = spec.boot.boot_mem_mib().saturating_mul(1 << 20);
        let (start, end) = monitored_range(spec.runtime.architecture, memory);
        if !names(base, "damon_reclaim.monitor_region_start")
            && !names(base, "damon_reclaim.monitor_region_end")
        {
            words.push(format!("damon_reclaim.monitor_region_start={start}"));
            words.push(format!("damon_reclaim.monitor_region_end={end}"));
        }
    }
    if !names(base, "page_reporting.page_reporting_order") {
        let boots_with = spec.boot.boot_mem_mib();
        let most = (spec.boot.mem_max_mib()).map_or(boots_with, |max| max.max(boots_with));
        let order = line.page_reporting.order(most.saturating_mul(1 << 20));
        words.push(format!("page_reporting.page_reporting_order={order}"));
    }
    for feature in KernelFeature::ALL {
        if feature == KernelFeature::CpuMitigations && spec.sentry {
            continue;
        }
        if line.kernel_features.kept(feature, &spec.runtime, base) == Kept::Off {
            words.push(feature.word().to_owned());
        }
    }
    words
}

/// Whether `base` names the kernel parameter `parameter`.
fn names(base: &str, parameter: &str) -> bool {
    base.split_ascii_whitespace().any(|word| {
        let key = word.split_once('=').map_or(word, |(key, _)| key);
        key.len() == parameter.len()
            && key
                .bytes()
                .zip(parameter.bytes())
                .all(|(a, b)| same_character(a) == same_character(b))
    })
}

/// A parameter's character as the kernel compares it: `-` is `_`.
const fn same_character(byte: u8) -> u8 {
    if byte == b'-' { b'_' } else { byte }
}

#[cfg(test)]
#[path = "boot_line.test.rs"]
mod tests;
