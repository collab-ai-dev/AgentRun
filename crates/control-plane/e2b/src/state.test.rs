use agentrun_api::models::SandboxState as NativeState;

use super::{NATIVE_STATES, Shown, native_states};
use crate::wire::models::SandboxState;

#[test]
fn every_native_state_maps_as_the_table_says() {
    let rows = [
        (NativeState::Running, Shown::Listed(SandboxState::Running)),
        (
            NativeState::Snapshotting,
            Shown::Listed(SandboxState::Running),
        ),
        (NativeState::Forking, Shown::Listed(SandboxState::Running)),
        (
            NativeState::RollingBack,
            Shown::Listed(SandboxState::Running),
        ),
        (NativeState::Resuming, Shown::Listed(SandboxState::Running)),
        (
            NativeState::Creating,
            Shown::ReadOnly(SandboxState::Running),
        ),
        (
            NativeState::Restoring,
            Shown::ReadOnly(SandboxState::Running),
        ),
        (NativeState::Pausing, Shown::Listed(SandboxState::Paused)),
        (NativeState::Paused, Shown::Listed(SandboxState::Paused)),
        (NativeState::Archiving, Shown::Listed(SandboxState::Paused)),
        (NativeState::Killing, Shown::Hidden),
        (NativeState::Quarantined, Shown::Hidden),
    ];
    assert_eq!(rows.len(), NATIVE_STATES.len());
    for (native, shown) in rows {
        assert_eq!(Shown::of(native), shown, "{native:?}");
    }
}

#[test]
fn a_start_in_flight_is_read_but_not_listed() {
    let shown = Shown::of(NativeState::Creating);
    assert_eq!(shown.read(), Some(SandboxState::Running));
    assert_eq!(shown.listed(), None);
    let hidden = Shown::of(NativeState::Killing);
    assert_eq!(hidden.read(), None);
    assert_eq!(hidden.listed(), None);
}

#[test]
fn a_list_asks_the_native_states_of_each_e2b_state() {
    let running = native_states(&[SandboxState::Running]);
    assert_eq!(
        running,
        vec![
            NativeState::Running,
            NativeState::Snapshotting,
            NativeState::Forking,
            NativeState::Resuming,
            NativeState::RollingBack,
        ]
    );
    let paused = native_states(&[SandboxState::Paused]);
    assert_eq!(
        paused,
        vec![
            NativeState::Pausing,
            NativeState::Paused,
            NativeState::Archiving
        ]
    );
    let both = native_states(&[]);
    assert_eq!(both.len(), running.len() + paused.len());
    assert_eq!(
        native_states(&[SandboxState::Paused, SandboxState::Running]),
        both
    );
    for hidden in [
        NativeState::Creating,
        NativeState::Restoring,
        NativeState::Killing,
        NativeState::Quarantined,
    ] {
        assert!(!both.contains(&hidden), "{hidden:?}");
    }
}
