//! The errors of the mount plane. Each refusal names what the design calls it: a field rule is
//! `invalid_request`, valid values that cannot go together `unsupported_combination`, a capture
//! the live mounts forbid `not_capturable`, a provider without room `infeasible`, a device mount
//! before reconciliation `mounts_unreconciled`. A failure says whose it is: the request's, which
//! fails on every node; nobody's, where another node may serve the mount; or the host's.

use std::any::Any;
use std::time::Duration;

use agentrun_domain::DomainError;
use agentrun_error::{
    BoxError, Condition, ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug,
};
use agentrun_vmm_driver::DriverError;
use agentrun_vmm_ir::VmmIrError;
use snafu::{Location, Snafu};

use crate::capture::NotCapturable;

/// How long a create refused as `mounts_unreconciled` waits before it asks again.
pub const UNRECONCILED_RETRY_AFTER: Duration = Duration::from_secs(1);

/// What is wrong with a credential file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CredentialFault {
    /// The node has no credentials directory.
    NoDirectory,
    /// No file at the reference.
    Missing,
    /// Not a plain file (a link, a directory, a device).
    NotPlainFile,
    /// Owned by another user than the node's.
    NotTheNodes,
    /// Readable or writable by the group or the world.
    OpenToOthers,
    /// The file could not be read.
    Unreadable,
}

impl CredentialFault {
    /// The fault's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            CredentialFault::NoDirectory => "the node has no credentials directory",
            CredentialFault::Missing => "no credential file",
            CredentialFault::NotPlainFile => "not a plain file",
            CredentialFault::NotTheNodes => "not owned by the node's user",
            CredentialFault::OpenToOthers => "readable or writable by the group or the world",
            CredentialFault::Unreadable => "the file cannot be read",
        }
    }
}

/// Whose a provider's failure is, read from its error's code and never from its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProviderFault {
    /// The request's: it fails on every node.
    Request,
    /// Nobody's: this node cannot serve the mount, and another one may.
    Node,
    /// The host's, and whatever an error does not say.
    Host,
}

impl ProviderFault {
    /// The fault an error's code tells.
    pub(crate) fn of(error: &BoxError) -> ProviderFault {
        match error.status_code() {
            StatusCode::Internal(InternalCode::InvalidRequest | InternalCode::Unsupported) => {
                ProviderFault::Request
            }
            StatusCode::Public(answer)
                if matches!(
                    answer.code,
                    PublicCode::InvalidRequest | PublicCode::UnsupportedCombination
                ) =>
            {
                ProviderFault::Request
            }
            StatusCode::Internal(InternalCode::NodeInfeasible) => ProviderFault::Node,
            _ => ProviderFault::Host,
        }
    }
}

