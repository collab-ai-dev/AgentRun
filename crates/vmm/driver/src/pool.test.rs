use agentrun_vmm_ir::JailNetwork;

use super::*;

const ISOLATED: JailShape = JailShape::new(JailNetwork::Isolated, false);
const ISOLATED_RESIZABLE: JailShape = JailShape::new(JailNetwork::Isolated, true);
const JAILED: JailShape = JailShape::new(JailNetwork::Jailed, false);
const JAILED_RESIZABLE: JailShape = JailShape::new(JailNetwork::Jailed, true);

fn small() -> PoolConfig {
    PoolConfig {
        low_watermark: 4,
        high_watermark: 10,
        resizable_percent: 25,
        refill_concurrency: 4,
        ..PoolConfig::default()
    }
}

fn fill<S>(pool: &mut ProcessPool<S>, now: Instant, mut make: impl FnMut() -> S) {
    loop {
        let planned = pool.plan_builds(now);
        if planned.is_empty() {
            return;
        }
        for reservation in planned {
            let slot = make();
            assert!(
                pool.settle(
                    reservation,
                    BuildOutcome::Built {
                        slot,
                        took: Duration::from_millis(10)
                    },
                    now
                )
                .is_none()
            );
        }
    }
}

#[test]
fn the_default_floors_and_shares_are_the_designs() {
    let config = PoolConfig::default();
    config.check().unwrap();
    assert_eq!(config.resizable_floor(), 103);
    assert_eq!(config.resizable_share(), 205);
    let now = Instant::now();
    let pool: ProcessPool<u32> = ProcessPool::new(config, &JailShape::ALL, now).unwrap();
    assert_eq!(pool.floor(ISOLATED), Some(1024));
    assert_eq!(pool.floor(JAILED_RESIZABLE), Some(103));
    // Every sibling's floor is held: no partition grows past its own floor.
    assert_eq!(pool.ceiling(ISOLATED), Some(1024));
    assert_eq!(pool.ceiling(ISOLATED_RESIZABLE), Some(103));
}

#[test]
fn bad_settings_are_refused() {
    let now = Instant::now();
    for config in [
        PoolConfig {
            low_watermark: 3,
            high_watermark: 2,
            ..PoolConfig::default()
        },
        PoolConfig {
            resizable_percent: 101,
            ..PoolConfig::default()
        },
        PoolConfig {
            refill_concurrency: 0,
            ..PoolConfig::default()
        },
        PoolConfig {
            backoff_min: Duration::ZERO,
            ..PoolConfig::default()
        },
    ] {
        assert!(ProcessPool::<u32>::new(config, &[ISOLATED], now).is_err());
    }
    assert!(ProcessPool::<u32>::new(small(), &[ISOLATED, ISOLATED], now).is_err());
}

#[test]
fn a_take_never_waits_and_a_miss_raises_the_target_to_the_ceiling() {
    let now = Instant::now();
    let mut pool: ProcessPool<u32> = ProcessPool::new(small(), &[ISOLATED], now).unwrap();
    assert_eq!(pool.ceiling(ISOLATED), Some(10));
    assert_eq!(pool.take(ISOLATED, now), Take::Miss);
    assert_eq!(pool.target(ISOLATED), Some(5));
    let mut n = 0;
    fill(&mut pool, now, || {
        n += 1;
        n
    });
    assert_eq!(pool.ready(ISOLATED), 5);
    // The oldest ready slot goes first.
    assert_eq!(pool.take(ISOLATED, now), Take::Slot(1));
    for _ in 0..20 {
        let _ = pool.take(ISOLATED, now);
    }
    assert_eq!(pool.target(ISOLATED), Some(10));
    // A shape the pool does not stock is a miss and moves nothing.
    assert_eq!(pool.take(JAILED, now), Take::Miss);
    assert_eq!(pool.target(JAILED), None);
}

#[test]
fn a_partition_grows_into_what_its_siblings_floors_leave_and_never_takes_one() {
    let now = Instant::now();
    let mut pool: ProcessPool<u32> =
        ProcessPool::new(small(), &[ISOLATED, ISOLATED_RESIZABLE], now).unwrap();
    // Floors: 4 and ceil(4 * 25%) = 1. Share of resizables: ceil(10 * 25%) = 3.
    assert_eq!(pool.floor(ISOLATED_RESIZABLE), Some(1));
    assert_eq!(pool.ceiling(ISOLATED), Some(9));
    assert_eq!(pool.ceiling(ISOLATED_RESIZABLE), Some(3));
    for _ in 0..10 {
        let _ = pool.take(ISOLATED_RESIZABLE, now);
    }
    assert_eq!(pool.target(ISOLATED_RESIZABLE), Some(3));
    assert_eq!(pool.ceiling(ISOLATED), Some(7));
    for _ in 0..10 {
        let _ = pool.take(ISOLATED, now);
    }
    assert_eq!(pool.target(ISOLATED), Some(7));
}

