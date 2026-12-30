use std::fs::OpenOptions;
use std::os::unix::fs::FileExt;

use agentrun_identity::ObjectDigest;
use bytes::Bytes;

use super::*;

fn object(size: u64) -> ObjectRef {
    ObjectRef::new(ObjectName::Content(ObjectDigest::from_bytes([9; 32])), size)
}

fn object_of(seed: u8, size: u64) -> ObjectRef {
    ObjectRef::new(
        ObjectName::Content(ObjectDigest::from_bytes([seed; 32])),
        size,
    )
}

fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 249) as u8).collect()
}

#[test]
fn a_run_is_written_data_then_records_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let cache = SparseCache::new(dir.path()).unwrap();
    let o = object(10 * CHUNK + 100);
    assert!(
        cache
            .records(&o, 0..11)
            .unwrap()
            .iter()
            .all(|r| !r.is_present())
    );
    let bytes = pattern(3 * CHUNK as usize);
    // A run split across segments at odd places.
    let run = [
        Bytes::copy_from_slice(&bytes[..1000]),
        Bytes::copy_from_slice(&bytes[1000..40_000]),
        Bytes::copy_from_slice(&bytes[40_000..]),
    ];
    cache.write_run(&o, 2, &run).unwrap();
    let records = cache.records(&o, 0..6).unwrap();
    assert_eq!(
        records.iter().map(|r| r.is_present()).collect::<Vec<_>>(),
        vec![false, false, true, true, true, false]
    );
    for (i, record) in records[2..5].iter().enumerate() {
        let start = i * CHUNK as usize;
        record.check(&bytes[start..start + CHUNK as usize]).unwrap();
    }
    let mut back = vec![0u8; 3 * CHUNK as usize];
    cache.read(&o, 2 * CHUNK, &mut back).unwrap();
    assert_eq!(back, bytes);
    // The short last chunk.
    let tail = pattern(100);
    cache
        .write_run(&o, 10, &[Bytes::from(tail.clone())])
        .unwrap();
    let record = cache.records(&o, 10..11).unwrap()[0];
    record.check(&tail).unwrap();
}

#[test]
fn a_self_checked_object_writes_format_checked_records() {
    let dir = tempfile::tempdir().unwrap();
    let cache = SparseCache::new(dir.path()).unwrap();
    let mut o = object(4 * CHUNK);
    o.self_checked = true;
    cache
        .write_run(&o, 0, &[Bytes::from(pattern(2 * CHUNK as usize))])
        .unwrap();
    let records = cache.records(&o, 0..2).unwrap();
    assert!(records.iter().all(|r| *r == ChunkRecord::FormatChecked));
}

#[test]
fn clearing_records_makes_chunks_absent() {
    let dir = tempfile::tempdir().unwrap();
    let cache = SparseCache::new(dir.path()).unwrap();
    let o = object(4 * CHUNK);
    cache
        .write_run(&o, 0, &[Bytes::from(pattern(4 * CHUNK as usize))])
        .unwrap();
    cache.clear(&o, 1..3).unwrap();
    let present: Vec<_> = cache
        .records(&o, 0..4)
        .unwrap()
        .iter()
        .map(|r| r.is_present())
        .collect();
    assert_eq!(present, vec![true, false, false, true]);
}

#[test]
fn corrupt_data_fails_its_record() {
    let dir = tempfile::tempdir().unwrap();
    let cache = SparseCache::new(dir.path()).unwrap();
    let o = object(2 * CHUNK);
    let bytes = pattern(2 * CHUNK as usize);
    cache
        .write_run(&o, 0, &[Bytes::from(bytes.clone())])
        .unwrap();
    let data = OpenOptions::new()
        .write(true)
        .open(cache.entry_dir(&o.name).join("data"))
        .unwrap();
    data.write_all_at(&[bytes[CHUNK as usize + 7] ^ 0xff], CHUNK + 7)
        .unwrap();
    let records = cache.records(&o, 0..2).unwrap();
    let mut chunk = vec![0u8; CHUNK as usize];
    cache.read(&o, CHUNK, &mut chunk).unwrap();
    assert!(records[1].check(&chunk).is_err());
    cache.read(&o, 0, &mut chunk).unwrap();
    assert!(records[0].check(&chunk).is_ok());
}

