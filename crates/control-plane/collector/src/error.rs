//! The collector's errors: a call to the control store or a node that failed, and what ends a
//! round or a start.

use std::any::Any;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_error::{
    ErrorExt, InternalCode, PublicAnswer, PublicCode, StatusCode, stack_trace_debug,
};
use agentrun_internal_api::boundary::DecodeError;
use snafu::{Location, Snafu};

/// A call to the control store or to a node that did not answer what it asked.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum CallError {
    #[snafu(display("{what}: {url:?} is not an http or https URL"))]
    Url {
        what: &'static str,
        url: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}: an https peer needs a transport identity ([tls])"))]
    NoIdentity {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}: the request body does not encode"))]
    Encode {
        what: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}: the request is not valid HTTP"))]
    Request {
        what: &'static str,
        #[snafu(source)]
        error: http::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} was not answered"))]
    Send {
        what: &'static str,
        #[snafu(source)]
        error: hyper_util::client::legacy::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} was not answered within {waited:?}"))]
    TimedOut {
        what: &'static str,
        waited: Duration,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}: the answer's body could not be read"))]
    ReadBody {
        what: &'static str,
        #[snafu(source)]
        error: Box<dyn std::error::Error + Send + Sync>,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} was refused ({status} {code}): {message}"))]
    Refused {
        what: &'static str,
        status: u16,
        code: String,
        message: String,
        retryable: bool,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} answered {status} without an error body"))]
    Status {
        what: &'static str,
        status: u16,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}: no control token is held for node {node}"))]
    NoToken {
        what: &'static str,
        node: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}: the answer does not decode"))]
    Decode {
        what: &'static str,
        source: DecodeError,
        #[snafu(implicit)]
        location: Location,
    },
}

impl CallError {
    /// A refusal with an internal code, as the store or a node answers one.
    pub fn refused(
        what: &'static str,
        status: u16,
        code: &str,
        message: &str,
        retryable: bool,
    ) -> Self {
        RefusedSnafu {
            what,
            status,
            code,
            message,
            retryable,
        }
        .build()
    }

    /// A call that got no answer within `waited`.
    pub fn timed_out(what: &'static str, waited: Duration) -> Self {
        TimedOutSnafu { what, waited }.build()
    }

    /// The internal code of a refusal; `None` for a call that got no decoded refusal.
    pub fn refusal_code(&self) -> Option<&str> {
        match self {
            CallError::Refused { code, .. } => Some(code),
            _ => None,
        }
    }
}

impl ErrorExt for CallError {
    fn status_code(&self) -> StatusCode {
        match self {
            CallError::Refused {
                code, retryable, ..
            } => {
                if let Ok(code) = code.parse::<InternalCode>() {
                    StatusCode::Internal(code)
                } else if let Ok(code) = code.parse::<PublicCode>() {
                    StatusCode::Public(PublicAnswer {
                        retryable: *retryable,
                        ..code.answer()
                    })
                } else if *retryable {
                    StatusCode::Public(PublicAnswer::DEPENDENCY_AWAY)
                } else {
                    StatusCode::Public(PublicCode::Internal.answer())
                }
            }
            CallError::Send { .. }
            | CallError::TimedOut { .. }
            | CallError::ReadBody { .. }
            | CallError::Status { .. } => StatusCode::Public(PublicAnswer::DEPENDENCY_AWAY),
            CallError::Url { .. }
            | CallError::NoIdentity { .. }
            | CallError::NoToken { .. }
            | CallError::Encode { .. }
            | CallError::Request { .. }
            | CallError::Decode { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// What stops a start of the collector or one of its rounds.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum CollectorError {
    #[snafu(display("cannot read the configuration {}", path.display()))]
    ReadConfig {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the configuration {} does not parse", path.display()))]
    ParseConfig {
        path: PathBuf,
        #[snafu(source)]
        error: toml::de::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the configuration is refused: {reason}"))]
    InvalidConfig {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the transport identity does not load"))]
    Identity {
        source: agentrun_tls::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the origin cannot be used"))]
    Origin {
        source: agentrun_origin::OriginError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the origin listed {key} behind the key before it: a listing out of order says nothing of what is not there"
    ))]
    OutOfOrder {
        key: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the origin lists no copy and the store knows of some: this is another bucket or prefix, or all of it is gone"
    ))]
    EmptyOrigin {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the store call {step} failed"))]
    Store {
        step: &'static str,
        source: CallError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the tenure of {origin} passed to {holder} at fence {fence}"))]
    TenureLost {
        origin: String,
        holder: String,
        fence: u64,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for CollectorError {
    fn status_code(&self) -> StatusCode {
        match self {
            CollectorError::Identity { source, .. } => source.status_code(),
            CollectorError::Origin { source, .. } => source.status_code(),
            CollectorError::Store { source, .. } => source.status_code(),
            CollectorError::TenureLost { .. } => StatusCode::Internal(InternalCode::Conflict),
            CollectorError::OutOfOrder { .. } | CollectorError::EmptyOrigin { .. } => {
                StatusCode::Internal(InternalCode::RemoteUnavailable)
            }
            CollectorError::ReadConfig { .. }
            | CollectorError::ParseConfig { .. }
            | CollectorError::InvalidConfig { .. } => {
                StatusCode::Internal(InternalCode::InvalidRequest)
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
