use std::sync::Arc;

use super::*;

#[derive(Debug, Default)]
struct Counter(u32);

#[test]
fn a_lock_guards_and_swaps() {
    let l = Lock::new(Counter(1));
    l.lock().0 += 1;
    assert_eq!(l.lock().0, 2);
    let old = l.swap(Counter(7));
    assert_eq!(old.0, 2);
    assert_eq!(l.into_inner().0, 7);
}

#[test]
fn a_class_is_the_guarded_type_or_an_explicit_one() {
    let typed = Lock::new(Counter(0));
    assert!(typed.class().ends_with("lock::tests::Counter"));
    let named = Lock::with_class(0u8, "mount table");
    assert_eq!(named.class(), "mount table");
}

#[test]
fn a_try_lock_takes_only_a_free_lock() {
    let l = Lock::new(Counter(0));
    let held = l.lock();
    assert!(l.try_lock().is_none());
    drop(held);
    assert!(l.try_lock().is_some());
}

#[test]
fn a_poisoned_lock_is_recovered() {
    let l = Arc::new(Lock::new(Counter(3)));
    let other = Arc::clone(&l);
    let r = std::thread::spawn(move || {
        let _g = other.lock();
        panic!("a holder that panics");
    })
    .join();
    assert!(r.is_err());
    assert_eq!(l.lock().0, 3);
}

#[test]
fn a_sharing_slot_copies_its_reference() {
    let slot = Slot::new(Arc::new(Lock::new(Counter(1))));
    let shared = slot.get();
    shared.lock().0 = 5;
    assert_eq!(slot.get().lock().0, 5);
    let old = slot.replace(Arc::new(Lock::new(Counter(9))));
    assert_eq!(old.lock().0, 5);
    assert_eq!(slot.get().lock().0, 9);
    assert!(Arc::ptr_eq(&old, &shared));
}

#[test]
fn a_kept_lock_derefs_to_its_guard() {
    let rw = std::sync::RwLock::new(4);
    let kept = keep("a read-write lock", &rw, |l| {
        l.read().unwrap_or_else(|p| p.into_inner())
    });
    assert_eq!(**kept, 4);
}