#[test]
fn an_idle_partition_falls_back_to_its_floor_ending_its_oldest() {
    let start = Instant::now();
    let mut pool: ProcessPool<u32> = ProcessPool::new(small(), &[ISOLATED], start).unwrap();
    for _ in 0..3 {
        let _ = pool.take(ISOLATED, start);
    }
    let mut n = 0;
    fill(&mut pool, start, || {
        n += 1;
        n
    });
    assert_eq!(pool.ready(ISOLATED), 7);
    assert!(pool.tick(start + Duration::from_secs(299)).is_empty());
    let ended = pool.tick(start + Duration::from_secs(300));
    assert_eq!(ended, [1, 2, 3]);
    assert_eq!(pool.target(ISOLATED), Some(4));
    assert_eq!(pool.ready(ISOLATED), 4);
}

#[test]
fn refill_is_bounded_split_and_settled_once() {
    let now = Instant::now();
    let mut pool: ProcessPool<u32> = ProcessPool::new(small(), &[ISOLATED, JAILED], now).unwrap();
    let planned = pool.plan_builds(now);
    assert_eq!(planned.len(), 4);
    let isolated = planned.iter().filter(|r| r.shape() == ISOLATED).count();
    assert_eq!(isolated, 2, "the workers are split across the partitions");
    assert!(pool.plan_builds(now).is_empty(), "every worker is busy");
    let mut planned = planned.into_iter();
    let first = planned.next().unwrap();
    let shape = first.shape();
    pool.settle(first, BuildOutcome::Failed, now);
    assert_eq!(pool.building(shape), 1);
    // The failed partition backs off; the other one takes the free worker.
    let next = pool.plan_builds(now);
    assert_eq!(next.len(), 1);
    assert_ne!(next[0].shape(), shape);
    let later = pool.plan_builds(now + Duration::from_millis(100));
    assert!(later.is_empty(), "no worker is free");
    for r in planned.chain(next) {
        pool.settle(
            r,
            BuildOutcome::Built {
                slot: 0,
                took: Duration::from_millis(10),
            },
            now,
        );
    }
    let after_backoff = pool.plan_builds(now + Duration::from_millis(100));
    assert!(after_backoff.iter().any(|r| r.shape() == shape));
}

#[test]
fn a_failed_partition_backs_off_doubling_to_the_maximum() {
    let now = Instant::now();
    let config = PoolConfig {
        refill_concurrency: 1,
        ..small()
    };
    let mut pool: ProcessPool<u32> = ProcessPool::new(config, &[ISOLATED], now).unwrap();
    let mut at = now;
    let mut reservation = pool.plan_builds(at).pop().unwrap();
    for wait_ms in [100, 200, 400, 800, 1600, 3200, 5000, 5000] {
        pool.settle(reservation, BuildOutcome::Failed, at);
        let wait = Duration::from_millis(wait_ms);
        assert!(
            pool.plan_builds(at + wait - Duration::from_millis(1))
                .is_empty()
        );
        at += wait;
        reservation = pool.plan_builds(at).pop().unwrap();
    }
    // A build that lands resets the backoff.
    pool.settle(
        reservation,
        BuildOutcome::Built {
            slot: 1,
            took: Duration::from_millis(5),
        },
        at,
    );
    assert_eq!(pool.plan_builds(at).len(), 1);
}

