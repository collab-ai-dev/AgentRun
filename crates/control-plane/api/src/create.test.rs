use agentrun_cp_placement::engine::{Reason, Unplaceable};
use agentrun_error::{HttpStatus, OperationKind, PublicCode};
use agentrun_scheduling::{FailureClass, NodeErrorCode, RejectionCode, Unplaced};

use super::*;

fn code(why: Reason) -> (PublicCode, HttpStatus, bool) {
    let answer = refusal(&why).public_answer(OperationKind::Create);
    (answer.code, answer.status, answer.retryable)
}

#[test]
fn every_unplaced_create_has_its_public_answer() {
    assert_eq!(
        code(Reason::QueueFull),
        (
            PublicCode::CapacityUnavailable,
            HttpStatus::TOO_MANY_REQUESTS,
            true
        ),
        "the tenant's own queue is full"
    );
    assert_eq!(code(Reason::QuotaExceeded).0, PublicCode::QuotaExceeded);
    assert_eq!(
        code(Reason::Unsupported).0,
        PublicCode::UnsupportedCombination
    );
    assert_eq!(
        code(Reason::Unplaced(Unplaced::OutcomeAmbiguous)),
        (
            PublicCode::CreateOutcomeAmbiguous,
            HttpStatus::INTERNAL_SERVER_ERROR,
            false
        )
    );
    assert_eq!(
        code(Reason::Failed {
            class: FailureClass::Ambiguous,
            code: NodeErrorCode::Ambiguous
        })
        .0,
        PublicCode::CreateOutcomeAmbiguous
    );
    assert_eq!(
        code(Reason::Failed {
            class: FailureClass::GuestFault,
            code: NodeErrorCode::GuestNotReady
        })
        .0,
        PublicCode::SandboxNotReady
    );
    assert_eq!(
        code(Reason::Unplaced(Unplaced::NoCapacity)),
        (
            PublicCode::CapacityUnavailable,
            HttpStatus::SERVICE_UNAVAILABLE,
            true
        )
    );
    assert_eq!(
        code(Reason::DeadlineExceeded).0,
        PublicCode::CapacityUnavailable
    );
    assert_eq!(
        code(Reason::Unplaced(Unplaced::SnapshotNotReady)).0,
        PublicCode::SnapshotNotReady
    );
    assert_eq!(
        code(Reason::Rejected(RejectionCode::InvalidRequest)).0,
        PublicCode::InvalidRequest
    );
}

#[test]
fn the_default_network_is_native_with_an_empty_selection() {
    let network = default_network();
    assert_eq!(network.egress_mode, public::EgressMode::Native);
    assert_eq!(network.adapter_profile_version, 1);
    assert!(network.policy.restrictions.is_empty());
    assert!(network.policy.grants.is_none());
    let value = serde_json::to_value(&network).unwrap();
    agentrun_api::models::NetworkInput::validate(&value).unwrap();
}

use agentrun_api::validate::Validated;

#[test]
fn only_a_create_that_left_no_sandbox_gives_its_quota_charge_back() {
    let node = agentrun_scheduling::NodeKey::new(
        agentrun_identity::NodeId::parse("nodea").unwrap(),
        agentrun_identity::InstanceId::from_uuid(agentrun_identity::Uuid::from_bytes(
            1u128.to_be_bytes(),
        )),
    );
    let after = |reason: Reason, attempts: Vec<NodeKey>| Unplaceable { reason, attempts };
    // Nothing dispatched: nothing can be left.
    assert!(leaves_no_sandbox(&after(
        Reason::Unplaced(Unplaced::OutcomeAmbiguous),
        Vec::new()
    )));
    // Every attempt ended for sure.
    assert!(leaves_no_sandbox(&after(
        Reason::Unplaced(Unplaced::NoCapacity),
        vec![node.clone()]
    )));
    assert!(leaves_no_sandbox(&after(
        Reason::DeadlineExceeded,
        vec![node.clone()]
    )));
    // An attempt may still hold a sandbox: the charge waits for the reconcile.
    assert!(!leaves_no_sandbox(&after(
        Reason::Unplaced(Unplaced::OutcomeAmbiguous),
        vec![node.clone()]
    )));
    assert!(!leaves_no_sandbox(&after(
        Reason::Failed {
            class: FailureClass::Ambiguous,
            code: NodeErrorCode::Ambiguous,
        },
        vec![node.clone()]
    )));
    assert!(!leaves_no_sandbox(&after(Reason::Cancelled, vec![node])));
}
