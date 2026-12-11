use std::path::{Path, PathBuf};

use super::*;

fn dirs(temp: &Path, count: usize) -> Vec<PathBuf> {
    (0..count).map(|i| temp.join(format!("data-{i}"))).collect()
}

#[test]
fn the_score_is_fnv1a_over_the_path_a_zero_and_the_key_finished_with_splitmix64() {
    // FNV-1a 64 of "a\0k", then the mixer, computed by hand.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in [b'a', 0, b'k'] {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash = (hash ^ (hash >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    hash = (hash ^ (hash >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    assert_eq!(score(Path::new("a"), b"k"), hash ^ (hash >> 31));
    assert_ne!(score(Path::new("a"), b"k"), score(Path::new("a"), b"j"));
    assert_ne!(score(Path::new("a"), b"k"), score(Path::new("b"), b"k"));
}

#[test]
fn every_root_is_opened_and_one_shard_takes_everything_new() {
    let temp = tempfile::tempdir().unwrap();
    assert!(Shards::open(&[]).is_err());
    let all = dirs(temp.path(), 3);
    let shards = Shards::open(&all).unwrap();
    assert_eq!(shards.len(), 3);
    for dir in &all {
        for sub in ["vms", "holds", "merging"] {
            assert!(dir.join("deltas").join(sub).is_dir(), "{dir:?} {sub}");
        }
    }
    assert_eq!(shards.first().path(), all[0].join("deltas"));
    assert_eq!(shards.data_dir_of(shards.first()), Some(all[0].as_path()));

    let one = Shards::open(&all[..1]).unwrap();
    for key in [b"a".as_slice(), b"b", b"c"] {
        assert_eq!(one.for_new(key, |_| false), one.first());
    }
}

#[test]
fn a_key_goes_to_the_first_ranked_shard_with_room() {
    let temp = tempfile::tempdir().unwrap();
    let shards = Shards::open(&dirs(temp.path(), 3)).unwrap();
    let ranked: Vec<PathBuf> = shards
        .ranked(b"vm-1")
        .into_iter()
        .map(|(dir, _)| dir.to_path_buf())
        .collect();
    assert_eq!(ranked.len(), 3);
    let scores: Vec<u64> = ranked.iter().map(|dir| score(dir, b"vm-1")).collect();
    assert!(scores.windows(2).all(|pair| pair[0] >= pair[1]));

    let root_of = |dir: &Path| shards.dirs().find(|(of, _)| *of == dir).unwrap().1;
    assert_eq!(shards.for_new(b"vm-1", |_| true), root_of(&ranked[0]));
    let first = ranked[0].clone();
    assert_eq!(
        shards.for_new(b"vm-1", |dir| dir != first),
        root_of(&ranked[1])
    );
    // No shard with room: the first ranked.
    assert_eq!(shards.for_new(b"vm-1", |_| false), root_of(&ranked[0]));
}

#[test]
fn a_vm_and_a_hold_are_found_again_by_their_names() {
    let temp = tempfile::tempdir().unwrap();
    let all = dirs(temp.path(), 2);
    let shards = Shards::open(&all).unwrap();
    let second = shards.roots().nth(1).unwrap().clone();
    second.vm("vm-7").unwrap();
    std::fs::create_dir(second.holds().join("hold-3")).unwrap();
    assert_eq!(shards.of_vm("vm-7"), Some(&second));
    assert_eq!(shards.of_hold("hold-3"), Some(&second));
    assert_eq!(shards.of_vm("vm-8"), None);
    assert_eq!(shards.of_hold("hold-4"), None);

    let file = all[1].join("deltas/vms/vm-7/disk");
    assert_eq!(shards.of_path(&file), Some(&second));
    assert_eq!(shards.of_path(&temp.path().join("elsewhere")), None);
}

#[test]
fn a_launch_goes_to_its_ties_and_is_refused_split_or_full() {
    let temp = tempfile::tempdir().unwrap();
    let all = dirs(temp.path(), 2);
    let shards = Shards::open(&all).unwrap();
    let first = shards.first().clone();
    let second = shards.roots().nth(1).unwrap().clone();
    std::fs::create_dir(first.holds().join("h1")).unwrap();
    std::fs::create_dir(second.holds().join("h2")).unwrap();
    let file = all[1].join("base.img");

    assert_eq!(
        shards.for_launch(&[Tie::Hold("h2"), Tie::File(&file)], b"k", |_| true),
        Ok(&second)
    );
    assert_eq!(
        shards.for_launch(&[Tie::Hold("h1"), Tie::Hold("h2")], b"k", |_| true),
        Err(Unplaced::Split(vec![all[0].clone(), all[1].clone()]))
    );
    assert_eq!(
        shards.for_launch(&[Tie::Hold("h2")], b"k", |dir| dir != all[1]),
        Err(Unplaced::Full(all[1].clone()))
    );
    // A tie found nowhere ties nothing: the launch is new.
    assert_eq!(
        shards.for_launch(&[Tie::Hold("gone")], b"k", |_| true),
        Ok(shards.for_new(b"k", |_| true))
    );
}

#[test]
fn one_shard_is_never_full_for_its_ties() {
    let temp = tempfile::tempdir().unwrap();
    let shards = Shards::open(&dirs(temp.path(), 1)).unwrap();
    std::fs::create_dir(shards.first().holds().join("h")).unwrap();
    assert_eq!(
        shards.for_launch(&[Tie::Hold("h")], b"k", |_| false),
        Ok(shards.first())
    );
}
