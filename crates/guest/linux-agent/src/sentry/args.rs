//! What the agent's sentry start names: the binary, the control directory's name, the one user of
//! a tenant with no root, and the command line in its order.

use std::os::fd::RawFd;
use std::path::Path;

use agentrun_guest_wire::boot::ClosedSockets;

/// The sentry beside an agent that runs from the tools drive.
pub const DRIVE_SENTRY: &str = "/run/agentrun-tools/bin/agentrun-sentry";
/// The sentry of the image, beside an agent of the image.
pub const IMAGE_SENTRY: &str = "/usr/bin/agentrun-sentry";

/// The sentry binary: the drive's for an agent that runs from the drive, else the image's.
pub fn sentry_binary(agent: &Path) -> &'static str {
    if agent == Path::new(agentrun_guest_wire::boot::AGENT_PATH) {
        DRIVE_SENTRY
    } else {
        IMAGE_SENTRY
    }
}

/// The name of a start's control directory: the agent's PID XOR the clock's nanoseconds within
/// the second.
pub fn control_name(pid: u32, nanos: u32) -> String {
    (pid ^ nanos).to_string()
}

/// The one user of a tenant with no root: compared by UID, GID and the groups sorted without
/// repeats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TenantUser {
    pub uid: u32,
    pub gid: u32,
    /// Sorted, without repeats.
    pub groups: Vec<u32>,
}

impl TenantUser {
    /// The user of these IDs.
    pub fn new(uid: u32, gid: u32, groups: &[u32]) -> TenantUser {
        let mut groups = groups.to_vec();
        groups.sort_unstable();
        groups.dedup();
        TenantUser { uid, gid, groups }
    }

    /// `UID:GID[:GROUP,GROUP...]`, as the sentry reads `--tenant-user`.
    pub fn text(&self) -> String {
        if self.groups.is_empty() {
            return format!("{}:{}", self.uid, self.gid);
        }
        let groups: Vec<String> = self.groups.iter().map(u32::to_string).collect();
        format!("{}:{}:{}", self.uid, self.gid, groups.join(","))
    }

    /// `UID:GID`, as a refusal names the user.
    pub fn short(&self) -> String {
        format!("{}:{}", self.uid, self.gid)
    }
}

/// What the sentry's command line names.
#[derive(Clone, Copy, Debug)]
pub struct Launch<'a> {
    /// The log pipe's write end.
    pub log: RawFd,
    /// `/dev/aspace`.
    pub aspace: RawFd,
    /// The listening control socket.
    pub control: RawFd,
    /// The sentry's empty root, `<dir>/root`.
    pub confine: &'a Path,
    /// The bind point, `<dir>/mounts`.
    pub bind_point: RawFd,
    /// The kernel's command line asks the indirect branch barrier.
    pub barrier: bool,
    /// The tenant's user namespace.
    pub userns: Option<RawFd>,
    /// What the start closes to the tenants of their sockets.
    pub closed: ClosedSockets,
    /// The most network namespaces at once beside the first, where the start says.
    pub network_namespaces: Option<u32>,
    /// Landlock's file rules stay on.
    pub file_rules: bool,
    /// The one user of a tenant with no root.
    pub tenant_user: Option<&'a TenantUser>,
    /// The tenant tree's root, bound at `/`.
    pub root: RawFd,
}

/// The arguments in their order: `--log-fd`, `--aspace-fd`, `--control-fd`, `--confine`,
/// `--bind-point-fd`, `--no-guest-record-locks`; then `--indirect-branch-barrier`, `--close`,
/// `--network-namespaces-max`, `--userns-fd`, `--no-landlock-file-rules` and `--tenant-user` where
/// they apply; then `--bind-fd <root> /`.
/// No watchdog thread: the agent's diagnostics ask the check. The record locks are the sentry's
/// own, always: the agent takes none of a tenant file, nothing else in the guest opens the
/// tenant tree, and a live mount carries no lock to its server, so a lock of the guest kernel
/// would exclude nobody and cost a call of every lock and unlock.
pub fn sentry_args(launch: &Launch<'_>) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "--log-fd".into(),
        launch.log.to_string(),
        "--aspace-fd".into(),
        launch.aspace.to_string(),
        "--control-fd".into(),
        launch.control.to_string(),
        "--confine".into(),
        launch.confine.to_string_lossy().into_owned(),
        "--bind-point-fd".into(),
        launch.bind_point.to_string(),
        "--no-guest-record-locks".into(),
    ];
    if launch.barrier {
        args.push("--indirect-branch-barrier".into());
    }
    if let Some(list) = launch.closed.list() {
        args.extend(["--close".into(), list]);
    }
    if let Some(most) = launch.network_namespaces {
        args.extend(["--network-namespaces-max".into(), most.to_string()]);
    }
    if let Some(userns) = launch.userns {
        args.extend(["--userns-fd".into(), userns.to_string()]);
    }
    if !launch.file_rules {
        args.push("--no-landlock-file-rules".into());
    }
    if let Some(user) = launch.tenant_user {
        args.extend(["--tenant-user".into(), user.text()]);
    }
    args.extend(["--bind-fd".into(), launch.root.to_string(), "/".into()]);
    args
}

#[cfg(test)]
#[path = "args.test.rs"]
mod tests;
