//! What the driver does to its host, behind ports: the spawn of a VMM, the process it watches and
//! ends, its cgroup leaf, and the `/proc` reads of discovery, captures and rounds.
//!
//! The Linux host ([`crate::linux::LinuxHost`]) implements them with pidfds, cgroup v2 files and
//! `/proc`; a test gives its own, so every rule of the driver runs on any platform.

use std::fmt;
use std::io;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::path::PathBuf;
use std::sync::Arc;

use agentrun_identity::BackendId;
use agentrun_vmm_driver::discovery::HostView;
use agentrun_vmm_driver::jail::account::AccountConfig;
use agentrun_vmm_driver::jail::cgroup::{CgroupLeaf, CpuShare};
use agentrun_vmm_driver::jail::ruleset::RulesetPlan;
use agentrun_vmm_driver::jail::run_dir::RunDir;
use agentrun_vmm_driver::{ExitWatch, VmUsage};

use crate::spawn::VmmCommand;

/// A running VMM process.
pub trait VmmProcess: Send + Sync + fmt::Debug {
    /// Its process ID.
    fn pid(&self) -> u32;

    /// Its start time in clock ticks: with the pid, what no reused pid matches.
    fn start_ticks(&self) -> u64;

    /// Sends `SIGKILL`; a process already gone is not an error.
    fn kill(&self) -> io::Result<()>;

    /// A watch of its exit.
    fn exit(&self) -> ExitWatch;

    /// A descriptor that becomes readable when it exits (its pidfd).
    fn exit_fd(&self) -> Option<BorrowedFd<'_>> {
        None
    }

    /// Writes its `oom_score_adj`.
    fn set_oom_score_adj(&self, value: i32) -> io::Result<()>;
}

/// One VMM's cgroup leaf.
pub trait LeafControl: Send + Sync + fmt::Debug {
    /// Writes the leaf's `memory.max` through the descriptor opened when the leaf was made.
    fn write_memory_max(&self, bytes: u64) -> io::Result<()>;

    /// Writes the `vcpus` child's `cpu.max` for this many vCPUs.
    fn write_vcpu_max(&self, vcpus: u32) -> io::Result<()>;

    /// The `vcpus` child's `cgroup.threads`, open for writing, of a resizable VM's leaf.
    fn vcpu_threads(&self) -> Option<BorrowedFd<'_>>;

    /// Writes the leaf's CPU share now, for a VM of a new size.
    fn write_share(&self, share: CpuShare) -> io::Result<()>;

    /// The leaf's `memory.current`.
    fn memory_current(&self) -> io::Result<u64>;

    /// What the leaf uses now.
    fn usage(&self) -> io::Result<VmUsage>;

    /// The leaf's anonymous memory, in bytes (`anon` of its `memory.stat`).
    fn anon_bytes(&self) -> io::Result<u64>;

    /// The OOM kills in the leaf.
    fn oom_kills(&self) -> io::Result<u64>;

    /// Removes the empty leaf.
    fn remove(&self) -> io::Result<()>;
}

/// What a spawn starts: one VMM in its run directory and its own leaf, under its jail.
#[derive(Debug)]
pub struct SpawnRequest<'a> {
    pub backend_id: BackendId,
    pub run_dir: &'a RunDir,
    pub leaf: &'a CgroupLeaf,
    /// The leaf gets its threaded `vcpus` child.
    pub resizable: bool,
    /// The leaf is a ready one, made plain ahead of the spawn: a resizable VM's spawn adds only
    /// its `vcpus` child.
    pub ready: bool,
    pub command: &'a VmmCommand,
    pub ruleset: &'a RulesetPlan,
    /// The directories the ruleset grants that a spawn makes first, so their rules can be added.
    pub make_dirs: &'a [PathBuf],
    pub account: AccountConfig,
    /// The VMM's `RLIMIT_NOFILE`.
    pub nofile: u64,
}

/// A VMM a spawn or an adoption gives the driver.
#[derive(Clone, Debug)]
pub struct Spawned {
    pub process: Arc<dyn VmmProcess>,
    pub leaf: Arc<dyn LeafControl>,
}

/// The driver's host.
pub trait ChHost: Send + Sync + fmt::Debug {
    /// Makes the leaf (or a ready leaf's `vcpus` child) and starts the VMM in it; answers once
    /// the process exists. A spawn that fails ends what it started; its leaf is the caller's to
    /// retire.
    fn spawn(&self, request: &SpawnRequest<'_>) -> io::Result<Spawned>;

    /// Makes a plain leaf at the start weight: a ready one, for an inline spawn to take.
    fn make_leaf(&self, leaf: &CgroupLeaf) -> io::Result<()>;

    /// Removes an empty leaf and its `vcpus` child; a leaf already gone is removed.
    fn remove_leaf(&self, leaf: &CgroupLeaf) -> io::Result<()>;

    /// Writes the CPU share a leaf's VM is owed.
    fn write_share(&self, leaf: &CgroupLeaf, share: CpuShare) -> io::Result<()>;

    /// Binds a VMM a previous control process started: a pidfd of the process, checked against
    /// its start ticks, and its leaf.
    fn adopt(&self, leaf: &CgroupLeaf, pid: u32, start_ticks: u64) -> io::Result<Spawned>;

    /// What discovery and adoption read of the host's processes.
    fn view(&self) -> &dyn HostView;

    /// The VMM's `/proc/<pid>/pagemap`, opened with `CAP_SYS_ADMIN` lowered.
    fn open_pagemap(&self, pid: u32) -> io::Result<OwnedFd>;

    /// Reads `out.len()` bytes of the VMM's memory at its virtual address `address`.
    fn read_process_memory(&self, pid: u32, address: u64, out: &mut [u8]) -> io::Result<()>;
}

/// The refusal of a host call this platform does not offer.
pub fn unsupported_here(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, format!("{what} needs Linux"))
}
