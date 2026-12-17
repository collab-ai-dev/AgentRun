use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;
use crate::EngineError;
use crate::testing::sandbox;

#[test]
fn a_redelivery_joins_the_running_attempt() {
    let attempts = Arc::new(Attempts::new());
    let id = sandbox();
    let deadline = Instant::now() + Duration::from_secs(5);
    let Entered::Mine(mine) = attempts.enter(id, deadline) else {
        panic!("the first delivery runs the attempt");
    };
    let Entered::Joined(join) = attempts.enter(id, deadline) else {
        panic!("the second delivery joins");
    };
    assert!(!join.wait(Instant::now() + Duration::from_millis(10)));
    assert!(attempts.running(&id));
    let waiter = std::thread::spawn(move || join.wait(Instant::now() + Duration::from_secs(5)));
    drop(mine);
    assert!(waiter.join().unwrap());
    assert!(!attempts.running(&id));
    assert_eq!(attempts.count(), 0);
}

#[test]
fn a_cancel_and_a_passed_deadline_refuse_the_attempt() {
    let attempts = Arc::new(Attempts::new());
    let id = sandbox();
    let Entered::Mine(mine) = attempts.enter(id, Instant::now() + Duration::from_secs(5)) else {
        panic!("mine");
    };
    assert!(mine.check().is_ok());
    assert!(attempts.cancel(&id));
    assert!(mine.cancel_flag().is_cancelled());
    assert!(matches!(mine.check(), Err(EngineError::Cancelled { .. })));
    drop(mine);
    assert!(!attempts.cancel(&id), "no attempt runs");
    let Entered::Mine(late) = attempts.enter(id, Instant::now()) else {
        panic!("late");
    };
    assert!(matches!(
        late.check(),
        Err(EngineError::BudgetExhausted { .. })
    ));
}

#[test]
fn cancel_all_cancels_every_running_attempt() {
    let attempts = Arc::new(Attempts::new());
    let deadline = Instant::now() + Duration::from_secs(5);
    let Entered::Mine(first) = attempts.enter(sandbox(), deadline) else {
        panic!("first");
    };
    let Entered::Mine(second) = attempts.enter(sandbox(), deadline) else {
        panic!("second");
    };
    assert_eq!(attempts.cancel_all(), 2);
    for guard in [&first, &second] {
        assert!(matches!(guard.check(), Err(EngineError::Cancelled { .. })));
    }
    drop((first, second));
    assert_eq!(attempts.cancel_all(), 0, "no attempt runs");
}
