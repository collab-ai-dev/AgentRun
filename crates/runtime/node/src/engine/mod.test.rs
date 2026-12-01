use agentrun_node_store::{NodeStore, RowCountBook, StoreConfig};

use super::*;
use crate::testing::{FakeNode, mutation};
use crate::{DrainProgress, KillOutcome};

#[test]
fn an_engine_refuses_a_store_opened_with_another_book() {
    let node = FakeNode::new();
    let other = tempfile::tempdir().unwrap();
    let store = NodeStore::open(
        StoreConfig::new(other.path()),
        node.identity.clone(),
        Box::new(RowCountBook::default()),
    )
    .unwrap();
    let key = load_or_create_owner_key(other.path()).unwrap();
    let identity = NodeIdentity::establish(
        &store,
        agentrun_identity::NodeId::parse("node2").unwrap(),
        node.identity.instance,
        key.clone(),
    )
    .unwrap();
    let driver = crate::testing::FakeDriver::new(node.host.clone(), key, other.path());
    let parts = EngineParts::new(
        node.settings.clone(),
        store,
        driver,
        identity,
        Arc::clone(&node.guest) as Arc<dyn GuestAgent>,
        Arc::clone(&node.assembly) as Arc<dyn StartAssembly>,
    );
    assert!(Engine::new(parts).is_err());
}

#[test]
fn a_fresh_node_serves_with_its_fence_open() {
    let node = FakeNode::new();
    let engine = node.engine();
    assert_eq!(engine.phase(), Phase::Serving);
    assert!(
        !engine.fence().is_closed(),
        "{:?}",
        engine.fence().reasons()
    );
    assert_eq!(engine.drain_progress(), DrainProgress::Open);
}

#[test]
fn the_operator_drain_is_stored_and_survives_a_restart() {
    let mut node = FakeNode::new();
    node.engine().hold_drain("maintenance").unwrap();
    assert_eq!(node.engine().drain_progress(), DrainProgress::Empty);
    node.restart();
    assert!(node.engine().fence().has(FenceReason::Drain));
    assert_eq!(node.engine().drain_progress(), DrainProgress::Empty);
    let refused = node
        .engine()
        .create(node.boot_request(crate::testing::sandbox()));
    assert!(refused.is_err(), "a drained node admits nothing");
    node.engine().end_drain().unwrap();
    node.restart();
    assert!(!node.engine().fence().is_closed());
}

#[test]
fn the_ledger_charges_a_run_until_its_vmm_exits() {
    let node = FakeNode::new();
    let engine = node.engine();
    let sandbox = node.create();
    let view = engine.ledger_view();
    assert_eq!(view.committed.sandboxes(), 1);
    assert_eq!(engine.launches_admitted(), 1);
    assert_eq!(engine.drain_progress(), DrainProgress::Open);
    let outcome = engine.kill(sandbox, mutation()).unwrap();
    assert!(matches!(outcome, KillOutcome::Ended(_)));
    assert!(engine.ledger_view().committed.is_zero());
    // The launch is the VMM's until its exit is taken.
    assert_eq!(engine.run_chores(), 1);
    assert_eq!(engine.launches_admitted(), 0);
    assert!(engine.launches_held().is_empty());
    assert_eq!(node.assembly.released.lock().len(), 1);
}

#[test]
fn a_halted_engine_refuses_every_call() {
    let node = FakeNode::new();
    let engine = node.engine().clone();
    engine.halt();
    assert!(!engine.is_alive());
    assert!(engine.get(crate::testing::sandbox()).is_err());
    assert_eq!(engine.phase(), Phase::Stopping);
}
