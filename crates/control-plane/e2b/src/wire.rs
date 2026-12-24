//! The E2B wire: the generated models of the E2B-compatible document and their boundary validation, and the
//! one way a request body enters.
//!
//! [`models`] and [`validate`] are generated from `specs/openapi/e2b.yaml` by `npm run codegen`, and the build
//! checks them against `generated-files.sha256`. Nothing in them is written by hand. A request model refuses
//! unknown fields; an answer model accepts them.

#[path = "generated/models/mod.rs"]
pub mod models;

#[path = "generated/validate.rs"]
pub mod validate;

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::error::{Result, UnknownFieldSnafu, invalid};
use validate::Validated;

/// The rule a field breaks that its model does not have.
const UNKNOWN_FIELD: &str = "unknown field";

/// The most characters of a field's path a refusal repeats.
const FIELD_ECHO_MAX: usize = 64;

/// Decodes a request body: the JSON parses, the value satisfies the model's schema (every bound, count,
/// closed value and unknown field), and the model decodes. Every refusal names what broke.
pub fn decode<T: Validated + DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    let value: Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(error) => {
            return invalid(format!(
                "the body is not JSON (line {}, column {})",
                error.line(),
                error.column()
            ));
        }
    };
    if let Err(violation) = T::validate(&value) {
        if violation.rule == UNKNOWN_FIELD {
            let path = violation.at.strip_prefix("$.").unwrap_or(&violation.at);
            let field: String = path.chars().take(FIELD_ECHO_MAX).collect();
            return UnknownFieldSnafu { field }.fail();
        }
        return invalid(format!(
            "the body breaks the {} schema: {violation}",
            T::NAME
        ));
    }
    serde_json::from_value(value)
        .or_else(|_| invalid(format!("the body does not decode as {}", T::NAME)))
}

#[cfg(test)]
#[path = "wire.test.rs"]
mod tests;
