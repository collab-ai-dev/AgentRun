//! The errors of the process edge: a refused log style, a logger already installed, a metrics
//! listener that cannot serve.

use std::any::Any;
use std::path::PathBuf;

use agentrun_error::{ErrorExt, PublicCode, StatusCode};
use snafu::{Location, Snafu};

/// An error of the telemetry a process starts with.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("cannot open the audit file {}", path.display()))]
    AuditFile {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{variable} names an empty log filter"))]
    EmptyFilter {
        variable: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{variable} names an invalid log filter {value:?}"))]
    InvalidFilter {
        variable: &'static str,
        value: String,
        #[snafu(source)]
        error: tracing_subscriber::filter::ParseError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{variable} is not Unicode text"))]
    NotUnicode {
        variable: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "{variable} is {value:?}; it takes 1, true, yes or on, or 0, false, no or off"
    ))]
    InvalidSwitch {
        variable: &'static str,
        value: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{variable} is {value:?}; it takes compact, json or pretty"))]
    InvalidFormat {
        variable: &'static str,
        value: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a log subscriber is already installed in this process"))]
    AlreadyInitialized {
        #[snafu(source)]
        error: tracing::subscriber::SetGlobalDefaultError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot start the log writer thread"))]
    SpawnWriter {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot listen for metrics on {address}"))]
    Bind {
        address: String,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the metrics listener on {listen} is refused: {reason}"))]
    Access {
        listen: std::net::SocketAddr,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the scraper's token file is refused"))]
    TokenFile {
        source: agentrun_secret_file::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{} holds {found} tokens, not 1 to {most}", path.display()))]
    TokenList {
        path: PathBuf,
        found: usize,
        most: usize,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot remove the stale metrics socket {}", path.display()))]
    RemoveStaleSocket {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{} is not a socket; the metrics listener does not replace it", path.display()))]
    NotASocket {
        path: PathBuf,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot make the metrics socket {} private", path.display()))]
    SocketPermissions {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the metrics export is refused"))]
    ExportSettings {
        source: agentrun_metrics::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::AuditFile { .. }
            | Error::EmptyFilter { .. }
            | Error::InvalidFilter { .. }
            | Error::NotUnicode { .. }
            | Error::InvalidSwitch { .. }
            | Error::InvalidFormat { .. }
            | Error::Access { .. }
            | Error::TokenList { .. }
            | Error::NotASocket { .. } => StatusCode::Public(PublicCode::InvalidRequest.answer()),
            Error::AlreadyInitialized { .. }
            | Error::SpawnWriter { .. }
            | Error::Bind { .. }
            | Error::RemoveStaleSocket { .. }
            | Error::SocketPermissions { .. } => StatusCode::Public(PublicCode::Internal.answer()),
            Error::ExportSettings { source, .. } => source.status_code(),
            Error::TokenFile { source, .. } => source.status_code(),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
