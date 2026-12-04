use crate::lock::{Lock, keep};

use super::*;

// Classes of the record's own tests: their names hold `lockorder::tests::`, so a cycle of them is
// recorded and does not panic.
#[derive(Debug, Default)]
struct First;
#[derive(Debug, Default)]
struct Second;
#[derive(Debug, Default)]
struct Released;
#[derive(Debug, Default)]
struct After;
#[derive(Debug, Default)]
struct SameClass;

fn class_of<T>() -> &'static str {
    std::any::type_name::<T>()
}

#[test]
fn two_orders_of_two_locks_are_a_cycle_naming_both_sites() {
    let a = Lock::new(First);
    let b = Lock::new(Second);
    {
        let _ga = a.lock();
        let _gb = b.lock();
    }
    {
        let _gb = b.lock();
        let _ga = a.lock();
    }
    let r = report();
    let (fa, sb) = (class_of::<First>(), class_of::<Second>());
    let edge = r.edges.iter().find(|e| e.held == fa && e.taken == sb);
    assert!(edge.is_some_and(
        |e| e.held_at.contains("lockorder.test.rs") && e.taken_at.contains("lockorder.test.rs")
    ));
    assert!(r.edges.iter().any(|e| e.held == sb && e.taken == fa));
    // One cycle, in one form: rotated to start at its least class name.
    let mut expected = vec![fa, sb];
    expected.sort_unstable();
    assert!(r.cycles.contains(&expected), "cycles: {:?}", r.cycles);
}

#[test]
fn a_released_lock_makes_no_edge() {
    let a = Lock::new(Released);
    let b = Lock::new(After);
    drop(a.lock());
    drop(b.lock());
    let r = report();
    let (ra, af) = (class_of::<Released>(), class_of::<After>());
    assert!(
        !r.edges
            .iter()
            .any(|e| (e.held == ra && e.taken == af) || (e.held == af && e.taken == ra))
    );
    assert!(held_classes().is_empty());
}

#[test]
fn one_class_makes_no_edge_and_its_first_pair_is_kept() {
    let a = Lock::new(SameClass);
    let b = Lock::new(SameClass);
    let ga = a.lock();
    let gb = b.lock();
    assert_eq!(
        held_classes(),
        [class_of::<SameClass>(), class_of::<SameClass>()]
    );
    // Guards drop in any order.
    drop(ga);
    drop(gb);
    let r = report();
    let same = class_of::<SameClass>();
    assert!(!r.edges.iter().any(|e| e.held == same && e.taken == same));
    assert!(r.same_class.iter().any(|p| p.held == same));
}

#[test]
fn a_retake_is_recorded_once_a_class() {
    let lock = 0u8;
    let class = "agentrun_sentry_kernel::lockorder::tests::retaken";
    let outer = keep(class, &lock, |_| ());
    let inner = keep(class, &lock, |_| ());
    let again = keep(class, &lock, |_| ());
    drop(again);
    drop(inner);
    drop(outer);
    let r = report();
    assert_eq!(r.retakes.iter().filter(|p| p.held == class).count(), 1);
    assert!(held_classes().is_empty());
}

#[test]
#[should_panic(expected = "lock-order cycle")]
fn a_cycle_of_other_classes_panics_in_a_unit_test() {
    let (x, y) = (0u8, 0u8);
    {
        let _gx = keep("cycle-test-x", &x, |_| ());
        let _gy = keep("cycle-test-y", &y, |_| ());
    }
    let _gy = keep("cycle-test-y", &y, |_| ());
    let _gx = keep("cycle-test-x", &x, |_| ());
}
