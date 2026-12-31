//! The errors of the node's host networking.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why a network decision, a kernel change or a channel exchange failed.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum NetError {
    #[snafu(display("the network setting is invalid: {reason}"))]
    InvalidSetting {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the name is invalid: {reason}"))]
    InvalidName {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the node's marks are spent in epoch {epoch}"))]
    MarksSpent {
        epoch: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the network epoch {epoch} is retiring"))]
    EpochRetiring {
        epoch: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the mark claim is refused: {reason}"))]
    ClaimRefused {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the transit pools hold no free generation"))]
    PoolSpent {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the admission cannot move from {from} to {to}"))]
    Phase {
        from: &'static str,
        to: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot read {path}"))]
    ReadFile {
        path: String,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the policy is refused"))]
    Policy {
        source: agentrun_network_policy::PolicyError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the nf_tables transaction cannot be encoded: {reason}"))]
    Encode {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the kernel refused {what} with errno {errno}"))]
    Kernel {
        what: &'static str,
        errno: i32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the kernel's answer is malformed: {reason}"))]
    Reply {
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the kernel did not answer {what} in time"))]
    Unanswered {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} failed"))]
    System {
        what: &'static str,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the kernel setting {path} did not take {value}"))]
    Setting {
        path: String,
        value: String,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("an rtnetlink request failed"))]
    Rtnl {
        source: agentrun_rtnl::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the network channel broke its rules: {reason}"))]
    Channel {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the network channel's frame is refused"))]
    Frame {
        source: agentrun_node_channel::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the peer's uid {uid} is not allowed on the network channel"))]
    PeerRefused {
        uid: u32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("this system has no {what}"))]
    Unsupported {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
}

impl NetError {
    /// The kernel's errno where the kernel refused a request.
    pub fn errno(&self) -> Option<i32> {
        match self {
            NetError::Kernel { errno, .. } => Some(*errno),
            _ => None,
        }
    }

    /// The errno of whatever call failed: of a request the kernel refused, or of the system.
    pub fn os_error(&self) -> Option<i32> {
        match self {
            NetError::Kernel { errno, .. } => Some(*errno),
            NetError::System { error, .. } => error.raw_os_error(),
            NetError::Rtnl {
                source: agentrun_rtnl::Error::Kernel { errno, .. },
                ..
            } => Some(*errno),
            _ => None,
        }
    }
}

impl ErrorExt for NetError {
    fn status_code(&self) -> StatusCode {
        use NetError as E;
        match self {
            E::InvalidSetting { .. } | E::InvalidName { .. } | E::ClaimRefused { .. } => {
                StatusCode::Internal(InternalCode::InvalidRequest)
            }
            E::Policy { source, .. } => source.status_code(),
            E::Frame { source, .. } => source.status_code(),
            E::Rtnl { source, .. } => source.status_code(),
            E::PoolSpent { .. } => StatusCode::Internal(InternalCode::CapacityUnavailable),
            E::Unsupported { .. } => StatusCode::Internal(InternalCode::Unsupported),
            E::Channel { .. } | E::PeerRefused { .. } => {
                StatusCode::Internal(InternalCode::WireMismatch)
            }
            E::MarksSpent { .. }
            | E::EpochRetiring { .. }
            | E::Phase { .. }
            | E::ReadFile { .. }
            | E::Encode { .. }
            | E::Kernel { .. }
            | E::Reply { .. }
            | E::Unanswered { .. }
            | E::System { .. }
            | E::Setting { .. } => StatusCode::Internal(InternalCode::NetworkUnavailable),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = NetError> = std::result::Result<T, E>;
