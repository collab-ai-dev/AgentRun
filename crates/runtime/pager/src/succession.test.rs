use agentrun_artifact_format::GenerationBitmap;

use super::*;

#[test]
fn the_journal_keeps_whole_records() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pager.removals");
    let published = dir.path().join("pager.discarded");
    let mut journal = RemovalJournal::open(&path, &published).unwrap();
    journal.append(3..7).unwrap();
    journal.append(100..101).unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes.len(), 32);
    assert_eq!(journal_records(&bytes).unwrap(), vec![3..7, 100..101]);
    bytes.extend_from_slice(&[1, 2, 3]);
    let torn = journal_records(&bytes).unwrap_err();
    assert!(torn.to_string().contains("torn"), "{torn}");
}

const PAGES: u64 = 100_000;

fn vmm() -> VmRecord {
    VmRecord {
        peer: PeerIdentity {
            pid: 7,
            start_time: 9,
            uid: 11,
        },
        regions: vec![RecordedRegion {
            host: 1 << 30,
            size: PAGES * 4096,
            offset: 0,
        }],
    }
}

/// A journal that was folded, its bitmap, and what was discarded since: a successor and a capture
/// find every page.
#[test]
fn a_long_journal_is_folded_into_the_bitmap_and_nothing_is_lost() {
    let dir = tempfile::tempdir().unwrap();
    let records = Records::in_dir(dir.path());
    let (mut journal, _mark) = records.begin(&vmm()).unwrap();
    assert!(!records.published().exists());
    let removed = PageSet::new(PAGES);
    let take = |journal: &mut RemovalJournal, range: Range<u64>| {
        removed.insert(range.clone());
        journal.append(range).unwrap();
    };
    let most = JOURNAL_FOLD_BYTES / JOURNAL_RECORD as u64;
    for page in 0..most {
        assert!(!journal.is_long());
        take(&mut journal, page..page + 1);
    }
    assert!(journal.is_long());
    let whole = || {
        assert_eq!(records.captured(PAGES).unwrap(), removed.to_bitmap());
    };
    whole();

    // A process that ended between the two steps of a fold: both say the same.
    let bytes = std::fs::read(records.journal()).unwrap();
    journal.fold(&removed).unwrap();
    assert!(!journal.is_long());
    assert_eq!(std::fs::metadata(records.journal()).unwrap().len(), 0);
    whole();
    std::fs::write(records.journal(), bytes).unwrap();
    whole();

    // A successor goes on where its predecessor stopped.
    drop(journal);
    let left = records.inherit(&vmm().peer, PAGES).unwrap();
    assert_eq!(left.removed, removed.to_bitmap());
    assert_eq!(left.regions.host_of(3), Some((1 << 30) + 3 * 4096));
    let mut journal = left.journal;
    assert!(journal.is_long());
    journal.fold(&removed).unwrap();
    take(&mut journal, most + 7..most + 9);
    whole();
    assert_eq!(removed.count(), most + 2);

    // A bitmap of another image, or a torn one, is refused.
    assert!(records.captured(PAGES + 64).is_err());
    std::fs::write(records.published(), [0u8; 12]).unwrap();
    assert!(records.captured(PAGES).is_err());
    assert!(records.inherit(&vmm().peer, PAGES).is_err());
}

