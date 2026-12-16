use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::time::Instant;

use super::*;

fn small(budget: usize, ceiling: usize, floors: [usize; 3]) -> RequestScheduler {
    RequestScheduler::new(SchedulerSettings {
        demand_ceiling: ceiling,
        background_budget: budget,
        startup_floor: floors[0],
        startup_floor_min: 1,
        startup_floor_max: 64,
        fill_floor: floors[1],
        publish_floor: floors[2],
        floor_rules: FloorRules::default(),
    })
}

/// Lets every ready task run.
async fn settle() {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

/// Spawns a waiter that records its label in `order` when granted, and holds its place until
/// told to drop it.
fn waiter(
    scheduler: &RequestScheduler,
    class: RequestClass,
    key: u64,
    urgent: bool,
    label: &'static str,
    order: &Arc<Mutex<Vec<&'static str>>>,
) -> (
    tokio::task::JoinHandle<()>,
    tokio::sync::oneshot::Sender<()>,
) {
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
    let scheduler = scheduler.clone();
    let order = Arc::clone(order);
    let task = tokio::spawn(async move {
        let permit = scheduler.acquire(class, key, urgent, false).await;
        order.lock().push(label);
        let _ = done_rx.await;
        drop(permit);
    });
    (task, done_tx)
}

#[tokio::test(start_paused = true)]
async fn demand_counts_against_no_budget_and_waits_only_past_its_ceiling() {
    let scheduler = small(1, 2, [1, 1, 1]);
    let background = scheduler.acquire(RequestClass::Fill, 1, false, false).await;
    let a = scheduler
        .acquire(RequestClass::Demand, 1, false, false)
        .await;
    let b = scheduler
        .acquire(RequestClass::Demand, 2, false, false)
        .await;
    assert_eq!(scheduler.snapshot().demand_in_flight, 2);
    let order = Arc::new(Mutex::new(Vec::new()));
    let (third, _hold) = waiter(&scheduler, RequestClass::Demand, 3, false, "third", &order);
    settle().await;
    assert!(order.lock().is_empty());
    assert_eq!(scheduler.snapshot().waiting[0], 1);
    // A promoted request starts outside the ceiling at once.
    let outside = scheduler
        .acquire(RequestClass::Demand, 4, false, true)
        .await;
    assert_eq!(scheduler.snapshot().demand_outside, 1);
    drop(a);
    settle().await;
    assert_eq!(*order.lock(), vec!["third"]);
    drop((b, outside, background));
    third.abort();
}

#[tokio::test(start_paused = true)]
async fn no_class_starts_past_its_floor_while_a_guest_reads() {
    let scheduler = small(8, 16, [2, 1, 1]);
    let order = Arc::new(Mutex::new(Vec::new()));
    let guest = scheduler.guest_blocked();
    let mut held = Vec::new();
    for _ in 0..2 {
        held.push(
            scheduler
                .acquire(RequestClass::Startup, 1, false, false)
                .await,
        );
    }
    // The startup class is at its floor and a guest is blocked: the third waits, and the hold
    // is counted.
    let holds = crate::metrics::METRICS.startup_floor_holds();
    let (task, release) = waiter(&scheduler, RequestClass::Startup, 1, false, "third", &order);
    settle().await;
    assert!(order.lock().is_empty());
    assert!(crate::metrics::METRICS.startup_floor_holds() > holds);
    // Fill is below its floor: it may always start one.
    let fill = scheduler.acquire(RequestClass::Fill, 1, false, false).await;
    assert!(scheduler.take_startup_held_back());
    // The guest's read ends: the waiter wakes on that release, not on a timer.
    drop(guest);
    settle().await;
    assert_eq!(*order.lock(), vec!["third"]);
    let _ = release.send(());
    task.await.unwrap();
    drop((held, fill));
}

#[tokio::test(start_paused = true)]
async fn a_demand_request_in_flight_holds_the_classes_at_their_floors() {
    let scheduler = small(8, 16, [1, 1, 1]);
    let demand = scheduler
        .acquire(RequestClass::Demand, 9, false, false)
        .await;
    let first = scheduler
        .acquire(RequestClass::Startup, 1, false, false)
        .await;
    let order = Arc::new(Mutex::new(Vec::new()));
    let (task, _hold) = waiter(
        &scheduler,
        RequestClass::Startup,
        1,
        false,
        "second",
        &order,
    );
    settle().await;
    assert!(order.lock().is_empty());
    drop(demand);
    settle().await;
    assert_eq!(*order.lock(), vec!["second"]);
    drop(first);
    task.abort();
}

#[tokio::test(start_paused = true)]
async fn a_freed_slot_goes_to_the_highest_class_but_keeps_a_lower_floor() {
    // Budget 3: startup holds 2 (floor 1), publish waits below its floor of 1.
    let scheduler = small(3, 16, [1, 0, 1]);
    let s1 = scheduler
        .acquire(RequestClass::Startup, 1, false, false)
        .await;
    let s2 = scheduler
        .acquire(RequestClass::Startup, 1, false, false)
        .await;
    let f1 = scheduler.acquire(RequestClass::Fill, 1, false, false).await;
    assert_eq!(scheduler.snapshot().in_flight, [2, 1, 0]);
    let order = Arc::new(Mutex::new(Vec::new()));
    let (t1, r1) = waiter(
        &scheduler,
        RequestClass::Startup,
        1,
        false,
        "startup",
        &order,
    );
    let (t2, r2) = waiter(
        &scheduler,
        RequestClass::Publish,
        1,
        false,
        "publish",
        &order,
    );
    settle().await;
    assert!(order.lock().is_empty());
    // One slot frees: startup is past its floor and publish waits below its own, so the slot is
    // the floor publish keeps.
    drop(f1);
    settle().await;
    assert_eq!(*order.lock(), vec!["publish"]);
    // The next free slot goes to the highest waiting class.
    drop(s1);
    settle().await;
    assert_eq!(*order.lock(), vec!["publish", "startup"]);
    let _ = (r1.send(()), r2.send(()));
    t1.await.unwrap();
    t2.await.unwrap();
    drop(s2);
    assert_eq!(scheduler.snapshot().in_flight, [0, 0, 0]);
}

#[tokio::test(start_paused = true)]
async fn inside_a_class_slots_go_round_robin_and_urgent_first() {
    let scheduler = small(1, 16, [0, 0, 1]);
    let first = scheduler
        .acquire(RequestClass::Publish, 1, false, false)
        .await;
    let order = Arc::new(Mutex::new(Vec::new()));
    let mut releases = Vec::new();
    let mut tasks = Vec::new();
    for (key, urgent, label) in [
        (1, false, "a1"),
        (1, false, "a2"),
        (1, false, "a3"),
        (2, false, "b1"),
        (3, false, "c1"),
        (2, false, "b2"),
        (9, true, "urgent"),
    ] {
        let (task, release) = waiter(
            &scheduler,
            RequestClass::Publish,
            key,
            urgent,
            label,
            &order,
        );
        tasks.push(task);
        releases.push(release);
        settle().await;
    }
    drop(first);
    for release in releases {
        settle().await;
        let _ = release.send(());
    }
    for task in tasks {
        task.await.unwrap();
    }
    // Arrival a1 a2 a3 b1 c1 b2 urgent; urgent first, then keys in turn.
    let got = order.lock().clone();
    assert_eq!(got[0], "urgent", "{got:?}");
    let rest: Vec<_> = got[1..].to_vec();
    assert_eq!(rest, vec!["a1", "b1", "c1", "a2", "b2", "a3"], "{got:?}");
}

#[tokio::test(start_paused = true)]
async fn a_promotion_frees_its_background_place() {
    let scheduler = small(1, 16, [1, 1, 1]);
    let permit = scheduler
        .acquire(RequestClass::Startup, 1, false, false)
        .await;
    let order = Arc::new(Mutex::new(Vec::new()));
    let (task, _hold) = waiter(&scheduler, RequestClass::Fill, 1, false, "fill", &order);
    settle().await;
    assert!(order.lock().is_empty());
    permit.promote();
    assert_eq!(permit.class(), Some(RequestClass::Demand));
    settle().await;
    assert_eq!(*order.lock(), vec!["fill"]);
    let snapshot = scheduler.snapshot();
    assert_eq!(snapshot.demand_outside, 1);
    assert_eq!(snapshot.promoted, 1);
    drop(permit);
    assert_eq!(scheduler.snapshot().demand_outside, 0);
    task.abort();
}

#[tokio::test(start_paused = true)]
async fn a_waiter_that_leaves_gives_nothing_away() {
    let scheduler = small(1, 1, [1, 1, 1]);
    let held = scheduler
        .acquire(RequestClass::Startup, 1, false, false)
        .await;
    let leaving = {
        let scheduler = scheduler.clone();
        tokio::spawn(async move {
            scheduler
                .acquire(RequestClass::Startup, 1, false, false)
                .await
        })
    };
    settle().await;
    assert_eq!(scheduler.snapshot().waiting[1], 1);
    leaving.abort();
    settle().await;
    assert_eq!(scheduler.snapshot().waiting[1], 0);
    drop(held);
    assert_eq!(scheduler.snapshot().in_flight, [0, 0, 0]);
    // The place is still there for the next one.
    let again = scheduler
        .acquire(RequestClass::Startup, 1, false, false)
        .await;
    assert_eq!(scheduler.snapshot().in_flight[0], 1);
    drop(again);
}

#[tokio::test(start_paused = true)]
async fn many_requesters_never_pass_the_budget_or_the_ceiling() {
    let scheduler = small(6, 4, [2, 1, 1]);
    let peak = Arc::new(Mutex::new((0usize, 0usize)));
    let mut tasks = Vec::new();
    for i in 0..200u64 {
        let scheduler = scheduler.clone();
        let peak = Arc::clone(&peak);
        let class = match i % 4 {
            0 => RequestClass::Demand,
            1 => RequestClass::Startup,
            2 => RequestClass::Fill,
            _ => RequestClass::Publish,
        };
        tasks.push(tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(i % 13)).await;
            let permit = scheduler.acquire(class, i % 5, i % 17 == 0, false).await;
            {
                let s = scheduler.snapshot();
                let mut peak = peak.lock();
                peak.0 = peak.0.max(s.demand_in_flight);
                peak.1 = peak.1.max(s.in_flight.iter().sum());
            }
            tokio::time::sleep(Duration::from_millis(1 + i % 7)).await;
            drop(permit);
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    let (demand, background) = *peak.lock();
    assert!(demand <= 4, "{demand}");
    assert!(background <= 6, "{background}");
    let s = scheduler.snapshot();
    assert_eq!(s.in_flight, [0, 0, 0]);
    assert_eq!(s.demand_in_flight, 0);
    assert_eq!(s.started.iter().sum::<u64>(), 200);
}

#[test]
fn the_startup_floor_follows_the_origin() {
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    let mut floor = StartupFloor::new(8, 4, 64);
    // Nothing held back: no move.
    assert_eq!(floor.tick(t0, Some(ms(10)), Some(ms(20)), false), None);
    // Held back, the origin healthy: a raise by a quarter.
    assert_eq!(
        floor.tick(t0 + ms(200), Some(ms(10)), Some(ms(20)), true),
        Some(FloorChange::Raise { from: 8, to: 10 })
    );
    // The p50 passes three times the lowest p10 of the last 5 s: a cut to half, held 2 s.
    assert_eq!(
        floor.tick(t0 + ms(400), Some(ms(40)), Some(ms(31)), true),
        Some(FloorChange::Cut { from: 10, to: 5 })
    );
    assert_eq!(
        floor.tick(t0 + ms(600), Some(ms(40)), Some(ms(25)), true),
        None
    );
    assert_eq!(
        floor.tick(t0 + ms(2300), Some(ms(40)), Some(ms(25)), true),
        None
    );
    assert_eq!(
        floor.tick(t0 + ms(2500), Some(ms(40)), Some(ms(25)), true),
        Some(FloorChange::Raise { from: 5, to: 7 })
    );
    // The low p10 ages out after 5 s: the same p50 no longer cuts.
    assert!(matches!(
        floor.tick(t0 + ms(6000), Some(ms(40)), Some(ms(100)), true),
        Some(FloorChange::Raise { .. })
    ));
    // Bounds hold.
    let mut low = StartupFloor::new(4, 4, 64);
    assert_eq!(low.tick(t0, Some(ms(1)), Some(ms(10)), true), None);
    assert_eq!(low.floor(), 4);
    let mut high = StartupFloor::new(64, 4, 64);
    assert_eq!(high.tick(t0, Some(ms(10)), Some(ms(10)), true), None);
    assert_eq!(high.floor(), 64);
}

#[tokio::test(start_paused = true)]
async fn setting_the_floor_wakes_a_held_startup_request() {
    let scheduler = small(16, 16, [1, 1, 1]);
    let guest = scheduler.guest_blocked();
    let first = scheduler
        .acquire(RequestClass::Startup, 1, false, false)
        .await;
    let order = Arc::new(Mutex::new(Vec::new()));
    let (task, _hold) = waiter(
        &scheduler,
        RequestClass::Startup,
        1,
        false,
        "second",
        &order,
    );
    settle().await;
    assert!(order.lock().is_empty());
    assert_eq!(scheduler.set_startup_floor(2), 2);
    settle().await;
    assert_eq!(*order.lock(), vec!["second"]);
    // The floor stays within its maximum and the budget (16 here).
    assert_eq!(scheduler.set_startup_floor(1000), 16);
    drop((guest, first));
    task.abort();
}

#[test]
fn the_floor_moves_by_its_rules_and_rises_only_with_a_queue_to_serve() {
    let ms = Duration::from_millis;
    let t0 = Instant::now();
    let rules = FloorRules {
        window: Duration::from_secs(1),
        hold: ms(500),
        raise_percent: 150,
        queue_percent: 200,
        cut_percent: 25,
    };
    let mut floor = StartupFloor::new(8, 2, 64).with_rules(rules);
    // Held back, but fewer waiting than twice the floor: no raise.
    assert_eq!(
        floor.tick_with(t0, Some(ms(10)), Some(ms(12)), true, 15),
        None
    );
    // Sixteen waiting: raised by half.
    assert_eq!(
        floor.tick_with(t0 + ms(200), Some(ms(10)), Some(ms(12)), true, 16),
        Some(FloorChange::Raise { from: 8, to: 12 })
    );
    // The origin slows past three times its lowest p10: cut to a quarter, and held.
    assert_eq!(
        floor.tick_with(t0 + ms(400), Some(ms(40)), Some(ms(31)), true, 100),
        Some(FloorChange::Cut { from: 12, to: 3 })
    );
    assert_eq!(
        floor.tick_with(t0 + ms(600), Some(ms(40)), Some(ms(25)), true, 100),
        None
    );
    // Past the hold, and past the window that held the lowest p10: it rises again.
    assert_eq!(
        floor.tick_with(t0 + ms(1700), Some(ms(40)), Some(ms(41)), true, 100),
        Some(FloorChange::Raise { from: 3, to: 5 })
    );
}
