use agentrun_chains::versions::SourceRules;

use super::*;
use crate::versions::error::VersionError;
use crate::versions::store::Policy;
use crate::versions::testing::{BLOCK, Bench, Running, deltas};

fn last(last: u32, max_bytes: u64) -> Policy {
    Policy {
        call: SourceRules {
            last: Some(last),
            within_ms: None,
        },
        max_bytes,
        ..Policy::default()
    }
}

/// The sandbox runs elsewhere now: nothing is placed.
struct Moved;

impl Placement for Moved {
    type Guard = ();

    fn lock_sandbox(&self) -> Option<()> {
        None
    }

    fn placed(&self, _guard: &(), _store: &VersionStore, _disk: Disk) {}
}

#[test]
fn takes_that_each_change_another_block_fold_by_sixes_and_every_version_reads_on() {
    let mut bench = Bench::new(64);
    let store = Mutex::new(bench.store(Policy::default()));
    let mut reads = Vec::new();
    for take in 0..13u64 {
        let id = bench.version(&mut store.lock(), take, take as u8 + 1);
        reads.push((id, bench.read()));
        let done = compact(&store, &NoVm).unwrap();
        let folded = [5, 11].contains(&take);
        assert_eq!(done.folds.len(), usize::from(folded), "take {take}");
        if folded {
            assert_eq!(done.folds[0], (Disk::Data, FoldWhy::Depth));
        }
        assert!(!done.over && !done.not_placed);
    }
    let store = store.into_inner();
    let chain = store.chain(Disk::Data).unwrap().unwrap();
    let levels: Vec<u8> = chain.files.iter().map(|file| file.level).collect();
    assert_eq!(levels, [0, 1, 1]);
    // No rule drops a version: each keeps its own files.
    assert_eq!(deltas(&store).len(), 13);
    for (id, bytes) in &reads {
        assert_eq!(&bench.read_version(&store, *id), bytes);
    }
    assert!(bench.merging_is_empty());
    assert_eq!(bench.store(Policy::default()).counted(), store.counted());
}

#[test]
fn a_rule_on_the_count_lets_the_folds_free_the_old_files() {
    let mut bench = Bench::new(64);
    let store = Mutex::new(bench.store(last(1, u64::MAX)));
    let mut dropped = 0;
    for take in 0..12u64 {
        bench.version(&mut store.lock(), take, take as u8 + 1);
        dropped += compact(&store, &NoVm).unwrap().dropped_by_rules;
    }
    assert_eq!(dropped, 11);
    let store = store.into_inner();
    assert_eq!(store.versions().len(), 1);
    assert!(deltas(&store).len() <= 2, "{:?}", deltas(&store));
    let id = store.versions()[0].id;
    assert_eq!(bench.read_version(&store, id), bench.read());
}

#[test]
fn a_disk_written_over_and_over_stays_inside_its_space() {
    let mut bench = Bench::new(64);
    let disk = 64 * BLOCK;
    let max = 2 * disk + disk / 2;
    let store = Mutex::new(bench.store(last(1_000, max)));
    let mut kept = None;
    let (mut for_room, mut folds) = (0, 0);
    for take in 0..40u64 {
        bench.write(0, 64, take as u8 + 1);
        let head = bench.cut();
        let id = store.lock().take(&bench.take(&head, take)).unwrap().id;
        if take == 3 {
            store.lock().amend(id, |record| record.keep = true).unwrap();
            kept = Some((id, bench.read()));
        }
        let done = compact(&store, &Running(&bench)).unwrap();
        for_room += done.dropped_for_room;
        folds += done.folds.len();
        let store = store.lock();
        assert!(!done.over, "take {take}");
        assert!(
            store.space().of_versions() <= max,
            "take {take}: {:?}",
            store.space()
        );
        store.check_room().unwrap();
    }
    assert!(for_room > 20, "{for_room}");
    assert!(folds > 0);
    let store = store.into_inner();
    let (id, bytes) = kept.unwrap();
    assert_eq!(bench.read_version(&store, id), bytes);
    let newest = store.versions().last().unwrap().id;
    assert_eq!(bench.read_version(&store, newest), bench.read());
    assert!(bench.merging_is_empty());
    assert!(bench.drive.chain().unwrap().sealed().len() <= 4);
    assert_eq!(bench.store(last(1_000, max)).counted(), store.counted());
}

