use std::collections::BTreeSet;

use super::*;

#[test]
fn the_places_are_drawn_once_each_and_the_same_in_every_run() {
    let some = drawn(1_250, 40);
    assert_eq!(some, drawn(1_250, 40));
    let apart: BTreeSet<usize> = some.iter().copied().collect();
    assert_eq!(apart.len(), 40);
    assert!(apart.iter().all(|place| *place < 1_250));
    // They are spread over the run, and not its first ones.
    assert!(apart.iter().any(|place| *place > 1_000), "{some:?}");
    let all: BTreeSet<usize> = drawn(3, 40).into_iter().collect();
    assert_eq!(all, BTreeSet::from([0, 1, 2]));
    assert!(drawn(0, 40).is_empty());
}
