//! The one error of the block bindings.

use std::any::Any;
use std::io;

use agentrun_error::{ErrorExt, InternalCode, StatusCode};
use snafu::{Location, Snafu};

/// A failed or refused kernel call.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum BlockError {
    #[snafu(display("{op} failed"))]
    Io {
        op: &'static str,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("{what} is not supported on this platform"))]
    Unsupported {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the file is not a block device"))]
    NotBlockDevice {
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the device's {field} is {actual}, the descriptor names {expected}"))]
    Mismatch {
        field: &'static str,
        expected: u64,
        actual: u64,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the device is writable; a base must be read-only"))]
    Writable {
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("a copy read {actual} bytes of an extent at {offset}, expected {expected}"))]
    ShortRead {
        offset: u64,
        expected: u64,
        actual: u64,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("the path {path} has no file name or no parent directory"))]
    Path {
        path: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl BlockError {
    /// The OS error number of a failed call, if the failure carries one.
    pub fn raw_os_error(&self) -> Option<i32> {
        match self {
            BlockError::Io { error, .. } => error.raw_os_error(),
            _ => None,
        }
    }

    /// Whether the failure is a full filesystem or quota (`ENOSPC`, `EDQUOT`).
    pub fn is_no_space(&self) -> bool {
        self.raw_os_error().is_some_and(is_no_space)
    }
}

/// Whether `errno` is a full filesystem or quota.
pub(crate) fn is_no_space(errno: i32) -> bool {
    errno == rustix::io::Errno::NOSPC.raw_os_error()
        || errno == rustix::io::Errno::DQUOT.raw_os_error()
}

impl ErrorExt for BlockError {
    fn status_code(&self) -> StatusCode {
        match self {
            BlockError::Io { .. } if self.is_no_space() => {
                StatusCode::Internal(InternalCode::RootFull)
            }
            BlockError::Io { .. } | BlockError::ShortRead { .. } | BlockError::Path { .. } => {
                StatusCode::Internal(InternalCode::BackingFailed)
            }
            BlockError::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
            BlockError::NotBlockDevice { .. }
            | BlockError::Mismatch { .. }
            | BlockError::Writable { .. } => StatusCode::Internal(InternalCode::NotRestorable),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of every call of the crate.
pub type Result<T, E = BlockError> = std::result::Result<T, E>;

/// Converts a rustix error number into an I/O error.
pub(crate) fn os(errno: rustix::io::Errno) -> io::Error {
    io::Error::from(errno)
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
