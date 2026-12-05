#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use agentrun_guest_wire::operations::AgentRequest;
use agentrun_guest_wire::operations::validate::validate;

use super::{hello_of, reclaim_request};
use crate::subsystems::RestoreHello;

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

#[test]
fn a_restores_hello_carries_its_seed_and_the_age_it_was_given() {
    let seed = agentrun_guest_wire::RestoreSeed {
        machine_id: "0123456789abcdef0123456789abcdef".to_owned(),
        wall_clock_unix_nanos: 1,
    };
    let best_effort = hello_of(Some(RestoreHello {
        seed: &seed,
        reclaim_min_age_ms: Some(5_000),
    }));
    assert_eq!(best_effort.restore.as_ref(), Some(&seed));
    assert_eq!(best_effort.reclaim_min_age_ms, Some(5_000));
    let latency_sensitive = hello_of(Some(RestoreHello {
        seed: &seed,
        reclaim_min_age_ms: None,
    }));
    assert_eq!(latency_sensitive.reclaim_min_age_ms, None);
    let fresh = hello_of(None);
    assert!(fresh.restore.is_none() && fresh.reclaim_min_age_ms.is_none());
}
