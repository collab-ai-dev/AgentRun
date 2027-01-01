#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use agentrun_error::ErrorExt;
use agentrun_identity::{BackendId, SandboxId};
use agentrun_node_store::NodeState;
use agentrun_vmm_driver::discovery::UnownedReason;

use crate::testing::{FakeFault, FakeNode, crash_when, mutation, sandbox};
use crate::{EngineError, FenceReason, GateState, KillOutcome, PauseRequest, Phase};

/// More than any wait of a sandbox tried once or twice.
const LATER: Duration = Duration::from_secs(5);

fn pause() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: true,
        hook_timeout_ms: None,
        archived: false,
    }
}

fn backend(node: &FakeNode, id: SandboxId) -> BackendId {
    node.engine().get(id).unwrap().backend_id().unwrap()
}

fn vmms_of(node: &FakeNode, id: SandboxId) -> Vec<BackendId> {
    let live = node.host.live_of(id).into_iter();
    live.map(|(backend, _)| backend).collect()
}

/// Tries what is due later, then asks the guests.
fn try_later(node: &FakeNode) -> usize {
    let engine = node.engine();
    let told = engine.recover_unheld_at(Instant::now() + LATER);
    engine.finish_resumes();
    engine.settle_pass(Instant::now() + Duration::from_secs(5));
    told
}

#[test]
fn a_vmm_that_does_not_answer_the_start_costs_its_sandbox_time_and_nothing_else() {
    let mut node = FakeNode::new();
    let ids = [node.create(), node.create(), node.create()];
    let before = node.engine().ledger_view();
    node.crash();
    node.host.inject(FakeFault::AdoptUnanswered);
    node.boot();
    let engine = node.engine();
    assert_eq!(engine.phase(), Phase::Serving);
    assert!(!engine.fence().has(FenceReason::Recovering));
    assert!(!engine.fence().has(FenceReason::Unaccounted));
    let held_back: Vec<_> = ids
        .into_iter()
        .filter(|id| engine.gate().state(id) == Some(GateState::Unheld))
        .collect();
    let [late] = held_back[..] else {
        panic!("one adoption was not answered: {held_back:?}");
    };
    let vmm = engine.get(late).unwrap().backend_id().unwrap();
    assert_eq!(engine.get(late).unwrap().state(), NodeState::Running);
    assert_eq!(
        engine.ledger_view().committed,
        before.committed,
        "its row keeps its charge"
    );
    for id in ids.into_iter().filter(|id| *id != late) {
        engine.pause(id, pause()).unwrap();
    }
    let refused = engine.pause(late, pause()).unwrap_err();
    assert!(matches!(refused, EngineError::Recovering { .. }));
    assert!(refused.retry_after().unwrap() >= Duration::from_millis(900));

    // The sweep does not take its VMM for one that nobody owns, and no try is made before its
    // time.
    engine.sweep();
    assert_eq!(engine.recover_unheld(), 0);
    assert_eq!(vmms_of(&node, late), [vmm]);

    // The second try is not answered either, and the third is.
    node.host.inject(FakeFault::AdoptUnanswered);
    assert_eq!(try_later(&node), 0);
    assert!(!engine.resumes_finished(), "one is still to come");
    assert_eq!(try_later(&node), 1);
    assert!(engine.resumes_finished());
    assert_eq!(engine.gate().gated(), []);
    let row = engine.get(late).unwrap();
    assert_eq!(
        (row.state(), row.backend_id()),
        (NodeState::Running, Some(vmm))
    );
    assert_eq!(
        engine.pause(late, pause()).unwrap().state(),
        NodeState::Paused
    );
    // Its exit gives back what its launch held, as every adopted VMM's does.
    engine.run_chores();
    assert_eq!(engine.launches_held(), []);
    assert_eq!(
        engine.resume(late, mutation()).unwrap().state(),
        NodeState::Running
    );
}

#[test]
fn a_proof_quarantines_at_the_first_try() {
    let mut node = FakeNode::new();
    let id = node.create();
    node.crash();
    node.host.inject(FakeFault::AdoptRefused);
    node.boot();
    let engine = node.engine();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Quarantined);
    assert_eq!(engine.gate().state(&id), None);
}