#[test]
fn a_successor_is_refused_what_may_have_lost_a_discard() {
    let dir = tempfile::tempdir().unwrap();
    let records = Records::in_dir(dir.path());
    let refused = |pages: u64| {
        let error = records.inherit(&vmm().peer, pages).unwrap_err();
        error.to_string()
    };
    assert!(refused(PAGES).contains("pager.vm.json"));
    let (mut journal, mark) = records.begin(&vmm()).unwrap();
    journal.append(1..3).unwrap();
    assert!(records.is_whole());
    mark.set();
    assert!(!records.is_whole());
    assert!(refused(PAGES).contains("the reading mark is Set"));
    mark.clear();
    // The image of another size, and another VMM than the one that is asked for.
    assert!(refused(PAGES + 1).contains("do not sum to the image's bytes"));
    let other = PeerIdentity {
        start_time: 10,
        ..vmm().peer
    };
    assert!(records.inherit(&other, PAGES).is_err());
    std::fs::remove_file(records.mark()).unwrap();
    assert!(refused(PAGES).contains("the reading mark is Missing"));

    // A new VM in the directory begins with none of it.
    let (_journal, _mark) = records.begin(&vmm()).unwrap();
    let left = records.inherit(&vmm().peer, PAGES).unwrap();
    assert_eq!(left.removed, GenerationBitmap::new(PAGES));
}

#[test]
fn a_fold_that_fails_keeps_the_journal_and_is_tried_later() {
    let dir = tempfile::tempdir().unwrap();
    let records = dir.path().join("pager.removals");
    let published = dir.path().join("none").join("pager.discarded");
    std::fs::write(&records, vec![0u8; JOURNAL_FOLD_BYTES as usize]).unwrap();
    let mut journal = RemovalJournal::open(&records, &published).unwrap();
    assert!(journal.is_long());
    assert!(journal.fold(&PageSet::new(64)).is_err());
    assert!(!journal.is_long(), "not again at once");
    assert_eq!(
        std::fs::metadata(&records).unwrap().len(),
        JOURNAL_FOLD_BYTES
    );
}

#[test]
fn removals_load_from_the_bitmap_and_the_journal() {
    let set = PageSet::new(128);
    let mut bitmap = GenerationBitmap::new(128);
    bitmap.set(1);
    let mut journal = Vec::new();
    journal.extend_from_slice(&10u64.to_le_bytes());
    journal.extend_from_slice(&12u64.to_le_bytes());
    load_removals(&set, Some(&bitmap), &journal).unwrap();
    assert_eq!(set.count(), 3);
    let mut bad = Vec::new();
    bad.extend_from_slice(&10u64.to_le_bytes());
    bad.extend_from_slice(&200u64.to_le_bytes());
    assert!(load_removals(&set, None, &bad).is_err());
    assert!(load_removals(&set, None, &journal[..15]).is_err());
    assert!(load_removals(&set, Some(&GenerationBitmap::new(64)), &[]).is_err());
}

#[test]
fn the_mark_is_read_from_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pager.reading");
    assert_eq!(read_mark(&path), MarkRead::Missing);
    let mark = ReadingMark::create(&path).unwrap();
    assert_eq!(read_mark(&path), MarkRead::Clear);
    mark.set();
    assert!(mark.is_set());
    assert_eq!(read_mark(&path), MarkRead::Set);
    let journal = dir.path().join("pager.removals");
    assert!(capture_journal_length(&path, &journal).is_err());
    mark.clear();
    assert_eq!(capture_journal_length(&path, &journal).unwrap(), 0);
    std::fs::write(&journal, [0u8; 40]).unwrap();
    assert_eq!(capture_journal_length(&path, &journal).unwrap(), 32);
    std::fs::write(&path, []).unwrap();
    assert_eq!(read_mark(&path), MarkRead::Unreadable);
}

#[test]
fn the_vm_record_names_its_vmm() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pager.vm.json");
    let peer = PeerIdentity {
        pid: 42,
        start_time: 7,
        uid: 1000,
    };
    let record = VmRecord {
        peer,
        regions: vec![RecordedRegion {
            host: 4096,
            size: 8192,
            offset: 0,
        }],
    };
    record.write(&path).unwrap();
    assert_eq!(VmRecord::read(&path, &peer).unwrap(), record);
    let other = PeerIdentity { pid: 43, ..peer };
    assert!(VmRecord::read(&path, &other).is_err());
    assert!(!dir.path().join("pager.vm.tmp").exists());
}
