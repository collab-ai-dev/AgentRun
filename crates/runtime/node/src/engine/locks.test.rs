use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::testing::sandbox;

#[test]
fn the_gate_refuses_by_access() {
    let gate = RecoveryGate::new();
    let id = sandbox();
    gate.begin_inventory();
    assert!(gate.check(&id, Access::Kill).is_err());
    assert!(gate.check(&id, Access::Recovery).is_ok());
    gate.end_inventory();
    gate.gate(id, GateState::Unheld);
    assert!(gate.check(&id, Access::Kill).is_err());
    gate.gate(id, GateState::Unsettled);
    assert!(
        gate.check(&id, Access::Kill).is_ok(),
        "kill passes once the VM is held"
    );
    assert!(gate.check(&id, Access::Mutate).is_err());
    gate.open(&id);
    assert!(gate.check(&id, Access::Mutate).is_ok());
    gate.kill_unrecorded(id);
    assert!(gate.check(&id, Access::Mutate).is_err());
    assert!(gate.check(&id, Access::Kill).is_ok());
    gate.kill_recorded(&id);
    assert!(gate.check(&id, Access::Mutate).is_ok());
}

#[test]
fn one_call_holds_a_sandbox_at_a_time() {
    let locks = Arc::new(SandboxLocks::new());
    let gate = Arc::new(RecoveryGate::new());
    let id = sandbox();
    let inside = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let locks = Arc::clone(&locks);
            let gate = Arc::clone(&gate);
            let inside = Arc::clone(&inside);
            let peak = Arc::clone(&peak);
            std::thread::spawn(move || {
                for _ in 0..20 {
                    let _guard = locks.acquire(id, Access::Mutate, &gate).unwrap();
                    let now = inside.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(now, Ordering::SeqCst);
                    std::thread::yield_now();
                    inside.fetch_sub(1, Ordering::SeqCst);
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(peak.load(Ordering::SeqCst), 1);
    assert!(!locks.is_held(&id));
    assert_eq!(locks.prune(), 1);
    assert!(locks.is_empty());
}

#[test]
fn a_held_lock_is_not_taken_by_a_try_and_is_not_pruned() {
    let locks = SandboxLocks::new();
    let gate = RecoveryGate::new();
    let id = sandbox();
    let guard = locks.acquire(id, Access::Recovery, &gate).unwrap();
    assert_eq!(guard.sandbox(), id);
    assert!(locks.try_acquire(id).is_none());
    assert_eq!(locks.prune(), 0);
    drop(guard);
    assert!(locks.try_acquire(id).is_some());
}
