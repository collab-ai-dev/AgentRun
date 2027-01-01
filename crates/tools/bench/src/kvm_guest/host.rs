//! What the host's kernel says of a guest: the memory of its VMM, the shadow page tables that KVM
//! keeps for it, and the module that serves `/dev/kvm`.

use std::path::{Path, PathBuf};

use agentrun_bench::host::cpuinfo_has_flag;
use agentrun_bench::levels::error::{NodeSnafu, ReadFileSnafu, Result};
use serde::Serialize;
use snafu::{OptionExt, ResultExt};

/// The modules of which one serves `/dev/kvm`.
const KVM_MODULES: [&str; 3] = ["kvm_pvm", "kvm_intel", "kvm_amd"];

/// Which KVM ran the guests.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Kvm {
    pub(crate) modules: Vec<&'static str>,
    /// The host's CPU names a hypervisor: the host is a guest itself.
    pub(crate) host_is_a_guest: bool,
}

impl Kvm {
    pub(crate) fn read() -> Self {
        let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
        Kvm {
            modules: KVM_MODULES
                .into_iter()
                .filter(|module| Path::new("/sys/module").join(module).exists())
                .collect(),
            host_is_a_guest: cpuinfo_has_flag(&cpuinfo, "hypervisor"),
        }
    }
}

/// The memory a guest holds on the host at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub(crate) struct Memory {
    pub(crate) vmm_rss_kib: u64,
    pub(crate) vmm_pss_kib: u64,
    pub(crate) vmm_private_dirty_kib: u64,
    /// `SecPageTables` of the host: the page tables of every guest on it. None where the kernel
    /// does not say.
    pub(crate) host_page_tables_kib: Option<u64>,
    pub(crate) group: Option<Group>,
    pub(crate) shadow: Option<ShadowCounters>,
}

/// What the control group of the VMM is charged, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Group {
    /// The page tables that KVM keeps for the guest.
    pub(crate) sec_pagetables: u64,
    /// All that the kernel keeps for the VMM, the page tables' translations included.
    pub(crate) kernel: u64,
}

/// KVM's own counters of a VM's shadow pages; root reads them, from debugfs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct ShadowCounters {
    pub(crate) mmu_shadow_zapped: u64,
    pub(crate) mmu_recycled: u64,
    pub(crate) pages_4k: u64,
}

impl ShadowCounters {
    /// What was counted since `before`; the pages mapped now are a state and stay.
    pub(crate) fn since(self, before: Self) -> Self {
        ShadowCounters {
            mmu_shadow_zapped: self
                .mmu_shadow_zapped
                .saturating_sub(before.mmu_shadow_zapped),
            mmu_recycled: self.mmu_recycled.saturating_sub(before.mmu_recycled),
            pages_4k: self.pages_4k,
        }
    }
}

/// Reads the memory of the VMM `pid`, whose control group is `group`.
pub(crate) fn memory(pid: u32, group: Option<&Path>) -> Result<Memory> {
    let smaps = read(&PathBuf::from(format!("/proc/{pid}/smaps_rollup")))?;
    let field = |key: &str| {
        kib(&smaps, key).with_context(|| NodeSnafu {
            what: format!("the memory of the VMM {pid}"),
            reason: format!("smaps_rollup names no {key}"),
        })
    };
    let meminfo = read(Path::new("/proc/meminfo"))?;
    Ok(Memory {
        vmm_rss_kib: field("Rss")?,
        vmm_pss_kib: field("Pss")?,
        vmm_private_dirty_kib: field("Private_Dirty")?,
        host_page_tables_kib: kib(&meminfo, "SecPageTables"),
        group: group
            .and_then(|at| group_of(&std::fs::read_to_string(at.join("memory.stat")).ok()?)),
        shadow: shadow_counters(pid),
    })
}

/// KVM's counters of the VM of `pid`: its directory is named by the process and a descriptor.
pub(crate) fn shadow_counters(pid: u32) -> Option<ShadowCounters> {
    let prefix = format!("{pid}-");
    let at = std::fs::read_dir("/sys/kernel/debug/kvm")
        .ok()?
        .flatten()
        .find(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))?
        .path();
    let counter = |name: &str| {
        std::fs::read_to_string(at.join(name))
            .ok()?
            .trim()
            .parse()
            .ok()
    };
    Some(ShadowCounters {
        mmu_shadow_zapped: counter("mmu_shadow_zapped")?,
        mmu_recycled: counter("mmu_recycled")?,
        pages_4k: counter("pages_4k")?,
    })
}

/// The minor and the major faults of the process `pid`.
pub(crate) fn faults(pid: u32) -> Result<(u64, u64)> {
    let stat = read(&PathBuf::from(format!("/proc/{pid}/stat")))?;
    faults_of(&stat).with_context(|| NodeSnafu {
        what: format!("the faults of the VMM {pid}"),
        reason: format!("its stat reads {stat:?}"),
    })
}

/// The mappings of the process `pid`.
pub(crate) fn mappings(pid: u32) -> Result<usize> {
    Ok(read(&PathBuf::from(format!("/proc/{pid}/maps")))?
        .lines()
        .count())
}

fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).context(ReadFileSnafu { path })
}

/// The value of `key` in `/proc/meminfo` or a `smaps_rollup`, in KiB.
fn kib(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let value = line.strip_prefix(key)?.strip_prefix(':')?;
        value.split_whitespace().next()?.parse().ok()
    })
}

/// The minor and the major faults in a `/proc/PID/stat`. The command's name may hold spaces and
/// parentheses, so the fields count from the last `)`: the state is the first after it, `minflt`
/// the eighth and `majflt` the tenth.
fn faults_of(stat: &str) -> Option<(u64, u64)> {
    let mut fields = stat.get(stat.rfind(')')? + 1..)?.split_whitespace();
    let minor = fields.nth(7)?.parse().ok()?;
    let major = fields.nth(1)?.parse().ok()?;
    Some((minor, major))
}

/// What a `memory.stat` says of the kernel's part.
fn group_of(stat: &str) -> Option<Group> {
    let value = |key: &str| {
        stat.lines().find_map(|line| {
            let (name, value) = line.split_once(' ')?;
            (name == key).then(|| value.trim().parse().ok()).flatten()
        })
    };
    Some(Group {
        sec_pagetables: value("sec_pagetables")?,
        kernel: value("kernel")?,
    })
}

#[cfg(test)]
#[path = "host.test.rs"]
mod tests;
