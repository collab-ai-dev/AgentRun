use std::time::Duration;

use agentrun_origin::FirstByteTimes;
use agentrun_remote_reads::{
    BoxFuture, FetchRequest, FloorRules, RequestClass, SchedulerSettings, SourceBody,
    SourceFailure, SourceKind,
};

use super::*;
use crate::testkit::MemorySource;

/// An origin that keeps its first-byte times.
#[derive(Debug, Default)]
struct Timed {
    times: FirstByteTimes,
}

impl RemoteSource for Timed {
    fn kind(&self) -> SourceKind {
        SourceKind::ObjectStorage
    }

    fn fetch(
        &self,
        _request: FetchRequest,
    ) -> BoxFuture<'_, std::result::Result<Box<dyn SourceBody>, SourceFailure>> {
        Box::pin(async {
            Err(SourceFailure::new(
                agentrun_remote_reads::SourceFault::NotHere,
                "a timed origin serves nothing",
            ))
        })
    }

    fn first_byte_times(&self) -> Option<&FirstByteTimes> {
        Some(&self.times)
    }
}

#[test]
fn a_move_names_its_direction_and_the_times_it_read() {
    let raised = FloorMove::of(
        FloorChange::Raise { from: 8, to: 10 },
        Some(Duration::from_millis(2)),
        None,
    );
    assert_eq!((raised.from, raised.to, raised.raised), (8, 10, true));
    assert_eq!(raised.p10, Some(Duration::from_millis(2)));
    let cut = FloorMove::of(FloorChange::Cut { from: 13, to: 6 }, None, None);
    assert!(!cut.raised);
    log_move(cut);
}

#[tokio::test(start_paused = true)]
async fn an_origin_that_keeps_no_times_moves_nothing() {
    let scheduler = RequestScheduler::new(SchedulerSettings::default());
    let follow = FloorFollow::of(MemorySource::with([]), scheduler.clone());
    let task = follow.spawn(CancellationToken::new());
    tokio::time::timeout(Duration::from_secs(1), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(scheduler.snapshot().floors[0], 8);
}

#[tokio::test(start_paused = true)]
async fn the_floor_rises_while_startups_wait_behind_a_guest_and_the_follow_ends_at_stop() {
    let scheduler = RequestScheduler::new(SchedulerSettings {
        startup_floor: 4,
        background_budget: 32,
        floor_rules: FloorRules::default(),
        ..SchedulerSettings::default()
    });
    let origin = Arc::new(Timed::default());
    for _ in 0..32 {
        origin.times.record(Duration::from_millis(2));
    }
    let follow = FloorFollow::of(origin, scheduler.clone());
    assert_eq!(follow.scheduler().snapshot().floors[0], 4);
    // The startup class at its floor while a guest reads: thirteen more wait, held back.
    let mut held = Vec::new();
    for _ in 0..4 {
        held.push(
            scheduler
                .acquire(RequestClass::Startup, 1, false, false)
                .await,
        );
    }
    let _guest = scheduler.guest_blocked();
    let waiting: Vec<_> = (0..13)
        .map(|_| {
            let scheduler = scheduler.clone();
            tokio::spawn(async move {
                scheduler
                    .acquire(RequestClass::Startup, 1, false, false)
                    .await
            })
        })
        .collect();
    tokio::task::yield_now().await;
    let stop = CancellationToken::new();
    let task = follow.spawn(stop.clone());
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert_eq!(scheduler.snapshot().floors[0], 5, "raised by a quarter");
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(1), task)
        .await
        .unwrap()
        .unwrap();
    for wait in waiting {
        wait.abort();
    }
}
