//! Why the agent's state refuses a value.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why the agent's state refuses a value.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("a restore seed's machine ID is 32 lowercase hex digits, not all zero"))]
    MachineId {
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        StatusCode::Internal(InternalCode::InvalidRequest)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
