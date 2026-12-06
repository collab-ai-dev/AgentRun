#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs::{self, FileTimes};
use std::path::Path;
use std::time::{Duration, SystemTime};

use ahash::AHashSet;

use super::*;
use crate::testing::FakeDisk;

/// Writes an object of `size` bytes into `dir`, last used `age_secs` ago; answers its digest.
fn object(dir: &Path, seed: u8, size: usize, age_secs: u64) -> ObjectDigest {
    let bytes = vec![seed; size];
    let digest = ObjectDigest::of_bytes(&bytes);
    let path = dir.join(ObjectName::Content(digest).to_string());
    fs::write(&path, &bytes).unwrap();
    let when = SystemTime::now() - Duration::from_secs(age_secs);
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(FileTimes::new().set_accessed(when).set_modified(when))
        .unwrap();
    digest
}

fn held(dir: &Path) -> Vec<ObjectDigest> {
    let mut held: Vec<ObjectDigest> = objects(&[dir.to_path_buf()])
        .into_iter()
        .map(|object| object.digest)
        .collect();
    held.sort();
    held
}

fn set(digests: &[ObjectDigest]) -> AHashSet<ObjectDigest> {
    digests.iter().copied().collect()
}

fn unpinned(_: &str) -> bool {
    false
}

#[test]
fn the_store_holds_only_its_files_named_by_their_content() {
    let dir = tempfile::tempdir().unwrap();
    let one = object(dir.path(), 1, 10, 0);
    fs::write(dir.path().join("staging"), b"x").unwrap();
    fs::create_dir(
        dir.path()
            .join(ObjectName::Content(ObjectDigest::of_bytes(b"d")).to_string()),
    )
    .unwrap();
    let found = objects(&[dir.path().to_path_buf(), dir.path().join("missing")]);
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].digest, found[0].size), (one, 10));
}

#[test]
fn before_a_pass_every_object_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let one = object(dir.path(), 1, 100, 60);
    let standings = Standings::default();
    assert_eq!(standings.of(&one), Standing::Kept);
    let evicted = sweep(&[dir.path().to_path_buf()], &standings, 0, &unpinned);
    assert_eq!(evicted, Evicted::default());
    assert_eq!(held(dir.path()), vec![one]);
}

#[test]
fn a_sweep_gives_up_redundant_then_ordinary_objects_least_recently_used_first() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = [dir.path().to_path_buf()];
    let kept = object(dir.path(), 1, 100, 500);
    let read = object(dir.path(), 2, 400, 500);
    let redundant = object(dir.path(), 3, 100, 10);
    let old = object(dir.path(), 4, 100, 300);
    let new = object(dir.path(), 5, 100, 20);
    let pinned_object = object(dir.path(), 6, 100, 400);
    let pinned_name = ObjectName::Content(pinned_object).to_string();
    let pinned = move |name: &str| name == pinned_name;
    let standings = Standings::new(set(&[kept]), set(&[read]), set(&[redundant, kept]));
    assert_eq!(
        standings.of(&kept),
        Standing::Kept,
        "kept is never redundant"
    );
    assert_eq!(standings.of(&read), Standing::Kept);

    // What no running guest reads holds 500 bytes; at a budget of 400 the redundant object goes
    // first, though it was used last.
    let evicted = sweep(&dirs, &standings, 400, &pinned);
    assert_eq!(
        evicted,
        Evicted {
            objects: 1,
            bytes: 100
        }
    );
    assert!(!held(dir.path()).contains(&redundant));
    // At 250, the ordinary object used longest ago, and the pinned one is skipped.
    let evicted = sweep(&dirs, &standings, 250, &pinned);
    assert_eq!(
        evicted,
        Evicted {
            objects: 2,
            bytes: 200
        }
    );
    let mut left = vec![kept, read, pinned_object];
    left.sort();
    assert_eq!(held(dir.path()), left);
    // Nothing more can go, however low the budget.
    assert_eq!(sweep(&dirs, &standings, 0, &pinned), Evicted::default());
    let _ = (old, new);
}

#[test]
fn the_budget_is_the_setting_else_a_quarter_of_the_filesystems_up_to_a_tib() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = [dir.path().to_path_buf(), dir.path().to_path_buf()];
    let disk = FakeDisk::default();
    assert_eq!(budget(&dirs, 0, &disk), None, "nothing measured");
    assert_eq!(budget(&dirs, 5, &disk), Some(5));
    disk.set(4_000, 1_000);
    assert_eq!(budget(&dirs, 0, &disk), Some(1_000), "one filesystem, once");
    disk.set(8 << 40, 1 << 40);
    assert_eq!(budget(&dirs, 0, &disk), Some(BUDGET_CAP));
}

#[test]
fn the_guard_gives_up_one_standing_toward_its_mark_on_a_pressed_filesystem() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = [dir.path().to_path_buf()];
    let redundant = object(dir.path(), 1, 100, 10);
    let ordinary = object(dir.path(), 2, 100, 10);
    let standings = Standings::new(AHashSet::new(), AHashSet::new(), set(&[redundant]));
    let marks = DiskWatermarks::default();
    let disk = FakeDisk::default();
    disk.set(1_000, 200);
    // At 80 % used nothing goes.
    let none = guard(
        &dirs,
        &standings,
        Standing::Redundant,
        &disk,
        marks,
        &unpinned,
    );
    assert_eq!(none, Evicted::default());
    // At 90 % the redundant object goes toward 75 %; the ordinary one waits its turn.
    disk.set(1_000, 100);
    let step = guard(
        &dirs,
        &standings,
        Standing::Redundant,
        &disk,
        marks,
        &unpinned,
    );
    assert_eq!(
        step,
        Evicted {
            objects: 1,
            bytes: 100
        }
    );
    assert_eq!(held(dir.path()), vec![ordinary]);
    let step = guard(
        &dirs,
        &standings,
        Standing::Ordinary,
        &disk,
        marks,
        &unpinned,
    );
    assert_eq!(
        step,
        Evicted {
            objects: 1,
            bytes: 100
        }
    );
    assert!(held(dir.path()).is_empty());
}
