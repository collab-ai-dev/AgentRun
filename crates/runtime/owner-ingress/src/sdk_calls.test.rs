use http::Response;

use super::*;
use crate::refusal::RefusalReason;

fn target(port: u16) -> Target {
    Target::Internal {
        port,
        path_and_query: "/files".to_owned(),
    }
}

/// How a call ended that met `answer` in the step whose refusal means `step`.
fn outcome(step: SdkOutcome, answer: Result<Response<()>, Refusal>) -> SdkOutcome {
    let mut call = SdkCall::begin(&target(SDK_PORT));
    call.step(step);
    let outcome = call.outcome(&answer);
    call.ended(&answer);
    outcome
}

#[test]
fn a_refusal_means_the_step_that_it_met() {
    let code = |code| Err(Refusal::code(code, RefusalReason::Guest, "refused"));
    for step in [
        SdkOutcome::RefusedTicket,
        SdkOutcome::RefusedCall,
        SdkOutcome::WakeFailed,
        SdkOutcome::DialFailed,
        SdkOutcome::GuestFailed,
    ] {
        assert_eq!(outcome(step, code(DataPlaneCode::OwnerUnavailable)), step);
        // These two say it themselves, wherever they are met.
        assert_eq!(
            outcome(step, code(DataPlaneCode::RouteClosed)),
            SdkOutcome::Closed
        );
        assert_eq!(outcome(step, Err(Refusal::not_here())), SdkOutcome::NotHere);
        assert_eq!(outcome(step, Ok(Response::new(()))), SdkOutcome::Answered);
    }
}

#[test]
fn a_call_is_told_of_once_and_only_one_to_the_daemons_port() {
    // Other tests count too, at the same time: a count only grows.
    let left = || METRICS.sdk_calls_total.get(SdkOutcome::ClientLeft);
    let before = left();
    drop(SdkCall::begin(&target(SDK_PORT)));
    assert!(left() > before);

    let mut call = SdkCall::begin(&target(8080));
    call.sent();
    assert!(!call.is_sdk);
    assert!(!SdkCall::begin(&Target::Agent).is_sdk);

    let woken = SdkTime {
        part: SdkPart::Daemon,
        woke: Woke::Yes,
    };
    let timed = METRICS.sdk_call_seconds.count_of(woken);
    let mut call = SdkCall::begin(&target(SDK_PORT));
    call.wakes();
    call.sent();
    call.ended(&Ok(Response::new(())));
    assert!(METRICS.sdk_call_seconds.count_of(woken) > timed);
}
