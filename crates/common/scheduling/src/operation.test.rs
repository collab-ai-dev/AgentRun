use agentrun_error::{ErrorExt, InternalCode, StatusCode};

use super::*;

use OperationState as S;

/// The legal moves, apart from the moves of every non-terminal state to cancelled and failed.
const MOVES: &[(OperationState, &[OperationState])] = &[
    (S::Queued, &[S::Admitted]),
    (S::Admitted, &[S::Dispatching, S::Queued]),
    (S::Dispatching, &[S::WaitingNode, S::Committing, S::Queued]),
    (S::WaitingNode, &[S::Offered, S::Queued]),
    (S::Offered, &[S::Committing, S::WaitingNode, S::Queued]),
    (
        S::Committing,
        &[
            S::Dispatching,
            S::Indeterminate,
            S::Ready,
            S::Queued,
            S::Failed,
        ],
    ),
    (
        S::Indeterminate,
        &[S::Committing, S::Ready, S::Queued, S::Failed],
    ),
    (S::Ready, &[S::Released]),
];

#[test]
fn exactly_the_table_moves_are_legal() {
    for from in OperationState::ALL {
        for to in OperationState::ALL {
            let listed = MOVES
                .iter()
                .any(|(state, targets)| *state == from && targets.contains(&to));
            let escape = !from.is_terminal() && matches!(to, S::Cancelled | S::Failed);
            assert_eq!(from.can_move_to(to), listed || escape, "{from} -> {to}");
            assert_eq!(from.move_to(to).is_ok(), listed || escape, "{from} -> {to}");
        }
    }
}

#[test]
fn ready_is_settled_and_not_terminal() {
    assert!(S::Ready.is_settled());
    assert!(!S::Ready.is_terminal());
    assert!(S::Ready.can_move_to(S::Released));
    for terminal in [S::Released, S::Cancelled, S::Failed] {
        assert!(terminal.is_terminal());
        assert!(terminal.is_settled());
    }
    assert!(!S::Committing.is_settled());
}

#[test]
fn no_state_moves_to_itself() {
    for state in OperationState::ALL {
        assert!(!state.can_move_to(state), "{state}");
        assert!(state.move_to(state).is_err(), "{state}");
    }
}

#[test]
fn an_illegal_move_is_a_conflict() {
    let error = S::Queued.move_to(S::Ready).unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::Conflict)
    );
    assert!(error.to_string().contains("queued"));
}

#[test]
fn states_have_their_wire_text() {
    assert_eq!(
        serde_json::to_string(&S::WaitingNode).unwrap(),
        "\"waiting_node\""
    );
    for state in OperationState::ALL {
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(json, format!("\"{}\"", state.as_str()));
        assert_eq!(
            serde_json::from_str::<OperationState>(&json).unwrap(),
            state
        );
    }
}

#[test]
fn a_charge_enters_and_leaves_by_its_phase() {
    use ChargeEvent as E;
    use ChargePhase as P;
    assert_eq!(P::Admitted.on(E::Refused).unwrap(), None);
    assert_eq!(P::Admitted.on(E::CancelledBeforeDispatch).unwrap(), None);
    assert_eq!(
        P::Admitted.on(E::OutcomeUnknown).unwrap(),
        Some(P::Indeterminate)
    );
    assert_eq!(P::Admitted.on(E::Accepted).unwrap(), Some(P::Creating));
    assert_eq!(P::Indeterminate.on(E::Accepted).unwrap(), Some(P::Creating));
    assert_eq!(P::Indeterminate.on(E::Refused).unwrap(), None);
    assert_eq!(P::Indeterminate.on(E::NodeLost).unwrap(), None);
    assert_eq!(P::Creating.on(E::ReportReached).unwrap(), None);
    // A creating charge leaves when a report shows the create, or when its node is lost and no
    // report will.
    assert_eq!(P::Creating.on(E::NodeLost).unwrap(), None);
    assert!(P::Creating.on(E::Refused).is_err());
    assert!(P::Admitted.on(E::ReportReached).is_err());
    assert!(P::Indeterminate.on(E::CancelledBeforeDispatch).is_err());
}

#[test]
fn attempt_knowledge_only_moves_forward() {
    use AttemptKnowledge as K;
    assert_eq!(K::Sent.advance(K::Unknown).unwrap(), K::Unknown);
    assert_eq!(K::Sent.advance(K::Admitted).unwrap(), K::Admitted);
    assert_eq!(K::Unknown.advance(K::Refused).unwrap(), K::Refused);
    assert_eq!(K::Admitted.advance(K::Admitted).unwrap(), K::Admitted);
    assert!(K::Unknown.advance(K::Sent).is_err());
    assert!(K::Admitted.advance(K::Refused).is_err());
    assert!(K::Refused.advance(K::Admitted).is_err());
    assert!(K::Admitted.advance(K::Unknown).is_err());
    assert!(K::Refused.is_final() && K::Admitted.is_final() && !K::Unknown.is_final());
}

#[test]
fn a_failure_class_decides_the_retry() {
    use FailureClass as F;
    use RetryDecision as R;
    assert_eq!(F::Refused.decide(0, 0), R::Replace);
    assert_eq!(F::HostFault.decide(1, 500), R::Retry);
    assert_eq!(F::HostFault.decide(0, 500), R::Fail);
    assert_eq!(F::HostFault.decide(1, 0), R::Fail);
    for class in [F::GuestFault, F::Invalid, F::Ambiguous] {
        assert_eq!(class.decide(5, 5_000), R::Fail);
    }
}
