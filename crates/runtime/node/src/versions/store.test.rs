use agentrun_chains::versions::{BaseIdentity, record_name};

use super::*;
use crate::versions::error::VersionError;
use crate::versions::testing::{BLOCK, Bench, deltas, new_id};

fn last(last: u32) -> Policy {
    Policy {
        call: SourceRules {
            last: Some(last),
            within_ms: None,
        },
        ..Policy::default()
    }
}

#[test]
fn a_sandbox_that_never_took_a_version_has_no_directory() {
    let bench = Bench::new(16);
    let none = VersionStore::open(
        &bench.root,
        crate::versions::testing::sandbox(),
        Policy::default(),
        false,
    );
    assert!(none.unwrap().is_none());
    let versions = bench.root.versions().unwrap();
    assert_eq!(std::fs::read_dir(&versions).unwrap().count(), 0);
    let store = bench.store(Policy::default());
    assert!(store.versions().is_empty());
    assert_eq!(std::fs::read_dir(&versions).unwrap().count(), 1);
}

#[test]
fn a_take_links_what_the_store_has_not_and_an_open_finds_it_all_again() {
    let mut bench = Bench::new(16);
    let mut store = bench.store(Policy::default());
    // Two cuts before the first take: it links both files.
    bench.write(0, 1, 1);
    bench.cut();
    let first = bench.version(&mut store, 1, 2);
    assert_eq!(deltas(&store).len(), 2);
    let at_first = bench.read();
    let second = bench.version(&mut store, 2, 3);
    assert_eq!(deltas(&store).len(), 3);
    let sequences: Vec<u64> = store.versions().iter().map(|v| v.sequence).collect();
    assert_eq!(sequences, [0, 1]);
    assert_eq!(bench.read_version(&store, first), at_first);
    assert_eq!(bench.read_version(&store, second), bench.read());
    assert_eq!(store.newest_cut(Disk::Data), Some("cut0002.d0.cow"));
    // The base is kept: the cache of the node may lose it.
    std::fs::remove_file(&bench.base).unwrap();
    let again = bench.store(Policy::default());
    assert_eq!(again.versions(), store.versions());
    assert_eq!(again.counted(), store.counted());
    assert_eq!(again.next_sequence(), 2);
    assert_eq!(bench.read_version(&again, first), at_first);
    assert!(bench.merging_is_empty());
}

#[test]
fn an_id_and_a_cut_are_recorded_once() {
    let mut bench = Bench::new(16);
    let mut store = bench.store(Policy::default());
    bench.write(0, 1, 1);
    let head = bench.cut();
    let take = bench.take(&head, 5);
    let record = store.take(&take).unwrap();
    assert_eq!((record.sequence, record.taken_at_ms), (0, 5));
    assert!(matches!(store.take(&take), Err(VersionError::Known { .. })));
    let again = bench.take(&head, 6);
    let error = store.take(&again).unwrap_err();
    assert!(error.to_string().contains("used twice"), "{error}");
    let mut empty = bench.take(&head, 7);
    empty.cuts.clear();
    assert!(matches!(
        store.take(&empty),
        Err(VersionError::Invalid { .. })
    ));
    assert_eq!(store.versions().len(), 1);
    assert_eq!(store.next_sequence(), 1);
    // The clock went back: the next version is not taken before this one.
    bench.write(1, 1, 2);
    let head = bench.cut();
    assert_eq!(store.take(&bench.take(&head, 2)).unwrap().taken_at_ms, 5);
}

#[test]
fn a_disk_on_another_base_is_refused_and_leaves_nothing() {
    let mut bench = Bench::new(16);
    let mut store = bench.store(Policy::default());
    bench.version(&mut store, 0, 1);
    bench.write(1, 1, 2);
    let head = bench.cut();
    let mut take = bench.take(&head, 9);
    if let Some(cut) = take.cuts.get_mut(&Disk::Data) {
        cut.base = BaseIdentity::Holes { bytes: 32 * BLOCK };
    }
    let before = deltas(&store);
    let error = store.take(&take).unwrap_err();
    assert!(error.to_string().contains("check the base"), "{error}");
    assert_eq!(deltas(&store), before);
    assert_eq!(store.versions().len(), 1);
    // A new attempt over the right base makes a version.
    store.take(&bench.take(&head, 9)).unwrap();
    assert_eq!(store.versions().len(), 2);
}

