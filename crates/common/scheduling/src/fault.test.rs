use super::*;

const HALF: u32 = LEVEL_ONE / 2;

fn at(ms: u64) -> UnixMs {
    UnixMs(ms)
}

#[test]
fn a_clear_score_is_open() {
    let score = FaultScore::clear();
    assert_eq!(score.level_at(at(0)), 0);
    assert_eq!(score.band_at(at(0)), FaultBand::CLEAR);
    assert!(score.is_clear_at(at(0)));
    assert_eq!(score.gate_at(at(0), false, None), Gate::Open);
}

#[test]
fn two_faults_in_a_row_trip() {
    let mut score = FaultScore::clear();
    score.record(FaultEvent::Fault, at(1_000));
    assert_eq!(score.level_at(at(1_000)), HALF);
    assert_eq!(score.band_at(at(1_000)).get(), 4);
    assert!(!score.is_tripped_at(at(1_000)));
    score.record(FaultEvent::Fault, at(1_000));
    assert_eq!(score.level_at(at(1_000)), LEVEL_ONE / 4 * 3);
    assert_eq!(score.band_at(at(1_000)).get(), 6);
    assert!(score.is_tripped_at(at(1_000)));
}

#[test]
fn four_busy_answers_trip() {
    let mut score = FaultScore::clear();
    for count in 1..=4 {
        score.record(
            FaultEvent::Busy {
                retry_after_ms: 200,
            },
            at(0),
        );
        assert_eq!(score.is_tripped_at(at(0)), count == 4, "after {count}");
    }
}

#[test]
fn a_busy_hold_keeps_the_band_at_two_until_its_retry_after() {
    let mut score = FaultScore::clear();
    score.record(
        FaultEvent::Busy {
            retry_after_ms: 300,
        },
        at(0),
    );
    assert_eq!(score.band_at(at(0)).get(), 2);
    // The level alone, a quarter decayed a little, is band 1; the hold keeps band 2.
    assert_eq!(FaultBand::of_level(score.level_at(at(299))).get(), 1);
    assert_eq!(score.band_at(at(299)), BUSY_BAND_FLOOR);
    assert_eq!(score.band_at(at(300)).get(), 1);

    let mut short = FaultScore::clear();
    short.record(FaultEvent::Busy { retry_after_ms: 0 }, at(0));
    assert!(short.is_busy_at(at(BUSY_HOLD_MIN_MS - 1)));
    assert!(!short.is_busy_at(at(BUSY_HOLD_MIN_MS)));

    let mut long = FaultScore::clear();
    long.record(
        FaultEvent::Busy {
            retry_after_ms: 60_000,
        },
        at(0),
    );
    assert!(long.is_busy_at(at(BUSY_HOLD_MAX_MS - 1)));
    assert!(!long.is_busy_at(at(BUSY_HOLD_MAX_MS)));
}

#[test]
fn the_level_halves_every_half_life() {
    let mut score = FaultScore::clear();
    score.record(FaultEvent::Fault, at(0));
    assert_eq!(score.level_at(at(HALF_LIFE_MS)), HALF / 2);
    assert_eq!(score.level_at(at(2 * HALF_LIFE_MS)), HALF / 4);
    // Half a half-life: 2^-1/2 from the table.
    assert_eq!(
        score.level_at(at(HALF_LIFE_MS / 2)),
        HALF * 46_341 / LEVEL_ONE
    );
    // Quantized to 1/64 of a half-life: a few milliseconds change nothing.
    assert_eq!(score.level_at(at(1)), HALF);
    assert_eq!(score.level_at(at(HALF_LIFE_MS / 64 - 1)), HALF);
    assert_eq!(score.level_at(at(HALF_LIFE_MS / 64)), HALF);
    assert!(score.level_at(at(HALF_LIFE_MS / 64 + 1)) < HALF);
    let mut previous = HALF;
    for ms in (0..10 * HALF_LIFE_MS).step_by(50) {
        let level = score.level_at(at(ms));
        assert!(level <= previous, "{ms}");
        previous = level;
    }
}

