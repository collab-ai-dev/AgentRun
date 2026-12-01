use agentrun_identity::{InstanceId, NodeId, Uuid};
use agentrun_scheduling::{NodeErrorCode, NodeKey};

use super::*;

fn key() -> NodeKey {
    NodeKey::new(
        NodeId::parse("node-0").unwrap(),
        InstanceId::from_boot(1, Uuid::from_bytes([1; 16])),
    )
}

#[test]
fn a_charge_goes_back_only_when_no_sandbox_may_be_left() {
    let none = Unplaceable::before_any_attempt(Reason::Unplaced(Unplaced::OutcomeAmbiguous));
    assert!(leaves_no_sandbox(&none), "no attempt, no sandbox");
    let ambiguous = Unplaceable {
        reason: Reason::Unplaced(Unplaced::OutcomeAmbiguous),
        attempts: vec![key()],
    };
    assert!(!leaves_no_sandbox(&ambiguous));
    let cancelled = Unplaceable {
        reason: Reason::Cancelled,
        attempts: vec![key()],
    };
    assert!(!leaves_no_sandbox(&cancelled));
    let refused = Unplaceable {
        reason: Reason::Unplaced(Unplaced::NoCapacity),
        attempts: vec![key()],
    };
    assert!(leaves_no_sandbox(&refused));
    let failed = Unplaceable {
        reason: Reason::Failed {
            class: FailureClass::Ambiguous,
            code: NodeErrorCode::Ambiguous,
        },
        attempts: vec![key()],
    };
    assert!(!leaves_no_sandbox(&failed));
    assert!(ambiguous_reason_is_ambiguous());
}

fn ambiguous_reason_is_ambiguous() -> bool {
    ambiguous(&Reason::Unplaced(Unplaced::OutcomeAmbiguous))
        && !ambiguous(&Reason::Unplaced(Unplaced::HostFaults))
        && !ambiguous(&Reason::Cancelled)
}

#[test]
fn an_outcome_names_itself_and_its_sandboxes() {
    let s = SandboxId::create_attempt(
        TenantId::from_value(1).unwrap(),
        OperationId::from_uuid(Uuid::from_bytes([2; 16])),
        key().incarnation,
        agentrun_identity::NodeTag::from_value(1).unwrap(),
    );
    let placed = ClientOutcome::Placed {
        node: key(),
        sandbox: s,
    };
    assert_eq!(placed.name(), "placed");
    assert_eq!(placed.sandboxes(), vec![s]);
    let refused = ClientOutcome::Refused {
        answer: PublicCode::QuotaExceeded.answer(),
        sandboxes: Vec::new(),
    };
    assert_eq!(refused.name(), "refused:quota_exceeded");
    assert!(refused.sandboxes().is_empty());
    assert_eq!(
        ClientOutcome::Ambiguous { sandboxes: vec![s] }.sandboxes(),
        vec![s]
    );
    assert_eq!(ClientOutcome::Lost { sandboxes: vec![] }.name(), "lost");
}

#[test]
fn a_refusal_the_warm_controller_reads_keeps_its_code() {
    assert_eq!(
        internal_code(PublicCode::QuotaExceeded),
        InternalErrorCode::QuotaExceeded
    );
    assert_eq!(
        internal_code(PublicCode::CapacityUnavailable),
        InternalErrorCode::CapacityUnavailable
    );
    assert_eq!(
        internal_code(PublicCode::Internal),
        InternalErrorCode::Internal
    );
}
