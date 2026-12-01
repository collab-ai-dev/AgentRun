use super::*;

#[test]
fn retiring_moves_only_an_active_version() {
    assert_eq!(VersionState::Active.retire(), VersionState::Retired);
    assert_eq!(VersionState::Retired.retire(), VersionState::Retired);
    assert_eq!(VersionState::Revoked.retire(), VersionState::Revoked);
}

#[test]
fn revocation_is_irreversible_and_idempotent() {
    for state in [
        VersionState::Active,
        VersionState::Retired,
        VersionState::Revoked,
    ] {
        assert_eq!(state.revoke(), VersionState::Revoked);
        assert_eq!(state.revoke().retire(), VersionState::Revoked);
    }
}

#[test]
fn only_an_active_version_is_selectable_and_revocation_closes_bindings() {
    assert!(VersionState::Active.is_selectable());
    assert!(!VersionState::Retired.is_selectable());
    assert!(!VersionState::Revoked.is_selectable());
    assert!(VersionState::Active.keeps_bindings());
    assert!(VersionState::Retired.keeps_bindings());
    assert!(!VersionState::Revoked.keeps_bindings());
}

#[test]
fn states_have_their_wire_text() {
    for (state, text) in [
        (VersionState::Active, "active"),
        (VersionState::Retired, "retired"),
        (VersionState::Revoked, "revoked"),
    ] {
        assert_eq!(state.to_string(), text);
        assert_eq!(
            serde_json::to_string(&state).unwrap(),
            format!("\"{text}\"")
        );
    }
}

#[test]
fn publishing_is_content_idempotent() {
    let content = PolicyDigest::of(b"one");
    let other = PolicyDigest::of(b"two");
    assert_eq!(PublishOutcome::of(None, &content), PublishOutcome::Created);
    assert_eq!(
        PublishOutcome::of(Some(&content), &content),
        PublishOutcome::Unchanged
    );
    assert_eq!(
        PublishOutcome::of(Some(&other), &content),
        PublishOutcome::Conflict
    );
    assert_eq!(PublishOutcome::Created.http_status(), 201);
    assert_eq!(PublishOutcome::Unchanged.http_status(), 200);
    assert_eq!(PublishOutcome::Conflict.http_status(), 409);
}
