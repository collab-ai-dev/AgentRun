// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

use vmm::rpc_interface::VmmAction;
use vmm::vstate::memory::read_advice::ReadAdviceConfig;

use super::super::parsed_request::{ParsedRequest, RequestError};
use super::Body;

pub(crate) fn parse_put_memory_read_advice(body: &Body) -> Result<ParsedRequest, RequestError> {
    let config = serde_json::from_slice::<ReadAdviceConfig>(body.raw())?;
    Ok(ParsedRequest::new_sync(VmmAction::SetMemoryReadAdvice(
        config,
    )))
}

#[cfg(test)]
mod tests {
    use vmm::vstate::memory::read_advice::ReadAdvice;

    use super::*;
    use crate::api_server::parsed_request::tests::vmm_action_from_request;

    #[test]
    fn test_parse_put_memory_read_advice() {
        assert_eq!(
            vmm_action_from_request(
                parse_put_memory_read_advice(&Body::new(r#"{"advice": "random"}"#)).unwrap()
            ),
            VmmAction::SetMemoryReadAdvice(ReadAdviceConfig {
                advice: ReadAdvice::Random
            })
        );
        parse_put_memory_read_advice(&Body::new(r#"{"advice": "willneed"}"#)).unwrap_err();
    }
}
