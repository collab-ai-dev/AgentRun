//! The error model every AgentRun crate follows.
//!
//! - Every crate's error is a snafu enum with `#[stack_trace_debug]` (never `#[derive(Debug)]`),
//!   `#[snafu(display(...))]`, an implicit `location`, and `source` for an internal cause or
//!   `error` with `#[snafu(source)]` for an external one.
//! - Each error implements [`ErrorExt`]; a wrapper delegates to its source.
//! - Crate boundaries use [`BoxError`].
//! - One table maps each internal code to a public answer ([`InternalCode::public_answer`]).

#![forbid(unsafe_code)]

extern crate self as agentrun_error;

mod body;
mod data_plane;
mod disposition;
mod ext;
mod internal;
mod public;
mod stack;

pub use agentrun_error_macro::stack_trace_debug;
pub use body::{BodyCode, ErrorBody};
pub use data_plane::DataPlaneCode;
pub use disposition::Disposition;
pub use ext::{ErrorExt, PUBLIC_DETAIL_MAX, StatusCode, bounded};
pub use internal::{Handler, InternalCode, OperationKind};
pub use public::{Condition, HttpStatus, PublicAnswer, PublicCode, UnknownCode};
pub use stack::{BoxError, StackError};

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
