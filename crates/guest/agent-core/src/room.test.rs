use std::future::poll_fn;

use super::*;

async fn next(tries: &mut WriteTries) -> Duration {
    let from = Instant::now();
    poll_fn(|cx| tries.poll_due(cx)).await;
    from.elapsed()
}

#[tokio::test(start_paused = true)]
async fn a_write_that_waits_is_tried_less_and_less_often() {
    let mut tries = WriteTries::default();
    let mut waits = Vec::new();
    for _ in 0..7 {
        waits.push(next(&mut tries).await.as_millis());
    }
    assert_eq!(waits, [500, 1_000, 2_000, 4_000, 8_000, 8_000, 8_000]);
}

#[tokio::test(start_paused = true)]
async fn a_write_that_went_begins_the_waits_anew_and_moves_no_timer() {
    let mut tries = WriteTries::default();
    tries.went();
    assert!(tries.timer.is_none(), "a stream that never waited has none");
    for _ in 0..4 {
        next(&mut tries).await;
    }
    tries.went();
    // The one that stood is the last long one.
    assert_eq!(next(&mut tries).await, Duration::from_secs(8));
    assert_eq!(next(&mut tries).await, Duration::from_secs(1));
}