#[test]
fn a_vmm_that_could_not_be_looked_at_is_looked_at_again() {
    let mut node = FakeNode::new();
    let id = node.create();
    let vmm = backend(&node, id);
    node.crash();
    let doubt = UnownedReason::InDoubt("its manifest does not read".to_owned());
    node.host.disown_for(vmm, Some(doubt));
    node.boot();
    let engine = node.engine();
    assert_eq!(engine.gate().state(&id), Some(GateState::Unheld));
    assert!(!engine.fence().has(FenceReason::Unaccounted));
    assert_eq!(try_later(&node), 0);
    node.host.disown_for(vmm, None);
    assert_eq!(try_later(&node), 1);
    assert_eq!(engine.get(id).unwrap().backend_id(), Some(vmm));
    engine.pause(id, pause()).unwrap();
}

#[test]
fn a_vmm_that_exits_while_its_sandbox_waits_is_judged_by_its_row() {
    let mut node = FakeNode::new();
    let id = node.create();
    let vmm = backend(&node, id);
    node.crash();
    node.host.inject(FakeFault::AdoptUnanswered);
    node.boot();
    node.host.crash(vmm, false);
    assert_eq!(try_later(&node), 1);
    let engine = node.engine();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Quarantined);
    engine.kill(id, mutation()).unwrap();
}

#[test]
fn a_kill_ends_a_sandbox_that_the_node_does_not_hold_yet() {
    let mut node = FakeNode::new();
    let ids = [node.create(), node.create()];
    node.crash();
    node.host.inject(FakeFault::AdoptUnanswered);
    node.host.inject(FakeFault::AdoptUnanswered);
    node.boot();
    let engine = node.engine();
    // One is not answered at the kill either: what is to end is bound whatever its API says.
    node.host.inject(FakeFault::AdoptUnanswered);
    assert!(matches!(
        engine.kill(ids[0], mutation()).unwrap(),
        KillOutcome::Ended(_)
    ));
    assert_eq!(vmms_of(&node, ids[0]), []);

    // A kill that the store cannot record ends the VMM too: its answer says that it is dead.
    engine.store().refuse_writes(true);
    let killed = engine.kill(ids[1], mutation()).unwrap();
    assert!(matches!(killed, KillOutcome::Unrecorded(_)));
    assert_eq!(vmms_of(&node, ids[1]), []);
    engine.store().refuse_writes(false);
    assert_eq!(engine.sweep().unrecorded_recorded, 1);
    try_later(&node);
    assert_eq!(engine.gate().gated(), []);
    assert!(engine.resumes_finished());
}

#[test]
fn a_store_that_refuses_a_write_of_the_recovery_quarantines_nobody() {
    let mut node = FakeNode::new();
    let (running, paused) = (node.create(), node.create());
    node.engine().pause(paused, pause()).unwrap();
    // The run of another is gone, which its row's recovery has to record.
    let gone = node.create();
    let vmm = backend(&node, gone);
    node.crash();
    node.host.crash(vmm, false);
    let engine = node.open();
    engine.store().refuse_writes(true);
    let recovering = engine.clone();
    let recovery = std::thread::spawn(move || recovering.start());
    let began = Instant::now();
    while engine.phase() != Phase::Serving {
        assert!(began.elapsed() < Duration::from_secs(30), "it serves");
        std::thread::sleep(Duration::from_millis(10));
    }
    recovery.join().unwrap().unwrap();
    assert_eq!(engine.get(running).unwrap().state(), NodeState::Running);
    assert_eq!(engine.get(paused).unwrap().state(), NodeState::Paused);
    assert_eq!(engine.gate().state(&gone), Some(GateState::Unheld));
    engine.store().refuse_writes(false);
    assert_eq!(engine.recover_unheld_at(Instant::now() + LATER), 1);
    assert_eq!(engine.get(gone).unwrap().state(), NodeState::Quarantined);
    engine.pause(running, pause()).unwrap();
    engine.halt();
}

