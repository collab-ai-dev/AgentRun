use agentrun_artifact_format::GenerationBitmap;

use super::*;

#[test]
fn the_journal_keeps_whole_records() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pager.removals");
    let mut journal = RemovalJournal::open(&path).unwrap();
    journal.append(3..7).unwrap();
    journal.append(100..101).unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes.len(), 32);
    assert_eq!(journal_records(&bytes).unwrap(), vec![3..7, 100..101]);
    bytes.extend_from_slice(&[1, 2, 3]);
    let torn = journal_records(&bytes).unwrap_err();
    assert!(torn.to_string().contains("torn"), "{torn}");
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
