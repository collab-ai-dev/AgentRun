#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::os::unix::fs::MetadataExt;

use super::*;
use crate::flat::fixture::chain_id;

fn store() -> (tempfile::TempDir, Arc<PartStore>) {
    let dir = tempfile::tempdir().unwrap();
    let store = PartStore::open(dir.path()).unwrap();
    (dir, store)
}

/// Stages a part of `bytes` bytes and installs it as the part of `chain` from 1 to 2.
fn install(store: &PartStore, chain: &str, bytes: usize) -> FilledPart {
    let staged = store.stage();
    fs::write(&staged, vec![7u8; bytes]).unwrap();
    store.install(&staged, chain_id(chain), 1, 2).unwrap()
}

fn device(store: &PartStore) -> u64 {
    fs::metadata(store.root()).unwrap().dev()
}

#[test]
fn an_installed_part_is_found_by_its_chain_and_generations() {
    let (_dir, store) = store();
    assert!(store.find(chain_id("a"), 1, 2).is_none());
    let part = install(&store, "a", 4096);
    assert_eq!(store.find(chain_id("a"), 1, 2), Some(part.clone()));
    assert!(store.find(chain_id("a"), 1, 3).is_none());
    let hex = chain_id("a").to_string().replace("sha256:", "");
    assert_eq!(
        part.path.file_name().unwrap().to_str().unwrap(),
        format!("{hex}-1-2.m.cow")
    );
    assert_eq!(part.link_name(), format!("part.{hex}.1-2.m.cow"));
    // A second install of the same part keeps the first and removes the staged one.
    let staged = store.stage();
    fs::write(&staged, b"other").unwrap();
    store.install(&staged, chain_id("a"), 1, 2).unwrap();
    assert!(!staged.exists());
    assert_eq!(fs::read(&part.path).unwrap().len(), 4096);
}

#[test]
fn eviction_takes_idle_parts_the_least_recently_modified_first_and_never_a_held_one() {
    let (dir, store) = store();
    let leased = install(&store, "leased", 4096);
    let linked = install(&store, "linked", 4096);
    let old = install(&store, "old", 4096);
    let new = install(&store, "new", 4096);
    let set_mtime = |path: &std::path::Path, seconds: u64| {
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
            .unwrap();
    };
    set_mtime(&leased.path, 1);
    set_mtime(&linked.path, 1);
    set_mtime(&old.path, 2);
    set_mtime(&new.path, 3);
    let lease = store.lease(&leased).unwrap();
    fs::hard_link(&linked.path, dir.path().join("vm-link")).unwrap();
    let one = store.evict(device(&store), 1);
    assert_eq!(one.parts, 1);
    assert!(!old.path.exists());
    let rest = store.evict(device(&store), u64::MAX);
    assert_eq!(rest.parts, 1);
    assert!(!new.path.exists());
    assert!(leased.path.exists() && linked.path.exists());
    drop(lease);
    assert_eq!(store.evict(device(&store), u64::MAX).parts, 1);
    assert!(!leased.path.exists());
    // Another filesystem's parts are not this one's.
    assert_eq!(
        store.evict(device(&store).wrapping_add(1), u64::MAX).parts,
        0
    );
}

#[test]
fn a_part_gone_is_not_leased_and_staging_is_cleared() {
    let (_dir, store) = store();
    let part = install(&store, "a", 4096);
    fs::remove_file(&part.path).unwrap();
    assert!(store.lease(&part).is_none());
    fs::write(store.stage(), b"left").unwrap();
    fs::write(store.stage(), b"left").unwrap();
    assert_eq!(store.clear_staging(), 2);
    assert_eq!(store.clear_staging(), 0);
}
