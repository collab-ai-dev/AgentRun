//! An egress worker's error: what stops it serving an admission, its channel, its audit or an
//! export. A refused flow is never one: it is a [`crate::Refusal`], counted and audited.

use std::any::Any;
use std::io;
use std::path::PathBuf;

use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why an egress worker cannot serve something.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum EgressError {
    #[snafu(display("cannot read {}", path.display()))]
    Read {
        path: PathBuf,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot write {}", path.display()))]
    Write {
        path: PathBuf,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the worker settings are invalid: {reason}"))]
    Settings {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the worker settings do not parse"))]
    SettingsJson {
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the group record is invalid: {reason}"))]
    GroupRecord {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot {what} on the network channel"))]
    ChannelIo {
        what: &'static str,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the network channel refused a frame"))]
    ChannelFrame {
        source: agentrun_node_channel::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the network channel's peer broke a rule: {reason}"))]
    ChannelRule {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot {what}"))]
    Socket {
        what: &'static str,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("an admission is refused: {reason}"))]
    AdmitRefused {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("this platform cannot {what}"))]
    Unsupported {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("an export image is unreadable: {reason}"))]
    Image {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for EgressError {
    fn status_code(&self) -> StatusCode {
        match self {
            EgressError::ChannelFrame { source, .. } => source.status_code(),
            EgressError::ChannelRule { .. } => StatusCode::Internal(InternalCode::WireMismatch),
            EgressError::Settings { .. }
            | EgressError::SettingsJson { .. }
            | EgressError::GroupRecord { .. } => StatusCode::Internal(InternalCode::InvalidRequest),
            EgressError::Unsupported { .. } => {
                StatusCode::Public(PublicCode::UnsupportedCombination.answer())
            }
            EgressError::Read { .. }
            | EgressError::Write { .. }
            | EgressError::ChannelIo { .. }
            | EgressError::Socket { .. }
            | EgressError::AdmitRefused { .. }
            | EgressError::Image { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The crate's result.
pub type Result<T, E = EgressError> = std::result::Result<T, E>;
