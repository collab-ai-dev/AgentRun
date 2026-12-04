//! Why a desktop frame does not decode or encode.

use std::any::Any;

use agentrun_error::{ErrorExt, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why a desktop frame was refused. Every refusal is the sender's fault: a frame that breaks the
/// contract or its bounds.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("{what} is {actual} bytes, over its bound of {limit}"))]
    TooLarge {
        what: &'static str,
        limit: usize,
        actual: usize,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} is not valid JSON of its type"))]
    Json {
        what: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} breaks a bound: {reason}"))]
    OutOfBounds {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} is malformed: {reason}"))]
    Malformed {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} carries {field}, which it must not"))]
    ForbiddenField {
        what: &'static str,
        field: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} lacks {field}"))]
    MissingField {
        what: &'static str,
        field: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the RDCleanPath version is {version}, not version 1"))]
    Version {
        version: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the answer does not fit the request: {reason}"))]
    AnswerMismatch {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        StatusCode::Public(PublicCode::InvalidRequest.answer())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The crate's result.
pub type Result<T, E = Error> = std::result::Result<T, E>;
