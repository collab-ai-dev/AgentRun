//! Where a body enters: the JSON parses, the value satisfies the model's schema, and the model decodes.
//!
//! The generated models refuse unknown fields and values outside an enumeration; the schema check adds
//! every pattern, length, bound, count and closed value, so a decoded model holds all of them.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use serde::de::DeserializeOwned;
use serde_json::Value;
use snafu::{Location, ResultExt, Snafu};

use crate::validate::{Validated, Violation};

/// Why a body was refused. Every refusal is the caller's: `invalid_request`.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum DecodeError {
    /// The body is not JSON.
    #[snafu(display("the body is not JSON"))]
    Json {
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },
    /// The body breaks its model's schema.
    #[snafu(display("the body breaks the {model} schema: {violation}"))]
    Schema {
        model: &'static str,
        violation: Violation,
        #[snafu(implicit)]
        location: Location,
    },
    /// The body satisfies the schema but does not decode as the model.
    #[snafu(display("the body does not decode as {model}"))]
    Model {
        model: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl DecodeError {
    /// Where the body breaks its schema, when it does.
    pub fn violation(&self) -> Option<&Violation> {
        match self {
            DecodeError::Schema { violation, .. } => Some(violation),
            DecodeError::Json { .. } | DecodeError::Model { .. } => None,
        }
    }
}

impl ErrorExt for DecodeError {
    fn status_code(&self) -> StatusCode {
        StatusCode::Internal(InternalCode::InvalidRequest)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Decodes a model from JSON text.
pub fn from_slice<T: Validated + DeserializeOwned>(bytes: &[u8]) -> Result<T, DecodeError> {
    let value: Value = serde_json::from_slice(bytes).context(JsonSnafu)?;
    from_value(value)
}

/// Decodes a model from a JSON value.
pub fn from_value<T: Validated + DeserializeOwned>(value: Value) -> Result<T, DecodeError> {
    if let Err(violation) = T::validate(&value) {
        return SchemaSnafu {
            model: T::NAME,
            violation,
        }
        .fail();
    }
    serde_json::from_value(value).context(ModelSnafu { model: T::NAME })
}

#[cfg(test)]
#[path = "boundary.test.rs"]
mod tests;
