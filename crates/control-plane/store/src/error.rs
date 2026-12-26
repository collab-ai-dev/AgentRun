//! The errors of the control store.
//!
//! Five store failures (`unavailable`, `contended`, `timed_out`, `commit_unknown`, `backend`) say
//! what happened to a transaction; a [`Refusal`] says the logic layer declined a request.

use std::any::Any;
use std::path::PathBuf;

use agentrun_error::{
    ErrorExt, PUBLIC_DETAIL_MAX, PublicAnswer, PublicCode, StatusCode, bounded, stack_trace_debug,
};
use agentrun_internal_api::models::InternalErrorCode;
use snafu::{Location, Snafu};

/// A refusal of the logic layer: the request is the caller's to change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Refusal {
    InvalidRequest,
    Unauthenticated,
    Forbidden,
    NotFound,
    LifecycleConflict,
    IdempotencyConflict,
    OperationSuperseded,
    AnchorSuperseded,
    AuthEpochConflict,
    Gone,
    QuotaExceeded,
    /// A bound of the whole cell is reached, whoever asks.
    CapacityUnavailable,
    NodeTagConflict,
    NodeTagTaken,
    RevisionGap,
}

impl Refusal {
    /// The wire code of the refusal.
    pub const fn wire_code(self) -> InternalErrorCode {
        match self {
            Refusal::InvalidRequest => InternalErrorCode::InvalidRequest,
            Refusal::Unauthenticated => InternalErrorCode::Unauthenticated,
            Refusal::Forbidden => InternalErrorCode::Forbidden,
            Refusal::NotFound => InternalErrorCode::NotFound,
            Refusal::LifecycleConflict => InternalErrorCode::LifecycleConflict,
            Refusal::IdempotencyConflict => InternalErrorCode::IdempotencyConflict,
            Refusal::OperationSuperseded => InternalErrorCode::OperationSuperseded,
            Refusal::AnchorSuperseded => InternalErrorCode::AnchorSuperseded,
            Refusal::AuthEpochConflict => InternalErrorCode::AuthEpochConflict,
            Refusal::Gone => InternalErrorCode::Gone,
            Refusal::QuotaExceeded => InternalErrorCode::QuotaExceeded,
            Refusal::CapacityUnavailable => InternalErrorCode::CapacityUnavailable,
            Refusal::NodeTagConflict => InternalErrorCode::NodeTagConflict,
            Refusal::NodeTagTaken => InternalErrorCode::NodeTagTaken,
            Refusal::RevisionGap => InternalErrorCode::RevisionGap,
        }
    }

    /// The HTTP status of the refusal.
    pub const fn http_status(self) -> u16 {
        match self {
            Refusal::InvalidRequest => 400,
            Refusal::Unauthenticated => 401,
            Refusal::Forbidden => 403,
            Refusal::NotFound => 404,
            Refusal::LifecycleConflict
            | Refusal::IdempotencyConflict
            | Refusal::OperationSuperseded
            | Refusal::AnchorSuperseded
            | Refusal::AuthEpochConflict
            | Refusal::NodeTagConflict
            | Refusal::NodeTagTaken
            | Refusal::RevisionGap => 409,
            Refusal::Gone => 410,
            Refusal::QuotaExceeded => 429,
            Refusal::CapacityUnavailable => 503,
        }
    }

    const fn public_code(self) -> PublicCode {
        match self {
            Refusal::InvalidRequest => PublicCode::InvalidRequest,
            Refusal::Unauthenticated => PublicCode::Unauthenticated,
            Refusal::Forbidden => PublicCode::Forbidden,
            Refusal::NotFound => PublicCode::NotFound,
            Refusal::LifecycleConflict
            | Refusal::AnchorSuperseded
            | Refusal::AuthEpochConflict
            | Refusal::NodeTagConflict
            | Refusal::NodeTagTaken => PublicCode::LifecycleConflict,
            Refusal::IdempotencyConflict => PublicCode::IdempotencyConflict,
            Refusal::OperationSuperseded => PublicCode::OperationSuperseded,
            Refusal::Gone => PublicCode::Gone,
            Refusal::QuotaExceeded => PublicCode::QuotaExceeded,
            Refusal::CapacityUnavailable => PublicCode::CapacityUnavailable,
            Refusal::RevisionGap => PublicCode::RevisionGap,
        }
    }
}