#[test]
fn an_absent_entry_is_remembered_and_a_write_makes_it() {
    let dir = tempfile::tempdir().unwrap();
    let cache = SparseCache::new(dir.path()).unwrap();
    let o = object(CHUNK);
    assert!(!cache.records(&o, 0..1).unwrap()[0].is_present());
    assert!(!cache.entry_dir(&o.name).exists(), "a read makes no entry");
    let mut buf = [0u8; 4];
    assert!(cache.read(&o, 0, &mut buf).is_err());
    cache
        .write_run(&o, 0, &[Bytes::from(pattern(CHUNK as usize))])
        .unwrap();
    assert!(cache.records(&o, 0..1).unwrap()[0].is_present());
}

#[test]
fn records_read_now_answer_an_entry_found_absent_and_decline_one_never_looked_at() {
    let dir = crate::nowait::nowait_tempdir();
    let cache = SparseCache::new(dir.path()).unwrap();
    let o = object(4 * CHUNK);
    assert_eq!(
        cache.records_now(&o, 0..4).unwrap(),
        None,
        "never looked at"
    );
    assert!(!cache.records(&o, 0..4).unwrap()[0].is_present());
    // Found absent a moment ago: every chunk absent, with no file touched.
    assert_eq!(
        cache.records_now(&o, 1..3).unwrap(),
        Some(vec![ChunkRecord::Absent; 2])
    );
    std::thread::sleep(ABSENT_MEMORY);
    assert_eq!(
        cache.records_now(&o, 1..3).unwrap(),
        None,
        "the absence aged out"
    );
    cache
        .write_run(&o, 0, &[Bytes::from(pattern(CHUNK as usize))])
        .unwrap();
    let records = cache.records_now(&o, 0..2).unwrap().unwrap();
    assert!(records[0].is_present() && !records[1].is_present());
}

#[test]
fn eviction_takes_only_entries_no_one_holds_and_leaves_no_half_entry() {
    let dir = tempfile::tempdir().unwrap();
    let cache = SparseCache::new(dir.path()).unwrap();
    let o = object(CHUNK);
    cache
        .write_run(&o, 0, &[Bytes::from(pattern(CHUNK as usize))])
        .unwrap();
    // This process holds it open: no eviction.
    assert!(!cache.evict(&o.name).unwrap());
    // Another process (another cache over the same directory) holds a shared lock.
    let other = SparseCache::new(dir.path()).unwrap();
    assert!(other.records(&o, 0..1).unwrap()[0].is_present());
    cache.close(&o.name);
    assert!(
        !cache.evict(&o.name).unwrap(),
        "the other holder's lock stops it"
    );
    other.close(&o.name);
    assert!(cache.evict(&o.name).unwrap());
    assert!(!cache.entry_dir(&o.name).exists());
    assert_eq!(
        cache
            .counters()
            .evicted
            .load(std::sync::atomic::Ordering::Relaxed),
        1
    );
    assert!(!cache.evict(&o.name).unwrap());
    // After the absent memory, the entry reads as absent.
    std::thread::sleep(ABSENT_MEMORY);
    assert!(!cache.records(&o, 0..1).unwrap()[0].is_present());
}

#[test]
fn an_entry_held_exclusively_is_a_miss_not_a_wait() {
    let dir = tempfile::tempdir().unwrap();
    let cache = SparseCache::new(dir.path()).unwrap();
    let o = object(CHUNK);
    cache
        .write_run(&o, 0, &[Bytes::from(pattern(CHUNK as usize))])
        .unwrap();
    cache.close(&o.name);
    let lock = std::fs::File::open(cache.entry_dir(&o.name).join("lock")).unwrap();
    lock.lock().unwrap();
    let records = cache.records(&o, 0..1).unwrap();
    assert!(!records[0].is_present());
    assert_eq!(
        cache
            .counters()
            .held_exclusively
            .load(std::sync::atomic::Ordering::Relaxed),
        1
    );
    lock.unlock().unwrap();
}

