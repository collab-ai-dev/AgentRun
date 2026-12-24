use std::time::Duration;

use agentrun_error::{ErrorExt, HttpStatus, OperationKind, PublicCode, StatusCode};
use agentrun_internal_api::models::InternalErrorCode;

use super::*;

fn answered(code: InternalErrorCode, retryable: bool) -> ApiError {
    AnsweredSnafu {
        peer: Peer::Node("node-a".to_owned()),
        code,
        message: "node-a: /var/lib/agentrun/vms is busy".to_owned(),
        detail: None,
        retryable,
        retry_after: None,
    }
    .build()
}

#[test]
fn a_public_code_a_peer_answers_keeps_its_row() {
    let e = answered(InternalErrorCode::LifecycleConflict, false);
    assert_eq!(
        e.public_code(OperationKind::Other),
        PublicCode::LifecycleConflict
    );
    assert_eq!(e.http_status(), HttpStatus::CONFLICT);
    // What the node says is for the operator, but for the words it writes for the tenant.
    assert_eq!(
        e.public_message(OperationKind::Other),
        generic_message(PublicCode::LifecycleConflict)
    );
}

fn told(code: InternalErrorCode, words: &str) -> ApiError {
    let mut e = answered(code, false);
    if let ApiError::Answered { detail, .. } = &mut e {
        *detail = Some(words.to_owned());
    }
    e
}

#[test]
fn a_tenant_reads_the_words_a_peer_wrote_for_it_and_none_that_name_the_node() {
    let words = |e: &ApiError| e.public_message(OperationKind::Other);
    let busy = "live_fs_busy: /data is open";
    assert_eq!(words(&told(InternalErrorCode::NotCapturable, busy)), busy);
    let fixed = generic_message(PublicCode::NotCapturable);
    let long = "x".repeat(PUBLIC_DETAIL_MAX + 1);
    for unusable in ["", "node-a is busy", &long] {
        let e = told(InternalErrorCode::NotCapturable, unusable);
        assert_eq!(words(&e), fixed);
    }
    // A failure of the cell is never explained.
    assert_eq!(
        words(&told(InternalErrorCode::Internal, "the disk is broken")),
        generic_message(PublicCode::Internal)
    );
}

#[test]
fn a_peer_s_refusal_of_this_server_is_no_refusal_of_the_tenant() {
    for code in [
        InternalErrorCode::Unauthenticated,
        InternalErrorCode::Forbidden,
    ] {
        let e = answered(code, true);
        assert!(e.is_peer_credential_refused());
        let answer = e.public_answer(OperationKind::Other);
        assert_eq!(answer, PublicCode::Internal.answer(), "{code}");
        assert!(!answer.retryable);
    }
    // Where the peer tells the tenant why, it refuses what the tenant asked for.
    let e = told(InternalErrorCode::Forbidden, "the name is another tenant's");
    assert!(!e.is_peer_credential_refused());
    assert_eq!(e.public_code(OperationKind::Other), PublicCode::Forbidden);
}

#[test]
fn every_public_code_has_a_text_of_its_own() {
    let texts: std::collections::BTreeSet<&str> = PublicCode::ALL
        .iter()
        .map(|code| generic_message(*code))
        .collect();
    assert_eq!(texts.len(), PublicCode::ALL.len());
}

#[test]
fn retryability_picks_the_condition_of_the_row() {
    let e = answered(InternalErrorCode::LifecycleConflict, true);
    assert!(e.public_answer(OperationKind::Other).retryable);
    let e = answered(InternalErrorCode::SnapshotNotReady, true);
    assert_eq!(
        e.public_answer(OperationKind::Other).status,
        HttpStatus::SERVICE_UNAVAILABLE
    );
    let e = answered(InternalErrorCode::SnapshotNotReady, false);
    assert_eq!(
        e.public_answer(OperationKind::Other).status,
        HttpStatus::CONFLICT
    );
    let e = answered(InternalErrorCode::Internal, true);
    assert_eq!(
        e.public_answer(OperationKind::Other).status,
        HttpStatus::SERVICE_UNAVAILABLE
    );
}

