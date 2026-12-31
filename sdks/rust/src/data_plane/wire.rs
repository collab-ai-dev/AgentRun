//! The client's side of the guest wire: the requests a data-plane client builds, turned into the
//! wire crate's operations, and the frames it reads.
//!
//! Every frame, operation payload and answer is the wire crate's: the handshake, the request
//! envelope, the refusal and keepalive frames, the framing and the canonical JSON. What this
//! module adds is the client's own inputs ([`ExecRequest`], [`SessionRequest`], [`RunAs`] and the
//! transfer options), which carry no wire encoding of their own. Stream bytes (process input and
//! output, file bytes and credit) travel in the envelope's protobuf variants, never in JSON.

use std::collections::BTreeMap;

use agentrun_guest_wire::agent::v1::{
    self as envelope, GuestEnvelope, HostEnvelope, guest_envelope, host_envelope,
};
use agentrun_guest_wire::operations::{
    self as wire, CreateSessionRequest, GuestFrame, OpenTransferRequest, RunAsRoot, RunAsUser,
    TransferDigest, TransferDirection,
};
use agentrun_guest_wire::{decode_control_json, encode_host};
use prost::Message;
use snafu::ResultExt;

pub use agentrun_guest_wire::operations::{
    CreateSessionResponse as SessionCreated, ExecAccepted, ExecResult, FileKind,
    FileStatResponse as FileStat, HttpLivenessProbe, Liveness, LivenessProbe, OutputStream,
    RestartPolicy, SessionExitFrame as SessionExit, SessionKind, Supervision, TcpLivenessProbe,
    TransferCommit, TransferResult,
};

use crate::error::{InvalidArgumentSnafu, Result, WireSnafu};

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

/// A command to run in the guest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecRequest {
    /// The program and its arguments; at least one element.
    pub argv: Vec<String>,
    pub cwd: Option<String>,
    pub env: BTreeMap<String, String>,
    pub run_as: Option<RunAs>,
    /// Makes the execution the sandbox's one running command of this name (1 to 128
    /// characters): while it runs, an execute naming it starts nothing and answers it.
    pub name: Option<String>,
    /// The process's OOM score adjustment, -1000 to 1000.
    pub oom_score_adj: Option<i64>,
    /// What the agent does with the named execution for as long as the guest runs: it checks
    /// its liveness and starts it again when it ends, as the restart policy says. A supervision
    /// needs a name.
    pub supervision: Option<Supervision>,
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
            confinement: None,
            name: self.name.clone(),
            supervision: self.supervision.clone(),
            oom_score_adj,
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
        }
    }

    /// The wire's request.
    pub(crate) fn to_wire(&self) -> CreateSessionRequest {
        CreateSessionRequest {
            argv: self.argv.clone(),
            columns: self.columns,
            cwd: self.cwd.clone(),
            env: (!self.env.is_empty()).then(|| self.env.clone()),
            kind: self.kind,
            rows: self.rows,
            run_as: self.run_as.as_ref().map(Into::into),
            confinement: None,
        }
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

/// The output stream a protobuf output frame names.
pub(crate) fn output_stream(stream: i32) -> Option<OutputStream> {
    match envelope::OutputStream::try_from(stream).ok()? {
        envelope::OutputStream::Stdout => Some(OutputStream::Stdout),
        envelope::OutputStream::Stderr => Some(OutputStream::Stderr),
        envelope::OutputStream::Pty => Some(OutputStream::Pty),
        envelope::OutputStream::Unspecified => None,
    }
}

/// One frame from the agent.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Incoming {
    Control(Box<GuestFrame>),
    Output(guest_envelope::Payload),
}

/// Decodes a frame's payload from the agent; a control frame is checked against the operation
/// schema.
pub(crate) fn decode(payload: &[u8]) -> Result<Incoming, DecodeError> {
    let envelope = GuestEnvelope::decode(payload).map_err(|_| DecodeError::Envelope)?;
    match envelope.payload {
        Some(guest_envelope::Payload::ControlJson(json)) => decode_control_json(&json)
            .map(|frame| Incoming::Control(Box::new(frame)))
            .map_err(|error| DecodeError::Control(error.to_string())),
        Some(other) => Ok(Incoming::Output(other)),
        None => Err(DecodeError::Empty),
    }
}

/// Why a frame from the agent does not decode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DecodeError {
    Envelope,
    Empty,
    Control(String),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::Envelope => f.write_str("a frame's payload is not an envelope"),
            DecodeError::Empty => f.write_str("an envelope carries nothing"),
            DecodeError::Control(reason) => write!(f, "a control frame does not decode: {reason}"),
        }
    }
}

/// One whole frame carrying a protobuf variant: the length, then the envelope.
pub(crate) fn encode_binary(payload: host_envelope::Payload) -> Result<Vec<u8>> {
    encode_host(&HostEnvelope {
        payload: Some(payload),
    })
    .context(WireSnafu)
}

#[cfg(test)]
#[path = "wire.test.rs"]
mod tests;
