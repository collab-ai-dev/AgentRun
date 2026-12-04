//! The errors of the transport: an identity that does not load, a listener refused at start, a
//! dial that fails.

use std::any::Any;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_error::{ErrorExt, PublicCode, StatusCode};
use snafu::{Location, Snafu};

/// An error of the internal transport.
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("cannot read {}", path.display()))]
    ReadFile {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the secret file {} is refused: {reason}", path.display()))]
    SecretFile {
        path: PathBuf,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{} is larger than {limit} bytes", path.display()))]
    FileTooLarge {
        path: PathBuf,
        limit: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} holds no PEM {kind}"))]
    Pem {
        what: String,
        kind: &'static str,
        #[snafu(source)]
        error: rustls::pki_types::pem::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} holds no certificate"))]
    NoCertificate {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the CA certificate {index} of {what} is refused"))]
    CaCertificate {
        what: String,
        index: usize,
        #[snafu(source)]
        error: rustls::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot build the {what}"))]
    Config {
        what: &'static str,
        #[snafu(source)]
        error: rustls::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot build the peer certificate verifier"))]
    Verifier {
        #[snafu(source)]
        error: rustls::server::VerifierBuilderError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("an identity loaded from PEM text has no files to reload"))]
    NotReloadable {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "a listener transport is loopback-cleartext, trusted-proxy, permissive or tls, not {value:?}"
    ))]
    InvalidMode {
        value: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{value:?} is not a caller role"))]
    InvalidRole {
        value: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a {mode} listener serves only a loopback address, not {listen}"))]
    NotLoopback {
        mode: &'static str,
        listen: SocketAddr,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a {mode} listener needs the process's TLS identity, and none is named"))]
    NoIdentity {
        mode: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot listen on {listen}"))]
    Bind {
        listen: SocketAddr,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("an internal hop dials https, not {uri}"))]
    NotHttps {
        uri: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{host:?} is not a server name or an address"))]
    ServerName {
        host: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot connect to {host}:{port}"))]
    Connect {
        host: String,
        port: u16,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the {step} with {host}:{port} took longer than {} ms", waited.as_millis()))]
    TimedOut {
        step: &'static str,
        host: String,
        port: u16,
        waited: Duration,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the TLS handshake with {host}:{port} failed"))]
    Handshake {
        host: String,
        port: u16,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{uri:?} is not the origin of a gRPC service"))]
    InvalidOrigin {
        uri: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::SecretFile { .. }
            | Error::FileTooLarge { .. }
            | Error::Pem { .. }
            | Error::NoCertificate { .. }
            | Error::CaCertificate { .. }
            | Error::Config { .. }
            | Error::Verifier { .. }
            | Error::NotReloadable { .. }
            | Error::InvalidMode { .. }
            | Error::InvalidRole { .. }
            | Error::NotLoopback { .. }
            | Error::NoIdentity { .. }
            | Error::NotHttps { .. }
            | Error::ServerName { .. }
            | Error::InvalidOrigin { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
            Error::ReadFile { .. } | Error::Bind { .. } => {
                StatusCode::Public(PublicCode::Internal.answer())
            }
            Error::Connect { .. } | Error::TimedOut { .. } | Error::Handshake { .. } => {
                StatusCode::Public(PublicCode::OwnerUnavailable.answer())
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
