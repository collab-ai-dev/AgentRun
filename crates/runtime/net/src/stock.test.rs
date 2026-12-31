use std::time::{Duration, Instant};

use super::*;

const FAST: Duration = Duration::from_millis(1);

fn settings(low: usize, high: usize) -> StockSettings {
    StockSettings {
        low_watermark: low,
        high_watermark: high,
        refill_workers: 4,
        inline_builds: 2,
    }
}

fn stock(low: usize, high: usize) -> SlotStock<u32> {
    SlotStock::new(settings(low, high)).unwrap()
}

/// A stock of `slots` ready ones, 0 the oldest.
fn stocked(low: usize, high: usize, slots: u32, now: Instant) -> SlotStock<u32> {
    let mut stock = stock(low, high);
    for slot in 0..slots {
        assert!(stock.returned_unused(slot, now));
    }
    stock
}

/// The builds that begin now, as many as may.
fn begin(stock: &mut SlotStock<u32>, now: Instant, busy: bool) -> Vec<BuildTicket> {
    std::iter::from_fn(|| match stock.next_work(now, busy) {
        Work::Build(ticket) => Some(ticket),
        other => {
            assert!(matches!(other, Work::Idle(_)), "{other:?}");
            None
        }
    })
    .collect()
}

fn idle(stock: &mut SlotStock<u32>, now: Instant, busy: bool) -> Option<Duration> {
    match stock.next_work(now, busy) {
        Work::Idle(bound) => bound,
        other => panic!("expected nothing to do, got {other:?}"),
    }
}

fn tap(name: &str) -> IfName {
    IfName::new(name).unwrap()
}

#[test]
fn settings_are_checked_and_the_urgent_floor_is_bounded() {
    let refused = [
        settings(4, 2),
        StockSettings {
            refill_workers: 0,
            ..settings(1, 2)
        },
        StockSettings {
            refill_workers: 65,
            ..settings(1, 2)
        },
        StockSettings {
            inline_builds: 0,
            ..settings(1, 2)
        },
        StockSettings {
            inline_builds: 65,
            ..settings(1, 2)
        },
    ];
    for settings in refused {
        assert!(settings.check().is_err(), "{settings:?}");
    }
    assert!(settings(0, 0).check().is_ok());
    assert_eq!(StockSettings::default().urgent_floor(), 64);
    assert_eq!(settings(8, 8).urgent_floor(), 1);
    assert_eq!(settings(320, 400).urgent_floor(), 20);
}

#[test]
fn refills_build_up_to_the_target_and_then_rest() {
    let mut stock = stock(4, 8);
    let now = Instant::now();
    let builds = begin(&mut stock, now, false);
    assert_eq!(builds.len(), 4, "no build proved slow yet");
    assert!(!stock.is_short() && !stock.has_more());
    for (slot, ticket) in (0..).zip(builds) {
        assert_eq!(stock.built(ticket, slot, FAST, now), None);
    }
    assert_eq!((stock.ready(), stock.building()), (4, 0));
    assert_eq!(
        idle(&mut stock, now, false),
        None,
        "only an event brings work"
    );
    assert_eq!(stock.take(now), Some(0), "the oldest first");
    assert!(stock.has_more());
    assert!(matches!(stock.next_work(now, false), Work::Build(_)));
}

#[test]
fn a_miss_raises_the_target_and_a_quiet_stock_relaxes() {
    let mut stock = stock(1, 3);
    let now = Instant::now();
    for (before, after) in [(1, 2), (2, 3), (3, 3)] {
        assert_eq!(stock.take(now), None);
        assert_eq!(stock.target(), before);
        stock.missed(now);
        assert_eq!(stock.target(), after);
    }
    for (slot, ticket) in (0..).zip(begin(&mut stock, now, false)) {
        stock.built(ticket, slot, FAST, now);
    }
    assert_eq!(stock.ready(), 3);
    assert_eq!(idle(&mut stock, now, false), Some(TARGET_RELAX));
    // Back to the low watermark: the two oldest ready slots are destroyed.
    let later = now + TARGET_RELAX;
    assert_eq!(stock.next_work(later, false), Work::Destroy(0));
    assert_eq!((stock.target(), stock.ready(), stock.doomed()), (1, 1, 1));
}

#[test]
fn starts_keep_refills_to_one_build_unless_the_stock_is_urgent() {
    let now = Instant::now();
    // At the urgent floor (2 of 32): one build beside a start.
    let mut calm = stocked(32, 64, 2, now);
    assert_eq!(begin(&mut calm, now, true).len(), 1);
    assert_eq!(begin(&mut calm, now, false).len(), 29);
    // Below it every allowed build runs.
    let mut urgent = stocked(32, 64, 1, now);
    assert_eq!(begin(&mut urgent, now, true).len(), 31);
}

