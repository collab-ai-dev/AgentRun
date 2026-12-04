#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use agentrun_guest_wire::operations::AgentRequest;
use agentrun_guest_wire::operations::validate::validate;

use super::reclaim_request;

fn checked(request: super::ReclaimGuestRequest) {
    let value = serde_json::to_value(AgentRequest::ReclaimGuest(request)).unwrap();
    validate("AgentRequest", &value).unwrap().unwrap();
}

#[test]
fn a_shed_before_a_capture_is_a_request_the_agent_wire_takes() {
    // A pause's long hook bound never reaches the wire as a step budget past its ceiling.
    let long = reclaim_request(3, true, Duration::from_secs(600));
    assert_eq!(long.step_budget_ms, 60_000);
    assert_eq!(long.steps.len(), 2);
    checked(long);
    let short = reclaim_request(3, false, Duration::from_millis(500));
    assert_eq!(short.step_budget_ms, 500);
    checked(short);
    let none = reclaim_request(1, false, Duration::ZERO);
    assert_eq!(none.step_budget_ms, 1);
    checked(none);
}
