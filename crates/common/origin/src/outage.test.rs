use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

/// An origin that was found down just now.
async fn down() -> Arc<Outage> {
    let outage = Arc::new(Outage::default());
    for _ in 0..FAILURES {
        outage.failed();
    }
    assert!(
        !outage.is_down(),
        "many failures in one moment are a hiccup"
    );
    tokio::time::sleep(FOR_AT_LEAST).await;
    outage.failed();
    assert!(outage.is_down());
    outage
}

#[tokio::test(start_paused = true)]
async fn an_answer_between_failures_shows_that_the_origin_works() {
    let outage = Outage::default();
    for _ in 0..10 {
        for _ in 0..FAILURES - 1 {
            outage.failed();
        }
        tokio::time::sleep(FOR_AT_LEAST).await;
        outage.answered();
    }
    outage.failed();
    assert!(!outage.is_down());
    let asked = Instant::now();
    outage.turn().await;
    assert_eq!(asked.elapsed(), Duration::ZERO);
}

#[tokio::test(start_paused = true)]
async fn one_reader_a_second_tries_an_origin_that_is_down_and_all_go_once_it_answers() {
    let outage = down().await;
    let gone = Arc::new(AtomicUsize::new(0));
    let readers: Vec<_> = (0..100)
        .map(|_| {
            let (outage, gone) = (Arc::clone(&outage), Arc::clone(&gone));
            tokio::spawn(async move {
                outage.turn().await;
                gone.fetch_add(1, Ordering::SeqCst);
            })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(5_500)).await;
    assert_eq!(gone.load(Ordering::SeqCst), 5);
    outage.answered();
    assert!(!outage.is_down());
    tokio::time::sleep(SPREAD / 2).await;
    let at_half = gone.load(Ordering::SeqCst);
    assert!(
        (30..80).contains(&at_half),
        "{at_half} went in half the time"
    );
    tokio::time::sleep(SPREAD / 2).await;
    for reader in readers {
        reader.await.unwrap();
    }
    assert_eq!(gone.load(Ordering::SeqCst), 100);
}

#[tokio::test(start_paused = true)]
async fn a_request_dropped_at_its_deadline_failed_and_one_dropped_before_says_nothing() {
    let outage = Outage::default();
    let deadline = Instant::now() + Duration::from_secs(5);
    drop(Asked::new(&outage, deadline));
    assert_eq!(outage.state.lock().failures, 0);
    let asked = Asked::new(&outage, deadline);
    tokio::time::sleep_until(deadline).await;
    drop(asked);
    assert_eq!(outage.state.lock().failures, 1);
    Asked::new(&outage, deadline).settle(true);
    assert_eq!(outage.state.lock().failures, 0);
}
