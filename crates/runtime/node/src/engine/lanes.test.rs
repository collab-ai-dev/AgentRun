use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::*;
use crate::settings::LaneBounds;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lane_runs_at_most_its_bound_at_once() {
    let lanes = Arc::new(Lanes::new(LaneBounds {
        reads: 1,
        mutations: 2,
        starts: 3,
        background: 1,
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
        mutations: 1,
        starts: 1,
        background: 1,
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
