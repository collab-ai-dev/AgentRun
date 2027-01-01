use agentrun_identity::InstanceId;

use super::*;

fn node(id: &str) -> NodeKey {
    NodeKey::new(
        NodeId::parse(id).unwrap(),
        InstanceId::parse("0190f5a87c3e7d4a9b2c1234567890ab").unwrap(),
    )
}

const BEST: Score = Score {
    traffic_degraded: false,
    fault_band: FaultBand::CLEAR,
    pressure: PressureLevel::Normal,
    at_warm_ceiling: false,
    stock_of_key: 0,
    template: TemplateDistance::Realized,
    memory: MemoryDistance::Mapped,
    fill: 0,
    stocks_lacking: 0,
};

fn ranked(id: &str, score: Score) -> RankKey {
    RankKey {
        score,
        tie: 0,
        node: node(id),
    }
}

fn best(id: &str) -> RankKey {
    ranked(id, BEST)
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
    let a = |score| ranked("a", score);
    let degraded = a(Score {
        traffic_degraded: true,
        ..BEST
    });
    let faulty = a(Score {
        fault_band: FaultBand::of_level(crate::fault::LEVEL_ONE / 2),
        ..BEST
    });
    let pressed = a(Score {
        pressure: PressureLevel::Critical,
        ..BEST
    });
    let far = a(Score {
        template: TemplateDistance::NotHeld,
        memory: MemoryDistance::None,
        ..BEST
    });
    let full = a(Score { fill: 99, ..BEST });
    let drained = a(Score {
        stocks_lacking: 4,
        ..BEST
    });
    let other_node = best("b");
    // A degraded network outranks every other key; then the fault band; then pressure.
    let worst_but_degraded = ranked(
        "z",
        Score {
            fault_band: FaultBand::WORST,
            pressure: PressureLevel::Critical,
            template: TemplateDistance::NotHeld,
            ..BEST
        },
    );
    assert!(worst_but_degraded < degraded);
    assert!(pressed < faulty);
    assert!(far < pressed);
    assert!(full < far);
    // What stands ready is the last that a node is told apart by, before the names.
    assert!(drained < full);
    assert!(other_node < drained);
    assert!(best("a") < other_node);
    let mut keys = vec![
        degraded.clone(),
        other_node.clone(),
        full.clone(),
        drained.clone(),
        faulty.clone(),
        far.clone(),
        pressed.clone(),
        best("a"),
    ];
    keys.sort();
    assert_eq!(
        keys,
        [
            best("a"),
            other_node,
            drained,
            full,
            far,
            pressed,
            faulty,
            degraded
        ]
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
fn an_unplaced_create_ends_by_its_doubt_then_its_faults_then_its_heaviest_refusal() {
    use RefusalWeight::{Fault, Ordinary, SenderDefect, SnapshotNotReady};
    let of = |unanswered, admitted_failed, store_failed, refused| {
        Unplaced::of(AttemptSummary {
            unanswered,
            admitted_failed,
            store_failed,
            refused,
        })
    };
    for refused in [
        None,
        Some(SenderDefect),
        Some(SnapshotNotReady),
        Some(Fault),
        Some(Ordinary),
    ] {
        for flag in [false, true] {
            assert_eq!(of(true, flag, flag, refused), Unplaced::OutcomeAmbiguous);
            assert_eq!(of(false, true, flag, refused), Unplaced::HostFaults);
        }
    }
    for (store_failed, refused, ends) in [
        (false, None, Unplaced::NoCapacity),
        (false, Some(Ordinary), Unplaced::NoCapacity),
        (false, Some(Fault), Unplaced::HostFaults),
        (false, Some(SnapshotNotReady), Unplaced::SnapshotNotReady),
        (false, Some(SenderDefect), Unplaced::Internal),
        (true, None, Unplaced::Internal),
        (true, Some(Ordinary), Unplaced::Internal),
        (true, Some(Fault), Unplaced::HostFaults),
        (true, Some(SnapshotNotReady), Unplaced::SnapshotNotReady),
    ] {
        assert_eq!(
            of(false, false, store_failed, refused),
            ends,
            "{store_failed} {refused:?}"
        );
    }
    assert_eq!(Unplaced::NoCapacity.to_string(), "no_capacity");
}

#[test]
fn a_refusal_for_want_of_room_outweighs_a_fault_and_a_fault_a_snapshot_not_ready() {
    let heaviest = |codes: &[RejectionCode]| codes.iter().map(|c| RefusalWeight::of(*c)).max();
    use RejectionCode as C;
    for (codes, weight) in [
        (
            &[C::SenderMismatch, C::DuplicateConflict][..],
            RefusalWeight::SenderDefect,
        ),
        (
            &[C::DuplicateConflict, C::SnapshotNotReady],
            RefusalWeight::SnapshotNotReady,
        ),
        // A version that is not on a node is the lightest: it says nothing of the node.
        (&[C::DiskVersionNotFound][..], RefusalWeight::VersionGone),
        (
            &[C::DiskVersionNotFound, C::SenderMismatch],
            RefusalWeight::SenderDefect,
        ),
        (&[C::NodeFault, C::SnapshotNotReady], RefusalWeight::Fault),
        (&[C::NodeFault, C::NodeBusy], RefusalWeight::Ordinary),
        (
            &[C::SnapshotNotReady, C::CapacityUnavailable],
            RefusalWeight::Ordinary,
        ),
        (
            &[C::SenderMismatch, C::NodeInfeasible],
            RefusalWeight::Ordinary,
        ),
    ] {
        assert_eq!(heaviest(codes), Some(weight), "{codes:?}");
    }
}

#[test]
fn a_candidate_names_its_node() {
    let candidate = Candidate {
        standing: Standing::Immediate,
        rank: best("n1"),
    };
    assert_eq!(candidate.node(), &node("n1"));
}
