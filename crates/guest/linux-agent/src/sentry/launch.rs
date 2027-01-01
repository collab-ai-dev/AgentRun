//! An execution or a session in a sentry guest, as a `Spawn` of the agent's sentry.
//!
//! - **Confinement**: none named or `kernel` runs in the sentry; `hardened` and `sandbox` are
//!   refused.
//! - **Identity**: the request's user and groups, resolved within the tenant's tree (root: 0, 0
//!   and no group). In a tenant with no root, root and any user but the one are refused before
//!   the sentry is asked.
//! - **Program**: `argv[0]` with a `/` as it is; else the first regular file of its name within
//!   the tree along `PATH` of the environment (its last entry), else the agent's own `PATH`, else
//!   the default; none fails the start.
//! - **Environment**: the agent's own variables overlaid by the request's, with the user's home.
//! - **Streams**: pipes as descriptors 0, 1 and 2, or the sentry's own terminal fed by two pipes
//!   (input, output) with the size. A process in the sentry has no guest PID; its signal is a
//!   posted `Signal` to its group, a session's kill `KillSession`, a resize `Resize`.

use std::path::Path;
use std::sync::Arc;

use agentrun_agent_core::{
    BoxFuture, ExitInfo, LaunchKind, LaunchSpec, ProcessControl, Signal, WholeTree,
};
use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{Confinement, SentryEnd};
use agentrun_sentry_control::{Request, Spawn, TerminalSize};

use super::args::TenantUser;
use super::link::{Leader, Link};
use crate::users::Identity;

/// The search path where neither the environment nor the agent names one.
pub const DEFAULT_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";
/// SIGTERM.
const SIGTERM: u32 = 15;
/// SIGKILL.
const SIGKILL: u32 = 9;

/// Refuses a confinement other than none or `kernel`.
pub fn check_confinement(confinement: Option<&Confinement>) -> Result<(), AgentError> {
    match confinement {
        None | Some(Confinement::None(_) | Confinement::Kernel(_)) => Ok(()),
        Some(Confinement::Hardened(_) | Confinement::Sandbox(_)) => {
            Err(agentrun_agent_core::unsupported(
                "this guest runs every process inside its sentry; no other confinement applies",
            ))
        }
    }
}

/// Refuses a process that had to be held together with what it starts: the agent signals a group
/// or a session of the sentry, and the sentry counts no CPU time of one process's own.
pub fn check_tree(whole_tree: WholeTree) -> Result<(), AgentError> {
    match whole_tree {
        WholeTree::Unasked | WholeTree::Preferred => Ok(()),
        WholeTree::Required => Err(agentrun_agent_core::unsupported(
            "this guest runs every process inside its sentry, which does not hold a command \
             together with everything it starts",
        )),
    }
}

/// In a tenant with no root: the one user a process may be, refused where it is root or where
/// `recorded` names another.
pub fn check_tenant(
    recorded: Option<&TenantUser>,
    identity: &Identity,
) -> Result<TenantUser, AgentError> {
    if identity.is_root() {
        return Err(agentrun_agent_core::unsupported(
            "the template's start gives the tenant no root, and the process is root's",
        ));
    }
    let user = TenantUser::new(identity.uid, identity.gid, &identity.groups);
    match recorded {
        Some(one) if *one != user => Err(other_user(one, &user)),
        _ => Ok(user),
    }
}

/// The refusal of a process of another user than the one.
pub fn other_user(one: &TenantUser, asked: &TenantUser) -> AgentError {
    agentrun_agent_core::unsupported(format!(
        "the template's start gives the tenant one user, {}, and the process is of {}",
        one.short(),
        asked.short()
    ))
}

/// The program `name` names: as it is with a `/`, else the first regular file along the search
/// path, which `is_file` checks within the tree.
pub fn find_program(
    name: &str,
    env: &[(String, String)],
    agent_path: Option<&str>,
    is_file: impl Fn(&str) -> bool,
) -> Option<String> {
    if name.contains('/') {
        return Some(name.to_string());
    }
    if name.is_empty() {
        return None;
    }
    let path = env
        .iter()
        .rev()
        .find(|(key, _)| key == "PATH")
        .map(|(_, value)| value.as_str())
        .or(agent_path)
        .unwrap_or(DEFAULT_PATH);
    path.split(':')
        .filter(|dir| !dir.is_empty())
        .map(|dir| format!("{}/{name}", dir.trim_end_matches('/')))
        .find(|candidate| is_file(candidate))
}

/// The IDs a `Spawn` carries: root is 0, 0 and no group.
pub fn spawn_ids(identity: &Identity) -> (u32, u32, Vec<u32>) {
    if identity.is_root() {
        return (0, 0, Vec::new());
    }
    (identity.uid, identity.gid, identity.groups.clone())
}

/// The OOM score a `Spawn` carries: one outside -1,000 to 1,000 is logged and not sent.
pub fn oom_score(adjust: Option<i32>) -> Option<i16> {
    let adjust = adjust?;
    match i16::try_from(adjust) {
        Ok(score) if (-1000..=1000).contains(&score) => Some(score),
        _ => {
            crate::log::line(&format!(
                "an oom_score_adj of {adjust} is outside -1000 to 1000 and is not sent"
            ));
            None
        }
    }
}

