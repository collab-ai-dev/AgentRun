//! The guest wire's error.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why a frame, a line or an argument of the guest wire is refused.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("a frame payload of {length} bytes is outside 1 byte to {max} bytes"))]
    FrameLength {
        length: u64,
        max: u32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot read a frame"))]
    ReadFrame {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the bytes are not exactly one frame"))]
    FrameBounds {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the frame's payload is not an envelope"))]
    Envelope {
        #[snafu(source)]
        error: prost::DecodeError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the envelope carries a stream's bytes, not a control frame"))]
    NotControl {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the control frame does not match its schema"))]
    Control {
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the control frame breaks the operation schema at {at}: {rule}"))]
    Schema {
        at: String,
        rule: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the operation schema has no definition {name}"))]
    NoSchema {
        name: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a control frame holds a value canonical JSON cannot carry"))]
    NotCanonical {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the peer speaks wire {peer}; this end speaks wire {ours}"))]
    WireMismatch {
        ours: String,
        peer: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} needs wire {needs}; the connection speaks wire {spoken}"))]
    WireTooOld {
        what: String,
        needs: String,
        spoken: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the kernel argument {argument} is refused: {reason}"))]
    BootArgument {
        argument: String,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the line {line:?} is refused: {reason}"))]
    Line {
        line: String,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the tools image's manifest is refused at {key}: {reason}"))]
    Attestation {
        key: String,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::WireMismatch { .. } => StatusCode::Internal(InternalCode::WireMismatch),
            Error::WireTooOld { .. } => StatusCode::Internal(InternalCode::Unsupported),
            Error::NoSchema { .. } => StatusCode::Internal(InternalCode::Unsupported),
            _ => StatusCode::Internal(InternalCode::InvalidRequest),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