#[test]
fn leftover_tombstones_are_swept_at_start() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".evicting-x-1/inner")).unwrap();
    std::fs::create_dir_all(dir.path().join("sha256:keep")).unwrap();
    SparseCache::new(dir.path()).unwrap();
    assert!(!dir.path().join(".evicting-x-1").exists());
    assert!(dir.path().join("sha256:keep").exists());
}

#[test]
fn records_of_a_run_split_at_chunk_bounds_match_whole_chunks() {
    let o = object(3 * CHUNK);
    let bytes = pattern(2 * CHUNK as usize + 5);
    let whole = run_records(&o, &[Bytes::from(bytes.clone())]);
    let split = run_records(
        &o,
        &[
            Bytes::copy_from_slice(&bytes[..3]),
            Bytes::copy_from_slice(&bytes[3..CHUNK as usize + 1]),
            Bytes::copy_from_slice(&bytes[CHUNK as usize + 1..]),
        ],
    );
    assert_eq!(whole, split);
    assert_eq!(whole.len(), 3 * 8);
}

/// An entry stays open while a reader holds it; the last reader to let it go closes it, and an
/// evictor may take it then.
#[test]
fn the_last_holder_to_let_an_entry_go_closes_it() {
    let dir = tempfile::tempdir().unwrap();
    let cache = SparseCache::new(dir.path()).unwrap();
    let o = object(CHUNK);
    cache.hold(&o.name);
    cache.hold(&o.name);
    cache
        .write_run(&o, 0, &[Bytes::from(pattern(CHUNK as usize))])
        .unwrap();
    cache.let_go(&o.name);
    assert!(!cache.evict(&o.name).unwrap(), "one reader still holds it");
    cache.let_go(&o.name);
    assert!(cache.evict(&o.name).unwrap());
    // A reader that lets go of an entry it never held changes nothing.
    cache.let_go(&o.name);
}

/// An entry whose object the node keeps whole goes under its readers; one that another process
/// reads stays until that one lets it go.
#[test]
fn a_superseded_entry_goes_though_readers_hold_it() {
    let dir = tempfile::tempdir().unwrap();
    let cache = SparseCache::new(dir.path()).unwrap();
    let o = object_of(9, 2 * CHUNK);
    cache.hold(&o.name);
    let run = [Bytes::from(pattern(2 * CHUNK as usize))];
    cache.write_run(&o, 0, &run).unwrap();
    let other = SparseCache::new(dir.path()).unwrap();
    assert!(other.records(&o, 0..1).unwrap()[0].is_present());
    assert!(!cache.supersede(&o.name).unwrap());
    // Held elsewhere, it reads on here too.
    assert!(cache.records(&o, 1..2).unwrap()[0].is_present());
    other.close(&o.name);
    assert!(cache.supersede(&o.name).unwrap());
    assert!(!cache.entry_dir(&o.name).exists());
    // To the reader that holds it every chunk is a miss, and no read fails.
    assert!(!cache.records(&o, 0..1).unwrap()[0].is_present());
    assert!(cache.supersede(&o.name).unwrap());
    // What a run in flight still writes starts a new entry.
    cache.write_run(&o, 0, &run).unwrap();
    assert!(cache.records(&o, 0..1).unwrap()[0].is_present());
    cache.let_go(&o.name);
    assert!(cache.evict(&o.name).unwrap());
}

