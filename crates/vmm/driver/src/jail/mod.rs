//! The jail: what confines one VMM. Its account, its filesystem ruleset, its descriptors, its run
//! directory, its cgroup leaf and vCPU child, its priority and limits, its seccomp filters and
//! its network namespace (the node's one empty namespace, which holds only loopback, down).
//!
//! [`Jail`] is the plan of one VMM's confinement; the spawn every backend shares ([`spawn`])
//! applies it in the child (enter the namespace, `no_new_privs`, the ruleset; `close_range`; the
//! descriptors; the directory, the account, `execve` with an empty environment).

pub mod account;
pub mod capture_dir;
pub mod cgroup;
pub mod descriptors;
pub mod device_nodes;
pub mod priority;
pub mod ruleset;
pub mod run_dir;
pub mod seccomp;
pub mod sockets;
pub mod spawn;
pub mod usage;

use std::path::Path;

use agentrun_identity::BackendId;
use agentrun_vmm_ir::{JailShape, VmDescription};

use crate::error::Result;
use account::AccountConfig;
use cgroup::{CgroupLeaf, CgroupTree, MemoryOverhead};
use priority::Priority;
use ruleset::{RulesetInputs, RulesetPlan};
use run_dir::RunDir;

/// The empty network namespace's name: `ariso-<tag>`, bound under `/run/netns` at the node's
/// first start and opened again at every later one, so VMMs that outlive a restart stay in it.
pub fn empty_namespace_name(tag: &str) -> String {
    format!("ariso-{tag}")
}

/// The plan of one VMM's confinement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jail {
    pub backend_id: BackendId,
    pub shape: JailShape,
    pub account: AccountConfig,
    pub ruleset: RulesetPlan,
    pub run_dir: RunDir,
    pub leaf: CgroupLeaf,
    pub priority: Priority,
    /// The leaf's `memory.max`, in bytes.
    pub memory_max_bytes: u64,
    /// The VMM's `RLIMIT_NOFILE`.
    pub nofile: u64,
}

/// What a jail is planned from.
#[derive(Clone, Debug)]
pub struct JailInputs<'a> {
    pub system_dir: &'a Path,
    pub backend_id: BackendId,
    pub cgroups: &'a CgroupTree,
    pub account: AccountConfig,
    /// The Landlock ABI the kernel offers.
    pub landlock_abi: u32,
    /// The ruleset's grants other than the run directory, which the plan fills in.
    pub ruleset: RulesetInputs,
    pub overhead: MemoryOverhead,
    /// `network.ingress.max_sandbox_connections`.
    pub max_sandbox_connections: u64,
}

impl Jail {
    /// Plans the jail of a VM. A host below Landlock ABI 4 is refused.
    pub fn plan(description: &VmDescription, inputs: JailInputs<'_>) -> Result<Self> {
        let abi = ruleset::negotiate(inputs.landlock_abi)?;
        let run_dir = RunDir::new(inputs.system_dir, inputs.backend_id);
        let mut grants = inputs.ruleset;
        grants.run_dir = run_dir.path().to_path_buf();
        let spec = description.spec();
        Ok(Jail {
            backend_id: inputs.backend_id,
            shape: JailShape::of(description),
            account: inputs.account,
            ruleset: RulesetPlan::new(abi, &grants),
            leaf: inputs.cgroups.leaf(inputs.backend_id),
            run_dir,
            priority: Priority::of(spec.priority, spec.size.vcpus()),
            memory_max_bytes: inputs
                .overhead
                .memory_max_bytes(spec.size.mem_mib(), spec.size.vcpus()),
            nofile: descriptors::nofile_limit(inputs.max_sandbox_connections),
        })
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