#[test]
fn a_level_below_one_sixty_fourth_reads_as_none() {
    let mut score = FaultScore::clear();
    score.record(FaultEvent::Fault, at(0));
    // 1/2 after five half-lives is exactly 1/64.
    assert_eq!(score.level_at(at(5 * HALF_LIFE_MS)), NONE_BELOW);
    assert_eq!(score.level_at(at(6 * HALF_LIFE_MS)), 0);
    assert_eq!(score.level_at(at(16 * HALF_LIFE_MS)), 0);
    assert_eq!(score.level_at(at(u64::MAX)), 0);
    assert!(score.is_clear_at(at(6 * HALF_LIFE_MS)));
}

#[test]
fn an_instant_before_the_last_change_decays_nothing() {
    let mut score = FaultScore::clear();
    score.record(FaultEvent::Fault, at(10_000));
    assert_eq!(score.level_at(at(5_000)), HALF);
    // A late answer weighs from the undecayed level and keeps the later instant.
    score.record(FaultEvent::Success, at(5_000));
    assert_eq!(score.level_at(at(10_000)), HALF / 8);
}

#[test]
fn a_success_divides_by_eight_and_ends_a_trip_and_a_hold() {
    let mut score = FaultScore::clear();
    score.record(FaultEvent::Fault, at(0));
    score.record(
        FaultEvent::Busy {
            retry_after_ms: 5_000,
        },
        at(0),
    );
    score.record(FaultEvent::Fault, at(0));
    assert!(score.is_tripped_at(at(0)));
    let before = score.level_at(at(0));
    score.record(FaultEvent::Success, at(0));
    assert_eq!(score.level_at(at(0)), before / 8);
    assert!(!score.is_tripped_at(at(0)));
    assert!(!score.is_busy_at(at(0)));
    assert_eq!(score.gate_at(at(0), false, None), Gate::Open);
}

#[test]
fn a_trip_ends_once_the_level_decays_away() {
    let mut score = FaultScore::clear();
    score.record(FaultEvent::Fault, at(0));
    score.record(FaultEvent::Fault, at(0));
    assert!(score.is_tripped_at(at(5 * HALF_LIFE_MS)));
    // 3/4 after six half-lives is below 1/64.
    assert!(!score.is_tripped_at(at(6 * HALF_LIFE_MS)));
    assert_eq!(score.gate_at(at(6 * HALF_LIFE_MS), true, None), Gate::Open);
    // A fault after that starts from clear: no trip.
    score.record(FaultEvent::Fault, at(6 * HALF_LIFE_MS));
    assert!(!score.is_tripped_at(at(6 * HALF_LIFE_MS)));
}

#[test]
fn a_tripped_node_takes_one_spaced_trial() {
    let mut score = FaultScore::clear();
    score.record(FaultEvent::Fault, at(0));
    score.record(FaultEvent::Fault, at(0));
    assert_eq!(score.gate_at(at(10), false, None), Gate::Trial);
    assert_eq!(score.gate_at(at(10), true, None), Gate::Shut);
    assert_eq!(score.gate_at(at(1_500), false, Some(at(1_000))), Gate::Shut);
    assert_eq!(
        score.gate_at(at(2_000), false, Some(at(1_000))),
        Gate::Trial
    );

    let mut busy = FaultScore::clear();
    for _ in 0..4 {
        busy.record(
            FaultEvent::Busy {
                retry_after_ms: 2_000,
            },
            at(0),
        );
    }
    assert_eq!(busy.gate_at(at(1_999), false, None), Gate::Shut);
    assert_eq!(busy.gate_at(at(2_000), false, None), Gate::Trial);
}

#[test]
fn bands_are_eighths() {
    assert_eq!(FaultBand::of_level(0).get(), 0);
    assert_eq!(FaultBand::of_level(LEVEL_ONE / 8 - 1).get(), 0);
    assert_eq!(FaultBand::of_level(LEVEL_ONE / 8).get(), 1);
    assert_eq!(FaultBand::of_level(LEVEL_ONE - 1), FaultBand::WORST);
    assert_eq!(FaultBand::of_level(u32::MAX), FaultBand::WORST);
    assert_eq!(TRIP_AT, LEVEL_ONE * 5 / 8);
}
