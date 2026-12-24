use super::*;
use crate::testing::FakeNode;

const DAY_MS: i64 = 86_400_000;

#[test]
fn a_later_process_counts_from_above_every_number_an_earlier_one_used() {
    let node = FakeNode::new();
    let store = node.engine().store();
    let now = i64::try_from(COUNTED_FROM_MS).unwrap() + DAY_MS;
    let (first, floor) = RevisionFloor::open(store, now).unwrap();
    // The clock is in the high bits.
    assert!(first >= 86_400_000 << BITS_PER_MS);
    let used = first + 5_000;
    floor.keep_ahead(store, used).unwrap();
    let (second, _) = RevisionFloor::open(store, now + 1_000).unwrap();
    assert!(second > used);
    // The clock went back by a day, and then to before the count: the kept number holds.
    let (third, _) = RevisionFloor::open(store, now - DAY_MS).unwrap();
    assert!(third > second);
    let (fourth, _) = RevisionFloor::open(store, 0).unwrap();
    assert!(fourth > third);
}

#[test]
fn the_kept_number_is_written_ahead_not_for_each_change() {
    let node = FakeNode::new();
    let store = node.engine().store();
    let kept = || {
        store
            .node()
            .read(|view| view.metadata(REVISION_FLOOR))
            .unwrap()
            .unwrap()
            .parse::<u64>()
            .unwrap()
    };
    let (first, floor) = RevisionFloor::open(store, 0).unwrap();
    let written = kept();
    assert_eq!(written, first + KEPT_AHEAD);
    floor.keep_ahead(store, first + 1_000_000).unwrap();
    assert_eq!(kept(), written);
    let far = first + KEPT_AHEAD / 2;
    floor.keep_ahead(store, far).unwrap();
    assert_eq!(kept(), far + KEPT_AHEAD);
}
