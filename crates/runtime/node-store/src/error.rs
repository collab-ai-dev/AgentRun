//! The errors of the node store.

use std::any::Any;
use std::path::PathBuf;

use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use agentrun_identity::OperationId;
use snafu::{Location, Snafu};

use crate::degraded::DegradedReason;

/// An error of the node store.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum StoreError {
    #[snafu(display("the {database} database failed to {what}"))]
    Sqlite {
        database: String,
        what: &'static str,
        #[snafu(source)]
        error: rusqlite::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the node store refuses writes: {reason}"))]
    Degraded {
        reason: DegradedReason,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "{} holds layout {found}, this build reads layout {expected}: drain the node and empty its system directory and every data directory",
        path.display()
    ))]
    LayoutMismatch {
        path: PathBuf,
        found: u32,
        expected: u32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "{} does not open as a database of the node store: remove the node's store and start it empty",
        path.display()
    ))]
    Unreadable {
        path: PathBuf,
        detail: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{} names this incarnation but {} is missing", incarnation.display(), path.display()))]
    ShardMissing {
        incarnation: PathBuf,
        path: PathBuf,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot {what} {}", path.display()))]
    Io {
        what: &'static str,
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot encode a body of {table}"))]
    EncodeBody {
        table: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a body of {table} does not decode"))]
    DecodeBody {
        table: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot compress a body of {table}"))]
    Compress {
        table: &'static str,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a body of {table} does not decompress"))]
    Decompress {
        table: &'static str,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a body of {table} declares {declared} bytes, above the bound of {bound}"))]
    BodyTooLarge {
        table: &'static str,
        declared: u64,
        bound: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("column {column} of {table} holds {value:?}, which is not a stored value"))]
    Column {
        table: &'static str,
        column: &'static str,
        value: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("operation {operation} was recorded with another request digest"))]
    IdempotencyConflict {
        operation: OperationId,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}"))]
    Conflict {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the roster sequence cannot move"))]
    Sequence {
        source: agentrun_identity::IdentityError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the {writer} writer was asked for by a thread that holds another writer: no step holds two writers"
    ))]
    LockOrder {
        writer: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the store configuration is invalid: {what}"))]
    Config {
        what: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl StoreError {
    /// Why the filesystem refused a write, where this error is such a refusal.
    pub fn degraded_reason(&self) -> Option<DegradedReason> {
        match self {
            StoreError::Degraded { reason, .. } => Some(*reason),
            StoreError::Sqlite { error, .. } => crate::backend::degraded_reason(error),
            StoreError::Io { error, .. } => DegradedReason::of_io(error),
            _ => None,
        }
    }

    /// Whether the store's file is unreadable or corrupt: the control process refuses to start
    /// on it, and an operator removes the node's store.
    pub fn is_corrupt(&self) -> bool {
        match self {
            StoreError::Unreadable { .. } => true,
            StoreError::Sqlite { error, .. } => crate::backend::is_corrupt(error),
            _ => false,
        }
    }

    /// Whether the error is an idempotency conflict.
    pub fn is_idempotency_conflict(&self) -> bool {
        matches!(self, StoreError::IdempotencyConflict { .. })
    }
}

impl ErrorExt for StoreError {
    fn status_code(&self) -> StatusCode {
        match self {
            StoreError::IdempotencyConflict { .. } => {
                StatusCode::Internal(InternalCode::IdempotencyConflict)
            }
            StoreError::Conflict { .. } => StatusCode::Internal(InternalCode::Conflict),
            StoreError::Sequence { source, .. } => source.status_code(),
            StoreError::LayoutMismatch { .. }
            | StoreError::Unreadable { .. }
            | StoreError::ShardMissing { .. }
            | StoreError::Config { .. }
            | StoreError::LockOrder { .. }
            | StoreError::EncodeBody { .. } => StatusCode::Public(PublicCode::Internal.answer()),
            StoreError::Sqlite { .. }
            | StoreError::Degraded { .. }
            | StoreError::Io { .. }
            | StoreError::DecodeBody { .. }
            | StoreError::Compress { .. }
            | StoreError::Decompress { .. }
            | StoreError::BodyTooLarge { .. }
            | StoreError::Column { .. } => StatusCode::Internal(InternalCode::StoreFailed),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = StoreError> = std::result::Result<T, E>;
