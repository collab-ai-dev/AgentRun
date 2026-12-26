use std::collections::BTreeSet;

use super::every_order;

#[test]
fn every_merge_is_walked_once_and_keeps_each_actors_order() {
    let mut seen = BTreeSet::new();
    let walked = every_order(&[2, 2], 100, |order| {
        assert_eq!(order.len(), 4);
        assert_eq!(order.iter().filter(|actor| **actor == 0).count(), 2);
        assert!(seen.insert(order.to_vec()), "{order:?} came twice");
    });
    assert_eq!((walked, seen.len()), (Some(6), 6));
    let mut calls = 0;
    assert_eq!(every_order(&[4, 3, 3], 5_000, |_| calls += 1), Some(4_200));
    assert_eq!(calls, 4_200);
}

#[test]
fn a_walk_past_its_cap_does_not_begin() {
    let mut calls = 0;
    assert_eq!(every_order(&[4, 3, 3], 4_199, |_| calls += 1), None);
    assert_eq!(every_order(&[40, 40, 40], usize::MAX, |_| calls += 1), None);
    assert_eq!(calls, 0);
    assert_eq!(
        every_order(&[], 1, |order| assert!(order.is_empty())),
        Some(1)
    );
}
