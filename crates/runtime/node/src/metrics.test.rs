use agentrun_metrics::{Registry, TextEncoder};

use super::*;

#[test]
fn the_phase_families_render_with_their_names() {
    static REGISTRY: Registry = Registry::new();
    assert_eq!(REGISTRY.register_collection(&PHASES), 3);
    let mut timeline = timeline(OperationLabel::VmmKill);
    timeline.lap(PhaseLabel::KillJournal);
    drop(timeline);
    let text = TextEncoder::encode_to_string(&REGISTRY);
    assert!(text.contains("agentrun_phase_duration_seconds"), "{text}");
    assert!(
        text.contains("agentrun_operation_duration_seconds"),
        "{text}"
    );
    assert!(
        text.contains("agentrun_operation_unattributed_seconds"),
        "{text}"
    );
    assert!(text.contains("phase=\"kill_journal\""), "{text}");
    assert!(text.contains("operation=\"vmm_kill\""), "{text}");
}

#[test]
fn a_driver_s_steps_are_nested_in_its_lap() {
    let steps = StartSteps::new();
    steps.add(StartStep::Prepare, Duration::from_micros(40));
    steps.add(StartStep::Load, Duration::from_micros(900));
    let before_prepare = PHASES.phase_count(PhaseLabel::VmmPrepare);
    let before_load = PHASES.phase_count(PhaseLabel::VmmLoad);
    let before_stage = PHASES.phase_count(PhaseLabel::VmmStage);
    let mut timeline = timeline(OperationLabel::VmmRestore);
    record_steps(&mut timeline, &steps);
    assert_eq!(timeline.attributed(), Duration::ZERO);
    assert_eq!(
        PHASES.phase_count(PhaseLabel::VmmPrepare),
        before_prepare + 1
    );
    assert_eq!(PHASES.phase_count(PhaseLabel::VmmLoad), before_load + 1);
    assert_eq!(PHASES.phase_count(PhaseLabel::VmmStage), before_stage);
}

#[test]
fn readiness_splits_into_connect_handshake_and_marks() {
    let parts = ReadyParts {
        handshake: Duration::from_micros(300),
        attempts: 2,
        agent_hello: Some(Duration::from_micros(20)),
        agent_ready: Some(Duration::from_micros(180)),
    };
    let connect = PHASES.phase_nanos(PhaseLabel::AgentConnect);
    let handshake = PHASES.phase_nanos(PhaseLabel::AgentHandshake);
    let hello = PHASES.phase_count(PhaseLabel::AgentMarkHello);
    let ready = PHASES.phase_count(PhaseLabel::AgentMarkReady);
    let mut timeline = timeline(OperationLabel::SandboxRestore);
    record_ready(&mut timeline, Duration::from_millis(1), &parts);
    assert_eq!(timeline.attributed(), Duration::ZERO);
    // Other tests time the same phases at once: each sum grows by at least this wait's part.
    assert!(PHASES.phase_nanos(PhaseLabel::AgentConnect) >= connect + 700_000);
    assert!(PHASES.phase_nanos(PhaseLabel::AgentHandshake) >= handshake + 300_000);
    assert!(PHASES.phase_count(PhaseLabel::AgentMarkHello) > hello);
    assert!(PHASES.phase_count(PhaseLabel::AgentMarkReady) > ready);
}

#[test]
fn parts_of_no_attempt_record_nothing() {
    let parts = ReadyParts {
        handshake: Duration::from_millis(5),
        attempts: 0,
        agent_hello: None,
        agent_ready: None,
    };
    let mut timeline = timeline(OperationLabel::ClosureSettle);
    let connect = PHASES.phase_nanos(PhaseLabel::AgentHandshake);
    record_ready(&mut timeline, Duration::from_millis(9), &parts);
    // No other test records a 5 ms handshake alone.
    assert!(PHASES.phase_nanos(PhaseLabel::AgentHandshake) < connect + 5_000_000);
    assert_eq!(timeline.attributed(), Duration::ZERO);
}

#[test]
fn every_row_state_but_the_ended_one_is_counted_under_its_short_name() {
    let mut counted = Vec::new();
    for state in NodeState::ALL {
        match RowState::of(*state) {
            Some(label) => {
                counted.push(label);
                assert_eq!(RowState::value(label.index(), 0), state.short_name());
            }
            None => assert_eq!(*state, NodeState::Ended),
        }
    }
    assert_eq!(counted.len(), RowState::CARDINALITY);
}

#[test]
fn a_refusal_is_counted_under_its_code_or_as_other() {
    for (code, counted) in [
        (
            RefusalCode::CapacityUnavailable,
            CreateRefusal::CapacityUnavailable,
        ),
        (RefusalCode::NodeBusy, CreateRefusal::NodeBusy),
        (RefusalCode::WarmCeiling, CreateRefusal::WarmCeiling),
        (RefusalCode::StaticInfeasible, CreateRefusal::Other),
        (RefusalCode::OfferInvalidOrExpired, CreateRefusal::Other),
    ] {
        assert_eq!(CreateRefusal::from(code), counted);
    }
}
