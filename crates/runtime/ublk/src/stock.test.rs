use std::time::{Duration, Instant};

use super::*;

const SHAPE: DeviceShape = DeviceShape::DEFAULT;
const OTHER: DeviceShape = DeviceShape {
    queues: 1,
    queue_depth: 64,
    max_io_bytes: 256 << 10,
};

fn ctx(now: Instant) -> RefillContext {
    RefillContext {
        now,
        room: HostRoom {
            limit: 8192,
            count: 100,
        },
        room_read_at: now,
        starting: false,
        last_start: None,
    }
}

fn stock(floor: u32) -> DeviceStock<u32> {
    let mut s = DeviceStock::new(StockPolicy::default());
    s.declare(SHAPE, floor);
    s
}

#[test]
fn a_take_hits_or_misses_and_a_miss_raises_the_target() {
    let now = Instant::now();
    let mut s = stock(2);
    s.adopt(SHAPE, 7);
    assert_eq!(s.take(SHAPE, now), Some(7));
    assert_eq!(s.take(SHAPE, now), None);
    assert_eq!((s.hits(), s.misses()), (1, 1));
    assert_eq!(s.target(SHAPE), 3);
    // A start ahead of demand is no demand.
    assert_eq!(s.take_ahead(SHAPE), None);
    assert_eq!((s.hits(), s.misses()), (1, 1));
    assert_eq!(s.target(SHAPE), 3);
}

#[test]
fn two_kinds_of_one_shape_share_its_floor() {
    let mut s = stock(128);
    s.declare(SHAPE, 128);
    assert_eq!(s.floor(SHAPE), 256);
    assert_eq!(s.target(SHAPE), 256);
}

#[test]
fn the_high_watermark_bounds_every_target() {
    let now = Instant::now();
    let mut s = DeviceStock::<u32>::new(StockPolicy {
        high_watermark: 4,
        ..StockPolicy::default()
    });
    s.declare(SHAPE, 2);
    s.declare(OTHER, 3);
    // The second floor takes only what the first leaves.
    assert_eq!(s.floor(OTHER), 2);
    assert_eq!(s.take(SHAPE, now), None);
    // No room: a miss raises nothing and never takes another shape's floor.
    assert_eq!(s.target(SHAPE), 2);
    assert_eq!(s.target(OTHER), 2);
}

#[test]
fn a_refill_adds_while_short_and_rests_at_its_target() {
    let now = Instant::now();
    let mut s = stock(2);
    assert_eq!(s.refill(SHAPE, &ctx(now)), RefillDecision::Add);
    s.begin_add(SHAPE);
    s.counted();
    assert_eq!(s.refill(SHAPE, &ctx(now)), RefillDecision::Add);
    s.begin_add(SHAPE);
    s.counted();
    assert_eq!(s.refill(SHAPE, &ctx(now)), RefillDecision::Idle);
    assert_eq!(s.added(SHAPE, 1, Duration::from_millis(2), now), None);
    assert_eq!(s.added(SHAPE, 2, Duration::from_millis(2), now), None);
    assert_eq!(s.available(SHAPE), 2);
    assert_eq!(s.refill(SHAPE, &ctx(now)), RefillDecision::Idle);
    assert_eq!(s.refill(OTHER, &ctx(now)), RefillDecision::Idle);
}

#[test]
fn a_refill_leaves_the_reserve_and_counts_again() {
    let now = Instant::now();
    let s = stock(4);
    let mut c = ctx(now);
    c.room.count = 7168;
    assert_eq!(
        s.refill(SHAPE, &c),
        RefillDecision::Wait(Duration::from_millis(250))
    );
    c.now = now + Duration::from_millis(300);
    assert_eq!(s.refill(SHAPE, &c), RefillDecision::Recount);
    // A stale count is read again at most every 250 ms.
    let mut stale = ctx(now + Duration::from_millis(300));
    stale.room_read_at = now;
    assert_eq!(s.refill(SHAPE, &stale), RefillDecision::Recount);
}

#[test]
fn near_the_limit_each_add_counts_first() {
    let now = Instant::now();
    let mut s = stock(4);
    let mut c = ctx(now);
    c.room.count = 6200;
    assert_eq!(s.refill(SHAPE, &c), RefillDecision::Add);
    s.begin_add(SHAPE);
    assert_eq!(s.refill(SHAPE, &c), RefillDecision::Recount);
    s.counted();
    assert_eq!(s.refill(SHAPE, &c), RefillDecision::Add);
}

#[test]
fn refills_yield_to_starts_unless_urgent() {
    let now = Instant::now();
    let mut s = stock(32);
    // Below its urgent floor (2) the stock adds beside a start.
    let mut c = ctx(now);
    c.starting = true;
    s.begin_add(SHAPE);
    s.counted();
    assert_eq!(s.refill(SHAPE, &c), RefillDecision::Add);
    s.adopt(SHAPE, 1);
    s.adopt(SHAPE, 2);
    // At its urgent floor, one add at a time while a start runs.
    assert!(matches!(s.refill(SHAPE, &c), RefillDecision::Wait(_)));
    // And for 100 ms after the last start.
    c.starting = false;
    c.last_start = Some(now);
    c.now = now + Duration::from_millis(40);
    c.room_read_at = c.now;
    assert_eq!(
        s.refill(SHAPE, &c),
        RefillDecision::Wait(Duration::from_millis(60))
    );
    c.now = now + Duration::from_millis(100);
    c.room_read_at = c.now;
    assert_eq!(s.refill(SHAPE, &c), RefillDecision::Add);
}

