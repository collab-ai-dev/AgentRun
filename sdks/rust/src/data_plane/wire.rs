//! What a data-plane client asks a guest agent for, turned into the wire crate's operations.
//!
//! Every operation payload and answer is the wire crate's. What this module adds is the client's
//! own inputs ([`ExecRequest`], [`SessionRequest`], [`RunAs`] and the transfer options), which
//! carry no wire encoding of their own.

use std::collections::BTreeMap;

use agentrun_guest_wire::operations::{
    self as wire, CreateSessionRequest, OpenTransferRequest, RunAsRoot, RunAsUser, TransferDigest,
    TransferDirection,
};

pub use agentrun_guest_wire::operations::{
    CreateSessionResponse as SessionCreated, ExecAccepted, ExecResult, FileKind,
    FileStatResponse as FileStat, HttpLivenessProbe, Liveness, LivenessProbe, OutputStream,
    RestartPolicy, SandboxNetwork, SessionExitFrame as SessionExit, SessionKind, Supervision,
    TcpLivenessProbe, TransferCommit, TransferResult, WorkspaceCommitResponse as WorkspaceCommit,
};

use std::time::Duration;

use crate::error::{InvalidArgumentSnafu, Result};

/// Who a process runs as. Absent runs it as root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunAs {
    Root,
    /// A user the guest's `/etc/passwd` lists, by name or by decimal uid.
    User {
        name: String,
    },
}

impl From<&RunAs> for wire::RunAs {
    fn from(run_as: &RunAs) -> Self {
        match run_as {
            RunAs::Root => wire::RunAs::Root(RunAsRoot {}),
            RunAs::User { name } => wire::RunAs::User(RunAsUser { name: name.clone() }),
        }
    }
}

/// How a process is confined inside the guest, beyond what its user may do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confinement {
    /// It has no capability and gains none, and a filter refuses it sockets to the host, netlink
    /// but for routing, `io_uring`, mounts and the injection of terminal input.
    Hardened,
    /// A sandbox of its own, which a process of a user other than root may have.
    Sandbox(SandboxOptions),
    /// The sentry of a guest that was built with one: every process of such a guest runs in it.
    Kernel,
}

/// The sandbox of one process: namespaces of its own, no capability, the filter of a hardened
/// process, and the guest's files read-only with a `/run` and a `/tmp` of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxOptions {
    /// Whether it has the guest's network or one of its own with nobody else in it.
    pub network: SandboxNetwork,
    /// How long it may run, at most an hour; it is killed then, and its exit code is 137.
    pub timeout: Duration,
    /// The workspace that it finds at `/workspace`, which it may write and nobody else has
    /// meanwhile ([`AgentConnection::create_workspace`](super::AgentConnection::create_workspace)).
    pub workspace: Option<String>,
}

impl SandboxOptions {
    /// The longest that a sandbox runs.
    pub const TIMEOUT_MOST: Duration = Duration::from_secs(3_600);

    /// A sandbox with a network of its own that runs for `timeout` at most.
    pub fn new(timeout: Duration) -> Self {
        SandboxOptions {
            network: SandboxNetwork::Private,
            timeout,
            workspace: None,
        }
    }
}

/// The wire's confinement of a process of `run_as`. What the agent refuses whatever the guest is
/// like is refused before it is sent.
fn confinement_to_wire(
    confinement: Option<&Confinement>,
    run_as: Option<&RunAs>,
) -> Result<Option<wire::Confinement>> {
    let refused = |reason: &str| {
        InvalidArgumentSnafu {
            what: "confinement",
            reason: reason.to_string(),
        }
        .fail()
    };
    Ok(Some(match confinement {
        None => return Ok(None),
        Some(Confinement::Hardened) => wire::Confinement::Hardened(wire::HardenedConfinement {}),
        Some(Confinement::Kernel) => wire::Confinement::Kernel(wire::KernelConfinement {}),
        Some(Confinement::Sandbox(options)) => {
            if !matches!(run_as, Some(RunAs::User { .. })) {
                return refused("a sandboxed process runs as a user other than root");
            }
            if options.timeout > SandboxOptions::TIMEOUT_MOST {
                return refused("a sandboxed process runs for an hour at most");
            }
            wire::Confinement::Sandbox(wire::SandboxConfinement {
                network: options.network,
                timeout_ms: u32::try_from(options.timeout.as_millis())
                    .unwrap_or(u32::MAX)
                    .max(1),
                workspace_id: options.workspace.clone(),
            })
        }
    }))
}

/// A command to run in the guest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecRequest {
    /// The program and its arguments; at least one element.
    pub argv: Vec<String>,
    pub cwd: Option<String>,
    pub env: BTreeMap<String, String>,
    pub run_as: Option<RunAs>,
    /// How it is confined beyond its user; `None` is not at all.
    pub confinement: Option<Confinement>,
    /// Makes the execution the sandbox's one running command of this name (1 to 128
    /// characters): while it runs, an execute naming it starts nothing and answers it.
    pub name: Option<String>,
    /// The process's OOM score adjustment, -1000 to 1000.
    pub oom_score_adj: Option<i64>,
    /// What the agent does with the named execution for as long as the guest runs: it checks
    /// its liveness and starts it again when it ends, as the restart policy says. A supervision
    /// needs a name.
    pub supervision: Option<Supervision>,
    /// Holds the command together with everything it starts: a kill ends all of it, also a
    /// program that began a session of its own, and the exit states the CPU time it used. A guest
    /// that cannot refuses the command.
    pub whole_tree: bool,
}

