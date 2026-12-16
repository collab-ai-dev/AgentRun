#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{HOMING_FOR, ShardReading, TemplateHomes, held_in, holds, lightest, measure};

fn reading(dir: &str, room: bool, snapshots: u64) -> ShardReading {
    ShardReading {
        dir: PathBuf::from(dir),
        room,
        snapshots,
    }
}

#[test]
fn the_home_is_the_shard_with_room_and_the_fewest_snapshot_bytes() {
    let shards = [
        reading("/d0", true, 900),
        reading("/d1", true, 100),
        reading("/d2", false, 0),
    ];
    assert_eq!(lightest(&shards, &[], b"disk"), PathBuf::from("/d1"));
    // A shard many homings arrive at gives way to an equal one.
    let even = [reading("/d0", true, 0), reading("/d1", true, 0)];
    let first = lightest(&even, &[], b"disk");
    let other = if first == Path::new("/d0") {
        "/d1"
    } else {
        "/d0"
    };
    assert_eq!(
        lightest(&even, &[first.as_path()], b"disk"),
        PathBuf::from(other)
    );
    // Where no shard has room, all are weighed.
    let full = [reading("/d0", false, 5), reading("/d1", false, 1)];
    assert_eq!(lightest(&full, &[], b"disk"), PathBuf::from("/d1"));
}

#[test]
fn ties_on_a_fresh_node_spread_templates_by_their_score() {
    let even = [reading("/d0", true, 0), reading("/d1", true, 0)];
    let homes: std::collections::BTreeSet<PathBuf> = (0..32)
        .map(|n| lightest(&even, &[], format!("template-{n}").as_bytes()))
        .collect();
    assert_eq!(homes.len(), 2, "both shards take templates");
    // A disk's tie always goes the same way.
    assert_eq!(lightest(&even, &[], b"same"), lightest(&even, &[], b"same"));
}

#[test]
fn a_homing_is_kept_until_its_disk_is_decoded() {
    let root = tempfile::tempdir().unwrap();
    let dirs: Vec<PathBuf> = (0..2).map(|n| root.path().join(format!("d{n}"))).collect();
    for dir in &dirs {
        std::fs::create_dir_all(dir).unwrap();
    }
    let homes = TemplateHomes::new(Duration::from_secs(10));
    let home = homes.home("upper.img", &dirs, &|_| true);
    assert!(dirs.contains(&home));
    // Filling the home's snapshots does not move a disk homed already.
    std::fs::create_dir_all(home.join("snapshots")).unwrap();
    std::fs::write(home.join("snapshots").join("big"), vec![1u8; 1 << 16]).unwrap();
    assert_eq!(homes.home("upper.img", &dirs, &|_| true), home);
    // A second disk arriving meanwhile goes to the other shard.
    let second = homes.home("lower.img", &dirs, &|_| true);
    assert_ne!(second, home);
    homes.decoded("upper.img");
    homes.decoded("lower.img");
    // Once decoded the disk is homed again, by the readings kept one sweep interval: still
    // equal, so by its arrivals and score.
    assert!(dirs.contains(&homes.home("upper.img", &dirs, &|_| true)));
    assert!(HOMING_FOR >= Duration::from_secs(60));
}

#[test]
fn a_node_of_one_shard_homes_everything_there() {
    let homes = TemplateHomes::new(Duration::from_secs(10));
    let dirs = [PathBuf::from("/only")];
    assert_eq!(
        homes.home("x.img", &dirs, &|_| false),
        PathBuf::from("/only")
    );
    assert_eq!(homes.home("x.img", &[], &|_| true), PathBuf::new());
}

#[test]
fn an_image_a_shard_holds_is_found_by_name_and_size() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(second.path().join("decoded")).unwrap();
    std::fs::write(second.path().join("decoded").join("img"), vec![0u8; 4096]).unwrap();
    let dirs = [first.path().to_path_buf(), second.path().to_path_buf()];
    assert!(holds(second.path(), "img", 4096));
    assert!(
        !holds(second.path(), "img", 8192),
        "another size is another image"
    );
    assert_eq!(held_in(&dirs, "img", 4096), Some(second.path()));
    assert_eq!(held_in(&dirs, "other", 4096), None);
}

#[test]
fn a_shards_snapshot_bytes_are_what_its_snapshots_take() {
    let dir = tempfile::tempdir().unwrap();
    let empty = measure(dir.path()).bytes;
    std::fs::create_dir_all(dir.path().join("snapshots").join("s1")).unwrap();
    std::fs::write(
        dir.path().join("snapshots").join("s1").join("memory"),
        vec![7u8; 1 << 16],
    )
    .unwrap();
    assert!(measure(dir.path()).bytes >= empty + (1 << 16));
}
