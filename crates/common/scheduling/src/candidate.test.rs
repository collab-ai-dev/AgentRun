use agentrun_identity::InstanceId;

use super::*;

fn node(id: &str) -> NodeKey {
    NodeKey::new(
        NodeId::parse(id).unwrap(),
        InstanceId::parse("0190f5a87c3e7d4a9b2c1234567890ab").unwrap(),
    )
}

fn best(id: &str) -> RankKey {
    RankKey {
        traffic_degraded: false,
        fault_band: FaultBand::CLEAR,
        pressure: PressureLevel::Normal,
        at_warm_ceiling: false,
        stock_of_key: 0,
        template: TemplateDistance::Realized,
        memory: MemoryDistance::Mapped,
        fill: 0,
        tie: 0,
        node: node(id),
    }
}

#[test]
fn standing_tells_feasible_from_candidate() {
    assert!(!Standing::Infeasible.is_feasible());
    for standing in [Standing::Tried, Standing::Shut] {
        assert!(standing.is_feasible());
        assert!(!standing.is_candidate());
    }
    for standing in [Standing::Feasible, Standing::Immediate] {
        assert!(standing.is_feasible());
        assert!(standing.is_candidate());
    }
}

#[test]
fn rank_keys_compare_in_the_table_order() {
    let degraded = RankKey {
        traffic_degraded: true,
        ..best("a")
    };
    let faulty = RankKey {
        fault_band: FaultBand::of_level(crate::fault::LEVEL_ONE / 2),
        ..best("a")
    };
    let pressed = RankKey {
        pressure: PressureLevel::Critical,
        ..best("a")
    };
    let far = RankKey {
        template: TemplateDistance::NotHeld,
        memory: MemoryDistance::None,
        ..best("a")
    };
    let full = RankKey {
        fill: 99,
        ..best("a")
    };
    let other_node = best("b");
    // A degraded network outranks every other key; then the fault band; then pressure.
    let worst_but_degraded = RankKey {
        fault_band: FaultBand::WORST,
        pressure: PressureLevel::Critical,
        template: TemplateDistance::NotHeld,
        ..best("z")
    };
    assert!(worst_but_degraded < degraded);
    assert!(pressed < faulty);
    assert!(far < pressed);
    assert!(full < far);
    assert!(best("a") < other_node);
    let mut keys = vec![
        degraded.clone(),
        other_node.clone(),
        full.clone(),
        faulty.clone(),
        far.clone(),
        pressed.clone(),
        best("a"),
    ];
    keys.sort();
    assert_eq!(
        keys,
        [best("a"), other_node, full, far, pressed, faulty, degraded]
    );
}

#[test]
fn distances_order_nearest_first() {
    assert!(TemplateDistance::Realized < TemplateDistance::Complete);
    assert!(TemplateDistance::Complete < TemplateDistance::Registered);
    assert!(TemplateDistance::Registered < TemplateDistance::NotHeld);
    assert!(MemoryDistance::Mapped < MemoryDistance::Decoded);
    assert!(MemoryDistance::Decoded < MemoryDistance::None);
}

#[test]
fn the_stable_tie_is_fnv_with_a_mixer() {
    let operation = OperationId::parse("0190f5a87c3e7d4a9b2c1234567890ab").unwrap();
    let first = NodeId::parse("node-1").unwrap();
    let second = NodeId::parse("node-2").unwrap();
    assert_eq!(stable_tie(&operation, &first), 0xacb1_cfcd_d36c_1ce6);
    assert_eq!(
        stable_tie(&operation, &first),
        stable_tie(&operation, &first)
    );
    assert_ne!(
        stable_tie(&operation, &first),
        stable_tie(&operation, &second)
    );
}

#[test]
fn an_unplaced_create_names_the_first_reason_that_holds() {
    let all = AttemptSummary {
        unanswered: true,
        admitted_failed: true,
        all_refusals_faults: true,
        snapshot_not_ready: true,
        internal: true,
    };
    assert_eq!(Unplaced::of(all), Unplaced::OutcomeAmbiguous);
    let no_unanswered = AttemptSummary {
        unanswered: false,
        ..all
    };
    assert_eq!(Unplaced::of(no_unanswered), Unplaced::HostFaults);
    let faults_only = AttemptSummary {
        all_refusals_faults: true,
        ..AttemptSummary::default()
    };
    assert_eq!(Unplaced::of(faults_only), Unplaced::HostFaults);
    let snapshot = AttemptSummary {
        snapshot_not_ready: true,
        internal: true,
        ..AttemptSummary::default()
    };
    assert_eq!(Unplaced::of(snapshot), Unplaced::SnapshotNotReady);
    let internal = AttemptSummary {
        internal: true,
        ..AttemptSummary::default()
    };
    assert_eq!(Unplaced::of(internal), Unplaced::Internal);
    assert_eq!(
        Unplaced::of(AttemptSummary::default()),
        Unplaced::NoCapacity
    );
    assert_eq!(Unplaced::NoCapacity.to_string(), "no_capacity");
}

#[test]
fn a_candidate_names_its_node() {
    let candidate = Candidate {
        standing: Standing::Immediate,
        rank: best("n1"),
    };
    assert_eq!(candidate.node(), &node("n1"));
}
