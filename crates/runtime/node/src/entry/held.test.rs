#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn digest(n: u8) -> ObjectDigest {
    ObjectDigest::of_bytes(&[n])
}

fn position(update: &wire::HeldManifests) -> (u64, u64) {
    let at = update.at.unwrap();
    (at.epoch, at.seq)
}

fn manifests(update: &wire::HeldManifests) -> Vec<Vec<u8>> {
    update
        .learned
        .iter()
        .map(|held| held.manifest.clone())
        .collect()
}

#[test]
fn a_new_process_is_told_the_whole_index_then_one_step_of_each_change() {
    let ledger = HeldLedger::new(7);
    let now = Instant::now();
    assert!(ledger.learn(digest(1), [digest(10)], None));
    assert!(!ledger.learn(digest(1), [digest(10)], None));
    let whole = ledger.update((1, 1), now).unwrap();
    assert!(whole.replace);
    assert_eq!(position(&whole), (7, 1));
    assert_eq!(manifests(&whole), vec![digest(1).as_bytes().to_vec()]);
    // One telling at a time.
    assert!(ledger.update((1, 1), now).is_none());
    ledger.answered(Some((7, 1)), now);
    assert!(ledger.update((1, 1), now).is_none());

    assert!(ledger.learn(digest(2), [digest(20)], Some(b"canonical")));
    let step = ledger.update((1, 1), now).unwrap();
    assert!(!step.replace);
    assert_eq!(position(&step), (7, 2));
    assert_eq!(manifests(&step), vec![digest(2).as_bytes().to_vec()]);
    assert_eq!(
        step.learned[0].canonical_manifest.as_deref(),
        Some(&b"canonical"[..])
    );
    ledger.answered(Some((7, 2)), now);

    // Another serving process is told the whole index again.
    let again = ledger.update((2, 5), now).unwrap();
    assert!(again.replace);
    assert_eq!(position(&again), (7, 3));
    assert_eq!(again.learned.len(), 2);
}

#[test]
fn a_gap_or_a_failed_telling_states_the_index_whole_and_a_failure_backs_off() {
    let ledger = HeldLedger::new(3);
    let now = Instant::now();
    ledger.learn(digest(1), [digest(10)], None);
    ledger.update((1, 1), now).unwrap();
    ledger.answered(Some((3, 1)), now);
    ledger.learn(digest(2), [digest(20)], None);
    ledger.update((1, 1), now).unwrap();
    // The remote process stands elsewhere: the whole index at once.
    ledger.answered(Some((0, 0)), now);
    let whole = ledger.update((1, 1), now).unwrap();
    assert!(whole.replace);
    assert_eq!(whole.learned.len(), 2);
    // Unanswered: the whole index after 100 ms, then 200 ms.
    ledger.answered(None, now);
    assert!(ledger.update((1, 1), now).is_none());
    let later = now + HELD_FIRST_RETRY;
    let retried = ledger.update((1, 1), later).unwrap();
    assert!(retried.replace);
    ledger.answered(None, later);
    assert!(ledger.update((1, 1), later + HELD_FIRST_RETRY).is_none());
    let third = later + HELD_FIRST_RETRY * 2;
    let at = position(&ledger.update((1, 1), third).unwrap());
    ledger.answered(Some(at), third);
    assert!(ledger.update((1, 1), third).is_none());
}

#[test]
fn the_wait_doubles_to_thirty_seconds() {
    let ledger = HeldLedger::new(1);
    let mut now = Instant::now();
    let mut waits = Vec::new();
    for _ in 0..12 {
        while ledger.update((1, 1), now).is_none() {
            now += Duration::from_millis(100);
        }
        ledger.answered(None, now);
        waits.push(ledger.inner.lock().wait);
    }
    assert_eq!(waits[0], HELD_FIRST_RETRY);
    assert_eq!(waits[1], HELD_FIRST_RETRY * 2);
    assert_eq!(*waits.last().unwrap(), HELD_MOST_RETRY);
}

#[test]
fn the_published_rows_are_learned_again_once() {
    let ledger = HeldLedger::new(1);
    assert!(ledger.take_relearn());
    assert!(!ledger.take_relearn());
}

#[test]
fn a_kept_entry_gathers_what_each_keeping_named_and_only_fetched_closures_and_imports_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let snapshots = dir.path().join("snapshots");
    let imports = dir.path().join("imports");
    let fetched = snapshots.join(format!("{}a", crate::entry::remote::FETCHED_CLOSURE));
    let built = snapshots.join("built");
    std::fs::create_dir_all(&fetched).unwrap();
    std::fs::create_dir_all(&built).unwrap();
    keep_entry(&fetched.join(HELD_ENTRY), digest(1), &[digest(10)]);
    keep_entry(
        &fetched.join(HELD_ENTRY),
        digest(1),
        &[digest(11), digest(10)],
    );
    keep_entry(&built.join(HELD_ENTRY), digest(2), &[digest(20)]);
    let imported = imports.join(format!("{}.entry", digest(3)));
    keep_entry(&imported, digest(3), &[digest(30)]);
    std::fs::write(imports.join("stray.tmp"), b"{}").unwrap();

    let (fetched, imported) = kept_entries(std::slice::from_ref(&snapshots), &imports);
    let mut gathered = vec![digest(10), digest(11)];
    gathered.sort();
    assert_eq!(fetched, vec![(digest(1), gathered)]);
    assert_eq!(imported, vec![(digest(3), vec![digest(30)])]);
}

fn bytes(digests: &[ObjectDigest]) -> Vec<Vec<u8>> {
    digests.iter().map(|d| d.as_bytes().to_vec()).collect()
}

