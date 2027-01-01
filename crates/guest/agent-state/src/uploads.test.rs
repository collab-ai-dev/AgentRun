use super::*;

#[test]
fn an_open_upload_is_found_by_its_key_and_its_result_after_its_end() {
    let mut ledger: UploadLedger<u32, &str> = UploadLedger::new(2);
    assert_eq!(ledger.lookup("k"), UploadLookup::Absent);
    ledger.insert("k", 1, 7);
    assert_eq!(ledger.lookup("k"), UploadLookup::Open(&7));
    assert_eq!(ledger.open_count(), 1);
    assert_eq!(ledger.complete("k", 1, "done"), Some(7));
    assert_eq!(ledger.lookup("k"), UploadLookup::Completed(&"done"));
    assert_eq!(ledger.open_count(), 0);
}

#[test]
fn only_the_last_results_are_remembered() {
    let mut ledger: UploadLedger<u32, u32> = UploadLedger::new(2);
    for (index, key) in ["a", "b", "c"].iter().enumerate() {
        ledger.insert(key, 1, 0);
        ledger.complete(key, 1, index as u32);
    }
    assert_eq!(ledger.lookup("a"), UploadLookup::Absent);
    assert_eq!(ledger.lookup("b"), UploadLookup::Completed(&1));
    assert_eq!(ledger.lookup("c"), UploadLookup::Completed(&2));
    let mut none: UploadLedger<u32, u32> = UploadLedger::new(0);
    none.insert("a", 1, 1);
    assert_eq!(none.complete("a", 1, 1), Some(1));
    assert_eq!(none.lookup("a"), UploadLookup::Absent);
}

#[test]
fn the_upload_without_a_connection_longest_is_reclaimed_first() {
    let mut ledger: UploadLedger<u32, u32> = UploadLedger::new(2);
    ledger.insert("a", 1, 1);
    ledger.insert("b", 1, 2);
    ledger.insert("c", 1, 3);
    assert!(ledger.detached_first().is_empty());
    ledger.detached("b", 1);
    ledger.detached("a", 1);
    assert_eq!(ledger.detached_first(), [&2, &1]);
    ledger.attached("b", 1);
    assert_eq!(ledger.detached_first(), [&1]);
    assert_eq!(ledger.remove("a", 1), Some(1));
    assert!(ledger.detached_first().is_empty());
    assert_eq!(ledger.lookup("a"), UploadLookup::Absent);
    assert!(format!("{ledger:?}").contains("open: 2"));
}

#[test]
fn a_cleared_ledger_answers_the_open_uploads_and_knows_no_key() {
    let mut ledger: UploadLedger<u32, u32> = UploadLedger::new(2);
    ledger.insert("open", 1, 1);
    ledger.insert("ended", 1, 2);
    ledger.complete("ended", 1, 7);
    assert_eq!(ledger.clear(), vec![1]);
    for key in ["open", "ended"] {
        assert_eq!(ledger.lookup(key), UploadLookup::Absent);
    }
    // The room for results is as before.
    for (index, key) in ["a", "b", "c"].iter().enumerate() {
        ledger.insert(key, 1, 0);
        ledger.complete(key, 1, index as u32);
    }
    assert_eq!(ledger.lookup("a"), UploadLookup::Absent);
    assert_eq!(ledger.lookup("b"), UploadLookup::Completed(&1));
}

#[test]
fn a_late_word_of_an_upload_changes_nothing_of_the_one_that_has_its_key_now() {
    let mut ledger: UploadLedger<u32, u32> = UploadLedger::new(2);
    ledger.insert("k", 1, 10);
    assert_eq!(ledger.remove("k", 1), Some(10));
    ledger.insert("k", 2, 20);
    assert_eq!(ledger.remove("k", 1), None);
    assert_eq!(ledger.complete("k", 1, 7), None);
    ledger.detached("k", 1);
    assert!(ledger.detached_first().is_empty());
    assert_eq!(ledger.lookup("k"), UploadLookup::Open(&20));
}
