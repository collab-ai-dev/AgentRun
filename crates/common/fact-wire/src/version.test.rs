use agentrun_error::{ErrorExt, InternalCode, StatusCode};

use super::FACT_PLANE;
use crate::common::v1::ContractVersion;

#[test]
fn one_major_talks_at_any_minor() {
    let later = ContractVersion { major: 1, minor: 7 };
    assert_eq!(FACT_PLANE.admit(Some(&later)).unwrap(), later);
}

#[test]
fn another_major_or_none_is_refused() {
    let error = FACT_PLANE
        .admit(Some(&ContractVersion { major: 2, minor: 0 }))
        .unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::WireMismatch)
    );
    let error = FACT_PLANE.admit(None).unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::InvalidRequest)
    );
}
