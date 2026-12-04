use super::*;

pub(crate) fn grant(n: u8) -> GrantId {
    GrantId::from_bytes([n; 16])
}

pub(crate) fn record(n: u8, state: RecordState) -> OwnershipRecord {
    OwnershipRecord {
        version: RECORD_VERSION,
        grant_id: grant(n),
        sandbox_id: "sbx".to_string(),
        username: DESKTOP_ACCOUNT.to_string(),
        password_sha256: "00".repeat(32),
        state,
        certificate_sha256: None,
        certificate_thumbprint: None,
        revoked: Vec::new(),
    }
}

#[test]
fn a_record_round_trips_and_keeps_no_password() {
    let password = DesktopPassword::from_entropy([7; 32]);
    let mut owned = record(1, RecordState::Ready);
    owned.password_sha256 = password_digest(&password);
    owned.certificate_sha256 = Some(CertificatePin::from([9; 32]));
    let json = serde_json::to_string(&owned).unwrap();
    assert!(!json.contains(password.expose()));
    assert!(json.contains(r#""state":"ready""#));
    assert_eq!(
        serde_json::from_str::<OwnershipRecord>(&json).unwrap(),
        owned
    );
}

#[test]
fn the_revocation_history_is_bounded_and_never_evicted() {
    let mut owned = record(0, RecordState::Ready);
    for n in 0..MAX_REVOKED_GRANTS as u8 {
        owned.grant_id = grant(n);
        assert!(owned.revoke_owner());
        assert!(owned.revoke_owner(), "a repeat is no new entry");
    }
    owned.grant_id = grant(200);
    assert!(!owned.revoke_owner());
    assert_eq!(owned.revoked.len(), MAX_REVOKED_GRANTS);
    assert!(owned.revoked(&grant(0)));
}
