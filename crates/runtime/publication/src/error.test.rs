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
        request: None,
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

#[test]
fn a_failure_of_the_disk_means_the_same_inside_an_encoder() {
    use std::io;
    let failed = |errno: i32| io::Error::from_raw_os_error(errno);
    let (no_space, io_error, no_files, denied, read_only) = (28, 5, 24, 13, 30);
    for (errno, class) in [
        (no_space, FailureClass::Retryable),
        (io_error, FailureClass::Retryable),
        (no_files, FailureClass::Retryable),
        (denied, FailureClass::Blocked),
        (read_only, FailureClass::Blocked),
    ] {
        let plain = IoSnafu {
            op: "write",
            path: "objects/x",
        }
        .into_error(failed(errno));
        assert_eq!(plain.class(), class, "errno {errno} at a write");
        let inside = LayerSnafu { what: "a layer" }.into_error(LayerError::Sink {
            error: failed(errno),
            location: snafu::location!(),
        });
        assert_eq!(inside.class(), class, "errno {errno} in an encoder");
    }
    let bytes = LayerSnafu { what: "a layer" }.into_error(LayerError::Input {
        detail: "runs out of order".to_owned(),
        location: snafu::location!(),
    });
    assert_eq!(bytes.class(), FailureClass::Blocked);
}
