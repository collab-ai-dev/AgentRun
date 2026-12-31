use std::time::Instant;

use super::*;
use crate::testing::FakeNode;

fn backend(node: &FakeNode, sandbox: SandboxId) -> BackendId {
    let view = node.engine().get(sandbox).unwrap();
    view.backend_id().unwrap()
}

#[test]
fn a_death_that_the_store_refuses_is_recorded_with_its_reason_once_it_takes_writes() {
    let node = FakeNode::new();
    let engine = node.engine();
    let sandbox = node.create();
    let vmm = backend(&node, sandbox);
    engine.store().refuse_writes(true);
    node.host.crash(vmm, true);
    assert_eq!(engine.run_chores(), 1);
    assert_eq!(engine.get(sandbox).unwrap().state(), NodeState::Running);
    // It is asked again no sooner than a pause later, and stays known while the store refuses.
    assert_eq!(engine.record_deaths(Instant::now()), 0);
    let later = Instant::now() + RECORD_PAUSE;
    assert_eq!(engine.record_deaths(later), 0);
    engine.store().refuse_writes(false);
    let later = Instant::now() + RECORD_PAUSE;
    assert_eq!(engine.record_deaths(later), 1);
    let ended = engine.get(sandbox).unwrap();
    assert_eq!(ended.state(), NodeState::Ended);
    assert_eq!(ended.end_reason(), Some("oom_killed"));
    assert!(engine.core.unrecorded_deaths.lock().is_empty());
    assert!(engine.ledger_view().committed.is_zero());
}

#[test]
fn a_kill_forgets_the_death_that_the_store_refused() {
    let node = FakeNode::new();
    let engine = node.engine();
    let sandbox = node.create();
    engine.store().refuse_writes(true);
    node.host.crash(backend(&node, sandbox), false);
    engine.run_chores();
    engine.store().refuse_writes(false);
    engine.kill(sandbox, crate::testing::mutation()).unwrap();
    let later = Instant::now() + RECORD_PAUSE;
    assert_eq!(engine.record_deaths(later), 0);
    assert!(engine.core.unrecorded_deaths.lock().is_empty());
}

#[test]
fn a_running_row_with_no_vmm_ends_at_the_second_sweep_that_finds_it() {
    let node = FakeNode::new();
    let engine = node.engine();
    let (lost, held, kept) = (node.create(), node.create(), node.create());
    let runs = |sandbox| engine.get(sandbox).unwrap().state() == NodeState::Running;
    // The exits of two are judged by nobody: their handles went without a word.
    {
        let handle = engine.core.live.take(&lost).unwrap();
        node.host.crash(handle.backend_id, false);
    }
    // The VMM of this one lives.
    let handle = engine.core.live.take(&held).unwrap();
    engine.run_chores();
    assert!(runs(lost), "no handle, no death");
    assert_eq!(engine.sweep().runs_without_vmm, 0, "seen once");
    assert_eq!(engine.sweep().runs_without_vmm, 1);
    assert_eq!(engine.get(lost).unwrap().state(), NodeState::Ended);
    assert_eq!(engine.get(lost).unwrap().end_reason(), Some("vmm_exited"));
    assert!(runs(held) && runs(kept));
    engine.core.file(held, handle);
}
