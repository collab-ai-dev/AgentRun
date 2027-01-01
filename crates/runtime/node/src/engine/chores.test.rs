use std::time::Duration;

use agentrun_identity::{BackendId, BackendKind, ExecutionGeneration};
use agentrun_vmm_driver::ExitStatus;

use super::*;
use crate::testing::sandbox;

#[test]
fn exits_are_taken_in_order_until_the_queue_stops() {
    let chores = Chores::new();
    let exit = |sequence| Exit {
        sandbox: sandbox(),
        backend_id: BackendId::new(BackendKind::Firecracker, 1, sequence).unwrap(),
        generation: ExecutionGeneration(1),
        status: ExitStatus::KILLED,
        backing_ended: false,
    };
    let (first, second) = (exit(1), exit(2));
    chores.push(first);
    chores.push(second);
    assert_eq!(chores.next(Duration::from_millis(1)), Some(first));
    assert_eq!(chores.take_all(), vec![second]);
    assert_eq!(chores.next(Duration::from_millis(1)), None);
    chores.stop();
    chores.push(exit(3));
    assert!(
        chores.take_all().is_empty(),
        "a stopped queue takes nothing"
    );
    assert_eq!(chores.next(Duration::from_secs(5)), None);
}
