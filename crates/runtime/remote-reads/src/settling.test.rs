use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::ObjectDigest;

use super::*;

fn name(n: u8) -> ObjectName {
    ObjectName::Content(ObjectDigest::from_bytes([n; 32]))
}

#[tokio::test(start_paused = true)]
async fn an_object_settles_when_its_last_hold_lets_go() {
    let settling = Settling::new();
    let first = settling.hold([name(1), name(2), name(1)]);
    assert_eq!(
        first.objects().len(),
        2,
        "an object named twice is held once"
    );
    let second = settling.hold([name(1)]);
    assert!(settling.is_held(&name(1)) && settling.is_held(&name(2)));
    assert!(!settling.is_held(&name(3)));
    assert!(settling.settled(&name(3), Duration::from_secs(1)).await);
    let waiter = {
        let settling = Arc::clone(&settling);
        tokio::spawn(async move { settling.settled(&name(1), SETTLE_WAIT_LIMIT).await })
    };
    tokio::time::sleep(Duration::from_secs(5)).await;
    drop(first);
    assert!(settling.is_held(&name(1)), "the second hold is still on it");
    assert!(!settling.is_held(&name(2)));
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(!waiter.is_finished());
    drop(second);
    assert!(waiter.await.unwrap());
    assert_eq!(settling.held(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_wait_ends_at_its_limit_with_the_object_still_held() {
    let settling = Settling::new();
    let _hold = settling.hold([name(4)]);
    let began = tokio::time::Instant::now();
    assert!(!settling.settled(&name(4), SETTLE_WAIT_LIMIT).await);
    assert_eq!(began.elapsed(), SETTLE_WAIT_LIMIT);
}

#[tokio::test(start_paused = true)]
async fn a_waiter_returns_the_moment_its_object_settles() {
    let settling = Settling::new();
    let hold = settling.hold([name(5)]);
    let began = tokio::time::Instant::now();
    let waiter = {
        let settling = Arc::clone(&settling);
        tokio::spawn(async move {
            let settled = settling.settled(&name(5), SETTLE_WAIT_LIMIT).await;
            (settled, began.elapsed())
        })
    };
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!waiter.is_finished());
    drop(hold);
    let (settled, after) = waiter.await.unwrap();
    assert!(settled);
    assert_eq!(
        after,
        Duration::from_millis(1500),
        "no later than the release"
    );
}
