use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode};
use agentrun_launch::{Refusal, RefusalCode};
use agentrun_node_store::NodeState;

use super::*;
use crate::testing::sandbox;

#[test]
fn every_refusal_code_has_an_internal_code() {
    for code in RefusalCode::ALL {
        let error = EngineError::refused(Refusal::new(code, "x"));
        assert_eq!(
            error.status_code(),
            StatusCode::Internal(refusal_code(code)),
            "{code}"
        );
        assert_eq!(error.is_retryable(), code.is_retryable(), "{code}");
        assert_eq!(error.disposition(), Disposition::NotApplied);
    }
}

#[test]
fn a_busy_refusal_advises_its_wait_and_recovery_advises_a_second() {
    let busy = EngineError::refused(Refusal::busy("full", 1_000));
    assert_eq!(busy.retry_after(), Some(Duration::from_millis(1_000)));
    let recovering = EngineError::recovering("its inventory");
    assert_eq!(recovering.retry_after(), Some(RECOVERING_RETRY_AFTER));
    assert!(recovering.is_retryable());
    assert_eq!(
        recovering.status_code(),
        StatusCode::Public(PublicCode::OwnerUnavailable.answer())
    );
}

#[test]
fn a_conflict_is_a_lifecycle_conflict_and_names_the_state() {
    let error = EngineError::conflict(sandbox(), NodeState::Paused, "snapshot");
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::Conflict)
    );
    assert!(error.to_string().contains("paused"), "{error}");
    assert!(!error.is_retryable());
}

#[test]
fn an_ambiguous_create_is_not_retryable_and_another_ambiguity_is() {
    let create = EngineError::Ambiguous {
        what: "x".into(),
        create: true,
        location: snafu::location!(),
    };
    assert!(!create.is_retryable());
    assert_eq!(create.disposition(), Disposition::Indeterminate);
    assert!(EngineError::ambiguous("y").is_retryable());
}

#[test]
fn a_driver_failure_carries_its_disposition() {
    let error = EngineError::Driver {
        operation: "kill",
        source: agentrun_vmm_driver::DriverError::failed("kill", Disposition::StillRunning, "x"),
        location: snafu::location!(),
    };
    assert_eq!(error.disposition(), Disposition::StillRunning);
    assert!(!error.is_retryable());
}

#[test]
fn a_step_s_failure_that_left_nothing_is_not_applied_and_keeps_its_code() {
    let step = |error: EngineError, code: InternalCode| {
        assert_eq!(error.disposition(), Disposition::Indeterminate, "{error}");
        let undone = error.with_nothing_left();
        assert_eq!(undone.disposition(), Disposition::NotApplied, "{undone}");
        assert_eq!(undone.status_code(), StatusCode::Internal(code), "{undone}");
    };
    step(
        EngineError::Subsystem {
            subsystem: "mount plane",
            what: "set up live mounts",
            error: BoxError::new(EngineError::ArtifactUnavailable {
                what: "a volume".to_owned(),
                location: snafu::location!(),
            }),
            location: snafu::location!(),
        },
        InternalCode::ArtifactUnavailable,
    );
    step(
        EngineError::Driver {
            operation: "attach",
            source: DriverError::failed("attach", Disposition::Indeterminate, "x"),
            location: snafu::location!(),
        },
        InternalCode::VmmFailed,
    );
    // An answer that says a VM may run is not changed.
    let ambiguous = EngineError::ambiguous("y").with_nothing_left();
    assert_eq!(ambiguous.disposition(), Disposition::Indeterminate);
}

#[test]
fn the_end_of_what_an_application_wrote_fits_what_its_tenant_is_told() {
    let error = EngineError::StartFailed {
        sandbox: sandbox(),
        reason: "the application exited 1".to_owned(),
        output: Some(format!("{}the last line", "é".repeat(600))),
        location: snafu::location!(),
    };
    let told = error.public_detail().unwrap();
    assert!(told.len() <= PUBLIC_DETAIL_MAX, "{}", told.len());
    assert!(
        told.starts_with("the application did not start: the application exited 1; it wrote: é")
    );
    assert!(told.ends_with("the last line"));
}
