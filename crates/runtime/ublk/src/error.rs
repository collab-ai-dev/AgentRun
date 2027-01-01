//! The errors of the devices.

use std::any::Any;
use std::io;
use std::time::Duration;

use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// A failed or refused device step.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum UblkError {
    #[snafu(display("{what} is not supported here"))]
    Unsupported {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the device settings are refused: {reason}"))]
    Settings {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{op} of device {dev_id} answered errno {errno}"))]
    Command {
        op: &'static str,
        dev_id: u32,
        errno: i32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{op} of device {dev_id} was answered, and the driver did not take {what}"))]
    NotTaken {
        op: &'static str,
        dev_id: u32,
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{op} failed"))]
    Io {
        op: String,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "device {dev_id} has {actual}, its recovery needs the shape it was created with ({expected})"
    ))]
    ShapeMismatch {
        dev_id: u32,
        expected: String,
        actual: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("device {dev_id} stayed in state {state} for {waited:?}"))]
    NotQuiesced {
        dev_id: u32,
        state: u16,
        waited: Duration,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the recovery of device {dev_id} cannot be recorded, and is not begun: {reason}"
    ))]
    NotBegun {
        dev_id: u32,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("device {dev_id}'s node {path} is missing after its start"))]
    NodeMissing {
        dev_id: u32,
        path: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the device mark is refused: {reason}"))]
    Mark {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the control thread is gone"))]
    ControlGone {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a read handed off ended unanswered"))]
    Abandoned {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("an open device does not tell which disk it is"))]
    Block {
        source: agentrun_block_sys::BlockError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the host holds {count} of its {limit} ublk devices"))]
    NoRoom {
        count: u32,
        limit: u32,
        #[snafu(implicit)]
        location: Location,
    },
}

impl UblkError {
    /// The recovery of device `dev_id` that is not begun, because it cannot be recorded.
    pub fn not_begun(dev_id: u32, reason: impl Into<String>) -> Self {
        NotBegunSnafu {
            dev_id,
            reason: reason.into(),
        }
        .build()
    }

    /// The errno a failed command answered, if this is one.
    pub fn errno(&self) -> Option<i32> {
        match self {
            UblkError::Command { errno, .. } => Some(*errno),
            UblkError::Io { error, .. } => error.raw_os_error(),
            _ => None,
        }
    }
}

impl ErrorExt for UblkError {
    fn status_code(&self) -> StatusCode {
        match self {
            UblkError::Block { source, .. } => source.status_code(),
            UblkError::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
            UblkError::Settings { .. } => StatusCode::Public(PublicCode::Internal.answer()),
            UblkError::NoRoom { .. } => StatusCode::Internal(InternalCode::CapacityUnavailable),
            UblkError::NodeMissing { .. } => StatusCode::Internal(InternalCode::StartFailed),
            UblkError::Command { .. }
            | UblkError::NotTaken { .. }
            | UblkError::Io { .. }
            | UblkError::ShapeMismatch { .. }
            | UblkError::NotQuiesced { .. }
            | UblkError::NotBegun { .. }
            | UblkError::Mark { .. }
            | UblkError::Abandoned { .. }
            | UblkError::ControlGone { .. } => StatusCode::Internal(InternalCode::BackingFailed),
        }
    }

    fn is_retryable(&self) -> bool {
        matches!(self, UblkError::NoRoom { .. })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of the devices.
pub type Result<T, E = UblkError> = std::result::Result<T, E>;

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
