//! The Linux platform under the agent core, and `agentrun-agent`'s parts: its start, the vsock
//! listeners, processes and PTYs on birth threads, the network init, the workload cgroup and
//! its memory guard, the OOM record, the restore seed's system calls, the freeze of the
//! filesystems, the SDK daemon's metadata address and, in a sentry guest, the agent's own sentry.

#![deny(unsafe_code)]

pub mod android;
pub mod application;
// Only a process on Linux uses it all; its logic is tested on every host.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub mod bubble;
pub mod cgroup;
mod confine;
pub mod cpus;
pub mod damon;
pub mod diagnostics;
pub mod env_exec;
pub mod env_file;
pub mod error;
#[cfg(target_os = "linux")]
pub mod file_watch;
pub mod free_lists;
pub mod freeze;
pub mod guard;
pub mod hold;
pub mod idle_caches;
mod launch;
// As `bubble`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod layer;
pub mod log;
pub mod memory;
pub mod metadata;
pub mod metrics;
pub mod mounts;
pub mod net;
pub mod oom;
pub mod placeholders;
pub mod platform;
pub mod reaper;
pub mod reclaim;
pub mod run_tree;
pub mod sdk_group;
pub mod seed;
pub mod sentry;
pub mod session;
pub mod spawn;
pub mod start;
pub mod storage;
pub mod tenant;
#[cfg(test)]
#[path = "testing.test.rs"]
mod testing;
pub mod users;
pub mod vsock;
pub mod within;
pub mod workspaces;

/// The wire version line the binary's bytes carry; a tools build reads it from the bytes, so it
/// works for an agent of another architecture.
pub const WIRE_VERSION_LINE: &str = "agentrun-agent-wire-version=1.8;";

/// Milliseconds since the Unix epoch, by the guest's clock.
pub fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Reads the kernel command line as the wire's boot arguments.
pub fn boot_arguments() -> Result<agentrun_guest_wire::BootArguments, error::Error> {
    use snafu::ResultExt;

    let cmdline = std::fs::read_to_string("/proc/cmdline")
        .map_err(error::system("read the kernel command line"))?;
    agentrun_guest_wire::BootArguments::parse(&cmdline).context(error::BootSnafu)
}

/// Runs the network init from the kernel command line.
pub fn net_init() -> Result<(), error::Error> {
    let boot = boot_arguments()?;
    let resolver = net::ResolverFile::of(&boot);
    net::run(&net::plan_of(&boot), resolver)
}

/// Runs the agent until the guest ends.
#[cfg(target_os = "linux")]
pub fn agent() -> Result<(), error::Error> {
    start::run()
}

/// Runs the agent: this system is no Linux guest.
#[cfg(not(target_os = "linux"))]
pub fn agent() -> Result<(), error::Error> {
    error::UnsupportedSnafu {
        action: "run the guest agent",
    }
    .fail()
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
