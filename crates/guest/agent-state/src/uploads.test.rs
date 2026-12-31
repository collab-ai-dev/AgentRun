use super::*;

#[test]
fn an_open_upload_is_found_by_its_key_and_its_result_after_its_end() {
    let mut ledger: UploadLedger<u32, &str> = UploadLedger::new(2);
    assert_eq!(ledger.lookup("k"), UploadLookup::Absent);
    ledger.insert("k", 7);
    assert_eq!(ledger.lookup("k"), UploadLookup::Open(&7));
    assert_eq!(ledger.open_count(), 1);
    assert_eq!(ledger.complete("k", "done"), Some(7));
    assert_eq!(ledger.lookup("k"), UploadLookup::Completed(&"done"));
    assert_eq!(ledger.open_count(), 0);
}

#[test]
fn only_the_last_results_are_remembered() {
    let mut ledger: UploadLedger<u32, u32> = UploadLedger::new(2);
    for (index, key) in ["a", "b", "c"].iter().enumerate() {
        ledger.insert(key, 0);
        ledger.complete(key, index as u32);
    }
    assert_eq!(ledger.lookup("a"), UploadLookup::Absent);
    assert_eq!(ledger.lookup("b"), UploadLookup::Completed(&1));
    assert_eq!(ledger.lookup("c"), UploadLookup::Completed(&2));
    let mut none: UploadLedger<u32, u32> = UploadLedger::new(0);
    none.insert("a", 1);
    assert_eq!(none.complete("a", 1), Some(1));
    assert_eq!(none.lookup("a"), UploadLookup::Absent);
}

#[test]
fn the_upload_without_a_connection_longest_is_reclaimed_first() {
    let mut ledger: UploadLedger<u32, u32> = UploadLedger::new(2);
    ledger.insert("a", 1);
    ledger.insert("b", 2);
    ledger.insert("c", 3);
    assert_eq!(ledger.longest_detached(), None);
    ledger.detached("b");
    ledger.detached("a");
    assert_eq!(ledger.longest_detached(), Some("b"));
    ledger.attached("b");
    assert_eq!(ledger.longest_detached(), Some("a"));
    assert_eq!(ledger.remove("a"), Some(1));
    assert_eq!(ledger.longest_detached(), None);
    assert_eq!(ledger.lookup("a"), UploadLookup::Absent);
    assert!(format!("{ledger:?}").contains("open: 2"));
}

#[test]
fn a_cleared_ledger_answers_the_open_uploads_and_knows_no_key() {
    let mut ledger: UploadLedger<u32, u32> = UploadLedger::new(2);
    ledger.insert("open", 1);
    ledger.insert("ended", 2);
    ledger.complete("ended", 7);
    assert_eq!(ledger.clear(), vec![1]);
    for key in ["open", "ended"] {
        assert_eq!(ledger.lookup(key), UploadLookup::Absent);
    }
    // The room for results is as before.
    for (index, key) in ["a", "b", "c"].iter().enumerate() {
        ledger.insert(key, 0);
        ledger.complete(key, index as u32);
    }
    assert_eq!(ledger.lookup("a"), UploadLookup::Absent);
    assert_eq!(ledger.lookup("b"), UploadLookup::Completed(&1));
}
