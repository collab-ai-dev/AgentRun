//! What the macOS profile admits. Exec, files and TCP forwards are admitted; a PTY, a named POSIX
//! user, a confinement and the environment file are not, and neither is any operation of a Linux
//! guest (mounts, reclaim and quiesce, hotplug, hooks, applications, metadata, workspaces,
//! metrics). The service's binding is admitted on the management port alone, which only the node
//! reaches. Every refusal is typed, so a caller never infers support from the system's name.
//!
//! The node registers the lifecycle refusals of the profile ([`ProfileAdmission::NODE_REFUSALS`]):
//! a memory capture restores only on its node, and archives and disk snapshots are refused
//! before an operation is written.

use agentrun_agent_core::{LaunchKind, LaunchSpec};
use agentrun_guest_wire::operations::{AgentRequest, Confinement, RunAs};
use agentrun_guest_wire::{AgentError, AgentErrorCode};

/// The listener a request arrived on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Port {
    /// The agent port, 1024: the node's and the public relay's work.
    Agent,
    /// The management port, 1026: the node's binding of the service.
    Management,
}

/// How the profile takes an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Admission {
    /// Admitted: the agent core runs it over the platform.
    Core,
    /// The service's binding: admitted on the management port only.
    Binding,
    /// Refused, for the reason given.
    Refused(&'static str),
}

const NO_MOUNTS: Admission = Admission::Refused("a macOS guest takes no mount");
const NO_GUEST_STEP: Admission =
    Admission::Refused("a macOS guest's memory capture is the VMM's, with no step in the guest");
const FIXED_SHAPE: Admission =
    Admission::Refused("a macOS guest's shape is fixed by its firmware tables");
const NO_HOOKS: Admission = Admission::Refused("a macOS guest holds no hooks");
const NO_APPLICATION: Admission = Admission::Refused("a macOS guest runs no template application");
const NO_WORKSPACES: Admission = Admission::Refused("a macOS guest has no workspaces");
const NO_LINUX_REPORTS: Admission =
    Admission::Refused("a macOS guest reports no Linux metrics or diagnostics");

/// Every operation of the wire and how the profile takes it.
const TABLE: [(&str, Admission); AgentRequest::OPERATIONS.len()] = [
    ("probe", Admission::Core),
    ("service_bootstrap", Admission::Binding),
    ("service_resume", Admission::Binding),
    ("get_metrics", NO_LINUX_REPORTS),
    ("get_diagnostics", NO_LINUX_REPORTS),
    (
        "get_sentry_dumps",
        Admission::Refused("a macOS guest runs no sentry"),
    ),
    (
        "set_memory_guard",
        Admission::Refused("a macOS guest has no memory guard"),
    ),
    ("mount_filesystems", NO_MOUNTS),
    ("unmount_filesystems", NO_MOUNTS),
    ("mount_block", NO_MOUNTS),
    ("unmount_block", NO_MOUNTS),
    ("write_back_block", NO_MOUNTS),
    ("mount_nfs", NO_MOUNTS),
    ("unmount_nfs", NO_MOUNTS),
    ("place_nfs_placeholders", NO_MOUNTS),
    ("mount_toolkits", NO_MOUNTS),
    ("mount_export", NO_MOUNTS),
    ("wait_filesystem_devices", NO_MOUNTS),
    ("reclaim_guest", NO_GUEST_STEP),
    ("quiesce_guest", NO_GUEST_STEP),
    ("thaw_guest", NO_GUEST_STEP),
    ("hold_workload", NO_GUEST_STEP),
    ("release_workload", NO_GUEST_STEP),
    ("set_online_vcpus", FIXED_SHAPE),
    ("set_online_memory", FIXED_SHAPE),
    (
        "set_environment",
        Admission::Refused("a macOS guest has no environment file"),
    ),
    ("set_hooks", NO_HOOKS),
    ("run_hook", NO_HOOKS),
    ("start_application", NO_APPLICATION),
    ("get_application", NO_APPLICATION),
    ("restart_application", NO_APPLICATION),
    (
        "serve_metadata",
        Admission::Refused("a macOS guest runs no SDK daemon"),
    ),
    ("execute", Admission::Core),
    ("create_session", Admission::Core),
    ("session_input", Admission::Core),
    ("resize_pty", Admission::Core),
    ("close_session", Admission::Core),
    ("attach", Admission::Core),
    ("open_transfer", Admission::Core),
    ("stat_file", Admission::Core),
    (
        "watch_files",
        Admission::Refused("a macOS guest watches no files"),
    ),
    ("create_workspace", NO_WORKSPACES),
    ("diff_workspace", NO_WORKSPACES),
    ("commit_workspace", NO_WORKSPACES),
    ("delete_workspace", NO_WORKSPACES),
];

/// The macOS profile's admission.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProfileAdmission;

impl ProfileAdmission {
    /// The refusals the node registers for the profile, so the API server refuses such a
    /// request before it writes an operation.
    pub const NODE_REFUSALS: [&'static str; 2] =
        ["guest-refuses/archive", "guest-refuses/disk-snapshot"];

    /// How the profile takes the operation `name`; `None` for a name the wire does not define.
    pub fn admission(name: &str) -> Option<Admission> {
        TABLE
            .iter()
            .find(|(operation, _)| *operation == name)
            .map(|(_, admission)| *admission)
    }

    /// The refusal of an operation that reached the platform on `port`: every operation the core
    /// does not run but the binding on the management port.
    pub fn refusal(name: &str, port: Port) -> AgentError {
        match (Self::admission(name), port) {
            (_, Port::Management) => refuse(
                AgentErrorCode::PermissionDenied,
                "the management port takes only the service's binding",
            ),
            (Some(Admission::Binding), Port::Agent) => refuse(
                AgentErrorCode::PermissionDenied,
                "only the management port binds the service",
            ),
            (Some(Admission::Refused(reason)), Port::Agent) => {
                refuse(AgentErrorCode::Unsupported, reason)
            }
            (Some(Admission::Core) | None, Port::Agent) => refuse(
                AgentErrorCode::Unsupported,
                format!("this guest does not run `{name}`"),
            ),
        }
    }

    /// Refuses a process the profile does not start: a PTY, a named POSIX user (a command runs as
    /// root, outside the user's session), or a confinement.
    pub fn check_launch(spec: &LaunchSpec) -> Result<(), AgentError> {
        if let LaunchKind::Pty { .. } = spec.kind {
            return Err(agentrun_agent_core::unsupported(
                "a macOS guest has no PTY session",
            ));
        }
        if let Some(RunAs::User(_)) = &spec.run_as {
            return Err(agentrun_agent_core::unsupported(
                "a macOS guest runs a command as root; it takes no named POSIX user",
            ));
        }
        match &spec.confinement {
            None | Some(Confinement::None(_)) => Ok(()),
            Some(_) => Err(agentrun_agent_core::unsupported(
                "a macOS guest confines no process",
            )),
        }
    }
}

fn refuse(code: AgentErrorCode, message: impl Into<String>) -> AgentError {
    agentrun_agent_core::refusal(code, message)
}

#[cfg(test)]
#[path = "profile.test.rs"]
mod tests;