#[test]
fn a_take_that_stopped_between_its_steps_left_no_version_and_no_file() {
    let mut bench = Bench::new(16);
    let mut store = bench.store(Policy::default());
    let first = bench.version(&mut store, 0, 1);
    bench.write(1, 1, 2);
    let head = bench.cut();
    // The files are linked and half a record is written under its staging name.
    store
        .dir()
        .link_delta(bench.drive.vm().path(), &head)
        .unwrap();
    std::fs::write(
        store.dir().file(&format!("{}.next", record_name(1))),
        b"{\"id\":",
    )
    .unwrap();
    drop(store);
    let mut store = bench.store(Policy::default());
    assert_eq!(store.versions().len(), 1);
    assert_eq!(deltas(&store).len(), 1);
    unlink(store.drain_gone());
    assert!(bench.merging_is_empty());
    assert_eq!(store.dir().records().unwrap().len(), 1);
    // The new attempt has the same cut and another ID.
    let second = store.take(&bench.take(&head, 9)).unwrap();
    assert_eq!(second.sequence, 1);
    assert_eq!(bench.read_version(&store, second.id), bench.read());
    assert_ne!(bench.read_version(&store, first), bench.read());
}

#[test]
fn a_record_that_cannot_be_read_fails_the_open_and_names_its_file() {
    let mut bench = Bench::new(16);
    let mut store = bench.store(Policy::default());
    bench.version(&mut store, 0, 1);
    std::fs::write(store.dir().file(&record_name(0)), b"{}").unwrap();
    let error =
        VersionStore::open(&bench.root, store.sandbox(), Policy::default(), true).unwrap_err();
    assert!(error.to_string().contains(&record_name(0)), "{error}");
    // Nothing of the store was touched.
    assert_eq!(deltas(&store).len(), 1);
}

#[test]
fn a_dropped_version_gives_back_what_only_it_named() {
    let mut bench = Bench::new(16);
    let mut store = bench.store(Policy::default());
    let ids: Vec<_> = (0..4)
        .map(|i| bench.version(&mut store, i, i as u8 + 1))
        .collect();
    let reads: Vec<_> = ids
        .iter()
        .map(|id| bench.read_version(&store, *id))
        .collect();
    // The oldest goes: the next one stands on its head, so no file goes.
    store.delete(ids[0]).unwrap();
    assert_eq!(deltas(&store).len(), 4);
    assert!(store.drain_gone().is_empty());
    // The newest goes: its head goes, by a rename.
    store.delete(ids[3]).unwrap();
    assert_eq!(deltas(&store).len(), 3);
    let gone = store.drain_gone();
    assert_eq!(gone.len(), 1);
    assert!(gone[0].starts_with(bench.root.merging()));
    unlink(gone);
    assert!(bench.merging_is_empty());
    for place in [1, 2] {
        assert_eq!(bench.read_version(&store, ids[place]), reads[place]);
    }
    assert!(matches!(
        store.delete(ids[3]),
        Err(VersionError::NotFound { .. })
    ));
    // The files are those that an open counts.
    let again = bench.store(Policy::default());
    assert_eq!(again.counted(), store.counted());
    store.delete(ids[2]).unwrap();
    store.delete(ids[1]).unwrap();
    unlink(store.drain_gone());
    assert!(deltas(&store).is_empty());
    assert!(store.counted().files.is_empty());
}

#[test]
fn a_sequence_number_stands_for_one_version_for_ever() {
    let mut bench = Bench::new(16);
    let mut store = bench.store(Policy::default());
    let ids: Vec<_> = (0..3).map(|i| bench.version(&mut store, i, 1)).collect();
    store.delete(ids[2]).unwrap();
    let fourth = bench.version(&mut store, 3, 1);
    assert_eq!(store.version(fourth).unwrap().sequence, 3);
    // A restart of the process in between.
    store.delete(fourth).unwrap();
    let mut store = bench.store(Policy::default());
    let fifth = bench.version(&mut store, 4, 1);
    assert_eq!(store.version(fifth).unwrap().sequence, 4);
    // A kill between the number and the removal of the record: the record still says it.
    store.dir().give(5).unwrap();
    let mut store = bench.store(Policy::default());
    assert_eq!(store.next_sequence(), 5);
    // All versions go.
    for id in [ids[0], ids[1], fifth] {
        store.delete(id).unwrap();
    }
    let mut store = bench.store(Policy::default());
    assert!(store.versions().is_empty());
    let sixth = bench.version(&mut store, 5, 1);
    assert_eq!(store.version(sixth).unwrap().sequence, 5);
}

