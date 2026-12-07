#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use parking_lot::Mutex;

use super::*;
use crate::error::{FaultSnafu, NoAnswerSnafu};

/// A VMM that answers a scripted run: the start, each status read, and the stop.
#[derive(Default)]
struct Script {
    start_fails: Option<bool>,
    statuses: Mutex<VecDeque<Result<u32, bool>>>,
    stop_fails: Option<bool>,
    sent: Mutex<Vec<&'static str>>,
}

/// A failure the VMM answered (`true`) or did not answer.
fn failure(call: &'static str, answered: bool) -> FirecrackerError {
    if answered {
        FaultSnafu {
            call,
            status: 400_u16,
            fault: "refused".to_owned(),
        }
        .build()
    } else {
        NoAnswerSnafu {
            call,
            waited: Duration::from_millis(1),
        }
        .build()
    }
}

impl HintingCalls for Script {
    fn start(&self) -> Result<(), FirecrackerError> {
        self.sent.lock().push("start");
        self.start_fails.map_or(Ok(()), |answered| {
            Err(failure("PATCH /balloon/hinting/start", answered))
        })
    }

    fn status(&self) -> Result<HintingStatus, FirecrackerError> {
        self.sent.lock().push("status");
        // Once the script is spent the run stays in progress.
        match self.statuses.lock().pop_front().unwrap_or(Ok(2)) {
            Ok(host_cmd) => Ok(HintingStatus {
                host_cmd,
                guest_cmd: None,
            }),
            Err(answered) => Err(failure("GET /balloon/hinting/status", answered)),
        }
    }

    fn stop(&self) -> Result<(), FirecrackerError> {
        self.sent.lock().push("stop");
        self.stop_fails.map_or(Ok(()), |answered| {
            Err(failure("PATCH /balloon/hinting/stop", answered))
        })
    }
}

fn script(statuses: &[Result<u32, bool>]) -> Script {
    Script {
        statuses: Mutex::new(statuses.iter().copied().collect()),
        ..Script::default()
    }
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

#[test]
fn a_run_reads_its_status_until_the_vmm_acknowledged_the_guest_s_stop() {
    let vmm = script(&[Ok(2), Ok(0), Ok(HINT_DONE)]);
    run(&vmm, soon(), Duration::ZERO).unwrap();
    assert_eq!(
        *vmm.sent.lock(),
        ["start", "status", "status", "status"],
        "a done run sends no stop"
    );
}

#[test]
fn a_run_past_its_bound_is_stopped_and_answers_not_applied() {
    let vmm = script(&[]);
    let started = Instant::now();
    let error = run(
        &vmm,
        Instant::now() + Duration::from_millis(30),
        Duration::from_millis(5),
    )
    .unwrap_err();
    assert!(started.elapsed() >= Duration::from_millis(30));
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(error.to_string().contains("passed its bound"), "{error}");
    let sent = vmm.sent.lock();
    assert_eq!(sent.first(), Some(&"start"));
    assert_eq!(sent.last(), Some(&"stop"));
    assert!(sent.iter().filter(|call| **call == "status").count() >= 2);
}

#[test]
fn a_status_that_fails_stops_the_run() {
    let vmm = script(&[Ok(2), Err(false)]);
    let error = run(&vmm, soon(), Duration::ZERO).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert_eq!(*vmm.sent.lock(), ["start", "status", "status", "stop"]);
}

#[test]
fn a_start_the_vmm_refused_is_not_applied_and_one_it_did_not_answer_is_in_doubt() {
    let refused = Script {
        start_fails: Some(true),
        ..Script::default()
    };
    let error = run(&refused, soon(), Duration::ZERO).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert_eq!(*refused.sent.lock(), ["start"]);
    let unanswered = Script {
        start_fails: Some(false),
        ..Script::default()
    };
    let error = run(&unanswered, soon(), Duration::ZERO).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);
}

#[test]
fn a_stop_the_vmm_did_not_answer_leaves_the_hinted_pages_in_doubt() {
    let vmm = Script {
        stop_fails: Some(false),
        ..Script::default()
    };
    let error = run(&vmm, Instant::now(), Duration::ZERO).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);
    assert_eq!(*vmm.sent.lock(), ["start", "status", "stop"]);
}
