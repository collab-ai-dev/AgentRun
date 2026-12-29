use super::*;

fn set(runs: &[Range<u64>]) -> BlockSet {
    let mut set = BlockSet::new();
    for run in runs {
        set.push(run.clone());
    }
    set
}

#[test]
fn neighbours_are_one_run() {
    let set = set(&[0..2, 2..3, 5..6, 5..9, 20..20]);
    assert_eq!(set.runs(), [0..3, 5..9]);
    assert_eq!(set.blocks(), 7);
    assert_eq!(set.bytes(), 7 * 4096);
    let blocks: BlockSet = [1u64, 2, 3, 7, 9].into_iter().collect();
    assert_eq!(blocks.runs(), [1..4, 7..8, 9..10]);
}

#[test]
fn a_union_has_every_block_of_both() {
    let a = set(&[0..2, 10..12, 30..31]);
    let b = set(&[2..4, 11..20, 40..41]);
    let both = set(&[0..4, 10..20, 30..31, 40..41]);
    assert_eq!(a.union(&b), both);
    assert_eq!(b.union(&a), both);
    assert_eq!(a.union(&BlockSet::new()), a);
    assert_eq!(BlockSet::new().union(&a), a);
}

#[test]
fn a_file_is_sixteen_bytes_a_run_and_nothing_else() {
    let set = set(&[1..3, 1 << 40..(1 << 40) + 1]);
    let bytes = set.encode();
    assert_eq!(bytes.len(), 32);
    assert_eq!(
        bytes[..16],
        [1, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(BlockSet::decode(&bytes).unwrap(), set);
    assert!(BlockSet::decode(&[]).unwrap().is_empty());
}

#[test]
fn a_damaged_file_is_refused() {
    let run = |first: u64, end: u64| [first.to_le_bytes(), end.to_le_bytes()].concat();
    assert!(BlockSet::decode(&run(1, 3)[..15]).is_err());
    assert!(BlockSet::decode(&run(3, 3)).is_err(), "an empty run");
    assert!(BlockSet::decode(&run(4, 3)).is_err(), "a run backwards");
    let touching = [run(1, 3), run(3, 4)].concat();
    assert!(BlockSet::decode(&touching).is_err(), "two runs that touch");
    let descending = [run(5, 6), run(1, 2)].concat();
    assert!(BlockSet::decode(&descending).is_err());
}