#[test]
fn hot_work_holds_refill_to_one_build_and_slow_builds_halve_it() {
    let now = Instant::now();
    let config = PoolConfig {
        refill_concurrency: 8,
        low_watermark: 64,
        high_watermark: 64,
        ..PoolConfig::default()
    };
    let mut pool: ProcessPool<u32> = ProcessPool::new(config, &[ISOLATED], now).unwrap();
    pool.begin_hot_work();
    assert_eq!(pool.parallel_builds(now), 1);
    pool.end_hot_work(now);
    assert_eq!(pool.parallel_builds(now + Duration::from_millis(99)), 1);
    assert_eq!(pool.parallel_builds(now + Duration::from_millis(100)), 8);

    let later = now + Duration::from_secs(1);
    let mut planned = pool.plan_builds(later);
    assert_eq!(planned.len(), 8);
    let built = |took| BuildOutcome::Built { slot: 0, took };
    pool.settle(
        planned.pop().unwrap(),
        built(Duration::from_millis(10)),
        later,
    );
    assert_eq!(pool.parallel_builds(later), 8);
    // A slow build of the eight that ran together holds the builds to half of them.
    pool.settle(
        planned.pop().unwrap(),
        built(Duration::from_millis(60)),
        later,
    );
    assert_eq!(pool.parallel_builds(later), 4);
    // Another slow build of the same stretch does not halve them again.
    pool.settle(
        planned.pop().unwrap(),
        built(Duration::from_millis(70)),
        later,
    );
    assert_eq!(pool.parallel_builds(later), 4);
    // Any other build allows one more.
    pool.settle(
        planned.pop().unwrap(),
        built(Duration::from_millis(12)),
        later,
    );
    assert_eq!(pool.parallel_builds(later), 5);
}

#[test]
fn a_build_under_20_ms_is_never_slow_and_the_fast_time_follows_a_slower_host() {
    let now = Instant::now();
    let config = PoolConfig {
        refill_concurrency: 8,
        low_watermark: 64,
        high_watermark: 64,
        ..PoolConfig::default()
    };
    let mut pool: ProcessPool<u32> = ProcessPool::new(config, &[ISOLATED], now).unwrap();
    let built = |took| BuildOutcome::Built { slot: 0, took };
    let one = |pool: &mut ProcessPool<u32>, took| {
        let reservation = pool.plan_build(now).unwrap();
        pool.settle(reservation, built(took), now);
    };
    one(&mut pool, Duration::from_millis(1));
    // Nineteen times the fastest, but under 20 ms: not slow.
    one(&mut pool, Duration::from_millis(19));
    assert_eq!(pool.parallel_builds(now), 8);
    // The host slows: the first slow build, alone, holds the builds to one.
    one(&mut pool, Duration::from_millis(100));
    assert_eq!(pool.parallel_builds(now), 1);
    // The fast time follows the slower host, until its builds are not slow and the refill
    // grows back to its bound.
    for _ in 0..40 {
        one(&mut pool, Duration::from_millis(100));
    }
    assert!(pool.fast_build().unwrap() > Duration::from_millis(25));
    assert_eq!(pool.parallel_builds(now), 8);
}

#[test]
fn single_build_plans_take_the_partitions_in_turn() {
    let now = Instant::now();
    let config = PoolConfig {
        refill_concurrency: 8,
        low_watermark: 8,
        high_watermark: 8,
        ..PoolConfig::default()
    };
    let mut pool: ProcessPool<u32> = ProcessPool::new(config, &[ISOLATED, JAILED], now).unwrap();
    let shapes: Vec<JailShape> = (0..4)
        .map(|_| pool.plan_build(now).unwrap().shape())
        .collect();
    assert_eq!(shapes, [ISOLATED, JAILED, ISOLATED, JAILED]);
}

#[test]
fn draining_hands_back_every_unit_and_every_late_build() {
    let now = Instant::now();
    let mut pool: ProcessPool<u32> = ProcessPool::new(small(), &[ISOLATED], now).unwrap();
    let mut n = 0;
    fill(&mut pool, now, || {
        n += 1;
        n
    });
    let _ = pool.take(ISOLATED, now);
    let in_flight = pool.plan_builds(now);
    assert_eq!(in_flight.len(), 1);
    let ended = pool.drain();
    assert_eq!(ended, [2, 3, 4]);
    assert!(pool.draining());
    assert!(pool.plan_builds(now).is_empty());
    for r in in_flight {
        let back = pool.settle(
            r,
            BuildOutcome::Built {
                slot: 50,
                took: Duration::from_millis(1),
            },
            now,
        );
        assert_eq!(back, Some(50));
    }
    assert_eq!(pool.ready(ISOLATED), 0);
}