/// An error of the mount plane.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum MountError {
    /// A value breaks a field rule.
    #[snafu(display("invalid {what}: {reason}"))]
    Invalid {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// Valid values that cannot go together, or a mount the backend or the start does not take.
    #[snafu(display("unsupported {what}: {reason}"))]
    Unsupported {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A value of the shared vocabulary does not hold.
    #[snafu(display("invalid {what}"))]
    Domain {
        what: &'static str,
        source: DomainError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A value of the VM description does not hold.
    #[snafu(display("invalid {what}"))]
    Description {
        what: &'static str,
        source: VmmIrError,
        #[snafu(implicit)]
        location: Location,
    },

    /// The live mounts forbid the capture.
    #[snafu(display("not capturable: {refusal}"))]
    NotCapturableRefusal {
        refusal: NotCapturable,
        #[snafu(implicit)]
        location: Location,
    },

    /// A provider this node does not register: another node may.
    #[snafu(display(
        "live mount provider {provider} is infeasible here: the node does not register the provider"
    ))]
    Unregistered {
        provider: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A provider that serves its most live mounts here: another node may have room.
    #[snafu(display("live mount provider {provider} has no room here: {reason}"))]
    NoRoom {
        provider: String,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    /// A mount this node can never serve: another node may.
    #[snafu(display("this node cannot serve {what}: {reason}"))]
    NodeInfeasible {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A device mount before a reconciliation pass has read the whole ledger.
    #[snafu(display("the mount ledger is not reconciled since the process started"))]
    Unreconciled {
        #[snafu(implicit)]
        location: Location,
    },

    /// A socket's path is past what a Unix socket's address holds.
    #[snafu(display(
        "the socket path {path} is {bytes} bytes, past the {most} a Unix socket's address holds"
    ))]
    SocketPath {
        path: String,
        bytes: usize,
        most: usize,
        #[snafu(implicit)]
        location: Location,
    },

    /// The mount stands against another one, or against what holds it: the request's.
    #[snafu(display("{what}: {reason}"))]
    Conflict {
        what: String,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    /// A compare-and-set of the ledger was lost, or a row, a session or its endpoint is not
    /// where the plane expects it: the host's.
    #[snafu(display("{what}: {reason}"))]
    Misplaced {
        what: String,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    /// The ledger port failed.
    #[snafu(display("the mount ledger failed to {verb}"))]
    Ledger {
        verb: &'static str,
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A provider failed; its message is scrubbed of every credential value.
    #[snafu(display("provider {provider} failed to {verb}: {message}"))]
    Provider {
        provider: String,
        verb: &'static str,
        message: String,
        fault: ProviderFault,
        retryable: bool,
        #[snafu(implicit)]
        location: Location,
    },

    /// A host directory is declared and the node runs no exporter.
    #[snafu(display("no exporter serves a host directory: the node has no virtiofsd"))]
    NoExporter {
        #[snafu(implicit)]
        location: Location,
    },

    /// A credential the mount names cannot be used; no server starts.
    #[snafu(display("credential {secret_ref} refused: {}", fault.as_str()))]
    Credential {
        secret_ref: String,
        fault: CredentialFault,
        #[snafu(implicit)]
        location: Location,
    },

    /// An endpoint fails its proof at construction.
    #[snafu(display("endpoint {endpoint} refused: {reason}"))]
    Endpoint {
        endpoint: String,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    /// A host file operation failed.
    #[snafu(display("cannot {what}"))]
    Io {
        what: String,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A scratch base could not be built: the start fails before the VM starts.
    #[snafu(display("the scratch base {shape} cannot be built: {reason}"))]
    ScratchBase {
        shape: String,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A mount's work did not end within its budget.
    #[snafu(display("{what} did not end within {budget:?}"))]
    Timeout {
        what: String,
        budget: Duration,
        #[snafu(implicit)]
        location: Location,
    },

    /// A session whose outcome is unknown, or whose changes no store takes: the mount is refused
    /// until it is settled.
    #[snafu(display("mount session {session} is quarantined: {reason}"))]
    Quarantined {
        session: String,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A driver call failed.
    #[snafu(display("the driver failed to {verb}"))]
    Driver {
        verb: &'static str,
        source: DriverError,
        #[snafu(implicit)]
        location: Location,
    },

    /// The guest agent failed a mount step.
    #[snafu(display("the guest failed to {verb} {tag}"))]
    Guest {
        verb: &'static str,
        tag: String,
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A rollback failed: the outcome is unknown and the sandbox is quarantined.
    #[snafu(display("{what}: the rollback failed and the outcome is unknown"))]
    Indeterminate {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl MountError {
    /// The refusal of a capture, where this error is one.
    pub fn not_capturable(&self) -> Option<&NotCapturable> {
        match self {
            MountError::NotCapturableRefusal { refusal, .. } => Some(refusal),
            _ => None,
        }
    }
}

impl ErrorExt for MountError {
    fn status_code(&self) -> StatusCode {
        match self {
            MountError::Invalid { .. } => StatusCode::Public(PublicCode::InvalidRequest.answer()),
            MountError::Unsupported { .. } => {
                StatusCode::Public(PublicCode::UnsupportedCombination.answer())
            }
            MountError::Domain { source, .. } => source.status_code(),
            MountError::Description { source, .. } => source.status_code(),
            MountError::NotCapturableRefusal { refusal, .. } => {
                let answer = if refusal.reason().is_busy() {
                    PublicCode::NotCapturable.answer_when(Condition::BusyHolder)
                } else {
                    PublicCode::NotCapturable.answer()
                };
                StatusCode::Public(answer)
            }
            MountError::NoRoom { .. } => StatusCode::Internal(InternalCode::CapacityUnavailable),
            MountError::Unreconciled { .. } => {
                StatusCode::Internal(InternalCode::MountsUnreconciled)
            }
            MountError::Conflict { .. } => StatusCode::Internal(InternalCode::Conflict),
            MountError::Ledger { source, .. } => source.status_code(),
            MountError::Guest { source, .. } => source.status_code(),
            MountError::Provider {
                fault: ProviderFault::Request,
                ..
            } => StatusCode::Public(PublicCode::InvalidRequest.answer()),
            // A host fault with a known outcome: a create is tried on another node.
            MountError::Provider {
                fault: ProviderFault::Host,
                ..
            }
            | MountError::Misplaced { .. }
            | MountError::Io { .. }
            | MountError::ScratchBase { .. }
            | MountError::Quarantined { .. }
            | MountError::Endpoint { .. } => StatusCode::Internal(InternalCode::BackingFailed),
            MountError::Credential { fault, .. } => match fault {
                CredentialFault::Missing | CredentialFault::NoDirectory => {
                    StatusCode::Public(PublicCode::InvalidRequest.answer())
                }
                _ => StatusCode::Internal(InternalCode::BackingFailed),
            },
            // This node cannot serve the mount; another node may.
            MountError::Provider {
                fault: ProviderFault::Node,
                ..
            }
            | MountError::Unregistered { .. }
            | MountError::NoExporter { .. }
            | MountError::NodeInfeasible { .. }
            | MountError::SocketPath { .. } => StatusCode::Internal(InternalCode::NodeInfeasible),
            MountError::Timeout { .. } => StatusCode::Internal(InternalCode::BudgetExhausted),
            MountError::Driver { source, .. } => source.status_code(),
            MountError::Indeterminate { .. } => StatusCode::Internal(InternalCode::Ambiguous),
        }
    }

    fn is_retryable(&self) -> bool {
        match self {
            MountError::Provider { retryable, .. } => *retryable,
            MountError::Unreconciled { .. } => true,
            other => other
                .status_code()
                .public_answer(agentrun_error::OperationKind::Other)
                .is_some_and(|answer| answer.retryable),
        }
    }

    fn retry_after(&self) -> Option<Duration> {
        match self {
            MountError::Unreconciled { .. } => Some(UNRECONCILED_RETRY_AFTER),
            MountError::Ledger { source, .. } => source.retry_after(),
            MountError::Driver { source, .. } => source.retry_after(),
            _ => None,
        }
    }

    fn public_detail(&self) -> Option<String> {
        self.not_capturable().map(ToString::to_string)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = MountError> = std::result::Result<T, E>;

pub(crate) fn invalid<T>(what: &'static str, reason: impl Into<String>) -> Result<T> {
    InvalidSnafu {
        what,
        reason: reason.into(),
    }
    .fail()
}

pub(crate) fn unsupported<T>(what: &'static str, reason: impl Into<String>) -> Result<T> {
    UnsupportedSnafu {
        what,
        reason: reason.into(),
    }
    .fail()
}

pub(crate) fn node_infeasible<T>(what: &'static str, reason: impl Into<String>) -> Result<T> {
    NodeInfeasibleSnafu {
        what,
        reason: reason.into(),
    }
    .fail()
}

pub(crate) fn misplaced<T>(what: impl Into<String>, reason: &'static str) -> Result<T> {
    MisplacedSnafu {
        what: what.into(),
        reason,
    }
    .fail()
}

pub(crate) fn conflict<T>(what: impl Into<String>, reason: &'static str) -> Result<T> {
    ConflictSnafu {
        what: what.into(),
        reason,
    }
    .fail()
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
