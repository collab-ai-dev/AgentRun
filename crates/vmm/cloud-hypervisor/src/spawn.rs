//! The spawn of a Cloud Hypervisor VMM: its command line and the jail it runs under, planned from
//! the driver crate's jail plans (account, ruleset, descriptors, run directory, leaf).
//!
//! A Cloud Hypervisor VMM inherits no descriptor: its TAP queues and its vCPU cgroup descriptor
//! travel over the API socket. It makes its API socket and its log in its run directory's `vmm/`,
//! and the node moves each into the run directory before the guest runs.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use agentrun_vmm_driver::Result;
use agentrun_vmm_driver::jail::capture_dir::CAPTURE_DIR;
use agentrun_vmm_driver::jail::descriptors::DescriptorPlan;
use agentrun_vmm_driver::jail::ruleset::{
    PathRule, RulesetInputs, RulesetPlan, access, handled_fs, negotiate,
};
use agentrun_vmm_driver::jail::run_dir::{API_SOCKET, RunDir, VMS_DIR, VSOCK_SOCKET};
use agentrun_vmm_driver::vmm_log::VMM_LOG_FILE;

/// The pointer socket of a desktop guest.
pub const POINTER_SOCKET: &str = "pointer.sock";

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
}

/// Where the VMM makes its API socket at start.
pub fn staged_api_socket(run_dir: &RunDir) -> PathBuf {
    run_dir.vmm_dir().join(API_SOCKET)
}

/// Where the VMM makes its vsock socket: its own directory.
pub fn staged_vsock_socket(run_dir: &RunDir) -> PathBuf {
    run_dir.vmm_dir().join(VSOCK_SOCKET)
}

/// Where the VMM makes a desktop guest's pointer socket.
pub fn staged_pointer_socket(run_dir: &RunDir) -> PathBuf {
    run_dir.vmm_dir().join(POINTER_SOCKET)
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
    /// Each data directory's delta root.
    pub delta_roots: Vec<PathBuf>,
    /// A desktop guest's display directory.
    pub display_dir: Option<PathBuf>,
}

/// A planned ruleset and the directories a spawn makes before it adds their rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedRuleset {
    pub plan: RulesetPlan,
    pub make_dirs: Vec<PathBuf>,
}

/// Plans one VMM's ruleset. A VM known at the spawn gets its own delta directory, and the VMM
/// makes a capture's files in its `capture/` (made with it before the spawn); a stocked VMM,
/// whose VM is not known yet, gets the VM directories of every delta root (`<root>/vms`), the
/// narrowest grant a ruleset fixed before `exec` can give a VM taken later. The spawn makes the
/// VMM's own directory, `vmm/`, the only one of the run directory it makes files in.
pub fn plan_ruleset(
    settings: &RulesetSettings,
    run_dir: &RunDir,
    delta_dir: Option<&Path>,
) -> Result<PlannedRuleset> {
    let abi = negotiate(settings.landlock_abi)?;
    let delta_dirs: Vec<PathBuf> = match delta_dir {
        Some(dir) => vec![dir.to_path_buf()],
        None => settings
            .delta_roots
            .iter()
            .map(|root| root.join(VMS_DIR))
            .collect(),
    };
    let inputs = RulesetInputs {
        vmm_binary: settings.vmm_binary.clone(),
        read_only_dirs: settings.read_only_dirs.clone(),
        devices: VMM_DEVICES.iter().map(PathBuf::from).collect(),
        run_dir: run_dir.path().to_path_buf(),
        delta_dir: delta_dirs.first().cloned(),
        capture_dirs: delta_dir
            .map(|dir| dir.join(CAPTURE_DIR))
            .into_iter()
            .collect(),
        display_dir: settings.display_dir.clone(),
    };
    let mut plan = RulesetPlan::new(abi, &inputs);
    let rights = (access::READ_FILE
        | access::WRITE_FILE
        | access::READ_DIR
        | access::TRUNCATE
        | access::IOCTL_DEV)
        & handled_fs(abi);
    for dir in delta_dirs.iter().skip(1) {
        plan.rules.push(PathRule {
            path: dir.clone(),
            access: rights,
            directory: true,
        });
    }
    let mut make_dirs = vec![run_dir.vmm_dir()];
    if delta_dir.is_none() {
        make_dirs.extend(delta_dirs);
    }
    Ok(PlannedRuleset { plan, make_dirs })
}

/// The descriptor plan of a Cloud Hypervisor spawn: no descriptor is given, so only the limit is
/// checked.
pub fn descriptor_plan(max_sandbox_connections: u64) -> Result<DescriptorPlan> {
    DescriptorPlan::new(&[], max_sandbox_connections)
}

#[cfg(test)]
#[path = "spawn.test.rs"]
mod tests;