#[test]
fn a_marker_round_trips() {
    let marker = PoolMarker {
        pid: 7,
        start_ticks: 99,
        jail: JAILED_RESIZABLE,
    };
    let json = serde_json::to_string(&marker).unwrap();
    assert_eq!(
        json,
        r#"{"pid":7,"start_ticks":99,"jail":"jailed_resizable"}"#
    );
    assert_eq!(serde_json::from_str::<PoolMarker>(&json).unwrap(), marker);
    assert!(
        serde_json::from_str::<PoolMarker>(r#"{"pid":7,"start_ticks":99,"jail":"x"}"#).is_err()
    );
    let error = spawn_wait_failed(Duration::from_millis(2000), "no socket");
    assert_eq!(error.disposition(), Disposition::NotApplied);
}

#[test]
fn workers_that_plan_one_build_each_fill_the_stock_with_nothing_left_in_flight() {
    let now = Instant::now();
    let config = small();
    let mut pool: ProcessPool<u32> = ProcessPool::new(config, &[ISOLATED], now).unwrap();
    let mut next = 0;
    loop {
        // Each worker of the refill reserves one build, builds it and settles it.
        let reservations: Vec<Reservation> = (0..config.refill_concurrency)
            .filter_map(|_| pool.plan_build(now))
            .collect();
        if reservations.is_empty() {
            break;
        }
        assert!(reservations.len() <= config.refill_concurrency);
        for reservation in reservations {
            next += 1;
            let built = BuildOutcome::Built {
                slot: next,
                took: Duration::from_millis(10),
            };
            assert!(pool.settle(reservation, built, now).is_none());
        }
    }
    assert_eq!(pool.ready(ISOLATED), config.low_watermark);
    assert_eq!(pool.building(ISOLATED), 0);
    // A take reopens the deficit, and the next worker refills it.
    assert!(matches!(pool.take(ISOLATED, now), Take::Slot(_)));
    let reservation = pool.plan_build(now).unwrap();
    assert!(pool.plan_build(now).is_none());
    let built = BuildOutcome::Built {
        slot: 99,
        took: Duration::from_millis(10),
    };
    assert!(pool.settle(reservation, built, now).is_none());
    assert_eq!(pool.ready(ISOLATED), config.low_watermark);
}

#[test]
fn a_planned_build_dropped_unsettled_holds_its_place() {
    let now = Instant::now();
    let config = small();
    let mut pool: ProcessPool<u32> = ProcessPool::new(config, &[ISOLATED], now).unwrap();
    // The old worker: it planned every build it could and built only the first.
    let mut planned = pool.plan_builds(now);
    assert_eq!(planned.len(), config.refill_concurrency);
    let first = planned.remove(0);
    drop(planned);
    let built = BuildOutcome::Built {
        slot: 1,
        took: Duration::from_millis(10),
    };
    assert!(pool.settle(first, built, now).is_none());
    assert_eq!(pool.building(ISOLATED), config.refill_concurrency - 1);
    // The dropped three stay in flight and in building: the deficit never reopens, and the
    // stock stalls short of its target.
    assert!(pool.plan_build(now).is_none());
    assert_eq!(pool.ready(ISOLATED), 1);
    assert_eq!(pool.building(ISOLATED), config.refill_concurrency - 1);
}

#[test]
fn a_pool_that_shares_only_cpus_builds_with_the_cpus_hot_work_leaves() {
    let start = Instant::now();
    let config = PoolConfig {
        low_watermark: 64,
        high_watermark: 128,
        refill_concurrency: 16,
        ..PoolConfig::default()
    };
    let mut pool: ProcessPool<u32> = ProcessPool::new(config, &[ISOLATED], start).unwrap();
    pool.pace_hot_work(HotPace::FreeCpus(8));
    assert_eq!(pool.parallel_builds(start), 16);
    for _ in 0..3 {
        pool.begin_hot_work();
    }
    assert_eq!(pool.parallel_builds(start), 5);
    for _ in 0..6 {
        pool.begin_hot_work();
    }
    // No burst takes the refill below two builds, and nor does a slow build.
    assert_eq!(pool.parallel_builds(start), 2);
    for took in [10, 200, 200] {
        let reservation = pool.plan_build(start).unwrap();
        let took = Duration::from_millis(took);
        pool.settle(reservation, BuildOutcome::Built { slot: 0, took }, start);
    }
    assert_eq!(pool.parallel_builds(start), 2);
    for _ in 0..14 {
        let reservation = pool.plan_build(start).unwrap();
        let took = Duration::from_millis(10);
        pool.settle(reservation, BuildOutcome::Built { slot: 0, took }, start);
    }
    for _ in 0..9 {
        pool.end_hot_work(start);
    }
    assert_eq!(pool.parallel_builds(start + Duration::from_millis(50)), 8);
    assert_eq!(pool.parallel_builds(start + Duration::from_millis(100)), 16);
    // The default pace holds a pool to one build.
    let mut one: ProcessPool<u32> = ProcessPool::new(config, &[ISOLATED], start).unwrap();
    one.begin_hot_work();
    assert_eq!(one.parallel_builds(start), 1);
}

#[test]
fn an_all_but_empty_partition_refills_at_full_width_beside_hot_work() {
    let now = Instant::now();
    let config = PoolConfig {
        low_watermark: 64,
        high_watermark: 128,
        resizable_percent: 50,
        refill_concurrency: 8,
        ..PoolConfig::default()
    };
    // Beside more starts than CPUs, a pool that shares only the CPUs keeps two builds.
    for (pace, beside) in [(HotPace::OneBuild, 1), (HotPace::FreeCpus(4), 2)] {
        let mut pool: ProcessPool<u32> =
            ProcessPool::new(config, &[ISOLATED, JAILED], now).unwrap();
        pool.pace_hot_work(pace);
        for _ in 0..9 {
            pool.begin_hot_work();
        }
        // Nothing is ready: both partitions build as if no start ran.
        let planned = pool.plan_builds(now);
        assert_eq!(planned.len(), 8, "{pace:?}");
        let (one, other): (Vec<_>, Vec<_>) =
            (planned.into_iter()).partition(|reservation| reservation.shape() == ISOLATED);
        assert_eq!((one.len(), other.len()), (4, 4));
        // A sixteenth of one partition's floor of 64 is ready, and nothing of the other's.
        let took = Duration::from_millis(5);
        for reservation in one {
            assert!(
                pool.settle(reservation, BuildOutcome::Built { slot: 0, took }, now)
                    .is_none()
            );
        }
        for reservation in other {
            pool.settle(reservation, BuildOutcome::Deferred, now);
        }
        assert_eq!(pool.ready(ISOLATED), 4);
        // The other one backs off, and what is no longer urgent keeps the pace beside the starts.
        assert_eq!(pool.plan_builds(now).len(), beside, "{pace:?}");
        assert!(!pool.wants_build(now));
        assert!(pool.wants_build(now + DEFERRED_BACKOFF));
        let urgent = pool.plan_builds(now + DEFERRED_BACKOFF);
        assert_eq!(urgent.len(), 8 - beside, "{pace:?}");
    }
}

#[test]
fn every_take_is_counted_by_its_outcome() {
    use crate::pool_metrics::{ClaimOutcome, METRICS};
    let now = Instant::now();
    let mut pool: ProcessPool<u32> = ProcessPool::new(small(), &[ISOLATED], now).unwrap();
    let misses = METRICS.claims(ISOLATED, ClaimOutcome::Miss);
    assert_eq!(pool.take(ISOLATED, now), Take::Miss);
    assert!(METRICS.claims(ISOLATED, ClaimOutcome::Miss) > misses);
    let mut next = 0;
    fill(&mut pool, now, || {
        next += 1;
        next
    });
    let hits = METRICS.claims(ISOLATED, ClaimOutcome::Hit);
    assert!(matches!(pool.take(ISOLATED, now), Take::Slot(_)));
    assert!(METRICS.claims(ISOLATED, ClaimOutcome::Hit) > hits);
    // A shape the pool does not stock is a miss of that shape.
    let unstocked = METRICS.claims(JAILED_RESIZABLE, ClaimOutcome::Miss);
    assert_eq!(pool.take(JAILED_RESIZABLE, now), Take::Miss);
    assert!(METRICS.claims(JAILED_RESIZABLE, ClaimOutcome::Miss) > unstocked);
    // A start the pool cannot serve is counted a miss, and moves no target.
    let target = pool.target(JAILED);
    let jailed = METRICS.claims(JAILED, ClaimOutcome::Miss);
    pool.unserved(JAILED);
    assert!(METRICS.claims(JAILED, ClaimOutcome::Miss) > jailed);
    assert_eq!(pool.target(JAILED), target);
}

#[test]
fn a_deferred_build_backs_its_partition_off_without_a_failure() {
    let now = Instant::now();
    let mut pool: ProcessPool<u32> = ProcessPool::new(small(), &[JAILED], now).unwrap();
    let first = pool.plan_build(now).unwrap();
    pool.settle(first, BuildOutcome::Deferred, now);
    // Backed off: nothing is planned until it passes.
    assert!(pool.plan_build(now + DEFERRED_BACKOFF / 2).is_none());
    let again = pool.plan_build(now + DEFERRED_BACKOFF).unwrap();
    // No failure counted: a build that then succeeds is stocked at once.
    pool.settle(
        again,
        BuildOutcome::Built {
            slot: 7,
            took: Duration::from_millis(1),
        },
        now + DEFERRED_BACKOFF,
    );
    assert_eq!(pool.ready(JAILED), 1);
}

#[test]
fn a_partition_that_keeps_finding_nothing_looks_less_often_until_something_comes_back() {
    let now = Instant::now();
    let mut pool: ProcessPool<u32> = ProcessPool::new(small(), &[JAILED], now).unwrap();
    let mut at = now;
    let mut waits = Vec::new();
    for _ in 0..5 {
        let (one, two) = (pool.plan_build(at).unwrap(), pool.plan_build(at).unwrap());
        // Builds that looked together double it once.
        pool.settle(one, BuildOutcome::Deferred, at);
        pool.settle(two, BuildOutcome::Deferred, at);
        let next = pool.next_change(at).unwrap();
        waits.push((next - at).as_millis());
        at = next;
    }
    assert_eq!(waits, [50, 100, 200, 400, 400]);
    let one = pool.plan_build(at).unwrap();
    pool.settle(one, BuildOutcome::Deferred, at);
    assert!(!pool.wants_build(at));
    pool.end_deferral();
    assert!(pool.wants_build(at));
}

#[test]
fn a_take_passes_over_dead_units_and_only_a_live_one_is_a_hit() {
    let now = Instant::now();
    let mut pool: ProcessPool<u32> = ProcessPool::new(small(), &[ISOLATED], now).unwrap();
    let mut n = 0;
    fill(&mut pool, now, || {
        n += 1;
        n
    });
    let target = pool.target(ISOLATED);
    let (taken, dead) = pool.take_live(ISOLATED, now, |slot| *slot > 2);
    assert_eq!((taken, dead), (Take::Slot(3), vec![1, 2]));
    assert_eq!(pool.target(ISOLATED), target, "it was no miss");
    // The dead ones are in no partition: their places are built again.
    assert_eq!(pool.ready(ISOLATED), 1);
    assert!(pool.wants_build(now));
    let (taken, dead) = pool.take_live(ISOLATED, now, |_| false);
    assert_eq!((taken, dead), (Take::Miss, vec![4]));
}

#[test]
fn a_dead_unit_leaves_its_partition_by_its_ticket_once() {
    let now = Instant::now();
    let mut pool: ProcessPool<u32> =
        ProcessPool::new(small(), &[ISOLATED, ISOLATED_RESIZABLE], now).unwrap();
    let mut n = 0;
    fill(&mut pool, now, || {
        n += 1;
        n
    });
    assert_eq!(pool.last_ticket(), 5);
    let gone = pool.remove_dead(3).unwrap();
    assert_eq!(pool.ready(ISOLATED) + pool.ready(ISOLATED_RESIZABLE), 4);
    assert_eq!(pool.remove_dead(3), None);
    assert!(pool.wants_build(now));
    // The others are still taken in their order.
    let mut left = Vec::new();
    for shape in [ISOLATED, ISOLATED_RESIZABLE] {
        while let Take::Slot(slot) = pool.take(shape, now) {
            left.push(slot);
        }
    }
    assert!(!left.contains(&gone), "{left:?} {gone}");
    assert_eq!(left.len(), 4);
}

#[test]
fn a_pool_tells_when_time_alone_changes_its_plan() {
    let start = Instant::now();
    let mut pool: ProcessPool<u32> = ProcessPool::new(small(), &[ISOLATED], start).unwrap();
    // There is work now, and nothing waits for a time.
    assert!(pool.wants_build(start));
    assert_eq!(pool.next_change(start), None);
    fill(&mut pool, start, || 1);
    assert!(!pool.wants_build(start));
    assert_eq!(pool.next_change(start), None, "full, and at its floor");
    // A raised target falls back once no take came for its time.
    for _ in 0..5 {
        let _ = pool.take(ISOLATED, start);
    }
    fill(&mut pool, start, || 1);
    let falls = start + small().idle_fallback;
    assert_eq!(pool.next_change(start), Some(falls));
    assert!(!pool.tick(falls).is_empty());
    assert_eq!(pool.next_change(falls), None);
    // A failure is waited out.
    let _ = pool.take(ISOLATED, falls);
    let failed = pool.plan_build(falls).unwrap();
    pool.settle(failed, BuildOutcome::Failed, falls);
    assert_eq!(pool.next_change(falls), Some(falls + small().backoff_min));
    let _ = pool.drain();
    assert_eq!(pool.next_change(falls), None);
}
