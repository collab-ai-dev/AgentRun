#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{OperationId, SandboxId, Tenancy};
use agentrun_node_store::{PreparedRow, WriterUse};

use crate::Clock;
use crate::subsystems::EndedRun;
use crate::testing::{FakeNode, mutation};

/// A running sandbox that an earlier restore brought to the node.
fn moved(node: &FakeNode) -> SandboxId {
    let id = node.create();
    let store = &node.engine().core.store;
    let mut draft = store.row_any(&id).unwrap().unwrap().to_draft();
    draft.record.tenancy = Tenancy(1);
    let row = PreparedRow::new(draft).unwrap();
    store
        .shard_for(&id)
        .write(WriterUse::Step, |txn| txn.put_row(row))
        .unwrap();
    id
}

fn told(node: &FakeNode) -> Vec<EndedRun> {
    std::mem::take(&mut *node.archives.ends.lock())
}

fn ended(id: SandboxId, kill: Option<OperationId>) -> EndedRun {
    EndedRun {
        sandbox: id,
        tenancy: Tenancy(1),
        kill,
        commit_may_land: false,
    }
}

#[test]
fn a_run_that_never_moved_ends_without_a_word() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine().kill(id, mutation()).unwrap();
    node.clock.advance(3_600_000);
    assert_eq!(node.engine().report_ends(), 0);
    assert_eq!(told(&node), []);
}

#[test]
fn a_killed_run_that_moved_is_told_of_once_its_killer_had_his_time() {
    let node = FakeNode::new();
    let id = moved(&node);
    let ask = mutation();
    node.engine().kill(id, ask).unwrap();
    node.clock.advance(59_000);
    assert_eq!(node.engine().report_ends(), 0);
    assert_eq!(told(&node), []);
    node.clock.advance(1_000);
    assert_eq!(node.engine().report_ends(), 1);
    assert_eq!(told(&node), [ended(id, Some(ask.operation_id))]);
    // It is told once.
    node.clock.advance(3_600_000);
    assert_eq!(node.engine().report_ends(), 0);
    assert_eq!(told(&node), []);
}

#[test]
fn a_run_that_ended_on_its_own_is_told_of_at_once_and_until_it_is_heard() {
    let node = FakeNode::new();
    let id = moved(&node);
    let entry = node.engine().core.store.row(&id).unwrap();
    node.clock
        .advance(entry.record.deadline_ms - node.clock.now_ms());
    node.archives
        .end_answers
        .lock()
        .extend([None, Some(false), Some(true)]);
    // The sweep that ends it tells of it, and nobody answers.
    assert_eq!(node.engine().sweep().expired, 1);
    assert_eq!(told(&node), [ended(id, None)]);
    // Its anchor waits for a restore: it is asked about again after a while.
    assert_eq!(node.engine().report_ends(), 0);
    assert_eq!(told(&node).len(), 1);
    assert_eq!(node.engine().report_ends(), 0);
    assert_eq!(told(&node), []);
    node.clock.advance(30_000);
    assert_eq!(node.engine().report_ends(), 1);
    assert_eq!(told(&node), [ended(id, None)]);
}

#[test]
fn an_end_that_nobody_heard_of_outlives_the_retention_of_its_row() {
    let node = FakeNode::new();
    let (heard, unheard) = (moved(&node), moved(&node));
    for id in [heard, unheard] {
        node.engine().kill(id, mutation()).unwrap();
    }
    node.clock.advance(60_000);
    let answers = [Some(true), None];
    node.archives.end_answers.lock().extend(answers);
    assert_eq!(node.engine().report_ends(), 1);
    node.clock.advance(7 * 86_400_000);
    let store = &node.engine().core.store;
    store.history_pass(node.engine().now_ms()).unwrap();
    let kept = [heard, unheard]
        .into_iter()
        .filter(|id| store.row_any(id).unwrap().is_some());
    assert_eq!(kept.count(), 1);
}
