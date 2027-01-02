//! The guest agent's protocol engine, for every Unix guest: the wire server and its state
//! without the system's own I/O.
//!
//! - [`Agent`]: the state every connection shares and the start of each connection: the
//!   handshake and the restore seed, admission and dispatch by request class, idempotency,
//!   keepalive, processes and their streams by offset, and transfers under credit.
//! - [`GuestPlatform`]: what a guest system gives the core: processes, files, the seed's system
//!   calls, the readiness evidence and the operations that are its own.
//! - [`Forwarder`]: the port-forward line protocol.
//! - [`Rest`]: the rest of the SDK daemon while no forward reaches it.
//! - [`files`]: the file operations a Unix platform shares.
//! - [`sentries`]: the guest's sentries as diagnostics read them: the agent's own sentry through
//!   its connection and log ring, the OCI runtime's through their index; logs past a cursor,
//!   metrics, checks and dumps.
//!
//! The core is platform-independent and runs over any byte transport, so every exchange is
//! tested over in-memory pipes.

#![forbid(unsafe_code)]

mod agent;
mod connection;
mod error;
#[cfg(unix)]
pub mod files;
mod forward;
mod frames;
mod holds;
mod hooks;
mod operations;
mod platform;
mod process;
mod rest;
mod room;
pub mod sentries;
mod supervise;
mod tally;
mod transfer;
mod watch;
mod writer;

pub use agent::{Agent, ConnectionSlot, KEEPALIVE_AFTER};
pub use connection::RESERVED_ENV_PREFIX;
pub use error::{
    Error, conflict, exhausted, indeterminate, internal, invalid, not_found, refusal, unsupported,
};
pub use forward::{
    ForwardTimings, Forwarder, WAITING_FORWARDS, connect_loopback, dial, loopback_host,
    read_prelude,
};
pub use holds::{CheckHolds, HoldCount, unheld};
pub use operations::APPLICATION_NAME;
pub use platform::{
    BoxFuture, DownloadSource, ExitInfo, FileChange, FileWatcher, GuestPlatform, LaunchKind,
    LaunchSpec, PlatformOperation, ProcessControl, ProcessInput, ProcessOutput, ReadyEvidence,
    Signal, SpawnError, SpawnedProcess, UploadOpen, UploadSink, WholeTree,
};
pub use rest::{DaemonGroup, REST_AFTER, Rest, Talk};
pub use room::WriteTries;
pub use supervise::{SUPERVISED_MOST, SupervisionTimings};
pub use tally::Tally;
pub use writer::AnswerData;