#[test]
fn keep_and_labels_change_and_the_version_stays_what_it_was() {
    let mut bench = Bench::new(16);
    let mut store = bench.store(last(1));
    let first = bench.version(&mut store, 0, 1);
    let second = bench.version(&mut store, 1, 2);
    let third = bench.version(&mut store, 2, 3);
    let kept = store
        .amend(first, |record| {
            record.keep = true;
            record
                .labels
                .insert("why".to_owned(), "base line".to_owned());
            record.sequence = 99;
            record.cuts.clear();
        })
        .unwrap();
    assert!(kept.keep);
    assert_eq!((kept.sequence, kept.cuts.len()), (0, 1));
    assert!(matches!(
        store.amend(new_id(), |_| {}),
        Err(VersionError::NotFound { .. })
    ));
    // The rule holds the newest; keep holds the first; the second goes.
    assert_eq!(store.drop_by_rules().unwrap(), 1);
    let left: Vec<_> = store.versions().iter().map(|v| v.id).collect();
    assert_eq!(left, [first, third]);
    assert!(store.version(second).is_none());
    let again = bench.store(last(1));
    assert_eq!(again.versions(), store.versions());
    assert_eq!(again.versions()[0].labels["why"], "base line");
}

#[test]
fn room_is_made_by_the_oldest_that_nothing_holds() {
    let mut bench = Bench::new(16);
    let mut store = bench.store(Policy::default());
    let ids: Vec<_> = (0..3).map(|i| bench.version(&mut store, i, 1)).collect();
    store.amend(ids[0], |record| record.keep = true).unwrap();
    assert!(store.may_drop());
    assert!(store.drop_for_room().unwrap());
    let left: Vec<_> = store.versions().iter().map(|v| v.id).collect();
    assert_eq!(left, [ids[0], ids[2]]);
    assert!(!store.may_drop());
    assert!(!store.drop_for_room().unwrap());
}

#[test]
fn a_store_over_its_space_refuses_the_next_take_by_what_holds_it() {
    let mut bench = Bench::new(16);
    let mut store = bench.store(Policy::default());
    let first = bench.version(&mut store, 0, 1);
    store.check_room().unwrap();
    store.set_policy(Policy {
        max_bytes: 1,
        ..Policy::default()
    });
    store.set_over(true);
    let error = store.check_room().unwrap_err();
    assert!(
        error
            .to_string()
            .contains("more than their max_bytes of 1: delete one, or keep one less"),
        "{error}"
    );
    // An open that finds the plain sum above the bound refuses too.
    let again = bench.store(store.policy());
    assert_eq!(again.over(), Some(OverWhy::Kept));
    store
        .amend(first, |record| record.durability = Durability::UPLOADING)
        .unwrap();
    store.set_over(true);
    let error = store.check_room().unwrap_err();
    assert!(
        error.to_string().contains(
            "bytes wait for the origin, more than the max_bytes of 1: wait, or delete one"
        ),
        "{error}"
    );
    store.set_over(false);
    store.check_room().unwrap();
}

#[test]
fn an_ended_store_leaves_by_a_rename() {
    let mut bench = Bench::new(16);
    let mut store = bench.store(Policy::default());
    bench.version(&mut store, 0, 1);
    let path = store.dir().path().to_path_buf();
    let aside = store.end().unwrap();
    assert!(!path.exists());
    unlink(vec![aside]);
    assert!(bench.merging_is_empty());
}

#[test]
fn a_version_held_for_a_start_outlives_its_delete_a_fold_and_the_end_of_its_store() {
    let mut bench = Bench::new(64);
    let mut store = bench.store(Policy::default());
    let ids: Vec<_> = (0..7)
        .map(|i| bench.version(&mut store, i, i as u8 + 1))
        .collect();
    let base = agentrun_chains::versions::base_identity(&bench.base).unwrap();
    let wanted = bench.read_version(&store, ids[3]);
    let mut held = store
        .check_out(ids[3], Disk::Data, &base, "op-1", 0)
        .unwrap();
    assert!(!held.indexed);
    // With no lock: the start builds the index, and the store takes it over.
    held.ensure_index().unwrap();
    assert!(store.adopt_index(&held).unwrap());
    assert!(!store.adopt_index(&held).unwrap());
    assert!(store.counted().files[&held.head].index_bytes > 0);
    // The next start of the same version has the index at once.
    let second = store
        .check_out(ids[3], Disk::Data, &base, "op-2", 0)
        .unwrap();
    assert!(second.indexed);
    second.release().unwrap();
    // The version is deleted, its chain is folded, and the store ends.
    store.delete(ids[3]).unwrap();
    unlink(store.drain_gone());
    let store = parking_lot::Mutex::new(store);
    let done = crate::versions::compact(&store, &crate::versions::NoVm).unwrap();
    assert_eq!(done.folds.len(), 1);
    unlink(vec![store.into_inner().end().unwrap()]);
    let (_drive, mut engine) = bench.start_from("clone", &held);
    assert_eq!(engine.read_all(), wanted);
    held.release().unwrap();
    assert_eq!(engine.read_all(), wanted);
    assert_eq!(std::fs::read_dir(bench.root.holds()).unwrap().count(), 0);
    assert!(bench.merging_is_empty());
}

