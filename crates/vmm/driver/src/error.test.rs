use agentrun_error::{ErrorExt, InternalCode, StatusCode};

use super::*;

#[test]
fn every_failure_carries_its_disposition() {
    assert_eq!(
        DriverError::unsupported("resize", "fixed boot").disposition(),
        Disposition::NotApplied
    );
    for disposition in [
        Disposition::NotApplied,
        Disposition::Applied,
        Disposition::StillRunning,
        Disposition::Gone,
        Disposition::Indeterminate,
    ] {
        let error = DriverError::failed("snapshot", disposition, "the VMM answered 500");
        assert_eq!(error.disposition(), disposition);
        let io = DriverError::io("create", disposition, std::io::Error::other("x"));
        assert_eq!(io.disposition(), disposition);
    }
}

#[test]
fn a_known_outcome_is_a_host_fault_and_an_unknown_one_ambiguous() {
    let code = |d| DriverError::failed("pause", d, "x").status_code();
    assert_eq!(
        code(Disposition::NotApplied),
        StatusCode::Internal(InternalCode::VmmFailed)
    );
    assert_eq!(
        code(Disposition::StillRunning),
        StatusCode::Internal(InternalCode::VmmFailed)
    );
    for d in [
        Disposition::Applied,
        Disposition::Gone,
        Disposition::Indeterminate,
    ] {
        assert_eq!(code(d), StatusCode::Internal(InternalCode::Ambiguous));
    }
    assert_eq!(
        DriverError::unsupported("attach_fs", "no").status_code(),
        StatusCode::Internal(InternalCode::Unsupported)
    );
}

#[test]
fn a_failed_spawn_wait_is_retryable_after_the_time_waited() {
    let error = DriverError::retry_after("spawn", Duration::from_millis(2000), "no socket");
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert_eq!(error.retry_after(), Some(Duration::from_millis(2000)));
    assert!(error.to_string().contains("not_applied"), "{error}");
    let lines = format!("{error:?}");
    assert!(lines.starts_with("0: spawn failed"), "{lines}");
}
