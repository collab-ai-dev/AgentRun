use std::sync::Arc;
use std::time::Duration;

use agentrun_metrics::{Registry, TextEncoder};
use parking_lot::Mutex;
use tokio::time::Instant;

use super::*;
use crate::metrics::FloorClass;

fn small(budget: usize, ceiling: usize, floors: [usize; BACKGROUND_CLASSES]) -> RequestScheduler {
    RequestScheduler::new(SchedulerSettings {
        demand_ceiling: ceiling,
        background_budget: budget,
        startup_floor: floors[0],
        startup_floor_min: 1,
        startup_floor_max: 64,
        memory_fill_floor: floors[1],
        disk_fill_floor: floors[2],
        publish_floor: floors[3],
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
    let scheduler = small(1, 2, [1, 0, 1, 1]);
    let background = scheduler
        .acquire(RequestClass::DiskFill, 1, false, false)
        .await;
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
    let scheduler = small(8, 16, [2, 0, 1, 1]);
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
    let fill = scheduler
        .acquire(RequestClass::DiskFill, 1, false, false)
        .await;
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
    let scheduler = small(8, 16, [1, 0, 1, 1]);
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
    let scheduler = small(3, 16, [1, 0, 0, 1]);
    let s1 = scheduler
        .acquire(RequestClass::Startup, 1, false, false)
        .await;
    let s2 = scheduler
        .acquire(RequestClass::Startup, 1, false, false)
        .await;
    let f1 = scheduler
        .acquire(RequestClass::DiskFill, 1, false, false)
        .await;
    assert_eq!(scheduler.snapshot().in_flight, [2, 0, 1, 0]);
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
    assert_eq!(scheduler.snapshot().in_flight, [0; BACKGROUND_CLASSES]);
}

#[tokio::test(start_paused = true)]
async fn inside_a_class_slots_go_round_robin_and_urgent_first() {
    let scheduler = small(1, 16, [0, 0, 0, 1]);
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

/// A requester whose only waiter gave up and that asks again has one turn, not two.
#[tokio::test(start_paused = true)]
async fn a_requester_that_gave_up_and_asks_again_keeps_one_turn() {
    let scheduler = small(1, 4, [1, 0, 0, 0]);
    let class = RequestClass::Startup;
    let running = scheduler.acquire(class, 9, false, false).await;
    let order = Arc::new(Mutex::new(Vec::new()));
    let (gone, _held) = waiter(&scheduler, class, 1, false, "gone", &order);
    settle().await;
    gone.abort();
    settle().await;
    let mut tasks = Vec::new();
    for (key, label) in [(1, "a1"), (1, "a2"), (2, "b1"), (1, "a3")] {
        let (task, done) = waiter(&scheduler, class, key, false, label, &order);
        // Each gives its place back as soon as it has it.
        drop(done);
        tasks.push(task);
        settle().await;
    }
    drop(running);
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(*order.lock(), ["a1", "b1", "a2", "a3"]);
}

#[tokio::test(start_paused = true)]
async fn a_promotion_frees_its_background_place() {
    let scheduler = small(1, 16, [1, 0, 1, 1]);
    let permit = scheduler
        .acquire(RequestClass::Startup, 1, false, false)
        .await;
    let order = Arc::new(Mutex::new(Vec::new()));
    let (task, _hold) = waiter(&scheduler, RequestClass::DiskFill, 1, false, "fill", &order);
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
    let scheduler = small(1, 1, [1, 0, 1, 1]);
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
    assert_eq!(scheduler.snapshot().in_flight, [0; BACKGROUND_CLASSES]);
    // The place is still there for the next one.
    let again = scheduler
        .acquire(RequestClass::Startup, 1, false, false)
        .await;
    assert_eq!(scheduler.snapshot().in_flight[0], 1);
    drop(again);
}

/// `count` requests of `class` that wait for a place and keep it.
fn crowd(
    scheduler: &RequestScheduler,
    class: RequestClass,
    count: u64,
) -> Vec<tokio::task::JoinHandle<()>> {
    (0..count)
        .map(|key| {
            let scheduler = scheduler.clone();
            tokio::spawn(async move {
                let _permit = scheduler.acquire(class, key, false, false).await;
                std::future::pending::<()>().await;
            })
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn memory_fills_go_on_beside_waiting_disk_fills_while_a_guest_reads() {
    let scheduler = RequestScheduler::new(SchedulerSettings::default());
    let guest = scheduler.guest_blocked();
    let mut tasks = crowd(&scheduler, RequestClass::DiskFill, 200);
    settle().await;
    assert_eq!(scheduler.snapshot().in_flight, [0, 0, 1, 0]);
    tasks.extend(crowd(&scheduler, RequestClass::MemoryFill, 200));
    settle().await;
    assert_eq!(scheduler.snapshot().in_flight, [0, 64, 1, 0]);
    // With no guest reading, the memory fills take what is left too.
    drop(guest);
    settle().await;
    assert_eq!(scheduler.snapshot().in_flight, [0, 127, 1, 0]);
    tasks.iter().for_each(tokio::task::JoinHandle::abort);
}

#[tokio::test(start_paused = true)]
async fn each_class_has_its_floor_when_the_startup_floor_is_at_its_most() {
    let settings = SchedulerSettings::default();
    let scheduler = RequestScheduler::new(settings);
    assert_eq!(settings.startup_floor_most(), 62);
    assert_eq!(scheduler.set_startup_floor(1_000), 62);
    let _guest = scheduler.guest_blocked();
    let mut tasks = Vec::new();
    for class in [
        RequestClass::Startup,
        RequestClass::MemoryFill,
        RequestClass::DiskFill,
        RequestClass::Publish,
    ] {
        tasks.extend(crowd(&scheduler, class, 100));
    }
    settle().await;
    let now = scheduler.snapshot();
    assert_eq!(now.in_flight, [62, 64, 1, 1]);
    assert_eq!(
        now.in_flight.iter().sum::<usize>(),
        settings.background_budget
    );
    tasks.iter().for_each(tokio::task::JoinHandle::abort);
    // A budget with no room beside the others' floors leaves startup its least.
    let tight = SchedulerSettings {
        background_budget: 16,
        ..settings
    };
    assert_eq!(tight.startup_floor_most(), STARTUP_FLOOR_MIN);
}

#[tokio::test(start_paused = true)]
async fn many_requesters_never_pass_the_budget_or_the_ceiling() {
    let scheduler = small(6, 4, [2, 0, 1, 1]);
    let peak = Arc::new(Mutex::new((0usize, 0usize)));
    let mut tasks = Vec::new();
    for i in 0..200u64 {
        let scheduler = scheduler.clone();
        let peak = Arc::clone(&peak);
        let class = match i % 5 {
            0 => RequestClass::Demand,
            1 => RequestClass::Startup,
            2 => RequestClass::DiskFill,
            3 => RequestClass::MemoryFill,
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
    assert_eq!(s.in_flight, [0; BACKGROUND_CLASSES]);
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
    let scheduler = small(16, 16, [1, 0, 1, 1]);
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
    // The floor stays within its maximum and what the others leave of the budget of 16.
    assert_eq!(scheduler.set_startup_floor(1000), 14);
    drop((guest, first));
    task.abort();
}

#[test]
fn the_startup_floor_moves_by_its_rules() {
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
    // Held back with the origin healthy: raised by half, with no count of waiting requests.
    assert_eq!(
        floor.tick(t0, Some(ms(10)), Some(ms(12)), true),
        Some(FloorChange::Raise { from: 8, to: 12 })
    );
    assert_eq!(floor.lowest(), Some(ms(10)));
    // A p50 at the queue share (200 %) of the lowest p10 is not past it: raised again.
    assert_eq!(
        floor.tick(t0 + ms(200), Some(ms(15)), Some(ms(20)), true),
        Some(FloorChange::Raise { from: 12, to: 18 })
    );
    // Past it: cut to a quarter, and held.
    assert_eq!(
        floor.tick(t0 + ms(400), Some(ms(40)), Some(ms(21)), true),
        Some(FloorChange::Cut { from: 18, to: 4 })
    );
    assert_eq!(
        floor.tick(t0 + ms(600), Some(ms(40)), Some(ms(15)), true),
        None
    );
    // Past the hold, and past the window that held the lowest p10: it rises again.
    assert_eq!(
        floor.tick(t0 + ms(1700), Some(ms(40)), Some(ms(41)), true),
        Some(FloorChange::Raise { from: 4, to: 6 })
    );
    // A raise is at least one.
    let mut small = StartupFloor::new(2, 1, 64).with_rules(FloorRules {
        raise_percent: 101,
        ..FloorRules::default()
    });
    assert_eq!(
        small.tick(t0, None, None, true),
        Some(FloorChange::Raise { from: 2, to: 3 })
    );
    // A maximum below the minimum (a budget below it) is the minimum, not a panic.
    let mut pinned = StartupFloor::new(8, 4, 2);
    assert_eq!(pinned.floor(), 4);
    assert_eq!(pinned.tick(t0, Some(ms(1)), Some(ms(1)), true), None);
    assert_eq!(pinned.floor(), 4);
}

#[test]
fn a_floor_change_names_its_floors_and_why() {
    static OWN: EngineMetrics = EngineMetrics::new();
    let raise = FloorChange::Raise { from: 8, to: 10 };
    let cut = FloorChange::Cut { from: 10, to: 5 };
    assert_eq!(raise.floors(), (8, 10));
    assert_eq!(cut.floors(), (10, 5));
    OWN.floor_changed(raise);
    assert_eq!(OWN.floor_changes(), (1, 0));
    OWN.floor_changed(cut);
    assert_eq!(OWN.floor_changes(), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn following_the_origin_moves_counts_and_reports_the_floor() {
    static OWN: EngineMetrics = EngineMetrics::new();
    let scheduler = RequestScheduler::with_metrics(
        SchedulerSettings {
            demand_ceiling: 16,
            background_budget: 128,
            startup_floor: 8,
            startup_floor_min: 4,
            startup_floor_max: 64,
            memory_fill_floor: 0,
            disk_fill_floor: 1,
            publish_floor: 1,
            floor_rules: FloorRules::default(),
        },
        &OWN,
    );
    let times = Arc::new(FirstByteTimes::default());
    for _ in 0..100 {
        times.record(Duration::from_millis(2));
    }
    // The startup class at its floor while a guest reads, with many more waiting.
    let mut held = Vec::new();
    for _ in 0..8 {
        held.push(
            scheduler
                .acquire(RequestClass::Startup, 1, false, false)
                .await,
        );
    }
    let guest = scheduler.guest_blocked();
    let waiting: Vec<_> = (0..200)
        .map(|_| {
            let scheduler = scheduler.clone();
            tokio::spawn(async move {
                let permit = scheduler
                    .acquire(RequestClass::Startup, 1, false, false)
                    .await;
                std::future::pending::<()>().await;
                drop(permit);
            })
        })
        .collect();
    settle().await;
    let moves = Arc::new(Mutex::new(Vec::new()));
    let follow = {
        let (scheduler, times, moves) = (scheduler.clone(), Arc::clone(&times), Arc::clone(&moves));
        tokio::spawn(async move {
            scheduler
                .follow_origin(&times, |change, read| moves.lock().push((change, read)))
                .await;
        })
    };
    // The first tick is at once: the waiters were held back before it.
    settle().await;
    assert_eq!(
        moves
            .lock()
            .iter()
            .map(|(change, _)| *change)
            .collect::<Vec<_>>(),
        vec![FloorChange::Raise { from: 8, to: 10 }]
    );
    // And each 200 ms after.
    tokio::time::sleep(Duration::from_millis(250)).await;
    settle().await;
    assert_eq!(moves.lock().len(), 2);
    assert_eq!(scheduler.snapshot().floors[0], 13);
    assert_eq!(OWN.scheduler_floor.get(FloorClass::Startup), 13);
    assert_eq!(OWN.floor_changes(), (2, 0));
    let (_, read) = moves.lock()[1];
    assert_eq!(read.lowest, read.p10);
    assert!(read.lowest.is_some());
    // Each tick publishes the times it read; every sample is alike, so every quantile is one.
    assert_eq!(read.p10, Some(Duration::from_nanos(2_048_000)));
    static REGISTRY: Registry = Registry::new();
    REGISTRY.register_collection(&OWN);
    let text = TextEncoder::encode_to_string(&REGISTRY);
    for quantile in ["0.1", "0.5", "0.95"] {
        let sample = format!(
            "agentrun_remote_origin_first_byte_seconds{{quantile=\"{quantile}\"}} 0.002048\n"
        );
        assert!(text.contains(&sample), "{sample}: {text}");
    }
    // A stall of a second: one late tick, not five at once.
    tokio::time::advance(Duration::from_secs(1)).await;
    settle().await;
    assert_eq!(moves.lock().len(), 3, "the missed ticks burst");
    follow.abort();
    for wait in waiting {
        wait.abort();
    }
    drop((held, guest));
}

/// Asserts the families `metrics` holds equal what `scheduler` holds now.
fn assert_published(scheduler: &RequestScheduler, metrics: &EngineMetrics) {
    let now = scheduler.snapshot();
    let gauge = |value: usize| i64::try_from(value).unwrap();
    assert_eq!(
        metrics.scheduler_in_flight.get(RequestClass::Demand),
        gauge(now.demand_in_flight + now.demand_outside)
    );
    for (index, class) in [
        RequestClass::Startup,
        RequestClass::MemoryFill,
        RequestClass::DiskFill,
        RequestClass::Publish,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            metrics.scheduler_in_flight.get(class),
            gauge(now.in_flight[index]),
            "{class:?}"
        );
        assert_eq!(
            metrics.scheduler_waiting.get(class),
            gauge(now.waiting[index + 1]),
            "{class:?}"
        );
    }
    assert_eq!(
        metrics.scheduler_waiting.get(RequestClass::Demand),
        gauge(now.waiting[0])
    );
    for (index, class) in [
        FloorClass::Startup,
        FloorClass::MemoryFill,
        FloorClass::DiskFill,
        FloorClass::Publish,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            metrics.scheduler_floor.get(class),
            gauge(now.floors[index]),
            "{class:?}"
        );
    }
    assert_eq!(metrics.scheduler_queued_total.value(), now.queued);
    assert_eq!(metrics.scheduler_promoted_total.value(), now.promoted);
    for (index, class) in [
        RequestClass::Demand,
        RequestClass::Startup,
        RequestClass::MemoryFill,
        RequestClass::DiskFill,
        RequestClass::Publish,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            metrics.scheduler_started_total.get(class),
            now.started[index],
            "{class:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn the_scheduler_publishes_its_places_by_class_as_they_change() {
    static OWN: EngineMetrics = EngineMetrics::new();
    let scheduler = RequestScheduler::with_metrics(
        SchedulerSettings {
            demand_ceiling: 4,
            background_budget: 2,
            startup_floor: 1,
            startup_floor_min: 1,
            startup_floor_max: 64,
            memory_fill_floor: 0,
            disk_fill_floor: 0,
            publish_floor: 0,
            floor_rules: FloorRules::default(),
        },
        &OWN,
    );
    assert_eq!(OWN.scheduler_budget.value(), 2);
    assert_eq!(OWN.scheduler_demand_ceiling.value(), 4);
    assert_published(&scheduler, &OWN);
    // Two fills take the budget; a startup request waits for a place.
    let fills = [
        scheduler
            .acquire(RequestClass::DiskFill, 1, false, false)
            .await,
        scheduler
            .acquire(RequestClass::DiskFill, 2, false, false)
            .await,
    ];
    let order = Arc::new(Mutex::new(Vec::new()));
    let (startup, release) = waiter(
        &scheduler,
        RequestClass::Startup,
        1,
        false,
        "startup",
        &order,
    );
    settle().await;
    assert_eq!(OWN.scheduler_in_flight.get(RequestClass::DiskFill), 2);
    assert_eq!(OWN.scheduler_waiting.get(RequestClass::Startup), 1);
    assert_eq!(OWN.scheduler_queued_total.value(), 1);
    assert_published(&scheduler, &OWN);
    // Demand takes a place outside the budget.
    let demand = scheduler
        .acquire(RequestClass::Demand, 9, false, false)
        .await;
    assert_eq!(OWN.scheduler_in_flight.get(RequestClass::Demand), 1);
    assert_published(&scheduler, &OWN);
    // A guest comes to wait on a fill: it is promoted, and its place goes to the startup request,
    // which is below its floor.
    fills[0].promote();
    settle().await;
    assert_eq!(*order.lock(), vec!["startup"]);
    assert_eq!(OWN.scheduler_promoted_total.value(), 1);
    assert_eq!(OWN.scheduler_in_flight.get(RequestClass::Demand), 2);
    assert_eq!(OWN.scheduler_in_flight.get(RequestClass::DiskFill), 1);
    assert_eq!(OWN.scheduler_in_flight.get(RequestClass::Startup), 1);
    assert_eq!(OWN.scheduler_waiting.get(RequestClass::Startup), 0);
    assert_published(&scheduler, &OWN);
    // The floor moves within what the others leave of the budget.
    assert_eq!(scheduler.set_startup_floor(6), 2);
    assert_eq!(OWN.scheduler_floor.get(FloorClass::Startup), 2);
    assert_published(&scheduler, &OWN);
    // Every place given back.
    let _ = release.send(());
    startup.await.unwrap();
    drop((fills, demand));
    for class in [
        RequestClass::Demand,
        RequestClass::Startup,
        RequestClass::MemoryFill,
        RequestClass::DiskFill,
        RequestClass::Publish,
    ] {
        assert_eq!(OWN.scheduler_in_flight.get(class), 0, "{class:?}");
        assert_eq!(OWN.scheduler_waiting.get(class), 0, "{class:?}");
    }
    assert_eq!(OWN.scheduler_started_total.get(RequestClass::DiskFill), 2);
    assert_eq!(OWN.scheduler_started_total.get(RequestClass::Startup), 1);
    assert_eq!(OWN.scheduler_started_total.get(RequestClass::Demand), 1);
    assert_published(&scheduler, &OWN);
}

#[tokio::test(start_paused = true)]
async fn a_startup_request_held_back_on_a_release_is_counted() {
    static OWN: EngineMetrics = EngineMetrics::new();
    let scheduler = RequestScheduler::with_metrics(
        SchedulerSettings {
            demand_ceiling: 16,
            background_budget: 8,
            startup_floor: 1,
            startup_floor_min: 1,
            startup_floor_max: 64,
            memory_fill_floor: 0,
            disk_fill_floor: 1,
            publish_floor: 1,
            floor_rules: FloorRules::default(),
        },
        &OWN,
    );
    let first = scheduler
        .acquire(RequestClass::Startup, 1, false, false)
        .await;
    let guest = scheduler.guest_blocked();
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
    // Held at its floor, with budget left, as it asked.
    assert_eq!(OWN.startup_floor_holds(), 1);
    assert!(scheduler.take_startup_held_back());
    // A fill comes and goes: each release re-pumps, finds it held again, and counts it.
    let fill = scheduler
        .acquire(RequestClass::DiskFill, 1, false, false)
        .await;
    drop(fill);
    assert_eq!(OWN.startup_floor_holds(), 2);
    assert!(scheduler.take_startup_held_back());
    assert!(order.lock().is_empty());
    drop(guest);
    settle().await;
    assert_eq!(*order.lock(), vec!["second"]);
    drop(first);
    task.abort();
}
