//! The workload cgroup `user`: the agent turns on the root's memory controller, makes `user`,
//! holds it to the guest's memory less a reserve, and moves itself into it, so every child is
//! born there and no exec pays a move. A sentry guest also writes the soft limit below it.

use agentrun_sentry_memory::MemorySoftLimit;

/// The root of the guest's hierarchy.
pub const ROOT: &str = "/sys/fs/cgroup";
/// The workload cgroup.
pub const WORKLOAD: &str = "/sys/fs/cgroup/user";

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
    use crate::error::system;

    std::fs::write(format!("{ROOT}/cgroup.subtree_control"), "+memory")
        .map_err(system("turn on the memory controller"))?;
    match std::fs::create_dir(WORKLOAD) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(system("make the workload cgroup")(error)),
    }
    std::fs::write(format!("{WORKLOAD}/memory.max"), limits.max.to_string())
        .map_err(system("write the workload's memory.max"))?;
    if let Some(high) = limits.high {
        std::fs::write(format!("{WORKLOAD}/memory.high"), high.to_string())
            .map_err(system("write the workload's memory.high"))?;
    }
    Ok(())
}

/// Moves the agent, every thread of it, into the workload cgroup.
#[cfg(target_os = "linux")]
pub fn enter() -> Result<(), crate::error::Error> {
    let pid = rustix::process::getpid().as_raw_nonzero().get();
    std::fs::write(format!("{WORKLOAD}/cgroup.procs"), pid.to_string()).map_err(
        crate::error::system("move the agent into the workload cgroup"),
    )
}

#[cfg(test)]
#[path = "cgroup.test.rs"]
mod tests;
