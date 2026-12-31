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
fn a_binding_splits_into_the_wait_for_its_port_and_its_answer() {
    let bound = ServiceBound {
        connects: 3,
        connect: Duration::from_millis(900),
        sends: 1,
        request: Duration::from_millis(400),
    };
    let connect = PHASES.phase_nanos(PhaseLabel::ServiceConnect);
    let answer = PHASES.phase_nanos(PhaseLabel::ServiceAnswer);
    let binding = PHASES.phase_count(PhaseLabel::ServiceBind);
    let mut timeline = timeline(OperationLabel::SandboxRestore);
    record_bound(&mut timeline, None);
    record_bound(&mut timeline, Some(&bound));
    // Other tests time the same phases at once: each sum grows by at least this binding's part.
    assert!(PHASES.phase_nanos(PhaseLabel::ServiceConnect) >= connect + 900_000_000);
    assert!(PHASES.phase_nanos(PhaseLabel::ServiceAnswer) >= answer + 400_000_000);
    assert!(PHASES.phase_count(PhaseLabel::ServiceBind) > binding);
}

#[test]
fn readiness_splits_into_connect_handshake_and_marks() {
    let parts = ReadyParts {
        handshake: Duration::from_micros(300),
        attempts: 2,
        agent_hello: Some(Duration::from_micros(20)),
        agent_ready: Some(Duration::from_micros(180)),
        hooks: None,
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
        hooks: None,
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

#[test]
fn every_host_object_is_a_series_of_the_launches_under_its_own_name() {
    for object in HostObject::ALL {
        let label = ObjectLabel(object);
        assert!(label.index() < ObjectLabel::CARDINALITY);
        assert_eq!(ObjectLabel::value(label.index(), 0), object.as_str());
    }
}

#[test]
fn a_hook_is_counted_by_its_point_and_its_end() {
    let aborted: Result<_, ()> = Ok(HookOutcome::Aborted {
        reason: "the hook failed".to_string(),
        disks_alone_at_expiry: false,
    });
    assert_eq!(HookEnd::of(&aborted), HookEnd::Aborted);
    assert_eq!(HookEnd::of::<()>(&Ok(HookOutcome::Ran)), HookEnd::Ran);
    assert_eq!(HookEnd::of(&Err(())), HookEnd::Unreached);
    assert_eq!(
        HookAt::from(HookPoint::SourceResumed),
        HookAt::SourceResumed
    );
}

/// The host counts the CPU time of every VMM; each reading adds what came since the last.
#[test]
fn what_every_vmm_uses_together_is_added_once() {
    static REGISTRY: Registry = Registry::new();
    static OWN: EngineMetrics = EngineMetrics::new();
    REGISTRY.register_collection(&OWN);
    let usage = |cpu_usec, memory_bytes| VmUsage {
        cpu_usec,
        memory_bytes,
        ..VmUsage::default()
    };
    // Past whatever other tests of this process read.
    let base = 1 << 50;
    OWN.show_usage_of_all(&usage(base, 5));
    let before = OWN.vmm_cpu_seconds_total.value();
    OWN.show_usage_of_all(&usage(base + 2_000_000, 7));
    // A reading that was overtaken adds nothing.
    OWN.show_usage_of_all(&usage(base + 1_000_000, 6));
    assert_eq!(OWN.vmm_cpu_seconds_total.value() - before, 2_000_000);
    assert_eq!(OWN.vmm_memory_bytes.value(), 6);
    assert!(TextEncoder::encode_to_string(&REGISTRY).contains("agentrun_vmm_memory_bytes 6"));
}
