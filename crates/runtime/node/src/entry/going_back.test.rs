#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::panic::{AssertUnwindSafe, catch_unwind};

use agentrun_identity::{BackendId, SandboxId, Uuid};
use agentrun_node_store::NodeState;
use agentrun_node_store::testkit::run_beside;

use crate::HandoffOutcome;
use crate::engine::HandoffRecord;
use crate::entry::pause::tests::{AFTER, BEFORE, assert_reads, guest_writes, pause_of};
use crate::kp::Crash;
use crate::subsystems::ArchiveAnswer;
use crate::testing::{FakeFault, FakeNode, mutation};

fn running_move() -> HandoffRecord {
    HandoffRecord {
        plan: serde_json::json!({ "migration": "test" }),
        migration: Uuid::from_bytes(u128::to_be_bytes(0x0190_f000_0000_7000_8000_0000_0000_0043)),
        running: true,
        stop_timeout_secs: 20,
        stopped_at_ms: 0,
        running_deadline_ms: None,
    }
}

/// A sandbox whose guest wrote before a move that holds it stopped and that the control store
/// abandons, with the VM it has.
fn held(node: &FakeNode) -> (SandboxId, BackendId) {
    let id = node.create();
    guest_writes(node, id, BEFORE, 0x5a);
    let backend = node.engine().get(id).unwrap().backend_id().unwrap();
    node.engine()
        .handoff_pause(id, mutation(), running_move())
        .unwrap();
    assert_eq!(node.host.stopped(), [backend]);
    node.archives
        .answers
        .lock()
        .extend([Some(ArchiveAnswer::Refused), Some(ArchiveAnswer::Abandoned)]);
    (id, backend)
}

/// Runs the archives and the publications until the move is decided and its end is told.
fn settle(node: &FakeNode) {
    for _ in 0..6 {
        let engine = node.engine();
        engine.run_archives();
        for status in engine.owed_publications().unwrap() {
            engine.turn_publication(status.artifact_id).unwrap();
        }
        node.clock.advance(1_100);
    }
}

fn state(node: &FakeNode, id: SandboxId) -> NodeState {
    node.engine().get(id).unwrap().state()
}

/// Where each migration was told that its sandbox is.
fn told(node: &FakeNode) -> Vec<HandoffOutcome> {
    node.engine().report_failures();
    let failures = node.archives.handoff_failures.lock();
    failures
        .iter()
        .map(|(_, failure)| failure.outcome)
        .collect()
}

fn calls(node: &FakeNode, name: &str) -> usize {
    let calls = node.host.calls();
    calls.iter().filter(|&&call| call == name).count()
}

/// The store refuses each write of a `running` row, or takes them again.
fn refuses_running_rows(node: &FakeNode, id: SandboxId, refuses: bool) {
    let statement = match refuses {
        true => {
            "CREATE TRIGGER no_running BEFORE UPDATE ON sandboxes WHEN NEW.state = 'running'
             BEGIN SELECT RAISE(ABORT, 'refused'); END;"
        }
        false => "DROP TRIGGER no_running;",
    };
    run_beside(node.engine().store().shard_for(&id).path(), statement).unwrap();
}

/// The sandbox runs in `backend` with what its guest wrote before the move, takes writes, and
/// its next pause and resume keep both.
fn assert_whole(node: &FakeNode, id: SandboxId, backend: BackendId, label: &str) {
    assert_eq!(state(node, id), NodeState::Running, "{label}");
    assert_eq!(node.host.live(), [backend], "{label}: in the VM it had");
    assert!(node.host.stopped().is_empty(), "{label}: it stands still");
    let row = node.engine().core.row(&id).unwrap();
    assert!(!row.record.runs_again, "{label}: it is on its way yet");
    guest_writes(node, id, AFTER, 0xa5);
    node.engine().pause(id, pause_of(false)).unwrap();
    node.engine().run_chores();
    node.engine().resume(id, mutation()).unwrap();
    assert_reads(node, id, BEFORE, 0x5a, label);
    assert_reads(node, id, AFTER, 0xa5, label);
}

