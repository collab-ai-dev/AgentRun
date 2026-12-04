// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

use std::fs::File;

use micro_http::StatusCode;
use serde::Deserialize;
use vmm::rpc_interface::VmmAction;
use vmm::vstate::memory::layers::MemoryLayers;

use super::super::parsed_request::{ParsedRequest, RequestError};
use super::Body;
use super::written_pages::keep_lent;

/// The body of `PUT /memory-layers`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MemoryLayersBody {
    layers: u32,
}

/// `PUT /memory-layers`: the run table is read and checked here, on the API thread.
pub(crate) fn parse_put_memory_layers(
    body: &Body,
    files: &[File],
) -> Result<ParsedRequest, RequestError> {
    let body = serde_json::from_slice::<MemoryLayersBody>(body.raw())?;
    let layers = MemoryLayers::from_lent(body.layers, keep_lent(files)?)
        .map_err(|err| RequestError::Generic(StatusCode::BadRequest, err.to_string()))?;
    Ok(ParsedRequest::new_sync(VmmAction::SetMemoryLayers(layers)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_put_memory_layers_refusals() {
        parse_put_memory_layers(&Body::new(r#"{"layers": 0, "x": 1}"#), &[]).unwrap_err();
        // One descriptor is missing.
        parse_put_memory_layers(&Body::new(r#"{"layers": 0}"#), &[]).unwrap_err();
        // A table that does not parse.
        let file = File::open("/dev/null").unwrap();
        parse_put_memory_layers(&Body::new(r#"{"layers": 0}"#), &[file]).unwrap_err();
    }
}