/// The guard's pass evicts the least recently used entries first, until it freed what it was
/// asked, and leaves an entry a reader holds however old.
#[test]
fn the_oldest_entries_no_reader_holds_are_evicted_until_enough_is_freed() {
    let dir = tempfile::tempdir().unwrap();
    let cache = SparseCache::new(dir.path()).unwrap();
    let objects: Vec<ObjectRef> = (1..=4).map(|seed| object_of(seed, CHUNK)).collect();
    for (age, o) in objects.iter().enumerate() {
        cache
            .write_run(o, 0, &[Bytes::from(pattern(CHUNK as usize))])
            .unwrap();
        cache.close(&o.name);
        let stamp = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000 + age as u64);
        std::fs::File::open(cache.entry_dir(&o.name).join("lock"))
            .unwrap()
            .set_modified(stamp)
            .unwrap();
    }
    // The oldest is held by a reader of another process (its open stamped it: stamp it oldest).
    let other = SparseCache::new(dir.path()).unwrap();
    assert!(other.records(&objects[0], 0..1).unwrap()[0].is_present());
    std::fs::File::open(cache.entry_dir(&objects[0].name).join("lock"))
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000))
        .unwrap();
    std::fs::create_dir_all(dir.path().join(".evicting-left-1")).unwrap();
    let report = evict_oldest(dir.path(), 1).unwrap();
    assert_eq!(report.in_use, 1);
    // The tombstone, then the oldest entry no reader holds.
    assert_eq!(report.evicted, 2);
    assert!(report.evicted_bytes >= CHUNK);
    assert!(cache.entry_dir(&objects[0].name).exists());
    assert!(!cache.entry_dir(&objects[1].name).exists());
    assert!(cache.entry_dir(&objects[2].name).exists());
    let report = evict_oldest(dir.path(), u64::MAX).unwrap();
    assert_eq!((report.evicted, report.in_use), (2, 1));
    assert!(cache.entry_dir(&objects[0].name).exists());
    assert_eq!(
        evict_oldest(&dir.path().join("absent"), 1).unwrap(),
        EvictionReport::default()
    );
}

fn self_checked(seed: u8, size: u64) -> ObjectRef {
    ObjectRef {
        self_checked: true,
        ..object_of(seed, size)
    }
}

#[test]
fn a_self_checked_run_written_is_known_present_and_a_checked_one_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let cache = SparseCache::new(dir.path()).unwrap();
    let o = self_checked(40, 8 * CHUNK);
    assert!(!cache.known_present(&o, 0..1));
    let run = [Bytes::from(pattern(3 * CHUNK as usize))];
    cache.write_run(&o, 1, &run).unwrap();
    assert!(cache.known_present(&o, 1..4));
    assert!(!cache.known_present(&o, 0..4));
    assert!(!cache.known_present(&o, 3..5));

    let checked = object_of(41, 8 * CHUNK);
    cache.write_run(&checked, 1, &run).unwrap();
    assert!(!cache.known_present(&checked, 1..4));
}

#[test]
fn records_read_mark_a_self_checked_entrys_chunks_present() {
    let dir = tempfile::tempdir().unwrap();
    let o = self_checked(42, 8 * CHUNK);
    {
        let cache = SparseCache::new(dir.path()).unwrap();
        cache
            .write_run(&o, 2, &[Bytes::from(pattern(2 * CHUNK as usize))])
            .unwrap();
    }
    // A new process: nothing is known until the records are read.
    let cache = SparseCache::new(dir.path()).unwrap();
    assert!(!cache.known_present(&o, 2..4));
    let records = cache.records(&o, 0..8).unwrap();
    assert!(records[2].is_present() && records[3].is_present());
    assert!(cache.known_present(&o, 2..4));
    assert!(!cache.known_present(&o, 1..4));
}

#[test]
fn a_cleared_span_is_no_longer_known_present_before_its_records_clear() {
    let dir = tempfile::tempdir().unwrap();
    let cache = SparseCache::new(dir.path()).unwrap();
    let o = self_checked(43, 8 * CHUNK);
    cache
        .write_run(&o, 0, &[Bytes::from(pattern(4 * CHUNK as usize))])
        .unwrap();
    // A reader took chunks 0..4 as present; a clear of chunk 2 lands before its read.
    assert!(cache.known_present(&o, 0..4));
    cache.clear(&o, 2..3).unwrap();
    assert!(!cache.known_present(&o, 0..4), "the reader declines");
    assert!(cache.known_present(&o, 0..2));
    assert!(!cache.records(&o, 2..3).unwrap()[0].is_present());
    // A closed entry is known nothing about.
    cache.close(&o.name);
    assert!(!cache.known_present(&o, 0..2));
}

