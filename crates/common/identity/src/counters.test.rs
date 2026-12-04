use super::*;

#[test]
fn tenancy_overflow_refuses_the_transition() {
    assert_eq!(Tenancy::BIRTH.next().unwrap(), Tenancy(1));
    assert!(Tenancy(u64::MAX).next().is_err());
}

#[test]
fn recovery_accepts_the_value_or_one_more() {
    let g = ExecutionGeneration(4);
    assert!(g.accepts_recovered(ExecutionGeneration(4)));
    assert!(g.accepts_recovered(ExecutionGeneration(5)));
    assert!(!g.accepts_recovered(ExecutionGeneration(6)));
    assert!(!g.accepts_recovered(ExecutionGeneration(3)));
}

#[test]
fn a_roster_sequence_composes_time_and_counter() {
    let s = RosterSequence::compose(5, 7);
    assert_eq!(s.ms_since_epoch(), 5);
    assert_eq!(s.counter(), 7);
}

#[test]
fn the_sequencer_never_moves_backwards_and_stores_its_floor_ahead() {
    let mut seq = RosterSequencer::resume(RosterSequence(0));
    let now = ROSTER_EPOCH_UNIX_MS + 1_000;
    let (first, floor) = seq.next(now).unwrap();
    assert_eq!(first, RosterSequence::compose(1_000, 0));
    let floor = floor.unwrap();
    assert_eq!(floor.ms_since_epoch(), 1_000 + ROSTER_FLOOR_AHEAD_MS);
    // The same millisecond counts up; a clock that steps back does not move the sequence back.
    let (second, none) = seq.next(now).unwrap();
    assert_eq!(second, RosterSequence::compose(1_000, 1));
    assert!(none.is_none());
    let (third, _) = seq.next(now - 500).unwrap();
    assert!(third > second);
    // After a restart the node resumes at the stored floor, past everything handed out.
    let mut resumed = RosterSequencer::resume(floor);
    let (after, new_floor) = resumed.next(now).unwrap();
    assert!(after >= floor && after > third);
    assert!(new_floor.unwrap() > floor);
}

#[test]
fn condemnations_start_at_one() {
    assert!(Condemnation::new(0).is_err());
    assert_eq!(Condemnation::after(None).unwrap().get(), 1);
    assert_eq!(
        Condemnation::after(Some(Condemnation::new(9).unwrap()))
            .unwrap()
            .get(),
        10
    );
}
