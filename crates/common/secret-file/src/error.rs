//! Why a file is not read, or not installed. The path is named, and never what the file holds.

use std::any::Any;
use std::path::PathBuf;

use agentrun_error::{ErrorExt, PublicCode, StatusCode};
use snafu::{Location, Snafu};

/// A file that is not read or not installed.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("cannot read {}", path.display()))]
    Read {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the secret file {} is refused: {reason}", path.display()))]
    Refused {
        path: PathBuf,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{} is larger than {limit} bytes", path.display()))]
    TooLarge {
        path: PathBuf,
        limit: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{reason}"))]
    Token {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot write {}", path.display()))]
    Write {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        StatusCode::Public(match self {
            Error::Refused { .. } | Error::TooLarge { .. } | Error::Token { .. } => {
                PublicCode::InvalidRequest.answer()
            }
            Error::Read { .. } | Error::Write { .. } => PublicCode::Internal.answer(),
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
