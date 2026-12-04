//! Why a frame was refused, or a client's exchange failed.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// A refused frame or a failed exchange on the control channel.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("a control frame of {length} bytes is above the bound of {bound}"))]
    FrameTooLarge {
        length: u32,
        bound: u32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a control frame is truncated"))]
    Truncated {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a control frame has an unknown kind {kind}"))]
    UnknownKind {
        kind: u8,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a metric sample has an unknown kind {kind}"))]
    UnknownMetricKind {
        kind: u8,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("an end for memory has an unknown cause {cause}"))]
    UnknownCause {
        cause: u8,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a count of {count} is above the {left} bytes left in the frame"))]
    CountTooLarge {
        count: u32,
        left: usize,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{count} descriptors are more than one message carries"))]
    TooManyDescriptors {
        count: usize,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the sentry speaks control version {version}"))]
    Version {
        version: u32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the sentry answered a reply of kind {kind} where another was due"))]
    Unexpected {
        kind: u8,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the sentry closed the control connection"))]
    Closed {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} is no ELF64 x86_64 file the dump reads: {why}"))]
    Elf {
        what: String,
        why: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the symbol file's build ID {found} is not the sentry's {expected}"))]
    SymbolsBuildId {
        found: String,
        expected: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the dump cannot read {path}"))]
    DumpRead {
        path: String,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the dump cannot be written"))]
    DumpWrite {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("process {pid} maps no image of its executable {exe}"))]
    NoImage {
        pid: i32,
        exe: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("unsupported: {what}"))]
    Unsupported {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the control connection failed"))]
    Io {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Closed { .. } | Error::Io { .. } => {
                StatusCode::Internal(InternalCode::GuestNotReady)
            }
            Error::TooManyDescriptors { .. }
            | Error::Elf { .. }
            | Error::SymbolsBuildId { .. }
            | Error::DumpRead { .. }
            | Error::DumpWrite { .. }
            | Error::NoImage { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
            Error::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
            _ => StatusCode::Internal(InternalCode::WireMismatch),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
