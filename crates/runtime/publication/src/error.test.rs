use agentrun_error::{ErrorExt, PublicCode, StatusCode};
use snafu::IntoError;

use super::*;

#[test]
fn a_closure_that_changed_is_terminal_and_answers_publication_failed() {
    let error = ClosureChangedSnafu {
        reason: "memory.diff grew",
    }
    .build();
    assert_eq!(error.class(), FailureClass::Terminal);
    assert!(!error.is_retryable());
    assert_eq!(
        error.status_code(),
        StatusCode::Public(PublicCode::PublicationFailed.answer())
    );
}

#[test]
fn a_refused_plan_blocks_the_job_for_an_operator() {
    let error = refused::<()>("a plan that disagrees").unwrap_err();
    assert_eq!(error.class(), FailureClass::Blocked);
    assert!(!error.is_retryable());
}

#[test]
fn a_stopped_step_and_a_torn_name_are_retryable() {
    assert_eq!(StoppedSnafu.build().class(), FailureClass::Retryable);
    let torn = TornSnafu { path: "objects/x" }.build();
    assert_eq!(torn.class(), FailureClass::Retryable);
    assert!(torn.is_retryable());
}

#[test]
fn an_origin_failure_is_classed_by_its_fault() {
    let busy = agentrun_origin::OriginError::Status {
        what: "put",
        status: 503,
        code: None,
        location: snafu::location!(),
    };
    let error = OriginSnafu { what: "objects/x" }.into_error(busy);
    assert_eq!(error.class(), FailureClass::Retryable);
    let refused = agentrun_origin::OriginError::Integrity {
        reason: "the bytes hash to another name".to_owned(),
        location: snafu::location!(),
    };
    let error = OriginSnafu { what: "objects/x" }.into_error(refused);
    assert_eq!(error.class(), FailureClass::Blocked);
}

#[test]
fn the_class_text_is_the_records() {
    assert_eq!(FailureClass::Retryable.to_string(), "retryable");
    assert_eq!(
        serde_json::to_string(&FailureClass::Terminal).unwrap(),
        "\"terminal\""
    );
}
