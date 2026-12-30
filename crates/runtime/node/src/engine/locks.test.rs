use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_error::ErrorExt as _;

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
    for state in [
        GateState::Unheld,
        GateState::Unsettled,
        GateState::Unfinished,
    ] {
        gate.gate(id, state);
        assert!(
            gate.check(&id, Access::Kill).is_ok(),
            "a kill needs no recovery: {state:?}"
        );
        assert!(gate.check(&id, Access::Mutate).is_err());
    }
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

#[test]
fn each_sandbox_is_tried_on_its_own_clock() {
    let gate = RecoveryGate::new();
    let (slow, new) = (sandbox(), sandbox());
    let start = Instant::now();
    gate.gate(slow, GateState::Unsettled);
    let mut now = start;
    let mut last = Duration::ZERO;
    for expected in [1, 2, 4, 8, 16, 32, 64, 128, 256, 300, 300] {
        assert_eq!(gate.due(GateState::Unsettled, now), [slow]);
        assert!(gate.begin_try(&slow, GateState::Unsettled, now));
        assert!(
            gate.due(GateState::Unsettled, now).is_empty(),
            "a try of it runs"
        );
        assert!(!gate.begin_try(&slow, GateState::Unsettled, now));
        assert_eq!(gate.oldest_try(), Some((slow, now)));
        let wait = gate
            .put_off(slow, GateState::Unsettled, now, "it is silent".to_owned())
            .unwrap();
        let expected = Duration::from_secs(expected);
        assert!(wait >= expected && wait <= expected * 6 / 5, "{wait:?}");
        assert!(wait >= last);
        assert_eq!(gate.oldest_try(), None);
        assert!(gate.due(GateState::Unsettled, now).is_empty());
        (now, last) = (now + wait, wait);
    }
    // One gated now is due at once, whatever the others wait for.
    gate.gate(new, GateState::Unsettled);
    assert_eq!(gate.due(GateState::Unsettled, start), [new]);
    assert_eq!(gate.count(GateState::Unsettled), 2);
}

#[test]
fn a_refusal_says_why_and_when_the_next_try_is() {
    let gate = RecoveryGate::new();
    let id = sandbox();
    let before = HeldBack {
        tries: 4,
        saw_a_vm: true,
    };
    let why = "the VMM does not answer".to_owned();
    let wait = gate.hold_back(id, before, Instant::now(), why);
    let refused = gate.check(&id, Access::Mutate).unwrap_err();
    let after = refused.retry_after().unwrap();
    assert!(
        after > Duration::from_secs(15) && after <= wait,
        "{after:?}"
    );
    assert!(refused.to_string().contains("does not answer"), "{refused}");
    assert_eq!(
        gate.held_back(&id),
        Some(HeldBack {
            tries: 5,
            saw_a_vm: true
        })
    );
    // Another state is another matter: what was put off before does not count for it.
    assert!(!gate.settled(&id, GateState::Unsettled));
    gate.gate(id, GateState::Unsettled);
    assert_eq!(gate.held_back(&id), None);
    assert_eq!(gate.due(GateState::Unsettled, Instant::now()), [id]);
    assert!(gate.settled(&id, GateState::Unsettled));
    assert!(gate.check(&id, Access::Mutate).is_ok());
}
