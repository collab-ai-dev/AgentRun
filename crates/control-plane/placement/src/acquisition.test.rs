use super::*;

fn shape(vcpu: u64) -> ResourceVector {
    ResourceVector::of(&[("vcpu", vcpu)]).unwrap()
}

#[test]
fn an_untracked_shape_is_suspect_and_observations_track_it() {
    let mut acquisition = Acquisition::new();
    assert_eq!(acquisition.pressure(&shape(1)), Pressure::Suspect);
    let starved = Census {
        fit_slots: 0,
        parked: 3,
        listed: 10,
        membership: 10,
        immediate: 0,
        feasible: 4,
    };
    assert_eq!(
        acquisition.observe(&shape(1), &starved, UnixMs(0)),
        Pressure::High
    );
    assert_eq!(acquisition.pressure(&shape(1)), Pressure::High);
    assert_eq!(acquisition.pressure(&shape(2)), Pressure::Suspect);
    acquisition.feed(&shape(2), true, UnixMs(0));
    assert_eq!(acquisition.len(), 2);
}

#[test]
fn idle_shapes_are_forgotten_and_the_table_is_bounded() {
    let mut acquisition = Acquisition::new();
    acquisition.feed(&shape(1), false, UnixMs(0));
    acquisition.feed(&shape(2), false, UnixMs(500_000));
    acquisition.prune(UnixMs(600_000));
    assert_eq!(acquisition.len(), 1);
    assert_eq!(acquisition.pressure(&shape(1)), Pressure::Suspect);

    let mut acquisition = Acquisition::new();
    for n in 0..MAX_TRACKED_SHAPES as u64 + 1 {
        acquisition.feed(&shape(n + 1), false, UnixMs(n));
    }
    assert_eq!(acquisition.len(), MAX_TRACKED_SHAPES);
    // The shape that came last is not tracked, whatever is seen of it, and none made room.
    let last = shape(MAX_TRACKED_SHAPES as u64 + 1);
    assert!(!acquisition.shapes.contains_key(&last));
    assert!(acquisition.shapes.contains_key(&shape(1)));
    let starved = Census::default();
    assert_eq!(
        acquisition.observe(&last, &starved, UnixMs(5_000)),
        Pressure::Suspect
    );
}