/// A ledger whose index the remote process `(1, 1)` was told, answered at its position.
fn told(ledger: &HeldLedger, now: Instant) {
    let update = ledger.update((1, 1), now).unwrap();
    ledger.answered(Some(position(&update)), now);
}

#[test]
fn a_deleted_object_leaves_every_entry_and_an_entry_left_with_none_goes() {
    let ledger = HeldLedger::new(2);
    let now = Instant::now();
    ledger.learn(digest(1), [digest(10), digest(11)], None);
    ledger.learn(digest(2), [digest(10)], None);
    told(&ledger, now);

    // An object no entry names changes nothing and owes no step.
    assert!(!ledger.forget_deleted([digest(99)]));
    assert!(ledger.update((1, 1), now).is_none());

    assert!(ledger.forget_deleted([digest(10), digest(99)]));
    assert_eq!(ledger.manifests(), vec![digest(1)]);
    let step = ledger.update((1, 1), now).unwrap();
    assert!(!step.replace);
    assert!(step.learned.is_empty());
    assert_eq!(step.deleted, bytes(&[digest(10)]));
    assert!(step.forgotten.is_empty());
    ledger.answered(Some(position(&step)), now);

    // The last object of the last entry: the entry goes with it.
    assert!(ledger.forget_deleted([digest(11)]));
    assert!(!ledger.forget_deleted([digest(11)]));
    assert!(ledger.manifests().is_empty());
    let step = ledger.update((1, 1), now).unwrap();
    assert!(!step.replace);
    assert_eq!(step.deleted, bytes(&[digest(11)]));
    assert!(step.forgotten.is_empty());
    ledger.answered(Some(position(&step)), now);
    assert!(ledger.update((1, 1), now).is_none());
}

#[test]
fn an_entry_learned_and_emptied_before_its_step_is_never_told() {
    let ledger = HeldLedger::new(2);
    let now = Instant::now();
    told(&ledger, now);
    ledger.learn(digest(1), [digest(10)], None);
    ledger.learn(digest(2), [digest(20), digest(10)], None);
    ledger.forget_deleted([digest(10)]);
    let step = ledger.update((1, 1), now).unwrap();
    assert_eq!(manifests(&step), vec![digest(2).as_bytes().to_vec()]);
    assert_eq!(step.learned[0].objects, bytes(&[digest(20)]));
    assert_eq!(step.deleted, bytes(&[digest(10)]));
}

#[test]
fn a_learn_that_meets_a_forgetting_not_yet_told_states_the_index_whole() {
    let ledger = HeldLedger::new(2);
    let now = Instant::now();
    ledger.learn(digest(1), [digest(10)], None);
    ledger.learn(digest(2), [digest(20)], None);
    told(&ledger, now);

    // The object comes back before its deletion is told: a step would learn it, then delete it.
    ledger.forget_deleted([digest(10)]);
    ledger.learn(digest(3), [digest(10)], None);
    let whole = ledger.update((1, 1), now).unwrap();
    assert!(whole.replace);
    assert!(whole.deleted.is_empty());
    assert_eq!(whole.learned.len(), 2);
    ledger.answered(Some(position(&whole)), now);

    // An entry emptied and learned again with other objects is a step: its deletion takes only
    // the object deleted, after the learn.
    ledger.forget_deleted([digest(20)]);
    ledger.learn(digest(2), [digest(21)], None);
    let step = ledger.update((1, 1), now).unwrap();
    assert!(!step.replace);
    assert_eq!(manifests(&step), vec![digest(2).as_bytes().to_vec()]);
    assert_eq!(step.learned[0].objects, bytes(&[digest(21)]));
    assert_eq!(step.deleted, bytes(&[digest(20)]));
}

#[test]
fn an_entry_dropped_whole_is_forgotten_and_one_learned_again_before_the_step_restates() {
    let ledger = HeldLedger::new(2);
    let now = Instant::now();
    ledger.learn(digest(1), [digest(10)], None);
    ledger.learn(digest(2), [digest(10), digest(20)], None);
    told(&ledger, now);

    assert!(ledger.drop_entry(digest(2)));
    assert!(!ledger.drop_entry(digest(2)), "it is gone already");
    assert_eq!(ledger.manifests(), vec![digest(1)]);
    let step = ledger.update((1, 1), now).unwrap();
    assert!(!step.replace);
    assert!(step.learned.is_empty() && step.deleted.is_empty());
    assert_eq!(step.forgotten, bytes(&[digest(2)]));
    ledger.answered(Some(position(&step)), now);

    // Learned again before its drop is told: a step would learn it, then forget it.
    ledger.drop_entry(digest(1));
    ledger.learn(digest(1), [digest(11)], None);
    let whole = ledger.update((1, 1), now).unwrap();
    assert!(whole.replace && whole.forgotten.is_empty());
    assert_eq!(manifests(&whole), vec![digest(1).as_bytes().to_vec()]);
}

#[test]
fn a_restatement_asked_while_a_step_is_in_flight_survives_its_answer() {
    let ledger = HeldLedger::new(2);
    let now = Instant::now();
    ledger.learn(digest(1), [digest(10)], None);
    told(&ledger, now);
    ledger.forget_deleted([digest(10)]);
    let step = ledger.update((1, 1), now).unwrap();
    assert_eq!(step.deleted, bytes(&[digest(10)]));
    // A deletion, then the object again, while the step is unanswered.
    ledger.forget_deleted([digest(10)]);
    ledger.learn(digest(5), [digest(50)], None);
    ledger.forget_deleted([digest(50)]);
    ledger.learn(digest(6), [digest(50)], None);
    ledger.answered(Some(position(&step)), now);
    let whole = ledger.update((1, 1), now).unwrap();
    assert!(whole.replace);
    assert_eq!(manifests(&whole), vec![digest(6).as_bytes().to_vec()]);
}