#[test]
fn a_whole_entry_is_copied_and_each_chunk_of_the_copy_checked() {
    let dir = tempfile::tempdir().unwrap();
    let cache = SparseCache::new(dir.path()).unwrap();
    let size = 5 * CHUNK + 777;
    let o = object(size);
    let bytes = pattern(size as usize);
    let to = tempfile::tempfile().unwrap();
    // An entry that lacks a chunk is not copied.
    cache
        .write_run(
            &o,
            0,
            &[Bytes::copy_from_slice(&bytes[..3 * CHUNK as usize])],
        )
        .unwrap();
    assert_eq!(cache.copy_whole(&o, &to).unwrap(), WholeCopy::NotWhole);
    assert_eq!(to.metadata().unwrap().len(), 0, "nothing was written");
    cache
        .write_run(
            &o,
            3,
            &[Bytes::copy_from_slice(&bytes[3 * CHUNK as usize..])],
        )
        .unwrap();
    assert_eq!(cache.copy_whole(&o, &to).unwrap(), WholeCopy::Copied);
    let mut copied = vec![0u8; size as usize];
    to.read_exact_at(&mut copied, 0).unwrap();
    assert_eq!(copied, bytes);
    // A byte of chunks 1 and 4 turned in the entry fails both chunks of the copy, every one
    // found by the one check.
    let data = OpenOptions::new()
        .write(true)
        .open(cache.entry_dir(&o.name).join("data"))
        .unwrap();
    for chunk in [1, 4] {
        data.write_all_at(&[bytes[(chunk * CHUNK) as usize] ^ 0xff], chunk * CHUNK)
            .unwrap();
    }
    assert_eq!(
        cache.copy_whole(&o, &to).unwrap(),
        WholeCopy::Failed { chunks: vec![1, 4] }
    );
    // A self-checked object's copy is not checked by the cache: its format checks it.
    let s = self_checked(3, 2 * CHUNK);
    cache
        .write_run(&s, 0, &[Bytes::from(vec![5u8; 2 * CHUNK as usize])])
        .unwrap();
    assert_eq!(cache.copy_whole(&s, &to).unwrap(), WholeCopy::Copied);
}

#[test]
fn writers_of_one_entry_take_turns_and_every_byte_lands() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Arc::new(SparseCache::new(dir.path()).unwrap());
    let chunks_each = (2 * WRITE_PIECE as u64).div_ceil(CHUNK) + 3;
    let o = object(4 * chunks_each * CHUNK);
    let bytes = pattern(o.size as usize);
    std::thread::scope(|scope| {
        for writer in 0..4u64 {
            let (cache, bytes) = (Arc::clone(&cache), &bytes);
            scope.spawn(move || {
                let first = writer * chunks_each;
                let span = (first * CHUNK) as usize..((first + chunks_each) * CHUNK) as usize;
                cache
                    .write_run(&o, first, &[Bytes::copy_from_slice(&bytes[span])])
                    .unwrap();
            });
        }
    });
    let mut back = vec![0u8; o.size as usize];
    cache.read(&o, 0, &mut back).unwrap();
    assert_eq!(back, bytes);
    let records = cache.records(&o, 0..4 * chunks_each).unwrap();
    assert!(records.iter().all(ChunkRecord::is_present));
}

#[test]
fn presence_spans_words() {
    let known = Presence::new(200);
    assert_eq!(known.0.len(), 4);
    // An empty range is never all present.
    assert!(!known.all(&(10..10)));
    // A range that crosses two word boundaries is set exactly.
    known.set(&(60..130));
    assert!(known.all(&(60..130)));
    assert!(known.all(&(64..128)));
    assert!(!known.all(&(59..130)));
    assert!(!known.all(&(60..131)));
    assert_eq!(known.0[0].load(Ordering::Relaxed), 0xf << 60);
    assert_eq!(known.0[1].load(Ordering::Relaxed), u64::MAX);
    assert_eq!(known.0[2].load(Ordering::Relaxed), 0b11);
    // And cleared exactly: a middle span, then its edges stay.
    known.clear(&(63..65));
    assert!(!known.all(&(60..130)));
    assert!(known.all(&(60..63)));
    assert!(known.all(&(65..130)));
    assert!(!known.all(&(63..64)));
    // Bits past what was set stay unknown, and a word past the object is never present.
    known.set(&(190..200));
    assert!(known.all(&(190..200)));
    assert!(!known.all(&(190..201)));
    known.set(&(256..300));
    assert!(!known.all(&(256..257)));
    // A whole word at once.
    known.clear(&(64..128));
    assert_eq!(known.0[1].load(Ordering::Relaxed), 0);
}
