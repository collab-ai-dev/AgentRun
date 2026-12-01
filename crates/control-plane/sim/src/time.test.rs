use agentrun_cp_admin::clock::Clock as _;

use super::*;

#[test]
fn the_clock_starts_at_the_epoch_and_never_moves_back() {
    let clock = SimClock::new();
    assert_eq!(clock.now(), UnixMs(EPOCH_MS));
    assert_eq!(clock.elapsed(), Duration::ZERO);
    assert_eq!(clock.advance_to(UnixMs(EPOCH_MS + 250)), 250);
    assert_eq!(clock.advance_to(UnixMs(EPOCH_MS + 100)), 0);
    assert_eq!(clock.now(), UnixMs(EPOCH_MS + 250));
    let shared = clock.clone();
    shared.advance_to(UnixMs(EPOCH_MS + 1_000));
    assert_eq!(clock.elapsed(), Duration::from_secs(1));
}

#[test]
fn the_worker_and_the_store_read_the_same_instant() {
    let clock = SimClock::new();
    clock.advance_to(UnixMs(EPOCH_MS + 42));
    assert_eq!(
        agentrun_cp_admin::clock::Clock::now_ms(&clock),
        clock.now_i64()
    );
    assert_eq!(clock.monotonic(), Duration::from_millis(42));
    assert_eq!(
        agentrun_cp_store::backend::Clock::now_ms(&clock),
        clock.now_i64()
    );
}