/// What a release brings back is what the next create needs: it stays, past the target too, and
/// nothing is built for it and nothing destroyed.
#[test]
fn creates_and_releases_that_keep_pace_build_and_destroy_nothing() {
    let now = Instant::now();
    let mut stock = stocked(3, 8, 3, now);
    let (mut builds, mut destroys, mut next) = (0, 0, 3);
    let mut work = |stock: &mut SlotStock<u32>, now: Instant| match stock.next_work(now, false) {
        Work::Build(ticket) => {
            builds += 1;
            stock.built(ticket, next, FAST, now);
            next += 1;
        }
        Work::Recycle(slot) => stock.recycled(slot, now),
        Work::Destroy(_) => destroys += 1,
        other => assert!(matches!(other, Work::Idle(_)), "{other:?}"),
    };
    for turn in 1..=8 {
        let now = now + DESTROY_PACE * turn;
        let slot = stock.take(now).unwrap();
        work(&mut stock, now);
        let ticket = stock.release(slot, false, false, now).unwrap();
        assert!(!stock.retired(ticket), "its VMM still runs");
        assert!(stock.exited(ticket));
        work(&mut stock, now);
    }
    assert_eq!((builds, destroys), (1, 0), "the first turn's build");
    assert_eq!((stock.ready(), stock.target()), (4, 3));
}

/// The slots a restarted process takes over are the depth its stock had grown to: they stay for
/// a whole quiet spell, which begins with the process and ends only with a demand.
#[test]
fn what_a_restart_takes_over_stays_until_a_quiet_spell_is_over() {
    let now = Instant::now();
    let mut stock = stock(3, 8);
    assert!((0..8).all(|slot| stock.adopt(slot)));
    assert!(!stock.adopt(8), "past the high watermark");
    let mut attaches = Vec::new();
    let last = loop {
        match stock.next_work(now, false) {
            Work::Attach(attaching, ticket) => attaches.push((attaching.slot, ticket)),
            other => break other,
        }
    };
    assert_eq!((attaches.len(), last), (8, Work::Destroy(8)));
    stock.destroyed();
    for (slot, ticket) in attaches {
        stock.attached(ticket, slot, FAST, now);
    }
    let almost = now + TARGET_RELAX - FAST;
    assert_eq!(idle(&mut stock, almost, false), Some(FAST));
    assert_eq!((stock.ready(), stock.doomed()), (8, 0));
    let over = now + TARGET_RELAX;
    assert_eq!(stock.next_work(over, false), Work::Destroy(0));
    assert_eq!((stock.ready(), stock.doomed()), (3, 4));

    // Starts that all find a pooled process ask the stock for nothing, and are demand as well.
    let mut stock = stocked(3, 8, 8, now);
    for minute in 0..20u32 {
        let now = now + Duration::from_secs(60) * minute;
        assert!(idle(&mut stock, now, false).is_some());
        stock.taken_with_process(now);
    }
    assert_eq!((stock.ready(), stock.doomed()), (8, 0));
}

/// The queue of a slot another process still holds is asked for again, a few times; any other
/// failure is the slot's end.
#[test]
fn a_slot_whose_queue_is_held_is_attached_again_shortly() {
    let mut stock = stock(0, 4);
    let mut now = Instant::now();
    assert!(stock.adopt(7));
    for attempt in 1..=ATTACH_TRIES {
        let Work::Attach(attaching, ticket) = stock.next_work(now, false) else {
            panic!("attempt {attempt}");
        };
        stock.attach_failed(ticket, attaching, true, now);
        if attempt < ATTACH_TRIES {
            assert_eq!(idle(&mut stock, now, false), Some(ATTACH_AGAIN));
            now += ATTACH_AGAIN;
        }
    }
    assert_eq!(stock.next_work(now, false), Work::Destroy(7));
    let mut stock = self::stock(0, 4);
    assert!(stock.adopt(8));
    if let Work::Attach(attaching, ticket) = stock.next_work(now, false) {
        stock.attach_failed(ticket, attaching, false, now);
    }
    assert_eq!(stock.next_work(now, false), Work::Destroy(8));
}

