use std::time::{Duration, Instant};

use super::*;

fn settings(low: usize, high: usize, workers: usize) -> StockSettings {
    StockSettings {
        low_watermark: low,
        high_watermark: high,
        refill_workers: workers,
        inline_builds: 2,
    }
}

#[test]
fn settings_are_checked_and_the_urgent_floor_is_bounded() {
    assert!(settings(4, 2, 1).check().is_err());
    assert!(settings(1, 2, 0).check().is_err());
    assert!(settings(1, 2, 257).check().is_err());
    assert_eq!(StockSettings::default().urgent_floor(), 64);
    assert_eq!(settings(8, 8, 1).urgent_floor(), 1);
    assert_eq!(settings(320, 400, 1).urgent_floor(), 20);
}

#[test]
fn refills_build_up_to_the_target_within_the_allowance() {
    let mut stock: SlotStock<u32> = SlotStock::new(settings(4, 8, 2)).unwrap();
    let now = Instant::now();
    assert_eq!(stock.next_work(now), Work::Build);
    assert_eq!(stock.next_work(now), Work::Build);
    assert!(matches!(stock.next_work(now), Work::Wait(_)));
    stock.built(1, Duration::from_millis(2), now);
    stock.built(2, Duration::from_millis(2), now);
    assert_eq!(stock.next_work(now), Work::Build);
    assert_eq!(stock.next_work(now), Work::Build);
    stock.built(3, Duration::from_millis(2), now);
    stock.built(4, Duration::from_millis(2), now);
    assert_eq!(stock.ready(), 4);
    assert!(matches!(stock.next_work(now), Work::Wait(_)));
    assert_eq!(stock.take(now), Some(1));
}

#[test]
fn a_miss_raises_the_target_and_an_idle_stock_relaxes() {
    let mut stock: SlotStock<u32> = SlotStock::new(settings(1, 3, 4)).unwrap();
    let now = Instant::now();
    assert_eq!(stock.take(now), None);
    assert_eq!(stock.target(), 2);
    stock.take(now);
    stock.take(now);
    assert_eq!(stock.target(), 3);
    for slot in 0..3 {
        assert_eq!(stock.next_work(now), Work::Build);
        stock.built(slot, Duration::from_millis(1), now);
    }
    let later = now + TARGET_RELAX;
    // Back to the low watermark: the two oldest ready slots are destroyed.
    assert_eq!(stock.next_work(later), Work::Destroy(0));
    assert_eq!(stock.target(), 1);
    assert_eq!(stock.ready(), 1);
    assert_eq!(stock.doomed(), 1);
}

#[test]
fn starts_keep_refills_to_one_build_unless_the_stock_is_urgent() {
    let mut stock: SlotStock<u32> = SlotStock::new(settings(32, 64, 8)).unwrap();
    let now = Instant::now();
    // Below the urgent floor (2): every allowed build runs.
    stock.start_began(now);
    for slot in 0..2 {
        assert_eq!(stock.next_work(now), Work::Build);
        stock.built(slot, Duration::from_millis(1), now);
    }
    assert_eq!(stock.next_work(now), Work::Build);
    assert!(matches!(stock.next_work(now), Work::Wait(_)));
    stock.built(2, Duration::from_millis(1), now);
    stock.start_ended(now);
    assert_eq!(
        stock.next_work(now + Duration::from_millis(50)),
        Work::Build
    );
    assert!(matches!(
        stock.next_work(now + Duration::from_millis(50)),
        Work::Wait(_)
    ));
    // Past the quiet time the allowance applies again.
    let later = now + START_QUIET;
    assert_eq!(stock.next_work(later), Work::Build);
    assert_eq!(stock.next_work(later), Work::Build);
}