/// The `Spawn` of a launch: the found program first, the environment, the directory (default
/// `/`), the IDs, the streams, a session of its own and the OOM score.
pub fn spawn_request(
    spec: &LaunchSpec,
    program: &str,
    identity: &Identity,
    env: &[(String, String)],
) -> Spawn {
    let (uid, gid, groups) = spawn_ids(identity);
    let mut argv = vec![program.as_bytes().to_vec()];
    argv.extend(spec.argv.iter().skip(1).map(|arg| arg.as_bytes().to_vec()));
    let (targets, terminal) = match spec.kind {
        LaunchKind::Pipes => (vec![0, 1, 2], None),
        LaunchKind::Pty { rows, columns } => (Vec::new(), Some(TerminalSize { rows, columns })),
    };
    Spawn {
        argv,
        envp: env
            .iter()
            .map(|(key, value)| format!("{key}={value}").into_bytes())
            .collect(),
        cwd: spec.cwd.clone().unwrap_or_else(|| "/".to_string()),
        uid,
        gid,
        groups,
        targets,
        terminal,
        new_session: true,
        oom_score_adj: oom_score(spec.oom_score_adj),
        ..Spawn::default()
    }
}

/// The refusal of a start the sentry answered with `errno` (Linux numbers).
pub fn refusal_of(errno: i32, program: &str) -> AgentError {
    match errno {
        // ENOENT, EACCES, EPERM, ENOEXEC, ENOTDIR.
        2 | 13 | 1 | 8 | 20 => agentrun_agent_core::invalid(format!(
            "`{program}` is missing or not executable in the sentry (errno {errno})"
        )),
        // EAGAIN, ENOMEM, ENFILE, EMFILE.
        11 | 12 | 23 | 24 => agentrun_agent_core::exhausted(format!(
            "the sentry is short of processes, descriptors or memory to start `{program}`"
        )),
        _ => agentrun_agent_core::internal(format!(
            "the sentry did not start `{program}` (errno {errno})"
        )),
    }
}

/// A process the agent runs in its sentry.
#[derive(Debug)]
pub struct SentryProcess {
    pub leader: Arc<Leader>,
    pub link: Arc<Link>,
    /// A session with the sentry's own terminal.
    pub pty: bool,
}

impl SentryProcess {
    fn post(&self, request: &Request) -> std::io::Result<()> {
        if !self.link.alive() {
            // The sentry ended: its processes end with it.
            return Ok(());
        }
        self.link
            .post(request)
            .map_err(|why| std::io::Error::new(std::io::ErrorKind::BrokenPipe, why))
    }
}

impl ProcessControl for SentryProcess {
    fn signal(&self, signal: Signal) -> std::io::Result<()> {
        let pid = self.leader.pid();
        match signal {
            Signal::Kill if self.pty => self.post(&Request::KillSession { session: pid }),
            Signal::Kill => self.post(&Request::Signal {
                pid,
                signal: SIGKILL,
                group: true,
            }),
            Signal::Terminate => self.post(&Request::Signal {
                pid,
                signal: SIGTERM,
                group: true,
            }),
        }
    }

    fn resize(&self, rows: u16, columns: u16) -> std::io::Result<()> {
        if !self.pty {
            return Err(std::io::ErrorKind::Unsupported.into());
        }
        self.post(&Request::Resize {
            pid: self.leader.pid(),
            rows,
            columns,
        })
    }

    fn exited(&self) -> BoxFuture<ExitInfo> {
        let leader = Arc::clone(&self.leader);
        Box::pin(async move {
            ExitInfo {
                code: leader.ended().await,
                setup_error: None,
            }
        })
    }

    fn reap(&self) {}

    fn oom_killed(&self, _ended: &ExitInfo) -> bool {
        self.leader.oom_killed()
    }

    fn sentry_end(&self) -> Option<SentryEnd> {
        self.leader.sentry_end().cloned()
    }
}

/// Reads a file of the tenant's tree, resolved within the tree.
pub fn tree_read(tree: &Path, path: &str) -> std::io::Result<Vec<u8>> {
    use std::io::Read as _;
    let mut file = std::fs::File::from(open_in_tree(tree, path, false)?);
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Whether `path` names a regular file of the tenant's tree, resolved within the tree.
pub fn tree_is_file(tree: &Path, path: &str) -> bool {
    open_in_tree(tree, path, true)
        .and_then(|fd| Ok(std::fs::File::from(fd).metadata()?.is_file()))
        .unwrap_or(false)
}

/// Opens `path` as the tree's root would resolve it, so its links cannot leave the tree; `look`
/// opens it only to look at it.
#[cfg(target_os = "linux")]
fn open_in_tree(tree: &Path, path: &str, look: bool) -> std::io::Result<std::os::fd::OwnedFd> {
    use rustix::fs::{Mode, OFlags};
    let access = if look {
        OFlags::PATH
    } else {
        OFlags::RDONLY | OFlags::NONBLOCK
    };
    crate::within::resolve::open(&tree.to_string_lossy(), path, access, Mode::empty())
}

/// Opens `path` below the tree: this system resolves no path within a root.
#[cfg(not(target_os = "linux"))]
fn open_in_tree(tree: &Path, path: &str, _look: bool) -> std::io::Result<std::os::fd::OwnedFd> {
    std::fs::File::open(tree.join(path.trim_start_matches('/'))).map(Into::into)
}

#[cfg(test)]
#[path = "launch.test.rs"]
mod tests;
