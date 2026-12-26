//! The workload cgroup `user`: the agent turns on the root's memory controller, makes `user`,
//! holds it to the guest's memory less a reserve, and moves itself into it, so every child is
//! born there and no exec pays a move. A sentry guest also writes the soft limit below it.
//!
//! Inside `user` the agent makes `sdk`, which the SDK daemon's start moves itself into. It has no
//! controller of its own: the agent alone writes the guest's memory limits.

use agentrun_sentry_memory::MemorySoftLimit;

/// The root of the guest's hierarchy.
pub const ROOT: &str = "/sys/fs/cgroup";
/// The workload cgroup.
pub const WORKLOAD: &str = "/sys/fs/cgroup/user";
/// The workload cgroup's name under the root.
pub const WORKLOAD_NAME: &str = "user";
/// The name of the SDK daemon's cgroup under the workload's.
pub const SDK_NAME: &str = "sdk";

/// What the cgroup files get: the hard limit and, in a sentry guest, the soft limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// `memory.max`.
    pub max: u64,
    /// `memory.high`, in a sentry guest.
    pub high: Option<u64>,
}

/// The limits of a workload held to `limit`.
pub fn limits(limit: u64, sentry: bool) -> Limits {
    Limits {
        max: limit,
        high: sentry.then(|| MemorySoftLimit::below(limit).0),
    }
}

/// Makes the workload cgroup and writes its limits.
#[cfg(target_os = "linux")]
pub fn make(limits: Limits) -> Result<(), crate::error::Error> {
    make_under(std::path::Path::new(ROOT), limits)
}

/// Makes the workload cgroup `user` under the hierarchy mounted at `root` and writes its
/// limits: the memory controller turned on in the root, the group made (or kept) with the SDK
/// daemon's inside it, its hard limit and, in a sentry guest, its soft limit.
pub fn make_under(root: &std::path::Path, limits: Limits) -> Result<(), crate::error::Error> {
    use crate::error::system;

    let workload = root.join(WORKLOAD_NAME);
    std::fs::write(root.join("cgroup.subtree_control"), "+memory")
        .map_err(system("turn on the memory controller"))?;
    for (group, step) in [
        (workload.clone(), "make the workload cgroup"),
        (workload.join(SDK_NAME), "make the SDK daemon's cgroup"),
    ] {
        match std::fs::create_dir(&group) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(system(step)(error)),
        }
    }
    std::fs::write(workload.join("memory.max"), limits.max.to_string())
        .map_err(system("write the workload's memory.max"))?;
    if let Some(high) = limits.high {
        std::fs::write(workload.join("memory.high"), high.to_string())
            .map_err(system("write the workload's memory.high"))?;
    }
    Ok(())
}

/// Moves the agent, every thread of it, into the workload cgroup.
#[cfg(target_os = "linux")]
pub fn enter() -> Result<(), crate::error::Error> {
    let pid = rustix::process::getpid().as_raw_nonzero().get();
    enter_under(std::path::Path::new(ROOT), pid.unsigned_abs())
}

/// Moves process `pid`, every thread of it, into the workload cgroup under `root`.
pub fn enter_under(root: &std::path::Path, pid: u32) -> Result<(), crate::error::Error> {
    std::fs::write(
        root.join(WORKLOAD_NAME).join("cgroup.procs"),
        pid.to_string(),
    )
    .map_err(crate::error::system(
        "move the agent into the workload cgroup",
    ))
}

#[cfg(test)]
#[path = "cgroup.test.rs"]
mod tests;