#[test]
fn a_slow_build_holds_the_next_and_failures_do_for_ever_longer() {
    let mut stock = stock(64, 128);
    let now = Instant::now();
    let builds = begin(&mut stock, now, false);
    assert_eq!(builds.len(), 64);
    stock.built(builds[0], 0, Duration::from_millis(2), now);
    // Slow: above 20 ms and four times the 2 ms of a fast one.
    stock.built(builds[1], 1, Duration::from_millis(30), now);
    assert_eq!(stock.allowance(), 32);
    for ticket in &builds[2..40] {
        assert_eq!(
            stock.build_failed(*ticket, now).is_some(),
            *ticket == builds[2]
        );
    }
    let held = idle(&mut stock, now, false).unwrap();
    assert!(held > Duration::from_secs(4), "{held:?}");
    assert_eq!(begin(&mut stock, now + held, false).len(), 8);
    // The first that works again tells how many failed.
    let told = stock.built(builds[40], 2, FAST, now).unwrap();
    assert_eq!(told.failures, 38);
}

/// With no generation to give, builds and recycles wait for the sweep that brings some back, and
/// ask again by themselves where none says so.
#[test]
fn spent_pools_hold_builds_and_recycles_until_a_sweep() {
    let now = Instant::now();
    let mut stock = stock(1, 4);
    let ticket = begin(&mut stock, now, false)[0];
    stock.build_waits(ticket, now);
    assert_eq!(stock.release(5, true, true, now), None);
    assert!(!stock.has_more());
    assert_eq!(idle(&mut stock, now, false), Some(SPENT_RECHECK));
    stock.swept();
    assert_eq!(stock.next_work(now, false), Work::Recycle(5));
    stock.recycle_waits(5, now);
    assert_eq!(idle(&mut stock, now, false), Some(SPENT_RECHECK));
    assert_eq!(
        stock.next_work(now + SPENT_RECHECK, false),
        Work::Recycle(5),
        "first in line, and at the latest then"
    );
    stock.recycle_failed(5);
    assert_eq!((stock.recycling(), stock.doomed()), (0, 1));
}

#[test]
fn a_released_slot_recycles_once_retired_and_exited_or_dies_late() {
    let mut stock = stock(0, 2);
    let now = Instant::now();
    let first = stock.release(7, false, false, now).unwrap();
    let second = stock.release(8, false, true, now).unwrap();
    assert_eq!(idle(&mut stock, now, false), Some(RELEASE_READY));
    assert!(!stock.retired(first));
    assert!(stock.exited(first));
    assert!(!stock.exited(first), "told once");
    assert_eq!(
        stock.next_work(now, true),
        Work::Recycle(7),
        "beside starts too"
    );
    stock.recycled(7, now);
    assert!(stock.take_given_up().is_empty());
    assert_eq!(
        stock.next_work(now + RELEASE_READY, false),
        Work::Destroy(8)
    );
    assert_eq!(stock.take_given_up(), [second]);
    assert!(!stock.retired(second), "too late");
    assert_eq!(stock.released(), 0);
}

/// Released slots are bounded: the oldest that wait for something go first, and those that wait
/// for a worker alone after them.
#[test]
fn too_many_released_slots_are_destroyed_oldest_first() {
    let now = Instant::now();
    let mut stock = stock(0, 0);
    // A stock that keeps none has nothing to recycle into: spent pools leave them all waiting.
    stock.spent_until = Some(now + SPENT_RECHECK);
    for slot in 0..40 {
        assert_eq!(stock.release(slot, true, true, now), None);
    }
    let waiting: Vec<_> = (40..80)
        .filter_map(|slot| stock.release(slot, false, false, now))
        .collect();
    assert_eq!(stock.next_work(now, false), Work::Destroy(40));
    assert_eq!(stock.take_given_up(), waiting[..16]);
    assert_eq!(stock.released(), 64);
    for slot in 80..130 {
        stock.release(slot, true, true, now);
    }
    stock.next_work(now, false);
    assert_eq!(stock.released(), 64);
    assert_eq!(stock.take_given_up(), waiting[16..]);
    assert_eq!(stock.clean.front(), Some(&26), "the oldest of the rest");
}

#[test]
fn destruction_is_paced_one_at_a_time_and_yields_to_starts() {
    let mut stock = stock(0, 0);
    let now = Instant::now();
    for slot in 1..=3 {
        stock.doom(slot, Doom::Surplus);
    }
    assert_eq!(stock.next_work(now, false), Work::Destroy(1));
    let later = now + DESTROY_PACE;
    assert!(!stock.has_more());
    assert_eq!(idle(&mut stock, later, false), None, "one runs still");
    stock.destroyed();
    assert_eq!(idle(&mut stock, now, false), Some(DESTROY_PACE));
    assert_eq!(idle(&mut stock, later, true), Some(DESTROY_PACE), "a start");
    assert_eq!(stock.next_work(later, false), Work::Destroy(2));
    stock.destroyed();
    // Too many of them go on beside starts.
    for slot in 0..=DESTROY_URGENT as u32 {
        stock.doom(slot, Doom::Late);
    }
    let next = later + DESTROY_PACE;
    assert_eq!(stock.next_work(next, true), Work::Destroy(3));
}

