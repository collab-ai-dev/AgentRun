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
    let starts = stock.starts();
    starts.began();
    for slot in 0..2 {
        assert_eq!(stock.next_work(now), Work::Build);
        stock.built(slot, Duration::from_millis(1), now);
    }
    assert_eq!(stock.next_work(now), Work::Build);
    assert!(matches!(stock.next_work(now), Work::Wait(_)));
    stock.built(2, Duration::from_millis(1), now);
    starts.ended();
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

/// What a release brings back is what the next create needs: it stays, past the target too, and
/// nothing is built for it and nothing destroyed.
#[test]
fn creates_and_releases_that_keep_pace_build_and_destroy_nothing() {
    let mut stock: SlotStock<u32> = SlotStock::new(settings(3, 8, 1)).unwrap();
    let now = Instant::now();
    for slot in 0..3 {
        assert_eq!(stock.next_work(now), Work::Build);
        stock.built(slot, Duration::from_millis(1), now);
    }
    let (mut builds, mut destroys, mut next) = (0, 0, 3);
    let mut work = |stock: &mut SlotStock<u32>, now: Instant| match stock.next_work(now) {
        Work::Build => {
            builds += 1;
            stock.built(next, Duration::from_millis(1), now);
            next += 1;
        }
        Work::Recycle(slot) => stock.recycled(slot),
        Work::Destroy(_) => destroys += 1,
        Work::Wait(_) => {}
    };
    for turn in 1..=8 {
        let now = now + DESTROY_PACE * turn;
        let slot = stock.take(now).unwrap();
        work(&mut stock, now);
        let ticket = stock.release(slot, now);
        stock.retired(ticket);
        stock.exited(ticket);
        work(&mut stock, now);
    }
    assert_eq!((builds, destroys), (1, 0), "the first turn's build");
    assert_eq!((stock.ready(), stock.target()), (4, 3));
}

/// The slots a restarted process takes over are the depth its stock had grown to: they stay for
/// a whole quiet spell, which begins with the process and ends only with a demand.
#[test]
fn what_a_restart_takes_over_stays_until_a_quiet_spell_is_over() {
    let taken_over = || {
        let mut stock: SlotStock<u32> = SlotStock::new(settings(3, 8, 1)).unwrap();
        assert!((0..8).all(|slot| stock.adopt(slot)));
        stock
    };
    let begin = Instant::now();
    let mut stock = taken_over();
    assert!(matches!(stock.next_work(begin), Work::Wait(_)));
    let almost = begin + TARGET_RELAX - Duration::from_millis(1);
    assert!(matches!(stock.next_work(almost), Work::Wait(_)));
    assert_eq!((stock.ready(), stock.doomed()), (8, 0));
    assert_eq!(stock.next_work(begin + TARGET_RELAX), Work::Destroy(0));
    assert_eq!((stock.ready(), stock.doomed()), (3, 4));

    // Starts that all find a pooled process ask the stock for nothing, and are demand as well.
    let mut stock = taken_over();
    for minute in 0..20u32 {
        let now = begin + Duration::from_secs(60) * minute;
        assert!(matches!(stock.next_work(now), Work::Wait(_)));
        stock.taken_with_process(now);
    }
    assert_eq!((stock.ready(), stock.doomed()), (8, 0));

    // A slot given back unused, or lent to a process of the pool, is none.
    let mut stock = taken_over();
    for minute in 0..5u32 {
        let now = begin + Duration::from_secs(60) * minute;
        assert!(matches!(stock.next_work(now), Work::Wait(_)));
        let slot = stock.take_for_pool().unwrap();
        assert!(stock.returned_unused(slot));
    }
    assert!(matches!(
        stock.next_work(begin + TARGET_RELAX),
        Work::Destroy(_)
    ));
    assert_eq!((stock.ready(), stock.doomed()), (3, 4));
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
    let starts = stock.starts();
    starts.began();
    assert!(matches!(stock.next_work(now + DESTROY_PACE), Work::Wait(_)));
    starts.ended();
    assert_eq!(
        stock.next_work(now + DESTROY_PACE + START_QUIET),
        Work::Destroy(2)
    );
    for slot in 0..=DESTROY_URGENT as u32 {
        stock.doom(slot);
    }
    starts.began();
    assert!(matches!(stock.next_work(now), Work::Destroy(_)));
}

/// A busy node has a start nearly always: the stock makes way for a while, then goes on at its
/// pace beside them, until a quiet time lets it make way again.
#[test]
fn starts_that_follow_each_other_hold_the_stock_up_for_a_while_alone() {
    let mut stock: SlotStock<u32> = SlotStock::new(settings(0, 0, 1)).unwrap();
    let begin = Instant::now();
    let starts = stock.starts();
    for slot in 0..20 {
        stock.doom(slot);
    }
    let (mut destroyed, mut first, mut stray) = (0, None, None);
    // Each start runs into the next for a minute; a worker looks every 100 ms.
    starts.began();
    for tick in 1..=600u32 {
        let now = begin + DESTROY_PACE * tick;
        starts.began();
        starts.ended();
        if matches!(stock.next_work(now), Work::Destroy(_)) {
            destroyed += 1;
            first.get_or_insert(now);
        } else if stock.may_destroy(now) {
            stray.get_or_insert(now);
        }
    }
    assert_eq!(destroyed, 20);
    assert!(first.unwrap() - begin >= YIELD_MOST);
    assert!(first.unwrap() - begin <= YIELD_MOST + 2 * DESTROY_PACE);
    assert!(stray.is_some(), "what no slot accounts for goes as well");
    // After a quiet time it makes way for the next start again.
    starts.ended();
    assert_eq!(starts.running(), 0);
    let quiet = begin + Duration::from_secs(70);
    assert!(matches!(stock.next_work(quiet), Work::Wait(_)));
    stock.doom(20);
    starts.began();
    let next = quiet + START_QUIET;
    assert!(matches!(stock.next_work(next), Work::Wait(_)));
    // The builds too are back at their allowance after the while, not at one for good.
    let mut stock: SlotStock<u32> = SlotStock::new(settings(32, 64, 4)).unwrap();
    stock.starts().began();
    let built = |stock: &mut SlotStock<u32>, now| {
        std::iter::from_fn(|| (stock.next_work(now) == Work::Build).then_some(())).count()
    };
    for slot in 0..4 {
        stock.recycled(slot);
    }
    assert_eq!(built(&mut stock, begin), 1);
    assert_eq!(built(&mut stock, begin + YIELD_MOST), 3);
}

/// A start that began and ended between two looks of the workers counts from the look.
#[test]
fn a_start_between_two_looks_is_seen() {
    let mut stock: SlotStock<u32> = SlotStock::new(settings(0, 0, 1)).unwrap();
    let now = Instant::now();
    stock.doom(1);
    let starts = stock.starts();
    starts.began();
    starts.ended();
    assert!(matches!(stock.next_work(now), Work::Wait(_)));
    assert_eq!(stock.next_work(now + START_QUIET), Work::Destroy(1));
    // An end with no begin counts nothing below zero.
    starts.ended();
    assert_eq!(starts.running(), 0);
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
    let starts = stock.starts();
    starts.began();
    assert!(!stock.may_destroy(later), "yields to a start");
    starts.ended();
    stock.doom(1);
    let quiet = later + START_QUIET;
    assert!(!stock.may_destroy(quiet), "a slot's destruction is first");
    assert_eq!(stock.next_work(quiet), Work::Destroy(1));
    assert!(stock.may_destroy(quiet + DESTROY_PACE));
}