#[test]
fn data_that_the_guest_discarded_is_given_back_by_a_fold() {
    let mut bench = Bench::new(128);
    let store = Mutex::new(bench.store(last(1, u64::MAX)));
    bench.write(0, 100, 7);
    let head = bench.cut();
    store.lock().take(&bench.take(&head, 1)).unwrap();
    bench.discard(0, 100);
    let head = bench.cut();
    store.lock().take(&bench.take(&head, 2)).unwrap();
    let done = compact(&store, &NoVm).unwrap();
    assert_eq!(done.folds, [(Disk::Data, FoldWhy::Garbage)]);
    let store = store.into_inner();
    assert_eq!(deltas(&store).len(), 1);
    assert!(
        store.counted().all_bytes() < 50 * BLOCK,
        "{}",
        store.counted().all_bytes()
    );
    let id = store.versions()[0].id;
    assert_eq!(
        bench.read_version(&store, id),
        vec![0u8; (128 * BLOCK) as usize]
    );
}

#[test]
fn kept_versions_above_the_space_refuse_the_take_until_one_is_deleted() {
    let mut bench = Bench::new(64);
    let disk = 64 * BLOCK;
    let max = disk + disk / 2;
    let store = Mutex::new(bench.store(last(1_000, max)));
    let mut ids = Vec::new();
    for take in 0..4u64 {
        bench.write(0, 64, take as u8 + 1);
        let head = bench.cut();
        let id = store.lock().take(&bench.take(&head, take)).unwrap().id;
        store.lock().amend(id, |record| record.keep = true).unwrap();
        ids.push(id);
    }
    let done = compact(&store, &NoVm).unwrap();
    assert!(done.over);
    assert_eq!(done.dropped_for_room, 0);
    let error = store.lock().check_room().unwrap_err();
    assert!(matches!(error, VersionError::Over { .. }));
    assert!(
        error.to_string().starts_with("the versions it keeps take "),
        "{error}"
    );
    // The guest writes on.
    bench.write(0, 1, 9);
    // The refusal outlives a restart of the process.
    let again = bench.store(last(1_000, max));
    assert!(again.check_room().is_err());
    drop(again);
    for id in &ids[..2] {
        let gone = {
            let mut store = store.lock();
            store.delete(*id).unwrap();
            store.drain_gone()
        };
        unlink(gone);
        compact(&store, &NoVm).unwrap();
    }
    store.lock().check_room().unwrap();
    let head = bench.cut();
    store.lock().take(&bench.take(&head, 9)).unwrap();
}

#[test]
fn a_fold_that_is_not_placed_leaves_no_file_and_drops_no_version_for_room() {
    let mut bench = Bench::new(64);
    let disk = 64 * BLOCK;
    let store = Mutex::new(bench.store(last(1_000, disk)));
    for take in 0..6u64 {
        bench.write(0, 64, take as u8 + 1);
        let head = bench.cut();
        store.lock().take(&bench.take(&head, take)).unwrap();
    }
    let before = deltas(&store.lock());
    let done = compact(&store, &Moved).unwrap();
    assert!(done.not_placed);
    assert!(done.folds.is_empty());
    assert_eq!(done.dropped_for_room, 0);
    assert_eq!(store.lock().versions().len(), 6);
    assert_eq!(deltas(&store.lock()), before);
    assert!(bench.merging_is_empty());
    // The next event of the store begins anew, and places.
    let done = compact(&store, &NoVm).unwrap();
    assert!(!done.not_placed && !done.folds.is_empty());
    assert!(!store.lock().space().over(disk));
}
