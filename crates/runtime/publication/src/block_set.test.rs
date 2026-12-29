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

fn vectors(name: &str) -> Vec<serde_json::Value> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors/disk-versions")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// The bytes that a text of hexadecimal digits stands for.
fn bytes_of(item: &serde_json::Value) -> Vec<u8> {
    let text = item["bytes_hex"].as_str().unwrap();
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

#[test]
fn every_block_set_of_the_vectors_is_read_as_it_says() {
    for item in vectors("block-set.valid.json") {
        let bytes = bytes_of(&item);
        let set = BlockSet::decode(&bytes).unwrap();
        let runs: Vec<_> = set.runs().iter().map(|run| [run.start, run.end]).collect();
        assert_eq!(
            serde_json::to_value(runs).unwrap(),
            item["expect"]["runs"],
            "{}",
            item["name"]
        );
        assert_eq!(set.encode(), bytes, "{}", item["name"]);
    }
    for item in vectors("block-set.invalid.json") {
        assert!(
            BlockSet::decode(&bytes_of(&item)).is_err(),
            "{}",
            item["name"]
        );
    }
}
