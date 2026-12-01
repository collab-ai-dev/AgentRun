use agentrun_error::{ErrorExt, InternalCode, StatusCode};

use super::ContractVersion;

#[test]
fn one_major_talks_at_any_minor() {
    let later = ContractVersion { major: 1, minor: 4 };
    assert_eq!(ContractVersion::REMOTE.admit(Some(later)).unwrap(), later);
    assert_eq!(ContractVersion::NET.admit(Some(later)).unwrap(), later);
}

#[test]
fn another_major_or_none_is_refused() {
    let other = ContractVersion { major: 2, minor: 0 };
    let error = ContractVersion::REMOTE.admit(Some(other)).unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::WireMismatch)
    );
    assert!(ContractVersion::NET.admit(None).is_err());
}
