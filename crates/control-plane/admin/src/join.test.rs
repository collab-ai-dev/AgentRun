use std::time::Duration;

use super::*;

#[tokio::test]
async fn every_future_answers_in_order() {
    let futures = (0..5u32).map(|i| async move {
        tokio::task::yield_now().await;
        i * 2
    });
    assert_eq!(join_limited(futures, 3).await, vec![0, 2, 4, 6, 8]);
    let none: Vec<std::future::Ready<u32>> = Vec::new();
    assert!(join_limited(none, 3).await.is_empty());
}

/// One that never ends holds its own place and nobody else's.
#[tokio::test(start_paused = true)]
async fn a_slow_one_holds_one_place() {
    let start = tokio::time::Instant::now();
    let calls = (0..100u32).map(|i| async move {
        let takes = if i == 0 { 60_000 } else { 10 };
        tokio::time::sleep(Duration::from_millis(takes)).await;
        i
    });
    let mut ended = Vec::new();
    let cut = tokio::time::timeout(
        Duration::from_secs(1),
        each(calls, 4, |i| {
            ended.push((i, start.elapsed()));
        }),
    );
    assert!(cut.await.is_err());
    // The rest went through the three other places, and what ended was handed over.
    assert_eq!(ended.len(), 99);
    let last = ended.iter().map(|(_, at)| *at).max().unwrap();
    assert!(last <= Duration::from_millis(340), "{last:?}");
}

#[tokio::test(start_paused = true)]
async fn no_more_than_the_limit_run_at_once() {
    let running = std::cell::Cell::new(0usize);
    let most = std::cell::Cell::new(0usize);
    let calls = (0..20u64).map(|i| {
        let (running, most) = (&running, &most);
        async move {
            running.set(running.get() + 1);
            most.set(most.get().max(running.get()));
            tokio::time::sleep(Duration::from_millis(1 + i % 3)).await;
            running.set(running.get() - 1);
        }
    });
    each(calls, 5, |()| {}).await;
    assert_eq!((most.get(), running.get()), (5, 0));
}

#[tokio::test(start_paused = true)]
async fn calls_are_added_as_others_end() {
    let start = tokio::time::Instant::now();
    let call = |ms: u64| async move {
        tokio::time::sleep(Duration::from_millis(ms)).await;
        ms
    };
    let mut running = Running::default();
    assert_eq!(running.next().await, None);
    running.push(call(1_000));
    running.push(call(10));
    let mut ended = Vec::new();
    while let Some(ms) = running.next().await {
        ended.push(ms);
        if ended.len() < 5 {
            running.push(call(10));
        }
    }
    assert_eq!(ended, [10, 10, 10, 10, 10, 1_000]);
    assert_eq!(start.elapsed(), Duration::from_secs(1));
}
