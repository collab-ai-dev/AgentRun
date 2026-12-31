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
    let Entered::Mine(mine) = attempts.enter(id, Starts::First, deadline) else {
        panic!("the first delivery runs the attempt");
    };
    let Entered::Joined(join) = attempts.enter(id, Starts::First, deadline) else {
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
    let Entered::Mine(mine) =
        attempts.enter(id, Starts::First, Instant::now() + Duration::from_secs(5))
    else {
        panic!("mine");
    };
    assert!(mine.check().is_ok());
    assert!(attempts.cancel(&id, Cancels::All));
    assert!(mine.cancel_flag().is_cancelled());
    assert!(matches!(mine.check(), Err(EngineError::Cancelled { .. })));
    drop(mine);
    assert!(!attempts.cancel(&id, Cancels::All), "no attempt runs");
    let Entered::Mine(late) = attempts.enter(id, Starts::First, Instant::now()) else {
        panic!("late");
    };
    assert!(matches!(
        late.check(),
        Err(EngineError::BudgetExhausted { .. })
    ));
}

#[test]
fn a_stop_cancels_every_running_attempt_and_each_that_comes_later() {
    let attempts = Arc::new(Attempts::new());
    let deadline = Instant::now() + Duration::from_secs(5);
    let Entered::Mine(first) = attempts.enter(sandbox(), Starts::First, deadline) else {
        panic!("first");
    };
    let second = attempts.enter_held(sandbox(), None, deadline);
    assert!(!attempts.is_closed());
    assert_eq!(attempts.close(), 2);
    let later = attempts.enter_held(sandbox(), None, deadline);
    for guard in [&first, &second, &later] {
        assert!(matches!(guard.check(), Err(EngineError::Cancelled { .. })));
    }
    drop((first, second, later));
    assert!(attempts.is_closed());
    assert_eq!(attempts.close(), 0, "no attempt runs");
}

#[test]
fn a_cancel_ends_only_the_starts_it_means() {
    let attempts = Arc::new(Attempts::new());
    let id = sandbox();
    let deadline = Instant::now() + Duration::from_secs(5);
    let (run, other) = (ExecutionId::new_v7(), ExecutionId::new_v7());
    let resume = attempts.enter_held(id, Some(run), deadline);
    // A create that is delivered again waits for the lock beside it, and joins no resume.
    let Entered::Mine(create) = attempts.enter(id, Starts::First, deadline) else {
        panic!("a create joined a resume");
    };
    let cancelled = || [&resume, &create].map(|attempt| attempt.cancel_flag().is_set());
    assert!(attempts.cancel(&id, Cancels::Create));
    assert_eq!(cancelled(), [false, true], "a late cancel of the create");
    drop(create);
    assert!(attempts.running(&id), "the resume runs on");
    assert!(!attempts.cancel(&id, Cancels::Run(other)));
    assert!(!resume.cancel_flag().is_set(), "another run was meant");
    assert!(attempts.cancel(&id, Cancels::Run(run)));
    assert!(resume.cancel_flag().is_set());
    drop(resume);
    assert!(!attempts.running(&id));
    // One whose run nobody can name ends with any.
    let unnamed = attempts.enter_held(id, None, deadline);
    assert!(attempts.cancel(&id, Cancels::Run(other)));
    assert!(unnamed.cancel_flag().is_set());
}
