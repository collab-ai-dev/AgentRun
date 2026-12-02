// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

use vmm::rpc_interface::VmmAction;
use vmm::vstate::vcpu_cgroup::VcpuCgroupConfig;

use super::super::parsed_request::{ParsedRequest, RequestError};
use super::Body;

pub(crate) fn parse_put_vcpu_cgroup(body: &Body) -> Result<ParsedRequest, RequestError> {
    let cfg = serde_json::from_slice::<VcpuCgroupConfig>(body.raw())?;
    Ok(ParsedRequest::new_sync(VmmAction::ConfineVcpus(cfg)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api_server::parsed_request::tests::vmm_action_from_request;

    #[test]
    fn test_parse_put_vcpu_cgroup() {
        parse_put_vcpu_cgroup(&Body::new("invalid")).unwrap_err();
        parse_put_vcpu_cgroup(&Body::new(r#"{"confine": true, "other": 1}"#)).unwrap_err();
        assert_eq!(
            vmm_action_from_request(
                parse_put_vcpu_cgroup(&Body::new(r#"{"confine": true}"#)).unwrap()
            ),
            VmmAction::ConfineVcpus(VcpuCgroupConfig { confine: true })
        );
    }
}
