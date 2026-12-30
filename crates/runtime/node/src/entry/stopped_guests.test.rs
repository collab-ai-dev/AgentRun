use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use agentrun_identity::SandboxId;

use crate::entry::disk_versions::tests::{node_with_root, take};
use crate::testing::{FakeFault, FakeNode, mutation};

/// A take of both disks of `id` whose cut ends with `disposition`.
fn cut_fails(node: &FakeNode, id: SandboxId, disposition: Disposition) {
    node.host.inject(FakeFault::CutFails(disposition));
    let mut asked = take(mutation());
    asked.root = true;
    node.engine().take_disk_version(id, asked).unwrap_err();
}

/// Lets a sweep ask the stopped guests, and answers how many times a guest was asked to run.
fn sweep(node: &FakeNode) -> usize {
    let before = node.host.calls().len();
    node.engine().run_stopped_guests();
    let until = Instant::now() + Duration::from_secs(20);
    while node.engine().core.stopped_guests.state.lock().asked {
        assert!(Instant::now() < until, "the thread did not end");
        std::thread::sleep(Duration::from_millis(1));
    }
    (node.host.calls()[before..].iter())
        .filter(|call| **call == "unsuspend")
        .count()
}

#[test]
fn a_guest_that_a_cut_left_stopped_is_asked_until_it_runs() {
    let (_dir, node, id) = node_with_root(true);
    assert_eq!(sweep(&node), 0, "no guest is stopped");
    cut_fails(&node, id, Disposition::Indeterminate);
    assert_eq!(node.engine().core.stopped_guests.len(), 1);
    node.host.inject(FakeFault::ResumeFails);
    assert_eq!(sweep(&node), 1);
    assert_eq!(node.engine().core.stopped_guests.len(), 1, "it stands");
    assert_eq!(sweep(&node), 1);
    assert_eq!(node.engine().core.stopped_guests.len(), 0, "it runs");
    assert_eq!(sweep(&node), 0);
}

#[test]
fn a_cut_that_did_nothing_and_a_cut_of_one_disk_leave_no_guest_stopped() {
    let (_dir, node, id) = node_with_root(true);
    cut_fails(&node, id, Disposition::NotApplied);
    assert_eq!(node.engine().core.stopped_guests.len(), 0);
    // The data disk alone: its cut holds no stop.
    node.host
        .inject(FakeFault::CutFails(Disposition::Indeterminate));
    let asked = take(mutation());
    node.engine().take_disk_version(id, asked).unwrap_err();
    assert_eq!(node.engine().core.stopped_guests.len(), 0);
}

#[test]
fn a_guest_that_another_operation_holds_is_asked_later_and_a_paused_one_never() {
    let (_dir, node, id) = node_with_root(true);
    let core = &node.engine().core;
    cut_fails(&node, id, Disposition::Indeterminate);
    let lock = core.locks.try_acquire(id).unwrap();
    assert_eq!(sweep(&node), 0);
    assert_eq!(core.stopped_guests.len(), 1);
    drop(lock);
    // Its memory is saved: it must write nothing after that.
    node.engine()
        .pause(id, crate::entry::disk_versions::tests::pause())
        .unwrap();
    assert_eq!(sweep(&node), 0);
    assert_eq!(core.stopped_guests.len(), 0);
}