impl ExecRequest {
    /// A request to run `argv` in the Android of an Android sandbox, with the environment that
    /// Android's init gives its services: a request's own `env`, `cwd` and `run_as` do not reach it.
    /// A command of [`ExecRequest::new`] runs beside Android.
    pub fn in_android<I, S>(argv: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let enter = agentrun_guest_wire::boot::IN_ANDROID.map(str::to_owned);
        ExecRequest::new(enter.into_iter().chain(argv.into_iter().map(Into::into)))
    }

    /// A request to run `argv`.
    pub fn new<I, S>(argv: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        ExecRequest {
            argv: argv.into_iter().map(Into::into).collect(),
            ..ExecRequest::default()
        }
    }

    /// The wire's request.
    pub(crate) fn to_wire(&self) -> Result<wire::ExecRequest> {
        let oom_score_adj = self
            .oom_score_adj
            .map(|adj| {
                i32::try_from(adj)
                    .ok()
                    .filter(|adj| (-1000..=1000).contains(adj))
                    .ok_or_else(|| {
                        InvalidArgumentSnafu {
                            what: "oom_score_adj",
                            reason: "an OOM score adjustment is -1000 to 1000".to_string(),
                        }
                        .build()
                    })
            })
            .transpose()?;
        // The agent refuses a supervision with no name: it is refused before it is sent.
        if self.supervision.is_some() && self.name.is_none() {
            return InvalidArgumentSnafu {
                what: "supervision",
                reason: "a supervision needs the execution's name".to_string(),
            }
            .fail();
        }
        Ok(wire::ExecRequest {
            argv: self.argv.clone(),
            cwd: self.cwd.clone(),
            env: (!self.env.is_empty()).then(|| self.env.clone()),
            run_as: self.run_as.as_ref().map(Into::into),
            confinement: confinement_to_wire(self.confinement.as_ref(), self.run_as.as_ref())?,
            name: self.name.clone(),
            supervision: self.supervision.clone(),
            whole_tree: self.whole_tree.then_some(true),
            oom_score_adj,
            // The connection's own.
            output_window: None,
        })
    }
}

/// A session to open in the guest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRequest {
    pub argv: Vec<String>,
    pub kind: SessionKind,
    /// The terminal's rows and columns, each at least 1.
    pub rows: Option<u32>,
    pub columns: Option<u32>,
    pub cwd: Option<String>,
    pub env: BTreeMap<String, String>,
    pub run_as: Option<RunAs>,
    /// How it is confined beyond its user; `None` is not at all.
    pub confinement: Option<Confinement>,
}

impl SessionRequest {
    /// A pseudo-terminal running `argv`, of `rows` by `columns`.
    pub fn pty<I, S>(argv: I, rows: u32, columns: u32) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        SessionRequest {
            argv: argv.into_iter().map(Into::into).collect(),
            kind: SessionKind::Pty,
            rows: Some(rows),
            columns: Some(columns),
            cwd: None,
            env: BTreeMap::new(),
            run_as: None,
            confinement: None,
        }
    }

    /// The wire's request.
    pub(crate) fn to_wire(&self) -> Result<CreateSessionRequest> {
        Ok(CreateSessionRequest {
            argv: self.argv.clone(),
            columns: self.columns,
            cwd: self.cwd.clone(),
            env: (!self.env.is_empty()).then(|| self.env.clone()),
            kind: self.kind,
            rows: self.rows,
            run_as: self.run_as.as_ref().map(Into::into),
            confinement: confinement_to_wire(self.confinement.as_ref(), self.run_as.as_ref())?,
            output_window: None,
        })
    }
}

/// How an upload opens its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UploadOptions {
    /// How the bytes reach the file; atomic by default, so a failed upload leaves the file as
    /// it was.
    pub commit: TransferCommit,
    /// Whether a missing file is created (the agent's default: yes).
    pub create: Option<bool>,
    /// Whether an in-place upload first cuts the file to nothing (the agent's default: yes).
    pub truncate: Option<bool>,
    /// The permission bits of a file the upload creates.
    pub mode: Option<u32>,
    /// Whether the agent returns the SHA-256 of the bytes.
    pub sha256: bool,
}

impl Default for UploadOptions {
    fn default() -> Self {
        UploadOptions {
            commit: TransferCommit::Atomic,
            create: None,
            truncate: None,
            mode: None,
            sha256: false,
        }
    }
}

impl UploadOptions {
    /// The wire's open of an upload to `path`.
    pub(crate) fn open(&self, path: &str) -> OpenTransferRequest {
        OpenTransferRequest {
            path: path.to_string(),
            direction: TransferDirection::Upload(wire::UploadTransfer {
                commit: self.commit,
                create: self.create,
                truncate: self.truncate,
                mode: self.mode,
            }),
            digest: self.sha256.then_some(TransferDigest::Sha256),
        }
    }
}

/// Which part of a file a download reads, and how far ahead the agent may send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadOptions {
    /// The file offset of the first byte.
    pub offset: u64,
    /// The most bytes to read; `None` reads to the end.
    pub length: Option<u64>,
    /// The bytes the agent may send ahead of the client's credit; at least 1.
    pub window: u64,
    /// Whether the agent returns the SHA-256 of the bytes.
    pub sha256: bool,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        DownloadOptions {
            offset: 0,
            length: None,
            window: 4 << 20,
            sha256: false,
        }
    }
}

impl DownloadOptions {
    /// The wire's open of a download of `path`.
    pub(crate) fn open(&self, path: &str) -> OpenTransferRequest {
        OpenTransferRequest {
            path: path.to_string(),
            direction: TransferDirection::Download(wire::DownloadTransfer {
                offset: (self.offset > 0).then_some(self.offset),
                length: self.length,
                window: self.window,
            }),
            digest: self.sha256.then_some(TransferDigest::Sha256),
        }
    }
}

#[cfg(test)]
#[path = "wire.test.rs"]
mod tests;