#[test]
fn an_internal_code_maps_by_the_operation_that_met_it() {
    assert_eq!(
        peer_status(InternalErrorCode::AnchorSuperseded, None, false),
        StatusCode::Internal(agentrun_error::InternalCode::AnchorSuperseded)
    );
    let e = answered(InternalErrorCode::AnchorSuperseded, false);
    assert_eq!(
        e.public_code(OperationKind::Other),
        PublicCode::LifecycleConflict
    );
    let e = answered(InternalErrorCode::NotHere, false);
    assert_eq!(
        e.public_code(OperationKind::Other),
        PublicCode::OwnerUnavailable
    );
    let e = answered(InternalErrorCode::AttemptCancelled, false);
    assert_eq!(
        e.public_code(OperationKind::ReadOfAttempt),
        PublicCode::NotFound
    );
    assert_eq!(
        e.public_code(OperationKind::Create),
        PublicCode::CapacityUnavailable
    );
}

#[test]
fn a_code_that_never_reaches_a_client_answers_internal_with_a_fixed_text() {
    let e = answered(InternalErrorCode::NoWarm, false);
    assert_eq!(e.public_code(OperationKind::Create), PublicCode::Internal);
    assert_eq!(
        e.public_message(OperationKind::Create),
        generic_message(PublicCode::Internal)
    );
}

#[test]
fn a_peer_that_did_not_answer_is_unavailable() {
    let node = UnreachableSnafu {
        peer: Peer::Node("node-a".to_owned()),
        reason: "connection refused".to_owned(),
        sent: false,
    }
    .build();
    assert_eq!(
        node.public_code(OperationKind::Other),
        PublicCode::OwnerUnavailable
    );
    assert!(node.is_unreachable());
    assert!(
        !node
            .public_message(OperationKind::Other)
            .contains("refused")
    );
    let store = UnreachableSnafu {
        peer: Peer::Store,
        reason: "timeout".to_owned(),
        sent: true,
    }
    .build();
    let answer = store.public_answer(OperationKind::Other);
    assert_eq!(answer.code, PublicCode::CapacityUnavailable);
    assert!(answer.retryable);
}

#[test]
fn a_refusal_carries_its_attempts_and_wait() {
    let id = agentrun_identity::SandboxId::parse("ar1-tenant01-0000000000000000000000001-node0001")
        .unwrap();
    let e = ApiError::refused(PublicCode::CreateOutcomeAmbiguous, "unknown")
        .with_sandbox_ids(vec![id])
        .with_retry_after(Duration::from_secs(3));
    assert_eq!(e.sandbox_ids(), &[id]);
    assert_eq!(e.retry_after(), Some(Duration::from_secs(3)));
    let n = native(e, OperationKind::Create);
    assert_eq!(n.sandbox_ids(), &[id]);
    assert_eq!(
        n.answer(OperationKind::Create).code,
        PublicCode::CreateOutcomeAmbiguous
    );
}

#[test]
fn configuration_failures_are_internal() {
    let e = ApiError::config("bad");
    assert_eq!(e.public_code(OperationKind::Other), PublicCode::Internal);
    assert!(e.to_string().contains("bad"));
}

#[test]
fn a_call_that_never_left_or_met_a_recovery_began_nothing() {
    let unreachable = |sent| {
        UnreachableSnafu {
            peer: Peer::Node("node-a".to_owned()),
            reason: "gone".to_owned(),
            sent,
        }
        .build()
    };
    assert!(unreachable(false).never_began());
    assert!(!unreachable(true).never_began());
    let answered = |code, retryable| ApiError::Answered {
        peer: Peer::Node("node-a".to_owned()),
        code,
        message: String::new(),
        detail: None,
        retryable,
        retry_after: None,
        location: snafu::location!(),
    };
    assert!(answered(InternalErrorCode::OwnerUnavailable, true).never_began());
    assert!(!answered(InternalErrorCode::OwnerUnavailable, false).never_began());
    assert!(!answered(InternalErrorCode::LifecycleConflict, true).never_began());
}
