use super::*;

fn vector(entries: &[(&str, u64)]) -> ResourceVector {
    ResourceVector::of(entries).unwrap()
}

#[test]
fn a_turn_is_bounded_and_rounds_only_when_woken_to() {
    let woken = Wake {
        tick: true,
        arrival: false,
    };
    let turn = Turn::plan(10, 3, woken);
    assert_eq!((turn.answers, turn.commands, turn.round), (10, 3, true));

    let quiet = Turn::plan(10, 3, Wake::default());
    assert!(!quiet.round);

    let arrival = Turn::plan(
        0,
        0,
        Wake {
            tick: false,
            arrival: true,
        },
    );
    assert!(arrival.round);

    let busy = Turn::plan(MAX_ANSWERS_PER_TURN * 3, MAX_COMMANDS_PER_TURN + 5, woken);
    assert_eq!(busy.answers, MAX_ANSWERS_PER_TURN);
    assert_eq!(busy.commands, MAX_COMMANDS_PER_TURN);
    // More results than the bound still wait: the round waits too.
    assert!(!busy.round);

    let drained = Turn::plan(MAX_ANSWERS_PER_TURN + MAX_WAITING_RESULTS, 0, woken);
    assert!(drained.round);
}

#[test]
fn readiness_closes_after_fifty_silent_intervals() {
    let last = UnixMs(1_000);
    assert!(engine_ready(last, UnixMs(1_000 + 4_999), 100, true));
    assert!(!engine_ready(last, UnixMs(1_000 + 5_000), 100, true));
    assert!(!engine_ready(last, last, 100, false));
}

#[test]
fn round_steps_run_in_order() {
    assert_eq!(RoundStep::ALL[0], RoundStep::SettleCharges);
    assert_eq!(RoundStep::ALL[9], RoundStep::Dispatch);
    assert!(RoundStep::ALL.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(RoundStep::Grant.next(), Some(RoundStep::EndOversized));
    assert_eq!(RoundStep::Dispatch.next(), None);
}

#[test]
fn a_round_admits_until_its_room_is_spent() {
    let headroom = vector(&[("vcpu", 10_000), ("memory", 10_000)]);
    let charges = vector(&[("vcpu", 4_000)]);
    let mut round = Round::new(7, UnixMs(5), &headroom, &charges);
    assert_eq!(round.sequence(), 7);
    assert_eq!(round.started_at(), UnixMs(5));
    assert_eq!(
        round.room(),
        &vector(&[("vcpu", 6_000), ("memory", 10_000)])
    );

    let request = vector(&[("vcpu", 2_000), ("memory", 1_000)]);
    assert!(round.try_admit(&request));
    assert!(round.try_admit(&request));
    assert!(round.try_admit(&request));
    assert!(!round.try_admit(&request));
    assert_eq!(round.admitted(), 3);
    assert_eq!(round.room(), &vector(&[("vcpu", 0), ("memory", 7_000)]));
    // A smaller request still fits what is left: a head that does not fit stops nothing.
    assert!(round.try_admit(&vector(&[("memory", 7_000)])));
}

#[test]
fn no_count_caps_a_round() {
    let headroom = vector(&[("sandbox", 100_000)]);
    let mut round = Round::new(1, UnixMs(0), &headroom, &ResourceVector::new());
    let one = vector(&[("sandbox", 1)]);
    for _ in 0..100_000 {
        assert!(round.try_admit(&one));
    }
    assert!(!round.try_admit(&one));
}

#[test]
fn a_round_is_due_on_arrival_or_after_the_interval() {
    assert!(Round::is_due(UnixMs(0), UnixMs(10), 100, true));
    assert!(!Round::is_due(UnixMs(0), UnixMs(99), 100, false));
    assert!(Round::is_due(UnixMs(0), UnixMs(100), 100, false));
}
