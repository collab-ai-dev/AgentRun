//! What the Windows profile admits, and the refusal of everything else.
//!
//! The service runs executions (an absolute executable, an explicit argv, the service's
//! identity, the request's environment over the service's own), attaches to them by offset,
//! moves files under credit, answers stats and probes, and is bound through the management
//! port. It refuses PTYs and sessions, POSIX identities and modes, confinement, supervision, the
//! environment file, mounts, the Linux lifecycle work, hooks, the application, the SDK daemon's
//! metadata, watches, workspaces and Linux metrics: each with `unsupported`, before anything
//! starts.

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{
    AgentRequest, AttachRequest, Confinement, ExecRequest, OpenTransferRequest, ProcessKind, RunAs,
    TransferCommit, TransferDirection,
};

use crate::refusal::{denied, invalid, unsupported};

/// The listener a connection came in on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Port {
    /// The public agent port: work, once the service is bound.
    Agent,
    /// The private management port: only the node reaches it, to bind the service.
    Management,
}

/// The operations the profile runs.
pub const ADMITTED: [&str; 7] = [
    "probe",
    "service_bootstrap",
    "service_resume",
    "execute",
    "attach",
    "open_transfer",
    "stat_file",
];

/// Why the profile refuses an operation it does not run, or `None` for one it runs.
pub fn refusal_of(operation: &str) -> Option<&'static str> {
    Some(match operation {
        "get_metrics" | "get_diagnostics" => {
            "a Windows guest reports no Linux metrics; probe answers its health"
        }
        "get_sentry_dumps" => "a Windows guest runs no sentry",
        "set_memory_guard" | "reclaim_guest" | "quiesce_guest" | "thaw_guest" | "hold_workload"
        | "release_workload" | "set_online_vcpus" | "set_online_memory" => {
            "a Windows guest has a fixed shape and takes no Linux lifecycle work"
        }
        "mount_filesystems"
        | "unmount_filesystems"
        | "mount_block"
        | "unmount_block"
        | "write_back_block"
        | "mount_nfs"
        | "unmount_nfs"
        | "place_nfs_placeholders"
        | "mount_toolkits"
        | "mount_export"
        | "wait_filesystem_devices" => "a Windows guest takes no mounts",
        "set_environment" => "a Windows guest has no environment file; commands carry their own",
        "set_hooks" | "run_hook" => "a Windows guest holds no hooks",
        "start_application" | "get_application" | "restart_application" => {
            "a Windows template starts no application"
        }
        "serve_metadata" => "a Windows guest runs no SDK daemon",
        "create_session" | "session_input" | "resize_pty" | "close_session" => {
            "a Windows guest has no sessions or PTYs; executions carry commands"
        }
        "watch_files" => "a Windows guest watches no files",
        "create_workspace" | "diff_workspace" | "commit_workspace" | "delete_workspace" => {
            "a Windows guest has no workspaces"
        }
        _ => return None,
    })
}

/// Admits `request` on `port`, or refuses it before anything starts. Paths are the platform's to
/// check.
pub fn admit(request: &AgentRequest, port: Port) -> Result<(), AgentError> {
    let operation = request.operation();
    if let Some(reason) = refusal_of(operation) {
        return Err(unsupported(reason));
    }
    match (request, port) {
        (AgentRequest::Probe, _) => Ok(()),
        (AgentRequest::ServiceBootstrap(_) | AgentRequest::ServiceResume(_), Port::Management) => {
            Ok(())
        }
        (AgentRequest::ServiceBootstrap(_) | AgentRequest::ServiceResume(_), Port::Agent) => {
            Err(denied("only the management port binds the service"))
        }
        (_, Port::Management) => Err(denied(
            "the management port takes only a bootstrap, a resume and a probe",
        )),
        (AgentRequest::Execute(exec), Port::Agent) => check_exec(exec),
        (AgentRequest::Attach(attach), Port::Agent) => check_attach(attach),
        (AgentRequest::OpenTransfer(open), Port::Agent) => check_transfer(open),
        (AgentRequest::StatFile(stat), Port::Agent) => no_nul("a path", &stat.path),
        (_, Port::Agent) => Err(unsupported(format!(
            "a Windows guest does not run `{operation}`"
        ))),
    }
}

fn no_nul(what: &str, text: &str) -> Result<(), AgentError> {
    if text.contains('\0') {
        return Err(invalid(format!("{what} holds a NUL")));
    }
    Ok(())
}

/// Checks an execution: its argv, directory and environment, and the parts of the request a
/// Windows guest does not have.
pub fn check_exec(exec: &ExecRequest) -> Result<(), AgentError> {
    if exec.argv.is_empty() {
        return Err(invalid("an execution names its program"));
    }
    for arg in &exec.argv {
        no_nul("an argument", arg)?;
    }
    if let Some(cwd) = &exec.cwd {
        no_nul("a working directory", cwd)?;
    }
    for (name, value) in exec.env.iter().flatten() {
        check_env_name(name)?;
        no_nul("an environment value", value)?;
    }
    match &exec.run_as {
        None | Some(RunAs::Root(_)) => {}
        Some(RunAs::User(_)) => {
            return Err(unsupported(
                "a Windows guest has no POSIX identities; an execution runs as the service",
            ));
        }
    }
    match &exec.confinement {
        None | Some(Confinement::None(_)) => {}
        Some(other) => {
            return Err(unsupported(format!(
                "a Windows guest offers no `{}` confinement; its job object is the boundary",
                other.kind()
            )));
        }
    }
    if exec.supervision.is_some() {
        return Err(unsupported("a Windows guest supervises no execution"));
    }
    if exec.oom_score_adj.is_some() {
        return Err(unsupported("a Windows guest has no OOM score"));
    }
    Ok(())
}

/// An environment name a Windows process can hold: not empty, no `=` and no NUL.
pub fn check_env_name(name: &str) -> Result<(), AgentError> {
    if name.is_empty() || name.contains('=') || name.contains('\0') {
        return Err(invalid(format!(
            "the environment name `{}` is invalid",
            name.escape_debug()
        )));
    }
    Ok(())
}

fn check_attach(attach: &AttachRequest) -> Result<(), AgentError> {
    match attach.kind {
        ProcessKind::Execution => Ok(()),
        ProcessKind::Session => Err(unsupported("a Windows guest has no sessions")),
    }
}

fn check_transfer(open: &OpenTransferRequest) -> Result<(), AgentError> {
    no_nul("a path", &open.path)?;
    if let TransferDirection::Upload(upload) = &open.direction {
        if upload.commit == TransferCommit::Atomic && upload.truncate == Some(false) {
            return Err(invalid("an atomic upload replaces the whole file"));
        }
        if upload.mode.is_some() {
            return Err(unsupported(
                "a Windows file has no POSIX mode; it takes its directory's access rules",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "profile.test.rs"]
mod tests;
