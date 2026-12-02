// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

use vmm::rpc_interface::VmmAction;
use vmm::vstate::dirty_rounds::DirtyPagesConfig;

use super::super::parsed_request::{ParsedRequest, RequestError};
use super::Body;

pub(crate) fn parse_put_dirty_pages(
    body: &Body,
    request_type: Option<&str>,
) -> Result<ParsedRequest, RequestError> {
    let config = serde_json::from_slice::<DirtyPagesConfig>(body.raw())?;
    match request_type {
        Some("harvest") => Ok(ParsedRequest::new_sync(VmmAction::HarvestDirtyPages(
            config,
        ))),
        Some("restore") => Ok(ParsedRequest::new_sync(VmmAction::RestoreDirtyPages(
            config,
        ))),
        Some(other) => Err(RequestError::InvalidPathMethod(
            format!("/dirty-pages/{other}"),
            micro_http::Method::Put,
        )),
        None => Err(RequestError::Generic(
            micro_http::StatusCode::BadRequest,
            "Missing dirty pages operation type.".to_string(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::api_server::parsed_request::tests::vmm_action_from_request;

    #[test]
    fn test_parse_put_dirty_pages() {
        let body = r#"{"bitmap_path": "round-set/set"}"#;
        let config = DirtyPagesConfig {
            bitmap_path: PathBuf::from("round-set/set"),
        };
        assert_eq!(
            vmm_action_from_request(
                parse_put_dirty_pages(&Body::new(body), Some("harvest")).unwrap()
            ),
            VmmAction::HarvestDirtyPages(config.clone())
        );
        assert_eq!(
            vmm_action_from_request(
                parse_put_dirty_pages(&Body::new(body), Some("restore")).unwrap()
            ),
            VmmAction::RestoreDirtyPages(config)
        );
        parse_put_dirty_pages(&Body::new(body), Some("other")).unwrap_err();
        parse_put_dirty_pages(&Body::new(body), None).unwrap_err();
        parse_put_dirty_pages(
            &Body::new(r#"{"bitmap_path": "x", "more": 1}"#),
            Some("harvest"),
        )
        .unwrap_err();
    }
}
