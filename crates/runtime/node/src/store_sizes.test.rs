#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::Path;

use super::*;

/// What `du` says of `dirs`: the blocks of each file once.
fn du(dirs: &[PathBuf]) -> u64 {
    fn add(path: &Path, seen: &mut ahash::AHashMap<(u64, u64), u64>) {
        let meta = fs::symlink_metadata(path).unwrap();
        seen.insert((meta.dev(), meta.ino()), meta.blocks() * 512);
        if meta.is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                add(&entry.unwrap().path(), seen);
            }
        }
    }
    let mut seen = ahash::AHashMap::new();
    for dir in dirs.iter().filter(|dir| dir.exists()) {
        add(dir, &mut seen);
    }
    seen.values().sum()
}

#[test]
fn each_store_s_size_is_shown_once_it_is_seen_whole_and_a_turn_looks_at_few_entries() {
    let root = tempfile::tempdir().unwrap();
    let dir = |name: &str| root.path().join(name);
    let (one, two, other) = (dir("one"), dir("two"), dir("other"));
    for at in [one.join("deep").join("deeper"), two.clone(), other.clone()] {
        fs::create_dir_all(at).unwrap();
    }
    for n in 0..30 {
        let size = 1 + n * 1000;
        fs::write(one.join(format!("{n}")), vec![7u8; size]).unwrap();
        fs::write(one.join("deep").join(format!("{n}")), vec![7u8; size]).unwrap();
        fs::write(other.join(format!("{n}")), vec![7u8; size]).unwrap();
    }
    // A second name of a file holds nothing more, and a hole nothing at all.
    fs::hard_link(one.join("29"), two.join("again")).unwrap();
    let sparse = fs::File::create(two.join("sparse")).unwrap();
    sparse.set_len(1 << 30).unwrap();
    let stores = vec![
        (StoreLabel::Published, vec![one.clone(), two.clone()]),
        (StoreLabel::Hydrated, vec![dir("absent")]),
        (StoreLabel::Snapshots, vec![other.clone()]),
    ];
    let mut walk = StoreWalk::new(stores);
    let (now, mut shown, mut turns) = (Instant::now(), Vec::new(), 0);
    while walk.at.is_some() || turns == 0 {
        let looked = walk.turn(now, 10, |store, bytes| shown.push((store, bytes)));
        assert!(looked <= 10);
        turns += 1;
        assert!(turns < 100, "the round does not end");
        if turns == 3 {
            assert!(shown.is_empty(), "no store is seen whole yet");
        }
    }
    let first = du(&[one.clone(), two.clone()]);
    assert!(first < 1 << 30);
    let expected = vec![
        (StoreLabel::Published, first),
        (StoreLabel::Hydrated, 0),
        (StoreLabel::Snapshots, du(&[other])),
    ];
    assert_eq!(shown, expected);

    // The next round starts a minute after this one did.
    let mut again = |at: Instant| walk.turn(at, usize::MAX, |_, _| {});
    assert_eq!(again(now + ROUND_EVERY / 2), 0);
    assert!(again(now + ROUND_EVERY) > 90);
}

#[test]
fn every_store_of_a_node_has_a_directory_of_its_own() {
    let mut settings = crate::testing::FakeNode::new().settings.clone();
    settings.hydration_dirs = vec![settings.data_dir.join("hydrated")];
    let stores = stores_of(&settings);
    assert_eq!(stores.len(), StoreLabel::CARDINALITY);
    let dirs: Vec<&PathBuf> = stores.iter().flat_map(|(_, dirs)| dirs).collect();
    for (at, dir) in dirs.iter().enumerate() {
        assert!(
            !dirs[at + 1..]
                .iter()
                .any(|other| other.starts_with(dir) || dir.starts_with(other)),
            "{} is counted twice",
            dir.display()
        );
    }
}
