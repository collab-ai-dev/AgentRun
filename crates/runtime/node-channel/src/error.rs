//! The node channel's error.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why a frame or a peer's message is refused.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("a frame of {length} bytes is over the bound of {max}"))]
    FrameLength {
        length: u64,
        max: u32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a frame does not decode as the channel's message"))]
    Decode {
        #[snafu(source)]
        error: prost::DecodeError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the message carries no channel version"))]
    NoVersion {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the peer speaks major {peer}; this end speaks major {ours}"))]
    OtherMajor {
        ours: u32,
        peer: u32,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::FrameLength { .. } | Error::Decode { .. } | Error::NoVersion { .. } => {
                StatusCode::Internal(InternalCode::InvalidRequest)
            }
            Error::OtherMajor { .. } => StatusCode::Internal(InternalCode::WireMismatch),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