#[test]
fn a_held_guest_that_surely_did_not_run_goes_back_to_its_checkpoint() {
    let node = FakeNode::local();
    let (id, backend) = held(&node);
    node.host.inject(FakeFault::ResumeFails);
    settle(&node);
    assert_eq!(state(&node, id), NodeState::Running);
    let live = node.host.live();
    assert_eq!(live.len(), 1, "one VM runs it");
    assert_ne!(live[0], backend, "a new one, from the checkpoint");
    assert_reads(&node, id, BEFORE, 0x5a, "restored");
    assert_eq!(told(&node), [HandoffOutcome::RunningOnSource]);
    node.engine().run_chores();
    let view = node.engine().core.with_book(|book| book.view());
    assert!(view.exiting.is_zero() && view.admitting.is_zero());
}

#[test]
fn a_guest_that_prepared_for_a_move_is_told_once_that_it_runs_on() {
    let node = FakeNode::local_hooked(crate::subsystems::TemplateHooks {
        before_checkpoint: true,
        after_restore: true,
    });
    let (id, backend) = held(&node);
    settle(&node);
    assert_eq!(state(&node, id), NodeState::Running);
    assert_eq!(node.host.live(), [backend], "in the VM it had");
    node.heard(id);
    let script = node.guest.script.lock();
    let points: Vec<_> = script.hooks.iter().map(|(_, point, _)| *point).collect();
    use crate::subsystems::HookPoint::{BeforeCheckpoint, SourceResumed};
    assert_eq!(points, [BeforeCheckpoint, SourceResumed]);
}

/// The guest may run: its disks may be newer than its checkpoint, and it is not ended for a
/// restore that would join the two.
#[test]
fn a_held_guest_whose_resume_is_not_heard_of_is_quarantined_with_its_vm() {
    let node = FakeNode::local();
    let (id, backend) = held(&node);
    let restores = calls(&node, "restore");
    node.host.inject(FakeFault::ResumeUnheard);
    settle(&node);
    assert_eq!(state(&node, id), NodeState::Quarantined);
    assert_eq!(node.host.live(), [backend], "its VM is kept");
    assert_eq!(calls(&node, "restore"), restores, "nothing is restored");
    assert_eq!(told(&node), [HandoffOutcome::Ended]);
}

#[test]
fn a_node_that_dies_once_a_held_guest_runs_keeps_the_guest_and_not_the_checkpoint() {
    let mut node = FakeNode::local();
    let (id, backend) = held(&node);
    let restores = calls(&node, "restore");
    node.host.inject(FakeFault::NodeDiesOnceResumed);
    let died = catch_unwind(AssertUnwindSafe(|| settle(&node)));
    assert!(died.unwrap_err().downcast_ref::<Crash>().is_some());
    // The guest goes on while its node is down.
    guest_writes(&node, id, 5 << 20, 0x3c);
    node.restart();
    assert_eq!(calls(&node, "restore"), restores, "nothing is restored");
    assert_reads(&node, id, 5 << 20, 0x3c, "after the restart");
    settle(&node);
    node.clock.advance(120_000);
    assert_eq!(told(&node), [HandoffOutcome::RunningOnSource]);
    let row = node.engine().core.row(&id).unwrap();
    assert!(row.record.snapshot.is_none(), "its checkpoint went");
    assert_whole(&node, id, backend, "after the restart");
    assert_reads(&node, id, 5 << 20, 0x3c, "after its next pause");
}

