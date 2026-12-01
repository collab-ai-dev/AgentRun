//! The seccomp changes each VMM carries over its upstream release's built-in filters. A pooled
//! VMM's threads made ahead install their kind's filter as the process starts; no rule is added
//! for it. The node never passes a custom or empty filter.

use agentrun_vmm_ir::Backend;

/// A thread kind of a VMM.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThreadKind {
    Vmm,
    Api,
    BlockWorker,
    VirtioInputWorker,
}

/// The rules one thread kind's filter adds and removes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FilterChange {
    pub backend: Backend,
    pub thread: ThreadKind,
    pub added: &'static [&'static str],
    pub removed: &'static [&'static str],
}

/// Every change, as the backends' patches carry them.
pub const FILTER_CHANGES: &[FilterChange] = &[
    FilterChange {
        backend: Backend::Firecracker,
        thread: ThreadKind::Vmm,
        added: &[
            "ioctl(PAGEMAP_SCAN)",
            "flock",
            "ioctl(BLKROGET)",
            "ioctl(BLKGETSIZE64)",
            "ioctl(BLKGETDISKSEQ)",
        ],
        removed: &["ioctl(KVM_GET_PIT2)"],
    },
    FilterChange {
        backend: Backend::Firecracker,
        thread: ThreadKind::Api,
        added: &["fcntl(F_DUPFD_CLOEXEC)"],
        removed: &[],
    },
    FilterChange {
        backend: Backend::Firecracker,
        thread: ThreadKind::BlockWorker,
        added: &[
            "flock",
            "ioctl(BLKROGET)",
            "ioctl(BLKGETSIZE64)",
            "ioctl(BLKGETDISKSEQ)",
        ],
        removed: &[],
    },
    FilterChange {
        backend: Backend::CloudHypervisor,
        thread: ThreadKind::Vmm,
        added: &[
            "flock",
            "fstatfs",
            "ioctl(BLKROGET)",
            "ioctl(BLKGETDISKSEQ)",
            "ioctl(PAGEMAP_SCAN)",
        ],
        removed: &["ioctl(SIOCSIFHWADDR)", "ioctl(FICLONERANGE)"],
    },
    FilterChange {
        backend: Backend::CloudHypervisor,
        thread: ThreadKind::VirtioInputWorker,
        added: &["recvfrom", "sched_getaffinity", "set_robust_list"],
        removed: &[],
    },
];

/// The ioctls that change a TAP: a filter that allows one lets a compromised VMM change a TAP
/// its jail reuses.
pub const TAP_CHANGING_IOCTLS: &[&str] = &[
    "ioctl(SIOCSIFHWADDR)",
    "ioctl(TUNSETIFF)",
    "ioctl(TUNSETPERSIST)",
    "ioctl(TUNSETOWNER)",
    "ioctl(TUNSETGROUP)",
    "ioctl(TUNSETLINK)",
    "ioctl(SIOCSIFMTU)",
    "ioctl(SIOCSIFFLAGS)",
];

/// The change of a backend's thread kind, where its patches carry one.
pub fn change(backend: Backend, thread: ThreadKind) -> Option<&'static FilterChange> {
    FILTER_CHANGES
        .iter()
        .find(|change| change.backend == backend && change.thread == thread)
}

/// The TAP-changing rules a filter's allowed rules name; a node refuses a filter where this is
/// not empty.
pub fn tap_changing(allowed: &[&str]) -> Vec<String> {
    allowed
        .iter()
        .filter(|rule| TAP_CHANGING_IOCTLS.contains(rule))
        .map(|rule| (*rule).to_string())
        .collect()
}

#[cfg(test)]
#[path = "seccomp.test.rs"]
mod tests;
