//! The spawn of one VMM as data: everything the child does between `clone3` and `execve`, fixed
//! before the clone so the child only replays it.
//!
//! The control process starts a VMM with `clone3(CLONE_VM | CLONE_VFORK | CLONE_FILES |
//! CLONE_CLEAR_SIGHAND | CLONE_PIDFD | CLONE_INTO_CGROUP)` into the VM's cgroup leaf. The child:
//!
//! 1. enters the node's empty network namespace, makes `vmm/` its account's and the log file in
//!    it, sets `no_new_privs`, and restricts itself to its Landlock ruleset;
//! 2. takes a table of its own with `close_range(bound, ~0, CLOSE_RANGE_UNSHARE)`;
//! 3. sets its standard descriptors to `/dev/null` and gives each descriptor its number (the
//!    jail's TAP queues from 3, then the vCPU cgroup descriptor of a resizable VM);
//! 4. closes every other number below the bound;
//! 5. sets its descriptor and core limits and its mask, enters its run directory, takes its
//!    account (base plus its own pid), checks it holds no capability, and calls `execve` with an
//!    empty environment.

use std::path::PathBuf;

use agentrun_identity::BackendId;
use agentrun_vmm_driver::jail::account::{AccountConfig, NO_CORE_LIMIT_BYTES, VMM_UMASK};
use agentrun_vmm_driver::jail::cgroup::CgroupLeaf;
use agentrun_vmm_driver::jail::descriptors::{DescriptorPlan, SHARED_DEVNULL_FD};
use agentrun_vmm_driver::jail::ruleset::RulesetPlan;
use agentrun_vmm_driver::jail::run_dir::{API_SOCKET, RunDir, VMM_SUBDIR};
use agentrun_vmm_driver::vmm_log::VMM_LOG_FILE;
use agentrun_vmm_driver::{DriverError, Result};

use crate::config::{DIRECT_IO_FLAG, REQUIRED_FLAGS};

/// The program name a VMM runs under.
pub const PROGRAM: &str = "firecracker";
/// The log level a VMM starts with.
pub const LOG_LEVEL: &str = "Info";

/// What a spawn is planned from.
#[derive(Clone, Debug)]
pub struct SpawnInputs<'a> {
    pub binary: PathBuf,
    pub backend_id: BackendId,
    pub run_dir: &'a RunDir,
    pub leaf: &'a CgroupLeaf,
    /// The node's empty network namespace.
    pub netns: PathBuf,
    pub ruleset: RulesetPlan,
    pub account: AccountConfig,
    /// `network.ingress.max_sandbox_connections`.
    pub max_sandbox_connections: u64,
    /// The slots of the spawn block leased for the descriptors given, in order: the TAP queues,
    /// then the vCPU cgroup descriptor.
    pub slots: Vec<i32>,
    /// How many of the slots are TAP queues.
    pub tap_queues: usize,
    /// Whether the last slot is the vCPU cgroup's `cgroup.threads`.
    pub vcpu_cgroup: bool,
    /// `--direct-io-block-devices`.
    pub direct_io: bool,
}

/// One VMM's spawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnPlan {
    pub binary: PathBuf,
    /// The arguments, the program name first.
    pub argv: Vec<String>,
    /// The environment: always empty.
    pub env: Vec<String>,
    /// The run directory, the VMM's working directory.
    pub cwd: PathBuf,
    /// The cgroup leaf the clone creates the process in.
    pub cgroup: PathBuf,
    /// The network namespace the child enters.
    pub netns: PathBuf,
    pub ruleset: RulesetPlan,
    /// The account: the child takes `base + its pid`.
    pub account: AccountConfig,
    pub umask: u32,
    /// `RLIMIT_CORE`, where core dumps are off.
    pub core_limit: Option<u64>,
    /// The descriptors' moves, bound and `RLIMIT_NOFILE`.
    pub descriptors: DescriptorPlan,
    /// The number each standard descriptor is copied from.
    pub stdio_from: i32,
    /// The directory the VMM makes its socket and log in, relative to `cwd`.
    pub vmm_dir: String,
    /// The log file the child makes for the VMM, relative to `cwd`.
    pub log: String,
}

impl SpawnPlan {
    /// Plans a spawn; more descriptors than a child can be given are refused before any process
    /// exists.
    pub fn new(inputs: SpawnInputs<'_>) -> Result<Self> {
        let expected = inputs.tap_queues + usize::from(inputs.vcpu_cgroup);
        if inputs.slots.len() != expected {
            return Err(DriverError::unsupported(
                "the VMM's spawn",
                format!(
                    "{} slots leased for {expected} descriptors",
                    inputs.slots.len()
                ),
            ));
        }
        let descriptors = DescriptorPlan::new(&inputs.slots, inputs.max_sandbox_connections)?;
        let api = format!("{VMM_SUBDIR}/{API_SOCKET}");
        let log = format!("{VMM_SUBDIR}/{VMM_LOG_FILE}");
        let mut argv: Vec<String> = vec![
            PROGRAM.into(),
            "--api-sock".into(),
            api,
            "--log-path".into(),
            log.clone(),
            "--level".into(),
            LOG_LEVEL.into(),
            "--id".into(),
            inputs.backend_id.to_string(),
        ];
        argv.extend(REQUIRED_FLAGS.iter().map(|flag| (*flag).to_string()));
        if inputs.direct_io {
            argv.push(DIRECT_IO_FLAG.into());
        }
        if inputs.vcpu_cgroup {
            let Some((_, number)) = descriptors.moves.last() else {
                return Err(DriverError::unsupported(
                    "the VMM's spawn",
                    "a resizable VM's spawn gives no vCPU cgroup descriptor",
                ));
            };
            argv.push("--vcpu-cgroup-fd".into());
            argv.push(number.to_string());
        }
        Ok(SpawnPlan {
            binary: inputs.binary,
            argv,
            env: Vec::new(),
            cwd: inputs.run_dir.path().to_path_buf(),
            cgroup: inputs.leaf.path().to_path_buf(),
            netns: inputs.netns,
            ruleset: inputs.ruleset,
            account: inputs.account,
            umask: VMM_UMASK,
            core_limit: (!inputs.account.core_dumps).then_some(NO_CORE_LIMIT_BYTES),
            descriptors,
            stdio_from: SHARED_DEVNULL_FD,
            vmm_dir: VMM_SUBDIR.into(),
            log,
        })
    }

    /// The numbers the child is given descriptors at.
    pub fn given(&self) -> Vec<i32> {
        self.descriptors.moves.iter().map(|(_, n)| *n).collect()
    }
}

#[cfg(test)]
#[path = "plan.test.rs"]
mod tests;
