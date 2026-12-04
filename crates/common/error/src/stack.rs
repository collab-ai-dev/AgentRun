//! The virtual stack: an error's chain of layers, each with its message and place.

use std::fmt;

use crate::ext::{ErrorExt, StatusCode};

/// One error of a chain of layers. `#[stack_trace_debug]` implements it for an error enum.
pub trait StackError: std::error::Error {
    /// Pushes this layer, numbered `layer`, and every layer below it to `buf`.
    fn debug_fmt(&self, layer: usize, buf: &mut Vec<String>);

    /// The internal error this layer wraps, if any.
    fn next(&self) -> Option<&dyn StackError>;

    /// The deepest internal error of the chain.
    fn last(&self) -> &dyn StackError
    where
        Self: Sized,
    {
        let mut current: &dyn StackError = self;
        while let Some(next) = current.next() {
            current = next;
        }
        current
    }

    /// The virtual stack as lines, layer 0 first.
    fn stack_lines(&self) -> Vec<String> {
        let mut buf = Vec::new();
        self.debug_fmt(0, &mut buf);
        buf
    }
}

/// The error at a crate boundary: any error of the model, boxed.
///
/// A wrapper that holds one delegates its code, retryability and retry hint to it.
pub struct BoxError {
    inner: Box<dyn ErrorExt + Send + Sync>,
}

impl BoxError {
    /// Boxes an error at a crate boundary.
    pub fn new<E: ErrorExt + Send + Sync + 'static>(error: E) -> Self {
        Self {
            inner: Box::new(error),
        }
    }

    /// The boxed error.
    pub fn inner(&self) -> &(dyn ErrorExt + Send + Sync) {
        self.inner.as_ref()
    }
}

impl fmt::Display for BoxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.inner, f)
    }
}

impl fmt::Debug for BoxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.inner.stack_lines().join("\n"))
    }
}

impl std::error::Error for BoxError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.inner.source()
    }
}

impl StackError for BoxError {
    fn debug_fmt(&self, layer: usize, buf: &mut Vec<String>) {
        self.inner.debug_fmt(layer, buf);
    }

    fn next(&self) -> Option<&dyn StackError> {
        self.inner.next()
    }
}

impl ErrorExt for BoxError {
    fn status_code(&self) -> StatusCode {
        self.inner.status_code()
    }

    fn is_retryable(&self) -> bool {
        self.inner.is_retryable()
    }

    fn retry_after(&self) -> Option<std::time::Duration> {
        self.inner.retry_after()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self.inner.as_any()
    }
}
