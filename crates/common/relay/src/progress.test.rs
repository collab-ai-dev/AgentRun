use std::sync::Arc;

use bytes::Bytes;
use http_body_util::{BodyExt, Channel, Empty};

use super::*;

const BOUNDS: HeadBounds = HeadBounds {
    body_idle: Duration::from_millis(1_000),
    head: Duration::from_millis(300),
};

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[tokio::test(start_paused = true)]
async fn a_request_without_a_body_has_the_head_bound_from_its_start() {
    let progress = BodyProgress::new(true);
    let started = Instant::now();
    let waited = await_head(std::future::pending::<()>(), &progress, BOUNDS).await;
    assert_eq!(waited, Err(Unanswered::Head));
    assert_eq!(started.elapsed(), ms(300));
}

#[tokio::test(start_paused = true)]
async fn each_frame_restarts_the_wait_and_the_answer_after_the_last_is_taken() {
    let progress = Arc::new(BodyProgress::new(false));
    let body = Arc::clone(&progress);
    // Ten frames, one each 200 ms: longer in all than either bound.
    let answer = async move {
        for _ in 0..10 {
            tokio::time::sleep(ms(200)).await;
            body.moved();
        }
        body.end();
        tokio::time::sleep(ms(100)).await;
        "head"
    };
    assert_eq!(await_head(answer, &progress, BOUNDS).await, Ok("head"));
}

#[tokio::test(start_paused = true)]
async fn a_body_that_stands_still_ends_the_wait_one_idle_bound_after_its_last_frame() {
    let progress = Arc::new(BodyProgress::new(false));
    let body = Arc::clone(&progress);
    let started = Instant::now();
    let answer = async move {
        for _ in 0..3 {
            tokio::time::sleep(ms(200)).await;
            body.moved();
        }
        std::future::pending::<()>().await
    };
    let waited = await_head(answer, &progress, BOUNDS).await;
    assert_eq!(waited, Err(Unanswered::BodyIdle));
    let elapsed = started.elapsed();
    assert!(elapsed >= ms(1_600) && elapsed < ms(1_610), "{elapsed:?}");
}

#[tokio::test(start_paused = true)]
async fn the_head_bound_counts_from_the_last_frame_and_not_from_a_period_of_its_own() {
    let progress = Arc::new(BodyProgress::new(false));
    let body = Arc::clone(&progress);
    let started = Instant::now();
    let answer = async move {
        tokio::time::sleep(ms(290)).await;
        body.end();
        std::future::pending::<()>().await
    };
    let waited = await_head(answer, &progress, BOUNDS).await;
    assert_eq!(waited, Err(Unanswered::Head));
    let elapsed = started.elapsed();
    assert!(elapsed >= ms(590) && elapsed < ms(600), "{elapsed:?}");
}

#[tokio::test(start_paused = true)]
async fn a_body_the_sender_let_go_has_the_head_bound_and_wakes_the_wait_once() {
    let progress = Arc::new(BodyProgress::new(true));
    let (_sender, body) = Channel::<Bytes>::new(1);
    let body = WatchedBody::new(body, Arc::clone(&progress));
    assert!(!progress.is_complete(), "an open body is not complete");
    let started = Instant::now();
    let mut polls = 0u32;
    let answer = async move {
        drop(body);
        std::future::poll_fn(|_| {
            polls += 1;
            assert!(polls < 5, "the wait spins");
            Poll::<()>::Pending
        })
        .await;
    };
    let waited = await_head(answer, &progress, BOUNDS).await;
    assert_eq!(waited, Err(Unanswered::Head));
    assert_eq!(started.elapsed().as_millis(), 300);
}

#[tokio::test(start_paused = true)]
async fn a_watched_body_tells_each_frame_and_its_end() {
    let progress = Arc::new(BodyProgress::new(true));
    let (mut sender, body) = Channel::<Bytes>::new(4);
    let mut body = WatchedBody::new(body, Arc::clone(&progress));
    let before = progress.last();
    tokio::time::sleep(ms(50)).await;
    sender.send_data(Bytes::from_static(b"a")).await.unwrap();
    assert!(body.frame().await.unwrap().is_ok());
    assert_eq!(progress.last() - before, ms(50));
    assert!(!progress.is_complete());
    drop(sender);
    assert!(body.frame().await.is_none());
    assert!(progress.is_complete());

    let _none = WatchedBody::new(Empty::<Bytes>::new(), Arc::clone(&progress));
    assert!(progress.is_complete(), "an empty body is complete at once");
}