#[test]
fn a_look_that_fails_is_made_again_and_a_stop_ends_the_wait() {
    let mut node = FakeNode::new();
    let id = node.create();
    node.crash();
    node.host.inject(FakeFault::DiscoverFails);
    node.boot();
    node.engine().pause(id, pause()).unwrap();
    node.crash();

    for _ in 0..64 {
        node.host.inject(FakeFault::DiscoverFails);
    }
    let engine = node.open();
    let recovering = engine.clone();
    let recovery = std::thread::spawn(move || recovering.start());
    let waits = || engine.progress().at(crate::progress::RECOVERY);
    let began = Instant::now();
    while waits().as_deref() != Some("waits to look at the run directories") {
        assert!(began.elapsed() < Duration::from_secs(10), "{:?}", waits());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(engine.phase(), Phase::Inventory);
    assert_eq!(engine.stalled(), None, "a wait on purpose is no stall");
    engine.stop_recovery();
    let error = recovery.join().unwrap().unwrap_err();
    assert!(matches!(error, EngineError::Halted { .. }), "{error}");
    engine.halt();
}

#[test]
fn a_vmm_that_a_start_left_unnamed_is_ended() {
    let mut node = FakeNode::new();
    let (id, other) = (node.create(), node.create());
    let (vmm, named) = (backend(&node, id), backend(&node, other));
    node.crash();
    let engine = node.open();
    engine
        .store()
        .shard_for(&id)
        .write(agentrun_node_store::WriterUse::Step, |txn| {
            txn.delete_row(&id)
        })
        .unwrap();
    engine.halt();
    for backend in [vmm, named] {
        let nameless = Some(UnownedReason::NoManifest);
        node.host.disown_for(backend, nameless);
    }
    // The first try to end it fails: it is unaccounted for, and the sweep ends it.
    node.host.inject(FakeFault::KillSurvives);
    node.boot();
    let engine = node.engine();
    assert!(engine.fence().has(FenceReason::Unaccounted));
    engine.sweep();
    assert!(!engine.fence().has(FenceReason::Unaccounted));
    assert_eq!(node.host.live(), [named], "a row names the other one");
    let row = engine.get(other).unwrap();
    assert_eq!(
        (row.state(), row.backend_id()),
        (NodeState::Quarantined, Some(named))
    );

    // The next start ends one at once.
    let third = node.create();
    let vmm = backend(&node, third);
    node.crash();
    let engine = node.open();
    engine
        .store()
        .shard_for(&third)
        .write(agentrun_node_store::WriterUse::Step, |txn| {
            txn.delete_row(&third)
        })
        .unwrap();
    node.host.disown_for(vmm, Some(UnownedReason::NoManifest));
    let (report, _) = engine.start().unwrap();
    assert_eq!((report.nameless_ended, report.unaccounted), (1, 0));
    assert_eq!(vmms_of(&node, third), []);
    engine.halt();
}

/// The start finds the VMM of a pause that a crash interrupted, and ends it with the pause. A VMM
/// that nobody owns would keep every start waiting for the next sweep.
#[test]
fn a_pause_that_the_start_finishes_leaves_no_vmm_to_account_for() {
    let mut node = FakeNode::new();
    let id = node.create();
    crash_when(
        |point| point == crate::kp::Point::Named("P3"),
        || {
            let _ = node.engine().pause(id, pause());
        },
    );
    node.crash();
    let engine = node.open();
    let (report, _) = engine.start().unwrap();
    assert_eq!((report.sealed, report.unaccounted), (1, 0));
    assert_eq!(engine.fence().reasons(), []);
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Paused);
    let resumed = engine.resume(id, mutation()).unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    engine.halt();
}

#[test]
fn an_unrecorded_kill_whose_vmm_does_not_end_keeps_its_charge_and_its_name() {
    for fault in [FakeFault::KillSurvives, FakeFault::AdoptRefused] {
        let mut node = FakeNode::new();
        let id = node.create();
        let vmm = backend(&node, id);
        let before = node.engine().ledger_view().committed;
        // The kill is remembered and answered; the process ends before the VMM did.
        let kill = crate::engine::UnrecordedKill {
            sandbox_id: id,
            operation_id: agentrun_identity::OperationId::new_create(),
            request: mutation().digest.to_string(),
        };
        node.engine().core.unrecorded.remember(&kill).unwrap();
        node.crash();
        node.host.inject(fault);
        node.boot();
        let engine = node.engine();
        assert_eq!(vmms_of(&node, id), [vmm]);
        assert!(engine.fence().has(FenceReason::Unaccounted), "{fault:?}");
        let view = engine.ledger_view();
        assert!(!view.exiting.is_zero(), "its charge stays: {view:?}");
        assert!(view.exiting.fits_within(&before));
        assert!(engine.create(node.boot_request(sandbox())).is_err());

        engine.sweep();
        assert_eq!(vmms_of(&node, id), []);
        assert!(!engine.fence().has(FenceReason::Unaccounted));
        assert!(engine.ledger_view().exiting.is_zero());
        engine.create(node.boot_request(sandbox())).unwrap();
    }
}
