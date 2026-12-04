use agentrun_error::{Disposition, ErrorExt, InternalCode, StatusCode};

use super::*;

#[test]
fn a_fault_is_an_answer_and_keeps_its_message() {
    let error = FaultSnafu {
        call: "PUT /drives",
        status: 400u16,
        fault: "bad drive".to_string(),
    }
    .build();
    assert!(error.answered());
    assert_eq!(error.fault(), Some((400, "bad drive")));
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::VmmFailed)
    );
}

#[test]
fn a_bound_that_passed_is_no_answer() {
    let error = NoAnswerSnafu {
        call: "PATCH /vm",
        waited: Duration::from_millis(5),
    }
    .build();
    assert!(!error.answered());
    assert!(error.to_string().contains("no answer within 5 ms"));
}

#[test]
fn the_driver_error_carries_the_classified_disposition() {
    let error = FirecrackerError::refused("no").into_driver("create", Disposition::Gone);
    assert_eq!(error.disposition(), Disposition::Gone);
    let error = FirecrackerError::host("x", io::Error::other("y"))
        .into_driver("suspend", Disposition::StillRunning);
    assert_eq!(error.disposition(), Disposition::StillRunning);
    assert!(format!("{error:?}").contains("suspend"));
}
