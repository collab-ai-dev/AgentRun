use std::future::pending;

use super::*;

fn bounds(lame_duck: u64, drain: u64) -> StopBounds {
    StopBounds {
        lame_duck: Duration::from_secs(lame_duck),
        drain: Duration::from_secs(drain),
    }
}

#[tokio::test(start_paused = true)]
async fn a_replica_serves_on_until_the_balancer_knows() {
    let drain = Drain::new();
    assert_eq!(drain.phase(), Phase::Open);
    let stopping = tokio::spawn({
        let drain = Arc::clone(&drain);
        async move { drain.stop(bounds(5, 10), pending()).await }
    });
    tokio::time::sleep(Duration::from_millis(4_900)).await;
    assert_eq!(drain.phase(), Phase::LameDuck);
    assert!(drain.is_open());
    assert!(!drain.idle().is_cancelled());
    // Nothing is open, so the drain is over with the lame duck.
    let stopped = stopping.await.unwrap();
    assert_eq!(stopped, Stopped { ended: 0, left: 0 });
    assert_eq!(drain.phase(), Phase::Stopped);
    assert!(!drain.is_open());
}

#[tokio::test(start_paused = true)]
async fn relays_finish_within_the_drain_time() {
    let drain = Drain::new();
    let guard = drain.guard();
    let closing = drain.idle().child_token();
    let releaser = tokio::spawn(async move {
        closing.cancelled().await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        drop(guard);
    });
    let stopped = drain.stop(bounds(0, 5), pending()).await;
    releaser.await.unwrap();
    assert_eq!(stopped.ended, 0);
    assert_eq!(drain.active(), 0);
}

#[tokio::test(start_paused = true)]
async fn what_is_left_after_the_drain_time_is_ended() {
    let drain = Drain::new();
    let stubborn = drain.guard();
    let ending = drain.guard();
    let end = drain.streams().child_token();
    let ender = tokio::spawn(async move {
        end.cancelled().await;
        drop(ending);
    });
    let stopped = drain.stop(bounds(0, 10), pending()).await;
    ender.await.unwrap();
    assert_eq!(stopped.ended, 2);
    assert_eq!(stopped.left, 1, "one did not end within the end wait");
    drop(stubborn);
    assert_eq!(drain.active(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_second_signal_ends_everything_at_once() {
    let drain = Drain::new();
    let guard = drain.guard();
    let end = drain.streams().child_token();
    let relay = tokio::spawn(async move {
        end.cancelled().await;
        drop(guard);
    });
    let started = tokio::time::Instant::now();
    let again = tokio::time::sleep(Duration::from_secs(1));
    let stopped = drain.stop(bounds(5, 10), again).await;
    assert_eq!(stopped, Stopped { ended: 1, left: 0 });
    assert_eq!(started.elapsed(), Duration::from_secs(1));
    assert!(drain.idle().is_cancelled());
    relay.await.unwrap();
}
