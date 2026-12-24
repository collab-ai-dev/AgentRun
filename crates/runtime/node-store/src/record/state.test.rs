use super::{ChargeClass, NodeState};

#[test]
fn every_state_round_trips_its_stored_name() {
    assert_eq!(NodeState::ALL.len(), 14);
    for state in NodeState::ALL {
        assert_eq!(NodeState::parse(state.as_str()), Some(*state));
        assert_eq!(state.to_string(), state.as_str());
    }
    assert_eq!(
        NodeState::parse("paused"),
        None,
        "a short name is never stored"
    );
    assert_eq!(NodeState::parse(""), None);
}

#[test]
fn three_states_store_their_wire_names() {
    assert_eq!(NodeState::Restoring.as_str(), "creating_from_artifact");
    assert_eq!(NodeState::Paused.as_str(), "paused_local_ready");
    assert_eq!(NodeState::Ended.as_str(), "terminal_local");
    assert_eq!(NodeState::Ended.as_str(), NodeState::ENDED_STORED);
    let differing = NodeState::ALL
        .iter()
        .filter(|state| state.as_str() != state.short_name())
        .count();
    assert_eq!(differing, 3);
}

#[test]
fn the_charge_follows_the_state() {
    assert_eq!(NodeState::Ended.charge(), ChargeClass::Nothing);
    assert_eq!(NodeState::Paused.charge(), ChargeClass::DiskOnly);
    assert_eq!(NodeState::Archiving.charge(), ChargeClass::DiskOnly);
    assert_eq!(NodeState::Warm.charge(), ChargeClass::Full);
    assert_eq!(NodeState::Quarantined.charge(), ChargeClass::Full);
    assert!(NodeState::Running.has_deadline());
    assert!(!NodeState::Paused.has_deadline());
    assert!(!NodeState::Warm.has_deadline());
    assert!(NodeState::Killing.is_transitional());
    assert!(!NodeState::Running.is_transitional());
}

#[test]
fn a_start_is_finished_in_the_states_only_a_run_reaches() {
    let finished: Vec<&str> = NodeState::ALL
        .iter()
        .filter(|state| state.shows_finished_restore())
        .map(|state| state.short_name())
        .collect();
    assert_eq!(
        finished,
        [
            "running",
            "snapshotting",
            "forking",
            "pausing",
            "paused",
            "archiving",
            "rolling_back"
        ]
    );
}
