//! The error of the disk files and the engine: a failed call, a refused file or request, a
//! refused update.

use std::any::Any;
use std::io;
use std::path::PathBuf;

use agentrun_block_sys::BlockError;
use agentrun_error::{ErrorExt, InternalCode, StatusCode};
use snafu::{Location, Snafu};

use crate::error::FormatError;

/// A failure of the engine or of an operation on a delta file. A guest request that fails with
/// any of them is answered `VIRTIO_BLK_S_IOERR`.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum EngineError {
    #[snafu(display("{op} failed"))]
    Io {
        op: &'static str,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("{op} of {path:?} failed"))]
    PathIo {
        op: &'static str,
        path: PathBuf,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("{op} transferred {actual} of {expected} bytes"))]
    Short {
        op: &'static str,
        expected: u64,
        actual: u64,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the file breaks its format"))]
    Format {
        source: FormatError,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("a kernel call of the block bindings failed"))]
    Block {
        source: BlockError,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("{path:?} is locked by another writer"))]
    Locked {
        path: PathBuf,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the request is refused: {reason}"))]
    Request {
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the file is refused: {reason}"))]
    File {
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the file system of {dir:?} cannot hold deltas: {reason}"))]
    FileSystem {
        dir: PathBuf,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the chain index is refused: {reason}"))]
    Index {
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the engine is fatal: a sync failed, and every request fails"))]
    Fatal {
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the writer is sealed: it takes no change"))]
    Sealed {
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the chain holds {sealed} sealed deltas: one more passes the depth limit"))]
    ChainFull {
        sealed: usize,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the drive update is refused: {reason}"))]
    Update {
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
}

impl EngineError {
    /// The OS error number of a failed call, if the failure carries one.
    pub fn raw_os_error(&self) -> Option<i32> {
        match self {
            EngineError::Io { error, .. } | EngineError::PathIo { error, .. } => {
                error.raw_os_error()
            }
            EngineError::Block { source, .. } => source.raw_os_error(),
            _ => None,
        }
    }

    /// Whether the failure is a full filesystem or quota (`ENOSPC`, `EDQUOT`).
    pub fn is_no_space(&self) -> bool {
        self.raw_os_error().is_some_and(|errno| {
            errno == rustix::io::Errno::NOSPC.raw_os_error()
                || errno == rustix::io::Errno::DQUOT.raw_os_error()
        })
    }
}

impl ErrorExt for EngineError {
    fn status_code(&self) -> StatusCode {
        match self {
            EngineError::Format { source, .. } => source.status_code(),
            EngineError::Block { source, .. } => source.status_code(),
            _ if self.is_no_space() => StatusCode::Internal(InternalCode::RootFull),
            EngineError::Io { .. } | EngineError::PathIo { .. } | EngineError::Short { .. } => {
                StatusCode::Internal(InternalCode::BackingFailed)
            }
            EngineError::File { .. } | EngineError::Index { .. } => {
                StatusCode::Internal(InternalCode::NotRestorable)
            }
            EngineError::Locked { .. }
            | EngineError::Sealed { .. }
            | EngineError::Update { .. } => StatusCode::Internal(InternalCode::Conflict),
            EngineError::Request { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
            EngineError::FileSystem { .. } => StatusCode::Internal(InternalCode::Unsupported),
            EngineError::Fatal { .. } => StatusCode::Internal(InternalCode::VmmFailed),
            EngineError::ChainFull { .. } => StatusCode::Internal(InternalCode::ChainFull),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of the engine and of the delta file operations.
pub type Result<T, E = EngineError> = std::result::Result<T, E>;