#[test]
fn a_slow_add_holds_the_refills() {
    let now = Instant::now();
    let mut s = stock(8);
    s.begin_add(SHAPE);
    s.counted();
    s.added(SHAPE, 1, Duration::from_millis(4), now);
    s.begin_add(SHAPE);
    s.counted();
    s.added(SHAPE, 2, Duration::from_millis(50), now);
    assert_eq!(
        s.refill(SHAPE, &ctx(now)),
        RefillDecision::Wait(Duration::from_millis(50))
    );
    // A slow add under 20 ms holds nothing.
    let mut t = stock(8);
    t.added(SHAPE, 1, Duration::from_millis(1), now);
    t.added(SHAPE, 2, Duration::from_millis(15), now);
    assert_eq!(t.refill(SHAPE, &ctx(now)), RefillDecision::Add);
}

#[test]
fn the_slow_adds_of_a_burst_do_not_become_usual() {
    let now = Instant::now();
    let mut s = stock(8);
    for (n, millis) in [1000, 900, 5, 5].into_iter().enumerate() {
        s.added(SHAPE, n as u32, Duration::from_millis(millis), now);
    }
    s.counted();
    assert_eq!(s.refill(SHAPE, &ctx(now)), RefillDecision::Add);
    s.added(SHAPE, 9, Duration::from_millis(300), now);
    assert_eq!(
        s.refill(SHAPE, &ctx(now)),
        RefillDecision::Wait(Duration::from_millis(300))
    );
    // A host that got slower for good is followed.
    let mut t = stock(200);
    t.added(SHAPE, 1, Duration::from_millis(5), now);
    for n in 0..64 {
        t.added(SHAPE, n, Duration::from_millis(60), now);
    }
    t.counted();
    let later = now + Duration::from_millis(60);
    t.added(SHAPE, 99, Duration::from_millis(60), later);
    assert_eq!(t.refill(SHAPE, &ctx(later)), RefillDecision::Add);
}

#[test]
fn a_failed_add_backs_off_doubling() {
    let now = Instant::now();
    let mut s = stock(2);
    s.begin_add(SHAPE);
    s.add_failed(SHAPE, now);
    assert_eq!(
        s.refill(SHAPE, &ctx(now)),
        RefillDecision::Wait(Duration::from_millis(250))
    );
    s.begin_add(SHAPE);
    s.add_failed(SHAPE, now);
    assert_eq!(
        s.refill(SHAPE, &ctx(now)),
        RefillDecision::Wait(Duration::from_millis(500))
    );
    s.begin_add(SHAPE);
    s.counted();
    let later = now + Duration::from_secs(1);
    s.added(SHAPE, 1, Duration::from_millis(1), later);
    assert_eq!(s.refill(SHAPE, &ctx(later)), RefillDecision::Add);
}

#[test]
fn an_idle_shape_falls_back_to_its_floor() {
    let now = Instant::now();
    let mut s = stock(1);
    assert_eq!(s.take(SHAPE, now), None);
    assert_eq!(s.take(SHAPE, now), None);
    assert_eq!(s.target(SHAPE), 3);
    for d in 0..3 {
        s.adopt(SHAPE, d);
    }
    assert!(s.decay(now + Duration::from_secs(299)).is_empty());
    let surplus = s.decay(now + Duration::from_secs(300));
    assert_eq!(surplus.len(), 2);
    assert_eq!(s.target(SHAPE), 1);
    assert_eq!(s.available(SHAPE), 1);
}

#[test]
fn a_release_hands_back_every_device_and_stocks_none() {
    let now = Instant::now();
    let mut s = stock(2);
    s.adopt(SHAPE, 1);
    s.adopt(OTHER, 2);
    s.begin_add(SHAPE);
    let mut released = s.release();
    released.sort_unstable();
    assert_eq!(released, vec![1, 2]);
    assert_eq!(s.take(SHAPE, now), None);
    assert_eq!(s.refill(SHAPE, &ctx(now)), RefillDecision::Idle);
    // An add the release overtook is handed back too.
    assert_eq!(s.added(SHAPE, 9, Duration::from_millis(1), now), Some(9));
}

#[test]
fn an_adopted_shape_is_kept_and_falls_back_to_its_floor_when_idle() {
    let now = Instant::now();
    // Undeclared: the shape is kept with a floor of 0 and a target that covers its devices.
    let mut s = stock(0);
    for d in 0..3 {
        s.adopt(OTHER, d);
    }
    assert!(s.shapes().any(|shape| shape == OTHER));
    assert_eq!((s.floor(OTHER), s.target(OTHER)), (0, 3));
    assert_eq!(s.refill(OTHER, &ctx(now)), RefillDecision::Idle);
    // A floor declared later counts the devices already held.
    s.declare(OTHER, 2);
    assert_eq!((s.floor(OTHER), s.target(OTHER)), (2, 3));
    // Idle from the first look on, not from before it.
    assert!(s.decay(now).is_empty());
    assert!(s.decay(now + Duration::from_secs(299)).is_empty());
    assert_eq!(s.decay(now + Duration::from_secs(300)).len(), 1);
    assert_eq!((s.target(OTHER), s.available(OTHER)), (2, 2));
    // Of a shape with no floor, every device is the idle shape's surplus.
    s.adopt(SHAPE, 9);
    assert_eq!(s.decay(now + Duration::from_secs(300)), vec![9]);
    assert_eq!(s.target(SHAPE), 0);
}
