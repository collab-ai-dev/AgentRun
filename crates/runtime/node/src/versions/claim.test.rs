use std::fs;

use super::*;
use crate::versions::store::{Policy, VersionStore};
use crate::versions::testing::{Bench, sandbox};

#[test]
fn the_stores_of_another_boot_are_gone_before_anything_lists_or_sends_them() {
    let mut bench = Bench::new(64);
    let versions = bench.root.versions().unwrap();
    // The first start of a host claims an empty directory, and discards nothing worth a word.
    let first = claim_stores(&versions, "boot-1").unwrap();
    assert!(first.is_some_and(|(counted, _)| counted == DiscardedVersions::default()));
    assert_eq!(claim_stores(&versions, "boot-1").unwrap(), None);

    let mut store = bench.store(Policy::default());
    let local = bench.version(&mut store, 1, 1);
    let uploading = bench.version(&mut store, 2, 2);
    store
        .amend(uploading, |record| {
            record.durability = Durability::UPLOADING;
        })
        .unwrap();
    let kept: Vec<_> = fs::read_dir(bench.base.parent().unwrap())
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    drop(store);

    // The same boot again: the store is as it was, and its upload may go on.
    assert_eq!(claim_stores(&versions, "boot-1").unwrap(), None);
    let store = VersionStore::open(&bench.root, sandbox(), Policy::default(), false)
        .unwrap()
        .unwrap();
    assert!(store.version(local).is_some());
    assert!(store.version(uploading).unwrap().uploading());
    drop(store);

    // Another boot: no store, so nothing to list and nothing to send.
    let (counted, aside) = claim_stores(&versions, "boot-2").unwrap().unwrap();
    assert_eq!(
        counted,
        DiscardedVersions {
            stores: 1,
            local: 1,
            uploading: 1,
            durable: 0,
            unreadable: 0,
        }
    );
    assert!(aside.is_dir());
    assert!(
        VersionStore::open(&bench.root, sandbox(), Policy::default(), false)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        fs::read_to_string(versions.join(agentrun_chains::BOOT_FILE)).unwrap(),
        "boot-2"
    );
    // What the store kept beside its base, on that base's file system, went with it.
    let left: Vec<_> = fs::read_dir(bench.base.parent().unwrap())
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .filter(|name| !kept.contains(name))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(
        agentrun_chains::remove_discarded(&versions).unwrap(),
        2,
        "the directory of the first claim and that of the second"
    );
    assert!(!aside.exists());
    assert_eq!(claim_stores(&versions, "boot-2").unwrap(), None);
}
