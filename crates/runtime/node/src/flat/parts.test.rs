#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::os::unix::fs::MetadataExt;

use super::*;
use crate::flat::fixture::chain_id;

fn store() -> (tempfile::TempDir, Arc<PartStore>) {
    let dir = tempfile::tempdir().unwrap();
    let store = PartStore::open(&[dir.path().to_path_buf()]).unwrap();
    (dir, store)
}

/// A store over the data directories `data` and `data-2`.
fn sharded() -> (tempfile::TempDir, Arc<PartStore>) {
    let dir = tempfile::tempdir().unwrap();
    let dirs = ["data", "data-2"].map(|name| dir.path().join(name));
    let store = PartStore::open(&dirs).unwrap();
    (dir, store)
}

/// Stages a part of `bytes` bytes and installs it as the part of `chain` from 1 to 2.
fn install(store: &PartStore, chain: &str, bytes: usize) -> FilledPart {
    install_in(store, 0, chain, bytes)
}

/// [`install`] in the store's root `root`.
fn install_in(store: &PartStore, root: usize, chain: &str, bytes: usize) -> FilledPart {
    let staged = PartStore::stage_in(&store.roots()[root]);
    fs::write(&staged, vec![7u8; bytes]).unwrap();
    store.install(&staged, chain_id(chain), 1, 2).unwrap()
}

fn device(store: &PartStore) -> u64 {
    fs::metadata(&store.roots()[0]).unwrap().dev()
}

#[test]
fn an_installed_part_is_found_by_its_chain_and_generations() {
    let (_dir, store) = store();
    assert!(store.find(chain_id("a"), 1, 2, None).is_none());
    let part = install(&store, "a", 4096);
    assert_eq!(store.find(chain_id("a"), 1, 2, None), Some(part.clone()));
    assert!(store.find(chain_id("a"), 1, 3, None).is_none());
    let hex = chain_id("a").to_string().replace("sha256:", "");
    assert_eq!(
        part.path.file_name().unwrap().to_str().unwrap(),
        format!("{hex}-1-2.m.cow")
    );
    assert_eq!(part.link_name(), format!("part.{hex}.1-2.m.cow"));
    // A second install of the same part keeps the first and removes the staged one.
    let staged = PartStore::stage_in(&store.roots()[0]);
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
    fs::write(PartStore::stage_in(&store.roots()[0]), b"left").unwrap();
    fs::write(PartStore::stage_in(&store.roots()[0]), b"left").unwrap();
    assert_eq!(store.clear_staging(), 2);
    assert_eq!(store.clear_staging(), 0);
}

#[test]
fn a_store_of_several_shards_keeps_each_part_where_it_was_filled() {
    let (dir, store) = sharded();
    let second = dir.path().join("data-2");
    let part = install_in(&store, 1, "a", 4096);
    assert!(part.path.starts_with(second.join("memory-parts")));
    // A run of either directory finds it, and nothing moved.
    for near in [None, Some(dir.path().join("data/snapshots/cp"))] {
        let found = store.find(chain_id("a"), 1, 2, near.as_deref());
        assert_eq!(found, Some(part.clone()));
    }
    // Where both have one, a run is given its own directory's.
    let first = install_in(&store, 0, "a", 4096);
    let near = |name: &str| {
        let run = dir.path().join(name).join("deltas/vms/run");
        store.find(chain_id("a"), 1, 2, Some(&run)).unwrap()
    };
    assert_eq!(near("data"), first);
    assert_eq!(near("data-2"), part);
    // A build left unfinished in any of them goes.
    fs::write(PartStore::stage_in(&store.roots()[0]), b"left").unwrap();
    fs::write(PartStore::stage_in(&store.roots()[1]), b"left").unwrap();
    assert_eq!(store.clear_staging(), 2);
    // A file that no root staged is no part.
    let stray = dir.path().join("stray.m.cow");
    fs::write(&stray, b"x").unwrap();
    assert!(store.install(&stray, chain_id("b"), 1, 1).is_err());
}

#[test]
fn two_runs_in_a_second_data_directory_share_one_copy_of_a_part() {
    let (dir, store) = sharded();
    let part = install_in(&store, 0, "a", 3 * 4096);
    let root = store.root_for(&dir.path().join("data-2/deltas/vms/run"));
    assert_eq!(root, store.roots()[1]);
    assert!(!store.is_apart(&part, root), "one filesystem holds both");
    let copies = parking_lot::Mutex::new(Vec::new());
    let bring = || {
        let admit = |bytes| {
            copies.lock().push(bytes);
            Some(())
        };
        store.bring(&part, root, admit).unwrap().unwrap()
    };
    let (one, other) = std::thread::scope(|scope| {
        let one = scope.spawn(bring);
        let other = scope.spawn(bring);
        (one.join().unwrap(), other.join().unwrap())
    });
    assert_eq!(one, other);
    assert_eq!(one.path.parent(), Some(root));
    assert_eq!(copies.lock().len(), 1, "one copy serves both");
    assert_eq!(fs::read(&one.path).unwrap(), fs::read(&part.path).unwrap());
    let inode = |path: &Path| fs::metadata(path).unwrap().ino();
    assert_ne!(inode(&one.path), inode(&part.path));
    // A third run links the copy that stands.
    assert_eq!(bring(), one);
    assert_eq!(copies.lock().len(), 1);
    // The staging is empty: the copy took its name whole.
    assert_eq!(store.clear_staging(), 0);
}

#[test]
fn a_copy_that_finds_no_room_or_whose_part_is_gone_leaves_nothing() {
    let (_dir, store) = sharded();
    let part = install_in(&store, 0, "a", 4096);
    let root = store.roots()[1].clone();
    assert_eq!(store.bring(&part, &root, |_| None::<()>).unwrap(), None);
    assert!(part.path.exists());
    fs::remove_file(&part.path).unwrap();
    assert!(store.bring(&part, &root, |_| Some(())).is_err());
    assert_eq!(store.clear_staging(), 0);
    assert_eq!(store.find(chain_id("a"), 1, 2, None), None);
}

/// The time of its file says when a part was filled, not when a run last mapped it.
#[test]
fn a_part_a_start_leased_outlives_a_newer_one_nobody_did() {
    let (_dir, store) = store();
    let busy = install(&store, "busy", 4096);
    let rested = install(&store, "rested", 4096);
    let unused = install(&store, "unused", 4096);
    let file = fs::File::options().write(true).open(&busy.path).unwrap();
    file.set_modified(std::time::UNIX_EPOCH).unwrap();
    drop(store.lease(&busy).unwrap());
    drop(store.lease(&rested).unwrap());
    drop(store.lease(&busy).unwrap());
    let exists = || [&busy, &rested, &unused].map(|part| part.path.exists());
    assert_eq!(store.evict(device(&store), 1).parts, 1);
    assert_eq!(exists(), [true, true, false]);
    assert_eq!(store.evict(device(&store), 1).parts, 1);
    assert_eq!(exists(), [true, false, false]);
}
