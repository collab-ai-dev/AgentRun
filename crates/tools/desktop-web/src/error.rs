//! Why the browser client refuses a step.

use std::any::Any;

use agentrun_error::{ErrorExt, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

use crate::client::Phase;

/// Why the browser client refused a step.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("the launch data or a frame is invalid"))]
    Protocol {
        source: agentrun_desktop_protocol::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the page's origin {origin:?} is not one the gateway serves: {reason}"))]
    Origin {
        origin: String,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the connect ticket expired at {expires_at}; it is {now}"))]
    Expired {
        expires_at: i64,
        now: i64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{step} cannot happen while the session is {phase:?}"))]
    Phase {
        step: &'static str,
        phase: Phase,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("an RDP message of {bytes} bytes is over the socket's bound of {limit}"))]
    MessageTooLarge {
        bytes: usize,
        limit: usize,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Protocol { source, .. } => source.status_code(),
            Error::Expired { .. } => StatusCode::Public(PublicCode::Unauthenticated.answer()),
            Error::Origin { .. } | Error::Phase { .. } | Error::MessageTooLarge { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The crate's result.
pub type Result<T, E = Error> = std::result::Result<T, E>;