/// Folds the files `first` to `last` of the newest chain of the data disk of `store`.
fn fold(bench: &Bench, store: &mut VersionStore, first: usize, last: usize) {
    let head = store.head(Disk::Data).unwrap().to_owned();
    let fold = agentrun_chains::versions::write_fold(&bench.root, store.dir(), &head, first, last)
        .unwrap();
    assert!(store.place(&head, &fold).unwrap());
    unlink(store.drain_gone());
}

#[test]
fn a_version_starts_again_after_a_fold_below_it() {
    let mut bench = Bench::new(64);
    let mut store = bench.store(Policy::default());
    let ids: Vec<_> = (0..7)
        .map(|i| bench.version(&mut store, i, i as u8 + 1))
        .collect();
    let base = agentrun_chains::versions::base_identity(&bench.base).unwrap();
    let wanted = bench.read_version(&store, ids[6]);
    let check_out = |store: &VersionStore, operation: &str| {
        store
            .check_out(ids[6], Disk::Data, &base, operation, 0)
            .unwrap()
    };
    let mut first = check_out(&store, "op-1");
    first.ensure_index().unwrap();
    assert!(store.adopt_index(&first).unwrap());
    // The newest file stays as it is, and the index of its chain names one that went.
    fold(&bench, &mut store, 3, 5);
    let mut second = check_out(&store, "op-2");
    assert!(!second.indexed);
    second.ensure_index().unwrap();
    // One more fold while the second start runs: its index is not the store's any more.
    fold(&bench, &mut store, 1, 2);
    assert!(!store.adopt_index(&second).unwrap());
    let mut third = check_out(&store, "op-3");
    assert!(!third.indexed);
    third.ensure_index().unwrap();
    assert!(store.adopt_index(&third).unwrap());
    let fourth = check_out(&store, "op-4");
    assert!(fourth.indexed);
    for (name, held) in [
        ("one", first),
        ("two", second),
        ("three", third),
        ("four", fourth),
    ] {
        let (_drive, mut engine) = bench.start_from(name, &held);
        assert_eq!(engine.read_all(), wanted, "{name}");
        held.release().unwrap();
    }
}

#[test]
fn an_index_that_names_other_files_is_left_out_of_a_start() {
    let mut bench = Bench::new(16);
    let mut store = bench.store(Policy::default());
    let ids: Vec<_> = (0..2)
        .map(|i| bench.version(&mut store, i, i as u8 + 1))
        .collect();
    let base = agentrun_chains::versions::base_identity(&bench.base).unwrap();
    let mut older = store
        .check_out(ids[0], Disk::Data, &base, "op-1", 0)
        .unwrap();
    older.ensure_index().unwrap();
    let index = |head: &str| agentrun_chains::names::index_name(head);
    let head = store.head(Disk::Data).unwrap().to_owned();
    std::fs::copy(
        older.hold.dir().join(index(&older.head)),
        store.dir().file(&index(&head)),
    )
    .unwrap();
    let mut newer = store
        .check_out(ids[1], Disk::Data, &base, "op-2", 0)
        .unwrap();
    assert!(!newer.indexed);
    assert!(!newer.hold.dir().join(index(&head)).exists());
    newer.ensure_index().unwrap();
    let (_drive, mut engine) = bench.start_from("clone", &newer);
    assert_eq!(engine.read_all(), bench.read_version(&store, ids[1]));
    older.release().unwrap();
    newer.release().unwrap();
}

#[test]
fn a_refused_check_leaves_no_hold() {
    let mut bench = Bench::new(16);
    let mut store = bench.store(Policy::default());
    let id = bench.version(&mut store, 0, 1);
    let base = agentrun_chains::versions::base_identity(&bench.base).unwrap();
    let other = BaseIdentity::Holes { bytes: 32 * BLOCK };
    store
        .amend(id, |record| record.expires_at_ms = Some(500))
        .unwrap();
    assert!(matches!(
        store.check_out(new_id(), Disk::Data, &base, "op", 0),
        Err(VersionError::NotFound { .. })
    ));
    // Over its time: gone for a start, whatever holds it.
    assert!(matches!(
        store.check_out(id, Disk::Data, &base, "op", 500),
        Err(VersionError::NotFound { .. })
    ));
    assert!(matches!(
        store.check_out(id, Disk::Root, &base, "op", 0),
        Err(VersionError::Invalid { .. })
    ));
    assert!(store.check_out(id, Disk::Data, &other, "op", 0).is_err());
    assert_eq!(std::fs::read_dir(bench.root.holds()).unwrap().count(), 0);
    assert!(bench.merging_is_empty());
    store
        .check_out(id, Disk::Data, &base, "op", 499)
        .unwrap()
        .release()
        .unwrap();
}