/// A busy node has a start nearly always: the stock makes way for a while, then goes on at its
/// pace beside them, until a quiet time lets it make way again.
#[test]
fn starts_that_follow_each_other_hold_the_stock_up_for_a_while_alone() {
    let begun = Instant::now();
    let mut stock = stock(0, 0);
    for slot in 0..20 {
        stock.doom(slot, Doom::Surplus);
    }
    let (mut destroyed, mut first) = (0, None);
    for tick in 1..=600u32 {
        let now = begun + DESTROY_PACE * tick;
        if let Work::Destroy(_) = stock.next_work(now, true) {
            stock.destroyed();
            destroyed += 1;
            first.get_or_insert(now);
        }
    }
    assert_eq!(destroyed, 20);
    let first = first.unwrap() - begun;
    assert!(first >= YIELD_MOST && first <= YIELD_MOST + 2 * DESTROY_PACE);
    // After a quiet time it makes way for the next start again.
    let quiet = begun + Duration::from_secs(70);
    assert_eq!(idle(&mut stock, quiet, false), None);
    stock.doom(20, Doom::Surplus);
    assert_eq!(idle(&mut stock, quiet, true), Some(DESTROY_PACE));
    // The builds too are back at their allowance after the while, not at one for good.
    let mut stock = stocked(32, 64, 4, begun);
    assert_eq!(begin(&mut stock, begun, true).len(), 1);
    assert_eq!(begin(&mut stock, begun + YIELD_MOST, true).len(), 27);
}

#[test]
fn inline_permits_are_bounded() {
    let mut stock = stock(0, 1);
    assert!(stock.inline_permit());
    assert!(stock.inline_permit());
    assert!(!stock.may_build_inline() && !stock.inline_permit());
    stock.inline_done();
    assert_eq!(stock.inline_running(), 1);
    assert!(stock.inline_permit());
}

/// A process of the pool waits for a slot as long as a start might need it.
#[test]
fn the_process_pool_takes_what_starts_leave() {
    let now = Instant::now();
    let mut stock = stocked(32, 64, 3, now);
    let target = stock.target();
    assert_eq!(stock.take_for_pool(now, 1, false), None, "a start waits");
    assert_eq!(stock.take_for_pool(now, 0, true), Some(0));
    assert_eq!(stock.take_for_pool(now, 0, true), None, "the urgent floor");
    assert_eq!(stock.take_for_pool(now, 0, false), Some(1));
    assert_eq!(stock.take_for_pool(now, 0, false), Some(2));
    assert_eq!(stock.take_for_pool(now, 0, false), None);
    assert_eq!(stock.target(), target, "no demand of its own");
    assert!(stock.returned_unused(1, now));
    assert_eq!(stock.ready(), 1);
    // Past the high watermark an unused one is destroyed, save at the stop.
    let mut full = stocked(1, 1, 1, now);
    assert!(!full.returned_unused(8, now));
    full.returned_at_stop(9);
    assert_eq!((full.ready(), full.doomed()), (2, 1));
}

/// A link of no slot goes after the doomed slots, at their pace; one that stays is tried again,
/// later each time.
#[test]
fn a_stray_link_goes_after_the_doomed_and_is_tried_again() {
    let mut stock = stock(0, 0);
    let now = Instant::now();
    stock.stray(tap("arx1"), now);
    stock.doom(1, Doom::NotLent);
    assert_eq!(stock.next_work(now, false), Work::Destroy(1));
    stock.destroyed();
    let mut at = now + DESTROY_PACE;
    for wait in [1, 10, 60, 60] {
        let Work::Remove(stray) = stock.next_work(at, false) else {
            panic!("the link's turn, before the wait of {wait} s");
        };
        assert_eq!(stray.tap, tap("arx1"));
        stock.destroyed();
        stock.stray_stays(stray, at);
        assert_eq!(idle(&mut stock, at, false), Some(Duration::from_secs(wait)));
        at += Duration::from_secs(wait);
    }
    assert_eq!(stock.strays(), 1);
}

#[test]
fn a_stop_takes_every_slot_with_what_is_to_become_of_it() {
    let now = Instant::now();
    let mut stock = stocked(4, 8, 2, now);
    assert!(stock.adopt(2));
    stock.release(3, true, true, now);
    let ticket = stock.release(4, true, false, now);
    stock.doom(5, Doom::Late);
    assert_eq!(stock.slots(), 6);
    let drained = stock.drain();
    assert_eq!(drained.ready, [0, 1, 2]);
    assert_eq!(drained.released, [(None, 3), (ticket, 4)]);
    assert_eq!(drained.doomed, [5]);
    assert_eq!(stock.slots(), 0);
}
