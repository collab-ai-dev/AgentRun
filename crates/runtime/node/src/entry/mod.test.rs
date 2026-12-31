use agentrun_node_store::NodeState;

use super::*;

/// The commands each state accepts, as the lifecycle's table states them, for the commands the
/// engine serves.
fn table(state: NodeState) -> &'static [Command] {
    use Command as C;
    use NodeState as S;
    match state {
        S::Creating | S::Restoring => &[C::Kill, C::CancelCreate, C::Get],
        S::Warm => &[C::Kill, C::CancelCreate, C::Get],
        S::Running => &[
            C::Pause,
            C::Snapshot,
            C::Rollback,
            C::Kill,
            C::Touch,
            C::Patch,
            C::Resize,
            C::Resume,
            C::CancelCreate,
            C::Get,
        ],
        S::Snapshotting | S::Forking | S::Pausing | S::Resuming | S::RollingBack => {
            &[C::Kill, C::CancelCreate, C::Get]
        }
        S::Paused => &[
            C::Resume,
            C::Kill,
            C::Pause,
            C::Patch,
            C::CancelCreate,
            C::Get,
        ],
        S::Archiving => &[C::Resume, C::Kill, C::CancelCreate, C::Get],
        S::Killing => &[C::Kill, C::CancelCreate, C::Get],
        S::Quarantined => &[C::Kill, C::CancelCreate, C::Get],
        S::Ended => &[C::DeleteRow, C::CancelCreate, C::Get],
    }
}

#[test]
fn every_state_accepts_exactly_its_commands() {
    for state in NodeState::ALL {
        for command in Command::ALL {
            assert_eq!(
                accepts(*state, command),
                table(*state).contains(&command),
                "{} {}",
                state.short_name(),
                command.as_str()
            );
        }
    }
}

/// The backings of a row's own execution stay in each state in which its VM may run: closing them
/// would stop the device of a living guest.
#[test]
fn only_a_row_without_a_vm_leaves_its_backings_over() {
    let without: Vec<_> = (NodeState::ALL.iter().copied())
        .filter(|state| !may_have_vm(*state))
        .collect();
    assert_eq!(
        without,
        [
            NodeState::Archiving,
            NodeState::Killing,
            NodeState::Quarantined,
            NodeState::Ended,
        ]
    );
}
