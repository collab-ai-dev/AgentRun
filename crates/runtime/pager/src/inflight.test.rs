use std::time::Duration;

use super::*;

#[tokio::test]
async fn a_covered_page_waits_for_its_span() {
    let inflight = InFlight::new();
    let Claim::Owner(owner) = inflight.claim(10..20) else {
        panic!("the first fault owns its span");
    };
    assert_eq!(owner.span(), 10..20);
    let Claim::Wait(released) = inflight.claim(15..30) else {
        panic!("a covered page waits");
    };
    assert!(!released.is_released());
    let waiter = tokio::spawn({
        let released = released.clone();
        async move { released.wait().await }
    });
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(!waiter.is_finished());
    drop(owner);
    waiter.await.unwrap();
    assert!(released.is_released());
    // A wait that starts after the release returns at once.
    released.wait().await;
    assert!(inflight.is_empty());
}

#[test]
fn a_span_is_cut_at_the_next_in_flight() {
    let inflight = InFlight::new();
    let Claim::Owner(later) = inflight.claim(20..40) else {
        panic!()
    };
    let Claim::Owner(earlier) = inflight.claim(5..30) else {
        panic!()
    };
    assert_eq!(earlier.span(), 5..20);
    assert_eq!(later.span(), 20..40);
    assert_eq!(inflight.len(), 2);
    assert!(matches!(inflight.claim(39..50), Claim::Wait(_)));
    let Claim::Owner(after) = inflight.claim(40..50) else {
        panic!()
    };
    assert_eq!(after.span(), 40..50);
    drop((later, earlier, after));
    assert!(inflight.is_empty());
}
