//! The spawn of a Cloud Hypervisor VMM: its command line and the jail it runs under, planned from
//! the driver crate's jail plans (account, ruleset, descriptors, run directory, leaf).
//!
//! A Cloud Hypervisor VMM inherits no descriptor: its TAP queues and its vCPU cgroup descriptor
//! travel over the API socket. It makes its API socket and its log in its run directory's `vmm/`,
//! and the node moves each into the run directory before the guest runs.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use agentrun_identity::BackendId;
use agentrun_vmm_driver::Result;
use agentrun_vmm_driver::jail::capture_dir::CAPTURE_DIR;
use agentrun_vmm_driver::jail::descriptors::DescriptorPlan;
use agentrun_vmm_driver::jail::ruleset::{RulesetInputs, RulesetPlan, negotiate};
use agentrun_vmm_driver::jail::run_dir::{API_SOCKET, RunDir, VMS_DIR, VSOCK_SOCKET};
use agentrun_vmm_driver::vmm_log::VMM_LOG_FILE;

use crate::desktop::own_display_dir;

/// The devices every Cloud Hypervisor VMM opens.
pub const VMM_DEVICES: [&str; 2] = ["/dev/kvm", "/dev/urandom"];

/// A VMM's command line: an empty environment, the API socket and the log in `vmm/`, and a guest
/// reset that ends the VMM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VmmCommand {
    pub binary: PathBuf,
    pub args: Vec<OsString>,
    /// The working directory: the run directory.
    pub cwd: PathBuf,
}

impl VmmCommand {
    /// The command of the VMM of `run_dir`.
    pub fn new(binary: &Path, run_dir: &RunDir) -> Self {
        let vmm = run_dir.vmm_dir();
        let mut socket = OsString::from("path=");
        socket.push(vmm.join(API_SOCKET));
        VmmCommand {
            binary: binary.to_path_buf(),
            args: vec![
                OsString::from("--api-socket"),
                socket,
                OsString::from("--log-file"),
                vmm.join(VMM_LOG_FILE).into_os_string(),
                OsString::from("--guest-reset-action"),
                OsString::from("exit-vmm"),
            ],
            cwd: run_dir.path().to_path_buf(),
        }
    }

    /// The command with the host's huge pages left whole in what the guest gives back, where
    /// `left` (`machine.given_back_huge_pages`).
    pub fn given_back_huge_pages(mut self, left: bool) -> Self {
        if left {
            self.args.push(OsString::from("--given-back-huge-pages"));
        }
        self
    }
}

/// Where the VMM makes its API socket at start.
pub fn staged_api_socket(run_dir: &RunDir) -> PathBuf {
    run_dir.vmm_dir().join(API_SOCKET)
}

/// Where the VMM makes its vsock socket: its own directory.
pub fn staged_vsock_socket(run_dir: &RunDir) -> PathBuf {
    run_dir.vmm_dir().join(VSOCK_SOCKET)
}

/// What every VMM's ruleset grants besides its run directory and its VM's files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RulesetSettings {
    /// The kernel's Landlock ABI.
    pub landlock_abi: u32,
    /// The VMM binary.
    pub vmm_binary: PathBuf,
    /// Read only: the guest kernels and firmware, the tools store, the decoded store and the
    /// assembled images of each data directory, the first data directory's scratch bases.
    pub read_only_dirs: Vec<PathBuf>,
    /// Each data directory's delta root, the first data directory's first: a VMM spawned before
    /// its VM is known gets its own directory `vms/<backend id>` in each.
    pub delta_roots: Vec<PathBuf>,
    /// The directory of the desktop guests' display directories: a VMM is granted its own there.
    pub display_dir: Option<PathBuf>,
}

/// A planned ruleset and the directories a spawn makes before it adds their rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedRuleset {
    pub plan: RulesetPlan,
    pub make_dirs: Vec<PathBuf>,
}

/// The VMM `backend_id`'s own directory in the delta root `root`: `vms/<backend id>`.
pub fn own_delta_dir(root: &Path, backend_id: BackendId) -> PathBuf {
    root.join(VMS_DIR).join(backend_id.to_string())
}

/// The delta directories of a VMM's spawn: the VM's chain directory `chain_dir` where the spawn
/// knows its VM, else its own directory in every delta root.
pub fn delta_dirs(
    settings: &RulesetSettings,
    backend_id: BackendId,
    chain_dir: Option<&Path>,
) -> Vec<PathBuf> {
    match chain_dir {
        Some(dir) => vec![dir.to_path_buf()],
        None => settings
            .delta_roots
            .iter()
            .map(|root| own_delta_dir(root, backend_id))
            .collect(),
    }
}

/// Plans one VMM's ruleset over its delta directories `delta_dirs` ([`delta_dirs`], each made
/// with its `capture/` before the spawn): each is granted as the VM's delta directory, and its
/// `capture/` lets the VMM make files. No other VM's directory is granted, and never `vms/`
/// itself; of the displays only the VMM's own directory, made before the spawn too. The spawn makes
/// the VMM's own directory, `vmm/`, the only one of the run directory it makes files in. Where the node applies CPU profiles, their directory `cpu_profile_dir` is read
/// only, like the guest kernels.
pub fn plan_ruleset(
    settings: &RulesetSettings,
    run_dir: &RunDir,
    delta_dirs: &[PathBuf],
    cpu_profile_dir: Option<&Path>,
) -> Result<PlannedRuleset> {
    let abi = negotiate(settings.landlock_abi)?;
    agentrun_vmm_driver::pool_metrics::METRICS.landlock_abi(abi);
    let mut read_only_dirs = settings.read_only_dirs.clone();
    read_only_dirs.extend(cpu_profile_dir.map(Path::to_path_buf));
    let inputs = RulesetInputs {
        vmm_binary: settings.vmm_binary.clone(),
        read_only_dirs,
        devices: VMM_DEVICES.iter().map(PathBuf::from).collect(),
        run_dir: run_dir.path().to_path_buf(),
        delta_dir: delta_dirs.first().cloned(),
        other_delta_dirs: delta_dirs.iter().skip(1).cloned().collect(),
        capture_dirs: delta_dirs.iter().map(|dir| dir.join(CAPTURE_DIR)).collect(),
        display_dir: settings
            .display_dir
            .as_deref()
            .map(|root| own_display_dir(root, run_dir.backend_id())),
    };
    Ok(PlannedRuleset {
        plan: RulesetPlan::new(abi, &inputs),
        make_dirs: vec![run_dir.vmm_dir()],
    })
}

/// The descriptor plan of a Cloud Hypervisor spawn: no descriptor is given, so only the limit is
/// checked.
pub fn descriptor_plan(max_sandbox_connections: u64) -> Result<DescriptorPlan> {
    DescriptorPlan::new(&[], max_sandbox_connections)
}

#[cfg(test)]
#[path = "spawn.test.rs"]
mod tests;
