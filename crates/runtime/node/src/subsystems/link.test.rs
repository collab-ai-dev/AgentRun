#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use agentrun_guest_wire::ReclaimStep;
use agentrun_guest_wire::operations::AgentRequest;
use agentrun_guest_wire::operations::validate::validate;

use super::{hello_of, reclaim_requests};
use crate::subsystems::RestoreHello;

fn checked(request: super::ReclaimGuestRequest) {
    let value = serde_json::to_value(AgentRequest::ReclaimGuest(request)).unwrap();
    validate("AgentRequest", &value).unwrap().unwrap();
}

#[test]
fn a_shed_before_a_capture_is_a_request_the_agent_wire_takes() {
    let one = |budget, drop| {
        let mut requests = reclaim_requests(3, drop, budget);
        assert_eq!(requests.len(), 1, "{requests:?}");
        requests.remove(0)
    };
    let short = one(Duration::from_millis(500), false);
    assert_eq!((short.step_budget_ms, short.steps.len()), (500, 1));
    checked(short);
    let dropping = one(Duration::from_secs(30), true);
    assert_eq!(dropping.step_budget_ms, 30_000);
    assert_eq!(dropping.steps, [ReclaimStep::Sync, ReclaimStep::DropCaches]);
    checked(dropping);
    let none = one(Duration::ZERO, false);
    assert_eq!(none.step_budget_ms, 1);
    checked(none);

    // A hold past a step's ceiling is syncs of at most 60 s, over requests of at most 8 steps,
    // and never more than a 600 s hold's syncs.
    let long = reclaim_requests(3, true, Duration::from_secs(600));
    assert_eq!(long.len(), 2);
    assert_eq!((long[0].steps.len(), long[1].steps.len()), (8, 3));
    assert_eq!(long[1].steps.last(), Some(&ReclaimStep::DropCaches));
    assert!(long.iter().all(|request| request.step_budget_ms == 60_000));
    for request in long {
        checked(request);
    }
    let odd = reclaim_requests(3, false, Duration::from_secs(90));
    assert_eq!((odd[0].steps.len(), odd[0].step_budget_ms), (2, 45_000));
    let past = reclaim_requests(3, false, Duration::from_secs(3_600));
    let syncs: usize = past.iter().map(|request| request.steps.len()).sum();
    assert_eq!(syncs, 10);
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

#[test]
fn a_daemon_s_answer_is_read_to_its_status_and_the_start_of_its_body() {
    use super::{answer_complete, http_answer};
    let done = b"HTTP/1.1 204 No Content\r\nDate: today\r\n\r\n";
    assert!(answer_complete(done));
    assert_eq!(http_answer(done).unwrap().status, 204);
    let refused =
        b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 22\r\n\r\n{\"message\":\"no token\"}";
    assert!(answer_complete(refused));
    let answer = http_answer(refused).unwrap();
    assert_eq!(answer.status, 401);
    assert_eq!(answer.excerpt, "{\"message\":\"no token\"}");
    // A head not yet whole, or a body shorter than its length, is read on.
    assert!(!answer_complete(
        b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 22\r\n"
    ));
    assert!(!answer_complete(
        b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 22\r\n\r\n{\"m"
    ));
    assert!(http_answer(b"SSH-2.0-OpenSSH\r\n\r\n").is_none());
    assert_eq!(http_answer(b"HTTP/1.0 204\r\n\r\n").unwrap().status, 204);
}
