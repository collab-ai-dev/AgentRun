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

    let (fetched, imported) = kept_entries(&snapshots, &imports);
    let mut gathered = vec![digest(10), digest(11)];
    gathered.sort();
    assert_eq!(fetched, vec![(digest(1), gathered)]);
    assert_eq!(imported, vec![(digest(3), vec![digest(30)])]);
}
