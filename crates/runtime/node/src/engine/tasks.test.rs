use std::time::Duration;

use agentrun_identity::{NodeTag, SandboxId};

use super::{Claimed, Tasks};

fn sandbox(index: u128) -> SandboxId {
    SandboxId::new(
        crate::testing::tenant(),
        index,
        NodeTag::from_value(5).unwrap(),
    )
}

#[test]
fn one_task_steps_a_sandbox_and_a_wake_meanwhile_steps_it_again() {
    let tasks = Tasks::new();
    let sandbox = sandbox(0);
    assert_eq!(tasks.claim(sandbox, 'a', 4, true), Claimed::Taken);
    assert!(tasks.steps(&sandbox));
    // The row stays due while it is stepped: that is no work of its own.
    assert_eq!(tasks.claim(sandbox, 'a', 4, false), Claimed::Stepping);
    tasks.stepped(sandbox, false, None);
    assert!(tasks.wake.take().is_empty());
    tasks.claim(sandbox, 'a', 4, true);
    assert_eq!(tasks.claim(sandbox, 'a', 4, true), Claimed::Stepping);
    tasks.stepped(sandbox, false, None);
    assert_eq!(tasks.wake.take(), [sandbox].into_iter().collect());
    assert!(!tasks.steps(&sandbox));
}

#[test]
fn a_sandbox_that_rests_is_let_be_and_a_class_s_threads_are_bounded() {
    let tasks = Tasks::new();
    let resting = sandbox(0);
    tasks.claim(resting, 'a', 4, false);
    tasks.stepped(resting, false, Some(Duration::from_millis(30)));
    assert_eq!(tasks.claim(resting, 'a', 4, true), Claimed::Later);
    assert!(tasks.held().1.is_some(), "the loop wakes when a rest ends");
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(tasks.held(), (0, None));
    for index in 1..5 {
        let taken = tasks.claim(sandbox(index), 'a', 4, false);
        assert_eq!(taken, Claimed::Taken);
    }
    assert_eq!(tasks.claim(resting, 'a', 4, false), Claimed::Later);
    assert_eq!(
        tasks.claim(resting, 'b', 1, false),
        Claimed::Taken,
        "another class has threads of its own"
    );
}
