//! The rules of a handoff that need no cell.

use agentrun_identity::OperationId;
use agentrun_internal_api::models as internal;

use super::restore_attempt;

#[test]
fn each_attempt_restores_under_an_operation_of_its_own() {
    let migration = OperationId::new_create();
    assert_ne!(restore_attempt(migration, 0), restore_attempt(migration, 1));
    assert_eq!(restore_attempt(migration, 2), restore_attempt(migration, 2));
}

#[test]
fn a_handoff_s_target_is_a_holder_once() {
    let instance = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1));
    let key = |node: &str| internal::NodeInstanceKey {
        node_id: node.to_owned(),
        instance_uid: instance,
    };
    let mut peers = internal::PeerHeld::new("root".to_owned(), vec![key("nodea")]);
    super::add_holder(&mut peers, &key("nodeb"));
    super::add_holder(&mut peers, &key("nodeb"));
    assert_eq!(peers.holders, [key("nodea"), key("nodeb")]);
    for n in 0..20 {
        super::add_holder(&mut peers, &key(&format!("more{n}")));
    }
    assert_eq!(peers.holders.len(), super::MOST_HOLDERS);
}

fn answered(code: internal::InternalErrorCode, retryable: bool) -> crate::error::ApiError {
    crate::error::ApiError::Answered {
        peer: crate::error::Peer::Node("node-a".to_owned()),
        code,
        message: "refused".to_owned(),
        detail: None,
        retryable,
        retry_after: None,
        location: snafu::location!(),
    }
}

#[test]
fn a_target_that_cannot_hold_the_closure_ends_the_handoff_at_once_or_at_the_window_s_end() {
    use internal::InternalErrorCode as W;
    use std::time::Duration;
    let window = Duration::from_secs(5);
    let refused = |error: &crate::error::ApiError, secs| {
        super::hold_refused(error, Duration::from_secs(secs), window)
    };
    // Refused for good: never asked again.
    let unqualified = answered(W::UnsupportedCombination, false);
    assert!(refused(&unqualified, 0));
    // No holder gave it, or no answer: asked again until the stop's window is spent.
    let ungiven = answered(W::ArtifactUnavailable, true);
    let silent = crate::error::ApiError::Unreachable {
        peer: crate::error::Peer::Store,
        reason: "timed out".to_owned(),
        sent: true,
        location: snafu::location!(),
    };
    for error in [&ungiven, &silent] {
        assert!(!refused(error, 0), "{error}");
        assert!(!refused(error, 4), "{error}");
        assert!(refused(error, 5), "{error}");
    }
}

#[test]
fn only_the_source_s_own_attempt_is_sent_again_while_its_image_is_built() {
    use internal::InternalErrorCode as W;
    let key = |node: &str, instance: u128| internal::NodeInstanceKey {
        node_id: node.to_owned(),
        instance_uid: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(instance)),
    };
    let recovery = internal::HandoffRecovery {
        source: key("nodea", 1),
        ..Default::default()
    };
    let waits = |owner, code, retryable| {
        let active = internal::ActiveAnchor {
            owner,
            ..Default::default()
        };
        super::source_waits(&recovery, &active, &answered(code, retryable))
    };
    assert!(waits(key("nodea", 1), W::ArtifactUnavailable, true));
    // It started again meanwhile, and its files are there still.
    assert!(waits(key("nodea", 9), W::ArtifactUnavailable, true));
    // Another node is passed over for the next one.
    assert!(!waits(key("nodeb", 2), W::ArtifactUnavailable, true));
    assert!(!waits(key("nodea", 1), W::ArtifactUnavailable, false));
    assert!(!waits(key("nodea", 1), W::CapacityUnavailable, true));
}