/// An error of the control store.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum StoreError {
    /// The database is unreachable, shutting down, out of connections, or a standby.
    #[snafu(display("the database is unavailable: {reason}"))]
    Unavailable {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A deadlock, a serialization failure, or a key another transaction inserted first.
    #[snafu(display("the transaction met a concurrent one: {reason}"))]
    Contended {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A statement or a row wait ran past its bound.
    #[snafu(display("a statement ran past its bound: {reason}"))]
    TimedOut {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A commit whose answer was lost: the caller's key, fence or expectation decides the retry.
    #[snafu(display("the commit's answer was lost: {reason}"))]
    CommitUnknown {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// Any other database error.
    #[snafu(display("the database failed: {reason}"))]
    Backend {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The call's bounds are full: every call thread runs and the queue is full.
    #[snafu(display("the store is at its call bounds"))]
    Overloaded {
        #[snafu(implicit)]
        location: Location,
    },

    /// The call's thread panicked: it may have panicked after its commit.
    #[snafu(display("the call's thread ended without an answer"))]
    Panicked {
        #[snafu(implicit)]
        location: Location,
    },

    /// The logic layer declined the request.
    #[snafu(display("{message}"))]
    Refused {
        refusal: Refusal,
        message: String,
        /// Whether the message is written for the tenant whose request it refuses.
        told: bool,
        #[snafu(implicit)]
        location: Location,
    },

    /// A transition names copies a condemnation took: it wrote nothing. The caller stores a new
    /// copy of each object and asks again; asking the same again never succeeds.
    #[snafu(display("a collection took the named copy of {}", listed(objects)))]
    StaleCopies {
        objects: Vec<String>,
        #[snafu(implicit)]
        location: Location,
    },

    /// A registration names objects its owner has to be shown to hold: it wrote nothing. The API
    /// server has the named copies read and sends the registration again.
    #[snafu(display("the registration has to be shown to hold {}", listed(objects)))]
    Unproven {
        objects: Vec<String>,
        #[snafu(implicit)]
        location: Location,
    },

    /// A request body broke its model.
    #[snafu(display("the request body is invalid"))]
    Decode {
        source: agentrun_internal_api::boundary::DecodeError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A stored row does not decode.
    #[snafu(display("a stored {what} does not decode"))]
    Corrupt {
        what: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A stored row breaks an invariant of its table.
    #[snafu(display("a stored {what} breaks its table: {detail}"))]
    Invariant {
        what: &'static str,
        detail: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The database holds another layout.
    #[snafu(display(
        "the database holds store layout {found}, this build declares layout {expected}: rebuild the database"
    ))]
    LayoutMismatch {
        found: String,
        expected: i64,
        #[snafu(implicit)]
        location: Location,
    },

    /// The database cannot serve the configured replicas.
    #[snafu(display(
        "the database admits {available} connections, the store needs {needed} ({replicas} replicas of {threads} call threads and one connection more, and {reserved} kept for others)"
    ))]
    TooFewConnections {
        available: i64,
        needed: i64,
        replicas: i64,
        threads: i64,
        reserved: i64,
        #[snafu(implicit)]
        location: Location,
    },

    /// The rows are of another history than the database's counter.
    #[snafu(display(
        "the rows hold stamps up to {stored} and the database is at {reached}: it was loaded from a copy, and no feed would answer its rows. Run `agentrun-store-maintenance new-epoch`"
    ))]
    StampsAhead {
        stored: i64,
        reached: i64,
        #[snafu(implicit)]
        location: Location,
    },

    /// A database that must hold a store is empty, or one that must be empty is not.
    #[snafu(display("{what}"))]
    WrongDatabase {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// Another process holds the SQLite file.
    #[snafu(display("another process holds {}", path.display()))]
    FileLocked {
        path: PathBuf,
        #[snafu(implicit)]
        location: Location,
    },

    /// A file of the store's configuration cannot be read.
    #[snafu(display("cannot read {}", path.display()))]
    ReadFile {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A secret file is not one the store takes.
    #[snafu(display("a secret file: {source}"))]
    SecretFile {
        source: agentrun_secret_file::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The configuration is invalid.
    #[snafu(display("invalid configuration: {reason}"))]
    Config {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A listener's transport or the files of its identity are refused.
    #[snafu(display("{what}: {source}"))]
    Transport {
        what: &'static str,
        source: agentrun_tls::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A file the maintenance tool writes cannot be written.
    #[snafu(display("cannot write {}", path.display()))]
    WriteFile {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A file does not read as a store backup.
    #[snafu(display("{} is not a whole store backup: {detail}", path.display()))]
    BadBackup {
        path: PathBuf,
        detail: String,
        #[snafu(implicit)]
        location: Location,
    },
}

/// The first of a list of names, and how many more there are.
fn listed(names: &[String]) -> String {
    const SHOWN: usize = 64;
    let shown = names.get(..SHOWN).unwrap_or(names).join(", ");
    match names.len().saturating_sub(SHOWN) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

/// The result of a store call.
pub type Result<T, E = StoreError> = std::result::Result<T, E>;

impl StoreError {
    /// Whether a call runs the transaction again after this error.
    pub fn reruns(&self) -> bool {
        matches!(
            self,
            StoreError::Unavailable { .. } | StoreError::Contended { .. }
        )
    }

    /// The refusal this error carries, if it is one.
    pub fn refusal(&self) -> Option<Refusal> {
        match self {
            StoreError::Refused { refusal, .. } => Some(*refusal),
            StoreError::StaleCopies { .. } => Some(Refusal::LifecycleConflict),
            StoreError::Unproven { .. } => Some(Refusal::Forbidden),
            StoreError::Decode { .. } => Some(Refusal::InvalidRequest),
            _ => None,
        }
    }

    /// Whether the same request may succeed later.
    pub fn retryable(&self) -> bool {
        match self {
            StoreError::Unavailable { .. }
            | StoreError::Contended { .. }
            | StoreError::TimedOut { .. }
            | StoreError::CommitUnknown { .. }
            | StoreError::Overloaded { .. }
            | StoreError::Panicked { .. }
            | StoreError::Refused {
                refusal: Refusal::CapacityUnavailable,
                ..
            } => true,
            // Another refusal stands until something else changes, a limit of a tenant included.
            _ => false,
        }
    }

    /// The HTTP status of this error on the store API.
    pub fn http_status(&self) -> u16 {
        if let Some(refusal) = self.refusal() {
            return refusal.http_status();
        }
        if self.retryable() { 503 } else { 500 }
    }

    /// The wire code of this error on the store API.
    pub fn wire_code(&self) -> InternalErrorCode {
        self.refusal()
            .map_or(InternalErrorCode::Internal, Refusal::wire_code)
    }
}

impl ErrorExt for StoreError {
    fn status_code(&self) -> StatusCode {
        if let Some(refusal) = self.refusal() {
            return StatusCode::Public(refusal.public_code().answer());
        }
        if self.retryable() {
            StatusCode::Public(PublicAnswer::DEPENDENCY_AWAY)
        } else {
            StatusCode::Public(PublicCode::Internal.answer())
        }
    }

    fn public_detail(&self) -> Option<String> {
        match self {
            StoreError::Refused {
                message,
                told: true,
                ..
            } => Some(bounded(message, PUBLIC_DETAIL_MAX).to_owned()),
            _ => None,
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A refusal with its message.
pub(crate) fn refuse<T>(refusal: Refusal, message: impl Into<String>) -> Result<T> {
    Err(self::refusal(refusal, message))
}

/// A refusal as an error value.
pub(crate) fn refusal(refusal: Refusal, message: impl Into<String>) -> StoreError {
    RefusedSnafu {
        refusal,
        message: message.into(),
        told: false,
    }
    .build()
}

/// A refusal whose words the tenant reads too: they name nothing but what is the tenant's own or
/// what it asked for.
pub(crate) fn tell<T>(refusal: Refusal, message: impl Into<String>) -> Result<T> {
    Err(telling(refusal, message))
}

/// A refusal written for the tenant, as an error value.
pub(crate) fn telling(refusal: Refusal, message: impl Into<String>) -> StoreError {
    RefusedSnafu {
        refusal,
        message: message.into(),
        told: true,
    }
    .build()
}

/// A stored row that breaks its table.
pub(crate) fn invariant<T>(what: &'static str, detail: impl Into<String>) -> Result<T> {
    InvariantSnafu {
        what,
        detail: detail.into(),
    }
    .fail()
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