/// The guest ran after its checkpoint, and its VM is gone: nothing on the node has both its
/// memory and its disks.
#[test]
fn a_held_guest_that_ran_and_died_with_its_node_is_quarantined() {
    let mut node = FakeNode::local();
    let (id, backend) = held(&node);
    node.host.inject(FakeFault::NodeDiesOnceResumed);
    let died = catch_unwind(AssertUnwindSafe(|| settle(&node)));
    assert!(died.unwrap_err().downcast_ref::<Crash>().is_some());
    node.crash();
    node.host.crash(backend, false);
    node.boot();
    assert_eq!(state(&node, id), NodeState::Quarantined);
    settle(&node);
    node.clock.advance(120_000);
    assert_eq!(told(&node), [HandoffOutcome::Ended]);
}

#[test]
fn a_held_guest_waits_for_a_store_that_refuses_its_way_back() {
    let node = FakeNode::local();
    let (id, backend) = held(&node);
    let charged = |node: &FakeNode| node.engine().ledger_view().committed;
    let before = charged(&node);
    refuses_running_rows(&node, id, true);
    settle(&node);
    assert_eq!(state(&node, id), NodeState::Paused);
    assert_eq!(node.host.stopped(), [backend], "it did not run");
    assert_eq!(calls(&node, "resume_held"), 0, "the VMM was not asked");
    assert_eq!(charged(&node), before, "the VM keeps its room");
    node.clock.advance(120_000);
    assert!(told(&node).is_empty(), "its end is not known yet");
    refuses_running_rows(&node, id, false);
    node.engine().run_archives();
    node.clock.advance(120_000);
    assert_eq!(told(&node), [HandoffOutcome::RunningOnSource]);
    let row = node.engine().core.row(&id).unwrap();
    assert!(row.record.snapshot.is_none(), "its checkpoint went");
    assert_whole(&node, id, backend, "once the store takes it");
}

#[test]
fn a_resume_runs_the_guest_on_that_waits_for_its_way_back() {
    for restart_application in [false, true] {
        let label = format!("a new application {restart_application}");
        let node = FakeNode::local();
        let (id, backend) = held(&node);
        refuses_running_rows(&node, id, true);
        settle(&node);
        node.engine().resume(id, mutation()).unwrap_err();
        assert_eq!(node.host.live(), [backend], "{label}: no second VM starts");
        refuses_running_rows(&node, id, false);
        if restart_application {
            node.engine().end_held(&id, mutation().operation_id);
            assert!(node.host.live().is_empty(), "{label}");
        }
        let resumed = node.engine().resume(id, mutation()).unwrap();
        assert_eq!(resumed.state(), NodeState::Running, "{label}");
        assert!(!node.engine().holds_vm(&id), "{label}");
        let live = node.host.live();
        assert_eq!(live.len(), 1, "{label}: {live:?}");
        assert_eq!(live[0] == backend, !restart_application, "{label}");
        assert_whole(&node, id, live[0], &label);
    }
}

/// The guest runs and the store refuses the row without the mark: the next pause takes the mark
/// away, and a restart before it finds a guest that runs.
#[test]
fn a_guest_that_runs_on_keeps_running_where_the_store_refuses_its_last_step() {
    for restarts in [false, true] {
        let label = format!("restarts {restarts}");
        let mut node = FakeNode::local();
        let (id, backend) = held(&node);
        let shard = node.engine().store().shard_for(&id).path().to_path_buf();
        run_beside(
            &shard,
            "CREATE TRIGGER no_end BEFORE UPDATE ON sandboxes
             WHEN NEW.state = 'running' AND OLD.state = 'running'
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .unwrap();
        settle(&node);
        assert_eq!(state(&node, id), NodeState::Running, "{label}");
        assert!(node.host.stopped().is_empty(), "{label}");
        assert!(node.engine().core.row(&id).unwrap().record.runs_again);
        run_beside(&shard, "DROP TRIGGER no_end;").unwrap();
        if restarts {
            node.restart();
        } else {
            node.engine().pause(id, pause_of(false)).unwrap();
            node.engine().resume(id, mutation()).unwrap();
        }
        let live = node.host.live();
        assert_eq!(live.len(), 1, "{label}");
        assert_eq!(live[0] == backend, restarts, "{label}");
        assert_whole(&node, id, live[0], &label);
    }
}
