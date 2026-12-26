//! `ErrorExt`: what every error of the model answers at an HTTP edge.

use std::any::Any;
use std::time::Duration;

use crate::internal::{InternalCode, OperationKind};
use crate::public::{HttpStatus, PublicAnswer};
use crate::stack::StackError;

/// The closed code an error carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatusCode {
    /// A public code with the status and retryability its row gives under the error's condition.
    Public(PublicAnswer),
    /// An internal code; its public answer depends on the operation that met it.
    Internal(InternalCode),
}

impl StatusCode {
    /// The public answer of this code for an operation of `kind`, or `None` when the code never
    /// reaches a client.
    pub fn public_answer(self, kind: OperationKind) -> Option<PublicAnswer> {
        match self {
            StatusCode::Public(answer) => Some(answer),
            StatusCode::Internal(code) => code.public_answer(kind),
        }
    }
}

/// The longest text an error says to a tenant, in bytes.
pub const PUBLIC_DETAIL_MAX: usize = 512;

/// The first `max` bytes of `text`, or fewer: no character is cut.
pub fn bounded(text: &str, max: usize) -> &str {
    match text.char_indices().find(|(at, c)| at + c.len_utf8() > max) {
        Some((at, _)) => &text[..at],
        None => text,
    }
}

/// The HTTP semantics of an error. Every error enum of the workspace implements it; a variant
/// that wraps another error delegates to its source.
pub trait ErrorExt: StackError + Send + Sync {
    /// The closed code of this error.
    fn status_code(&self) -> StatusCode;

    /// Whether the same request may succeed later.
    fn is_retryable(&self) -> bool {
        self.status_code()
            .public_answer(OperationKind::Other)
            .is_some_and(|answer| answer.retryable)
    }

    /// The wait a retryable answer advises (`Retry-After`), if any.
    fn retry_after(&self) -> Option<Duration> {
        None
    }

    /// What the error says to the tenant whose request it refuses, where it was written for one.
    ///
    /// The text of an error is for the operator: it may name a node, an address, a path of the
    /// host or a table. Another process answers a tenant this text alone, and at most
    /// [`PUBLIC_DETAIL_MAX`] bytes of it.
    fn public_detail(&self) -> Option<String> {
        None
    }

    /// The HTTP status this error answers on a public route.
    fn http_status(&self) -> HttpStatus {
        self.status_code()
            .public_answer(OperationKind::Other)
            .map_or(HttpStatus::INTERNAL_SERVER_ERROR, |answer| answer.status)
    }

    /// The error as `Any`, so that a caller can downcast a boxed error.
    fn as_any(&self) -> &dyn Any;
}