#[test]
fn a_slow_build_halves_the_allowance_and_holds_builds() {
    let mut stock: SlotStock<u32> = SlotStock::new(settings(64, 128, 8)).unwrap();
    let now = Instant::now();
    for _ in 0..8 {
        assert_eq!(stock.next_work(now), Work::Build);
    }
    stock.built(0, Duration::from_millis(2), now);
    // Slow: above 20 ms and four times the 2 ms baseline. Seven were running.
    stock.built(1, Duration::from_millis(30), now);
    assert_eq!(stock.allowance(), 3);
    // Held for the lateness (10 ms), unless urgent: the stock is above its floor of 4? No: 2
    // ready, so builds go on.
    assert_eq!(stock.ready(), 2);
    let mut urgent: SlotStock<u32> = SlotStock::new(settings(64, 128, 8)).unwrap();
    for slot in 0..4 {
        urgent.next_work(now);
        urgent.built(slot, Duration::from_millis(2), now);
    }
    urgent.next_work(now);
    urgent.built(9, Duration::from_millis(40), now);
    assert_eq!(urgent.ready(), 5);
    assert!(matches!(urgent.next_work(now), Work::Wait(_)));
    assert_eq!(
        urgent.next_work(now + Duration::from_millis(32)),
        Work::Build
    );
}

#[test]
fn a_released_slot_recycles_once_retired_and_exited_or_dies_late() {
    let mut stock: SlotStock<u32> = SlotStock::new(settings(0, 2, 1)).unwrap();
    let now = Instant::now();
    let first = stock.release(7, now);
    let second = stock.release(8, now);
    assert!(matches!(stock.next_work(now), Work::Wait(_)));
    stock.retired(first);
    assert!(matches!(stock.next_work(now), Work::Wait(_)));
    stock.exited(first);
    assert_eq!(stock.next_work(now), Work::Recycle(7));
    stock.recycled(7);
    stock.retired(second);
    assert_eq!(stock.next_work(now + RELEASE_READY), Work::Destroy(8));
    assert_eq!(stock.released(), 0);
}

#[test]
fn destruction_is_paced_and_yields_to_starts() {
    let mut stock: SlotStock<u32> = SlotStock::new(settings(0, 0, 1)).unwrap();
    let now = Instant::now();
    stock.doom(1);
    stock.doom(2);
    assert_eq!(stock.next_work(now), Work::Destroy(1));
    assert!(matches!(stock.next_work(now), Work::Wait(_)));
    stock.start_began(now);
    assert!(matches!(stock.next_work(now + DESTROY_PACE), Work::Wait(_)));
    stock.start_ended(now + DESTROY_PACE);
    assert_eq!(
        stock.next_work(now + DESTROY_PACE + START_QUIET),
        Work::Destroy(2)
    );
    for slot in 0..=DESTROY_URGENT as u32 {
        stock.doom(slot);
    }
    stock.start_began(now);
    assert!(matches!(stock.next_work(now), Work::Destroy(_)));
}

#[test]
fn inline_permits_are_bounded() {
    let mut stock: SlotStock<u32> = SlotStock::new(settings(0, 1, 1)).unwrap();
    assert!(stock.inline_permit());
    assert!(stock.inline_permit());
    assert!(!stock.inline_permit());
    stock.inline_done();
    assert!(stock.inline_permit());
    assert!(stock.adopt(1));
    assert!(!stock.adopt(2));
    assert_eq!(stock.doomed(), 1);
}

#[test]
fn a_take_for_the_pool_moves_no_target_and_an_unused_slot_comes_back_ready() {
    let mut stock = SlotStock::<u32>::new(settings(2, 8, 1)).unwrap();
    let target = stock.target();
    assert!(stock.adopt(1));
    assert!(stock.adopt(2));
    assert_eq!(stock.take_for_pool(), Some(1));
    assert_eq!(stock.target(), target, "the pool's take moves no target");
    assert_eq!(stock.take_for_pool(), Some(2));
    assert_eq!(stock.take_for_pool(), None);
    assert_eq!(stock.target(), target, "nor does a take that finds none");
    assert!(stock.returned_unused(1));
    assert_eq!(stock.ready(), 1);
}

#[test]
fn what_no_slot_accounts_for_goes_at_the_doomed_slots_pace_and_after_them() {
    let mut stock: SlotStock<u32> = SlotStock::new(settings(0, 0, 1)).unwrap();
    let now = Instant::now();
    assert!(stock.may_destroy(now));
    assert!(!stock.may_destroy(now), "one a pace");
    let later = now + DESTROY_PACE;
    stock.start_began(later);
    assert!(!stock.may_destroy(later), "yields to a start");
    stock.start_ended(later);
    stock.doom(1);
    let quiet = later + START_QUIET;
    assert!(!stock.may_destroy(quiet), "a slot's destruction is first");
    assert_eq!(stock.next_work(quiet), Work::Destroy(1));
    assert!(stock.may_destroy(quiet + DESTROY_PACE));
}
