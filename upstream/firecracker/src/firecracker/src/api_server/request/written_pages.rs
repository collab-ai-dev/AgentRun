// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

use std::fs::File;

use micro_http::StatusCode;
use vmm::rpc_interface::VmmAction;
use vmm::vstate::written_pages::{WrittenPagesConfig, WrittenPagesRequest};

use super::super::parsed_request::{ParsedRequest, RequestError};
use super::Body;

/// Keeps the descriptors a request lent, each duplicated close-on-exec (`F_DUPFD_CLOEXEC`); the
/// request's own copies close with the request.
pub(crate) fn keep_lent(files: &[File]) -> Result<Vec<File>, RequestError> {
    files
        .iter()
        .map(|file| {
            file.try_clone().map_err(|err| {
                RequestError::Generic(
                    StatusCode::BadRequest,
                    format!("Cannot keep a lent descriptor: {err}"),
                )
            })
        })
        .collect()
}

pub(crate) fn parse_put_written_pages(
    body: &Body,
    files: &[File],
) -> Result<ParsedRequest, RequestError> {
    let config = serde_json::from_slice::<WrittenPagesConfig>(body.raw())?;
    Ok(ParsedRequest::new_sync(VmmAction::SetWrittenPages(
        WrittenPagesRequest {
            config,
            files: keep_lent(files)?,
        },
    )))
}

#[cfg(test)]
mod tests {
    use std::os::fd::AsRawFd;

    use vmm::vstate::written_pages::WrittenPagesSource;

    use super::*;
    use crate::api_server::parsed_request::tests::vmm_action_from_request;

    #[test]
    fn test_parse_put_written_pages() {
        let lent = File::open("/dev/null").unwrap();
        let parsed = parse_put_written_pages(
            &Body::new(r#"{"source": "pagemap"}"#),
            std::slice::from_ref(&lent),
        )
        .unwrap();
        match vmm_action_from_request(parsed) {
            VmmAction::SetWrittenPages(request) => {
                assert_eq!(request.config.source, WrittenPagesSource::Pagemap);
                assert_eq!(request.files.len(), 1);
                assert_ne!(request.files[0].as_raw_fd(), lent.as_raw_fd());
            }
            other => panic!("unexpected action {other:?}"),
        }
        parse_put_written_pages(&Body::new(r#"{"source": "other"}"#), &[]).unwrap_err();
    }
}
