use std::time::Duration;

use super::*;

#[tokio::test]
async fn an_idle_replica_stops_at_once() {
    let drain = Drain::new();
    assert!(drain.is_open());
    let stopped = drain.stop(Duration::from_secs(10)).await;
    assert_eq!(stopped, Stopped { ended: 0, left: 0 });
    assert!(!drain.is_open());
    assert_eq!(*drain.subscribe().borrow(), Phase::Stopped);
}

#[tokio::test]
async fn relays_finish_within_the_drain_time() {
    let drain = Drain::new();
    let guard = drain.guard();
    let mut phase = drain.subscribe();
    let releaser = tokio::spawn(async move {
        phase.wait_for(|p| *p == Phase::Draining).await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(guard);
    });
    let stopped = drain.stop(Duration::from_secs(5)).await;
    releaser.await.unwrap();
    assert_eq!(stopped.ended, 0);
    assert_eq!(drain.active(), 0);
}

#[tokio::test(start_paused = true)]
async fn what_is_left_after_the_drain_time_is_ended() {
    let drain = Drain::new();
    let stubborn = drain.guard();
    let ending = drain.guard();
    let mut phase = drain.subscribe();
    let ender = tokio::spawn(async move {
        phase.wait_for(|p| *p == Phase::Stopped).await.unwrap();
        drop(ending);
    });
    let stopped = drain.stop(Duration::from_secs(10)).await;
    ender.await.unwrap();
    assert_eq!(stopped.ended, 2);
    assert_eq!(stopped.left, 1, "one did not end within the end wait");
    drop(stubborn);
    assert_eq!(drain.active(), 0);
}
