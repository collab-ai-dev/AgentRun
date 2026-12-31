use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::*;
use crate::metrics::{LaneLabel, METRICS};
use crate::settings::LaneBounds;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lane_runs_at_most_its_bound_at_once() {
    let lanes = Arc::new(Lanes::new(LaneBounds {
        reads: 1,
        ends: 1,
        mutations: 2,
        captures: 4,
        starts: 3,
        background: 1,
        versions: 1,
    }));
    let running = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let mut calls = Vec::new();
    for _ in 0..12 {
        let lanes = Arc::clone(&lanes);
        let running = Arc::clone(&running);
        let peak = Arc::clone(&peak);
        calls.push(tokio::spawn(async move {
            lanes
                .run(LaneKind::Mutations, move || {
                    let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(now, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(10));
                    running.fetch_sub(1, Ordering::SeqCst);
                    7
                })
                .await
        }));
    }
    for call in calls {
        assert_eq!(call.await.unwrap().unwrap(), 7);
    }
    assert_eq!(peak.load(Ordering::SeqCst), 2);
    assert_eq!(lanes.lane(LaneKind::Starts).bound(), 3);
    assert_eq!(lanes.lane(LaneKind::Mutations).available(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_closed_lane_refuses_and_a_panic_is_answered() {
    let lanes = Lanes::new(LaneBounds::default());
    let panicked = lanes
        .run(LaneKind::Reads, || -> u8 { panic!("a call panicked") })
        .await;
    assert!(matches!(panicked, Err(LaneError::Panicked { .. })));
    lanes.close();
    let closed = lanes.run(LaneKind::Reads, || 1).await;
    assert!(matches!(closed, Err(LaneError::Closed { .. })));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_closed_lane_counts_its_calls_in_flight_until_they_return() {
    let lanes = Arc::new(Lanes::new(LaneBounds {
        reads: 2,
        ends: 1,
        mutations: 1,
        captures: 4,
        starts: 1,
        background: 1,
        versions: 1,
    }));
    assert_eq!(lanes.busy(), 0);
    let (entered, running) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel::<()>();
    let call = {
        let lanes = Arc::clone(&lanes);
        tokio::spawn(async move {
            lanes
                .run(LaneKind::Starts, move || {
                    entered.send(()).unwrap();
                    held.recv().unwrap();
                })
                .await
        })
    };
    tokio::task::spawn_blocking(move || running.recv().unwrap())
        .await
        .unwrap();
    assert_eq!(lanes.busy(), 1);
    lanes.close();
    assert_eq!(
        lanes.busy(),
        1,
        "a call in flight holds its place past the close"
    );
    release.send(()).unwrap();
    call.await.unwrap().unwrap();
    assert_eq!(lanes.busy(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_take_of_a_version_holds_no_place_of_a_kill() {
    let lanes = Arc::new(Lanes::new(LaneBounds {
        reads: 1,
        ends: 1,
        mutations: 1,
        captures: 4,
        starts: 1,
        background: 1,
        versions: 1,
    }));
    let (entered, running) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel::<()>();
    let take = {
        let lanes = Arc::clone(&lanes);
        tokio::spawn(async move {
            lanes
                .run(LaneKind::Versions, move || {
                    entered.send(()).unwrap();
                    held.recv().unwrap();
                })
                .await
        })
    };
    tokio::task::spawn_blocking(move || running.recv().unwrap())
        .await
        .unwrap();
    // The take waits for its guest: a kill runs beside it.
    lanes.run(LaneKind::Mutations, || ()).await.unwrap();
    release.send(()).unwrap();
    take.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_caller_that_goes_and_a_call_that_panics_leave_no_gauge_up() {
    let lanes = Arc::new(Lanes::new(LaneBounds {
        reads: 1,
        ends: 1,
        mutations: 1,
        captures: 4,
        starts: 1,
        background: 1,
        versions: 1,
    }));
    // The gauges are the process's: no other test of the crate runs a call in this lane.
    let label = LaneLabel::Background;
    let (entered, running) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel::<()>();
    let holder = {
        let lanes = Arc::clone(&lanes);
        tokio::spawn(async move {
            lanes
                .run(LaneKind::Background, move || {
                    entered.send(()).unwrap();
                    held.recv().unwrap();
                })
                .await
        })
    };
    tokio::task::spawn_blocking(move || running.recv().unwrap())
        .await
        .unwrap();
    assert_eq!(METRICS.lane_running.get(label), 1);
    // A caller waits for the one place and goes away.
    let waiter = {
        let lanes = Arc::clone(&lanes);
        tokio::spawn(async move { lanes.run(LaneKind::Background, || ()).await })
    };
    while METRICS.lane_waiting.get(label) == 0 {
        tokio::task::yield_now().await;
    }
    waiter.abort();
    assert!(waiter.await.unwrap_err().is_cancelled());
    assert_eq!(METRICS.lane_waiting.get(label), 0);
    release.send(()).unwrap();
    holder.await.unwrap().unwrap();
    // A call that panics gives its place and its count back.
    let panicked = lanes
        .run(LaneKind::Background, || -> () {
            panic!("a call of the test")
        })
        .await;
    assert!(panicked.is_err());
    assert_eq!(METRICS.lane_running.get(label), 0);
    lanes.run(LaneKind::Background, || ()).await.unwrap();
}

/// A lane of four with two takes of one tenant that hang: its third waits though two places are
/// free, and another tenant's take runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_tenant_has_half_of_the_takes_and_leaves_the_rest_to_others() {
    let lanes = Arc::new(Lanes::new(LaneBounds {
        reads: 1,
        ends: 1,
        mutations: 1,
        captures: 4,
        starts: 1,
        background: 1,
        versions: 4,
    }));
    let tenant = |text: &str| TenantId::parse(text).unwrap();
    let (one, other) = (tenant("t0a1b2c3"), tenant("t9z8y7x6"));
    let (entered, running) = std::sync::mpsc::channel();
    let mut releases = Vec::new();
    let mut takes = Vec::new();
    for _ in 0..2 {
        let (release, held) = std::sync::mpsc::channel::<()>();
        releases.push(release);
        let (lanes, entered) = (Arc::clone(&lanes), entered.clone());
        takes.push(tokio::spawn(async move {
            let hang = move || {
                entered.send(()).unwrap();
                held.recv().unwrap();
            };
            lanes.run_take(one, hang).await
        }));
    }
    tokio::task::spawn_blocking(move || {
        running.recv().unwrap();
        running.recv().unwrap();
    })
    .await
    .unwrap();

    let third = lanes.run_take(one, || ());
    assert!(
        tokio::time::timeout(Duration::from_millis(50), third)
            .await
            .is_err(),
        "a third take of the tenant ran beside two"
    );
    assert_eq!(
        lanes.lane(LaneKind::Versions).busy(),
        2,
        "it holds no place"
    );
    lanes.run_take(other, || ()).await.unwrap();

    // One that ends lets the next of its tenant in.
    releases.pop().unwrap().send(()).unwrap();
    lanes.run_take(one, || ()).await.unwrap();
    releases.pop().unwrap().send(()).unwrap();
    for take in takes {
        take.await.unwrap().unwrap();
    }
    assert_eq!(lanes.takes.tenants(), 0, "no entry is left of anybody");
    lanes.close();
    let closed = lanes.run_take(one, || ()).await;
    assert!(matches!(closed, Err(LaneError::Closed { .. })));
}

/// A capture waits for its guest's hook: one tenant's slow hooks leave three quarters of the lane
/// to the others, and what ends a run has a lane of its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_tenant_has_a_quarter_of_the_captures_and_holds_up_no_kill() {
    let lanes = Arc::new(Lanes::new(LaneBounds {
        ends: 1,
        captures: 8,
        ..LaneBounds::default()
    }));
    let tenant = |text: &str| TenantId::parse(text).unwrap();
    let (one, other) = (tenant("t0a1b2c3"), tenant("t9z8y7x6"));
    let (entered, running) = std::sync::mpsc::channel();
    let mut releases = Vec::new();
    let mut captures = Vec::new();
    for _ in 0..2 {
        let (release, held) = std::sync::mpsc::channel::<()>();
        releases.push(release);
        let (lanes, entered) = (Arc::clone(&lanes), entered.clone());
        captures.push(tokio::spawn(async move {
            let hook = move || {
                entered.send(()).unwrap();
                held.recv().unwrap();
            };
            lanes.run_capture(one, hook).await
        }));
    }
    tokio::task::spawn_blocking(move || {
        running.recv().unwrap();
        running.recv().unwrap();
    })
    .await
    .unwrap();

    let third = lanes.run_capture(one, || ());
    assert!(
        tokio::time::timeout(Duration::from_millis(50), third)
            .await
            .is_err(),
        "a third capture of the tenant ran beside two"
    );
    lanes.run_capture(other, || ()).await.unwrap();
    lanes.run(LaneKind::Ends, || ()).await.unwrap();
    for release in releases {
        release.send(()).unwrap();
    }
    for capture in captures {
        capture.await.unwrap().unwrap();
    }
    lanes.run_capture(one, || ()).await.unwrap();
    assert_eq!(lanes.prepares.tenants(), 0, "no entry is left of anybody");
    lanes.close();
    let closed = lanes.run_capture(one, || ()).await;
    assert!(matches!(closed, Err(LaneError::Closed { .. })));
}
