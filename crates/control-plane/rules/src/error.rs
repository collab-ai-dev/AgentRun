//! The refusals of a rule.

use std::any::Any;

use agentrun_error::{ErrorExt, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// A request that no rule serves.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum RuleError {
    /// The request asks for what its tenant's policy or its own other fields exclude.
    #[snafu(display("{message}"))]
    Refused {
        code: PublicCode,
        message: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
}

/// The crate's result.
pub type Result<T, E = RuleError> = std::result::Result<T, E>;

impl RuleError {
    /// The public code of the refusal.
    pub fn code(&self) -> PublicCode {
        match self {
            RuleError::Refused { code, .. } => *code,
        }
    }
}

impl ErrorExt for RuleError {
    fn status_code(&self) -> StatusCode {
        StatusCode::Public(self.code().answer())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
