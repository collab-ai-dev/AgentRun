use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

#[test]
fn the_first_namespace_uses_the_tables_ids() {
    let first = PidNamespace::first();
    assert!(first.is_first());
    assert_eq!(first.attach(77), Ok(()));
    assert_eq!(first.local_id(77), Some(77));
    assert_eq!(first.global_id(77), Some(77));
    assert!(!first.init_ended());
}

#[test]
fn a_child_gives_ids_from_one_in_itself_and_its_ancestors() {
    let live = Arc::new(AtomicUsize::new(0));
    let first = PidNamespace::first();
    let a = PidNamespace::child(&first, &live).unwrap_or_else(|e| panic!("{e}"));
    let b = PidNamespace::child(&a, &live).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(live.load(Ordering::SeqCst), 2);
    assert_eq!(a.attach(10), Ok(()));
    assert_eq!(b.attach(11), Ok(()));
    assert_eq!(a.local_id(10), Some(1));
    assert_eq!(a.local_id(11), Some(2));
    assert_eq!(b.local_id(11), Some(1));
    assert_eq!(b.global_id(1), Some(11));
    assert_eq!(b.members(), 1);
    // The end of a namespace's process 1 ends it: no new process enters.
    b.detach(11);
    assert!(b.init_ended());
    assert_eq!(a.local_id(11), None);
    assert_eq!(b.attach(12), Err(Errno::ENOMEM));
    // A failure takes back what the ancestors gave.
    assert_eq!(a.members(), 1);
    drop(b);
    drop(a);
    assert_eq!(live.load(Ordering::SeqCst), 0);
}

#[test]
fn a_failed_clone_gives_its_ids_back() {
    let live = Arc::new(AtomicUsize::new(0));
    let first = PidNamespace::first();
    let ns = PidNamespace::child(&first, &live).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ns.attach(20), Ok(()));
    assert_eq!(ns.attach(21), Ok(()));
    ns.give_back(21);
    assert_eq!(ns.attach(22), Ok(()));
    assert_eq!(ns.local_id(22), Some(2));
}

#[test]
fn an_ended_process_gives_no_id_back() {
    let live = Arc::new(AtomicUsize::new(0));
    let first = PidNamespace::first();
    let ns = PidNamespace::child(&first, &live).unwrap_or_else(|e| panic!("{e}"));
    for global in [30, 31, 32] {
        assert_eq!(ns.attach(global), Ok(()));
    }
    assert_eq!(ns.local_id(32), Some(3));
    ns.detach(32);
    assert_eq!(ns.attach(33), Ok(()));
    assert_eq!(ns.local_id(33), Some(4));
}

#[test]
fn ids_restart_at_300_past_the_top() {
    let live = Arc::new(AtomicUsize::new(0));
    let first = PidNamespace::first();
    let ns = PidNamespace::child(&first, &live).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ns.attach(1), Ok(()));
    ns.state.lock().next = TOP_ID;
    assert_eq!(ns.attach(2), Ok(()));
    assert_eq!(ns.local_id(2), Some(TOP_ID));
    assert_eq!(ns.attach(3), Ok(()));
    assert_eq!(ns.local_id(3), Some(RESTART_ID));
    // An ID in use is skipped.
    ns.state.lock().next = TOP_ID;
    assert_eq!(ns.attach(4), Ok(()));
    assert_eq!(ns.local_id(4), Some(RESTART_ID + 1));
}

#[test]
fn depth_and_live_bounds() {
    let live = Arc::new(AtomicUsize::new(0));
    let mut ns = PidNamespace::first();
    let mut kept = Vec::new();
    for _ in 0..MAX_DEPTH {
        ns = PidNamespace::child(&ns, &live).unwrap_or_else(|e| panic!("{e}"));
        kept.push(Arc::clone(&ns));
    }
    assert_eq!(ns.level(), MAX_DEPTH);
    assert_eq!(
        PidNamespace::child(&ns, &live).map(|_| ()),
        Err(Errno::ENOSPC)
    );
    drop(kept);
    drop(ns);
    assert_eq!(live.load(Ordering::SeqCst), 0);
    let first = PidNamespace::first();
    let many: Vec<_> = (0..MAX_LIVE)
        .map(|_| PidNamespace::child(&first, &live).unwrap_or_else(|e| panic!("{e}")))
        .collect();
    assert_eq!(
        PidNamespace::child(&first, &live).map(|_| ()),
        Err(Errno::ENOSPC)
    );
    drop(many);
    assert!(PidNamespace::child(&first, &live).is_ok());
}
