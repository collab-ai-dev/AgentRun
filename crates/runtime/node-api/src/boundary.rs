//! Where a body enters: a generated model, checked against its schema before it decodes. No
//! hand-written type is a JSON input.

use agentrun_api::validate::Validated as PublicValidated;
use agentrun_internal_api::validate::Validated as InternalValidated;
use serde::de::DeserializeOwned;
use snafu::ResultExt;

use crate::error::{BodySnafu, NodeApiError, Result};

/// The largest body a route reads.
pub(crate) const BODY_LIMIT: usize = 8 << 20;

/// An internal model of a node control body. A placed create's workload is canonical JSON, which
/// leaves out every null member; its schema makes each member that takes `null` optional, so it
/// decodes here too.
pub(crate) fn internal<T: InternalValidated + DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    agentrun_internal_api::boundary::from_slice(bytes).context(BodySnafu)
}

/// A public model of a standalone route's body; an empty body reads as `{}` where the route's
/// body is optional.
pub(crate) fn public<T: PublicValidated + DeserializeOwned>(
    bytes: &[u8],
    optional: bool,
) -> Result<T> {
    let value: serde_json::Value = if bytes.iter().all(u8::is_ascii_whitespace) && optional {
        serde_json::Value::Object(serde_json::Map::new())
    } else {
        serde_json::from_slice(bytes)
            .map_err(|error| NodeApiError::invalid(format!("the body is not JSON: {error}")))?
    };
    if let Err(violation) = T::validate(&value) {
        return Err(NodeApiError::invalid(format!(
            "the body breaks the {} schema: {violation}",
            T::NAME
        )));
    }
    serde_json::from_value(value).map_err(|error| {
        NodeApiError::invalid(format!("the body does not decode as {}: {error}", T::NAME))
    })
}

#[cfg(test)]
#[path = "boundary.test.rs"]
mod tests;
