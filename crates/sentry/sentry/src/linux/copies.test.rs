use std::os::fd::AsFd;

use agentrun_aspace_sys::copies::ArgSource;

use super::*;

/// Two thread pages over a memory file of their size, as a space's mapping would be.
fn pages() -> PageMapping {
    let fd =
        rustix::fs::memfd_create("pages", rustix::fs::MemfdFlags::CLOEXEC).expect("memfd_create");
    rustix::fs::ftruncate(&fd, THREAD_PAGES_SIZE as u64).expect("ftruncate");
    PageMapping::thread_pages(fd.as_fd()).expect("mapping")
}

/// Writes argument-copy slot `k`: its address, length and offset.
fn write_slot(m: &PageMapping, k: usize, addr: u64, len: u32, off: u32) {
    let slot = offsets::ARG_COPIES + SLOT * k;
    m.word64(slot).expect("slot").store(addr, Ordering::Relaxed);
    m.word32(slot + 8)
        .expect("len")
        .store(len, Ordering::Relaxed);
    m.word32(slot + 12)
        .expect("off")
        .store(off, Ordering::Relaxed);
}

/// Writes the argument copy count.
fn write_count(m: &PageMapping, count: u32) {
    m.word32(offsets::ARG_COPY_COUNT)
        .expect("count")
        .store(count, Ordering::Release);
}

#[test]
fn each_call_has_one_row_and_a_described_number() {
    let mut seen = std::collections::BTreeSet::new();
    for &(nr, first, _) in TABLE {
        assert!(nr < DESCRIBED_CALLS, "call {nr}");
        assert!(seen.insert(nr), "call {nr} twice");
        assert!(first.is_some(), "call {nr} copies nothing");
    }
}

#[test]
fn rows_name_what_the_calls_read() {
    // openat: its path, the second argument.
    assert_eq!(descriptor(257).copies(), [Some(ArgCopy::string(1)), None]);
    // rename: both paths.
    assert_eq!(
        descriptor(82).copies(),
        [Some(ArgCopy::string(0)), Some(ArgCopy::string(1))]
    );
    // select: 128 bytes of the read set and 16 of the timeout.
    let [set, timeout] = descriptor(23).copies();
    assert_eq!(set.and_then(|c| c.kind.fixed_bytes()), Some(128));
    assert_eq!(timeout.and_then(|c| c.kind.fixed_bytes()), Some(16));
    // rt_sigreturn: 512 bytes at the stack pointer.
    let [frame, _] = descriptor(15).copies();
    assert_eq!(frame.map(|c| c.source), Some(ArgSource::Stack));
    assert_eq!(frame.and_then(|c| c.kind.fixed_bytes()), Some(512));
    // connect: as many bytes as its length says.
    assert_eq!(
        descriptor(42).copies()[0].map(|c| c.kind),
        Some(CopyKind::Sized)
    );
    // accept and ioctl read nothing before a wait or through a number: no row.
    assert_eq!(descriptor(43), CopyDescriptor::NONE);
    assert_eq!(descriptor(16), CopyDescriptor::NONE);
    assert_eq!(descriptor(600), CopyDescriptor::NONE);
}

#[test]
fn answered_calls_have_no_row() {
    for nr in [39u64, 186, 24, 202, 0, 1, 8, 5, 17] {
        assert_eq!(descriptor(nr), CopyDescriptor::NONE, "call {nr}");
    }
}

#[test]
fn the_index_holds_the_table_and_nothing_else() {
    let mut listed = std::collections::BTreeMap::new();
    for &(nr, a, b) in TABLE {
        listed.insert(u64::from(nr), CopyDescriptor::new(a, b));
        assert_eq!(
            descriptor(u64::from(nr)),
            CopyDescriptor::new(a, b),
            "call {nr}"
        );
    }
    for nr in 0..u64::from(DESCRIBED_CALLS) {
        if !listed.contains_key(&nr) {
            assert_eq!(descriptor(nr), CopyDescriptor::NONE, "call {nr}");
        }
    }
    assert_eq!(descriptor(u64::from(DESCRIBED_CALLS)), CopyDescriptor::NONE);
    assert_eq!(descriptor(u64::MAX), CopyDescriptor::NONE);
}

#[test]
fn the_kinds_a_lookup_reads_are_the_descriptors() {
    for nr in 0..u64::from(DESCRIBED_CALLS) + 2 {
        let want = descriptor(nr).copies().map(|c| match c.map(|c| c.kind) {
            Some(CopyKind::String) => STRING,
            Some(CopyKind::Fixed { .. } | CopyKind::Sized) => BYTES,
            _ => NO_COPY,
        });
        assert_eq!(serves_of(nr), want, "call {nr}");
    }
}

#[test]
fn the_head_words_are_the_first_words() {
    let m = pages();
    let head = m.head_words::<23>();
    let checked = m.words64::<23>(0).expect("words");
    assert!(std::ptr::eq(head, checked));
}

#[test]
fn word_arrays_are_the_pages_words_checked_once() {
    let m = pages();
    let words = m.words64::<20>(8).expect("words");
    for (i, w) in words.iter().enumerate() {
        assert!(std::ptr::eq(w, m.word64(8 + 8 * i).expect("word")));
    }
    let end = m.len();
    assert!(m.words64::<2>(end - 16).is_some());
    assert!(m.words64::<3>(end - 16).is_none());
    assert!(m.words64::<1>(4).is_none());
    assert!(m.words64::<1>(usize::MAX - 7).is_none());
}

#[test]
fn bytes_go_into_and_out_of_the_page_by_words() {
    let m = pages();
    for len in [0usize, 1, 7, 8, 9, 16, 37] {
        let bytes: Vec<u8> = (0..len).map(|i| i as u8 + 1).collect();
        // Dirty the words first: a store pads its last word with zeros.
        assert!(m.store_bytes(64, &[0xFF; 48]));
        assert!(m.store_bytes(64, &bytes));
        let mut padded = vec![0u8; len.div_ceil(8) * 8];
        assert!(m.load_bytes(64, &mut padded));
        assert_eq!(&padded[..len], &bytes[..]);
        assert!(padded[len..].iter().all(|&b| b == 0), "{len}");
        // A load fills a buffer of any length.
        let mut back = vec![0u8; len];
        assert!(m.load_bytes(64, &mut back));
        assert_eq!(back, bytes);
    }
    let end = m.len();
    // Neither passes the end, nor takes an offset off a word.
    assert!(!m.store_bytes(end - 8, &[1; 9]));
    assert!(m.store_bytes(end - 8, &[1; 8]));
    assert!(!m.store_bytes(64 + 4, &[1; 4]));
    let mut buf = [7u8; 9];
    assert!(!m.load_bytes(end - 8, &mut buf));
    assert!(!m.load_bytes(64 + 4, &mut buf[..4]));
    // A refused load leaves the buffer.
    assert_eq!(buf, [7u8; 9]);
    // A load at exactly the end is refused and leaves its buffer.
    let mut four = [7u8; 4];
    assert!(!m.load_bytes(end, &mut four));
    assert_eq!(four, [7u8; 4]);
    // An append adds exactly `len` bytes after the vector's own; a refused one leaves it.
    assert!(m.store_bytes(128, b"abcdefghijk"));
    let mut out = b"xy".to_vec();
    assert!(m.append_bytes(128, 11, &mut out));
    assert_eq!(out, b"xyabcdefghijk");
    assert!(!m.append_bytes(end - 8, 9, &mut out));
    assert!(!m.append_bytes(128 + 4, 3, &mut out));
    assert!(!m.append_bytes(end, 1, &mut out));
    assert_eq!(out, b"xyabcdefghijk");
    // An append of any length adds exactly its bytes: no zero padding of the last word, nothing
    // for a length of 0.
    let at = DATA_PAGE_OFFSET + 256;
    for len in [0usize, 1, 7, 8, 9, 16, 37] {
        let bytes: Vec<u8> = (1..=len).map(|i| i as u8).collect();
        assert!(m.store_bytes(at, &[0xFF; 48]));
        assert!(m.store_bytes(at, &bytes));
        let mut out = vec![0xAA, 0xBB];
        assert!(m.append_bytes(at, len, &mut out), "{len}");
        assert_eq!(out.len(), 2 + len, "{len}");
        assert_eq!(out[..2], [0xAA, 0xBB], "{len}");
        assert_eq!(out[2..], bytes[..], "{len}");
    }
}

#[test]
fn a_copy_is_read_where_it_lies() {
    let m = pages();
    // The bytes go in by single words, not by the module's own byte store.
    let bytes: Vec<u8> = (0..37u8).collect();
    for (i, &b) in bytes.iter().enumerate() {
        let word = m.word64(DATA_PAGE_OFFSET + 8 * (i / 8)).expect("word");
        let mut le = word.load(Ordering::Relaxed).to_le_bytes();
        le[i % 8] = b;
        word.store(u64::from_le_bytes(le), Ordering::Relaxed);
    }
    // An append keeps what the vector held.
    let mut out = vec![0xAA];
    assert!(append(&m, 0, 37, &mut out));
    assert_eq!(out[0], 0xAA);
    assert_eq!(out[1..], bytes[..]);
    let mut out = Vec::new();
    assert!(append(&m, 16, 21, &mut out));
    assert_eq!(out, bytes[16..]);
    let mut buf = [0u8; 37];
    assert!(read(&m, 0, &mut buf));
    assert_eq!(buf.to_vec(), bytes);
    // A read at a word offset that is not 0.
    let mut word = [0u8; 8];
    assert!(read(&m, 8, &mut word));
    assert_eq!(word[..], bytes[8..16]);
    // At exactly the end of the pages, and across it, is refused; an empty read is taken.
    let past = m.len() - DATA_PAGE_OFFSET;
    let mut out = vec![0xAA];
    assert!(!append(&m, past, 8, &mut out));
    let mut buf = [7u8; 8];
    assert!(!read(&m, past, &mut buf));
    assert!(!read(&m, past - 8, &mut [0u8; 9]));
    assert!(!append(&m, past - 8, 9, &mut out));
    assert_eq!(out, [0xAA]);
    assert_eq!(buf, [7u8; 8]);
    assert!(read(&m, 0, &mut []));
}

#[test]
fn a_lookup_answers_a_processed_slot_of_the_address_and_kind_asked() {
    let m = pages();
    // openat (257): one string copy of argument 1.
    write_slot(&m, 0, 0x5000, 12, 0);
    write_count(&m, 0);
    assert_eq!(lookup(&m, 257, 0x5000, true, 0), None, "count 0");
    write_count(&m, 1);
    assert_eq!(lookup(&m, 257, 0x5000, true, 0), Some((0, 12)));
    // Another address, the other kind, a call with no descriptor, numbers past the table.
    assert_eq!(lookup(&m, 257, 0x5008, true, 0), None);
    assert_eq!(lookup(&m, 257, 0x5000, false, 4), None);
    assert_eq!(lookup(&m, 39, 0x5000, true, 0), None);
    assert_eq!(
        lookup(&m, u64::from(DESCRIBED_CALLS), 0x5000, true, 0),
        None
    );
    assert_eq!(lookup(&m, u64::MAX, 0x5000, true, 0), None);
    // rename (82): two strings; the second slot answers only when processed.
    write_slot(&m, 1, 0x6000, 3, 16);
    write_count(&m, 1);
    assert_eq!(lookup(&m, 82, 0x6000, true, 0), None);
    write_count(&m, 2);
    assert_eq!(lookup(&m, 82, 0x5000, true, 0), Some((0, 12)));
    assert_eq!(lookup(&m, 82, 0x6000, true, 0), Some((16, 3)));
    // A count of 7 reads no third slot.
    write_slot(&m, 2, 0x7000, 3, 32);
    write_count(&m, 7);
    assert_eq!(lookup(&m, 82, 0x7000, true, 0), None);
    assert_eq!(lookup(&m, 82, 0x5000, true, 0), Some((0, 12)));
    assert_eq!(lookup(&m, 82, 0x6000, true, 0), Some((16, 3)));
    // capget (125): 8 bytes of the header; a byte copy shorter than asked is refused.
    write_slot(&m, 0, 0x8000, 8, 0);
    write_count(&m, 1);
    assert_eq!(lookup(&m, 125, 0x8000, false, 8), Some((0, 8)));
    assert_eq!(lookup(&m, 125, 0x8000, false, 9), None);
    assert_eq!(lookup(&m, 125, 0x8000, true, 0), None);
    // Not copied.
    write_slot(&m, 0, 0x8000, NOT_COPIED, 0);
    assert_eq!(lookup(&m, 125, 0x8000, false, 8), None);
    // An offset off a word.
    write_slot(&m, 0, 0x8000, 8, 4);
    assert_eq!(lookup(&m, 125, 0x8000, false, 8), None);
    // A string whose NUL passes the room is refused; bytes of the same length fit.
    write_slot(&m, 0, 0x5000, 48, 2000);
    assert_eq!(lookup(&m, 257, 0x5000, true, 0), None);
    write_slot(&m, 0, 0x9000, 48, 2000);
    assert_eq!(lookup(&m, 42, 0x9000, false, 48), Some((2000, 48)));
    // A huge length and offset.
    write_slot(&m, 0, 0x9000, u32::MAX - 1, u32::MAX);
    assert_eq!(lookup(&m, 42, 0x9000, false, 1), None);
    // A huge length at an offset on a word: only the end check refuses it.
    write_slot(&m, 0, 0x9000, u32::MAX - 1, u32::MAX - 7);
    assert_eq!(lookup(&m, 82, 0x9000, true, 0), None);
    assert_eq!(lookup(&m, 271, 0x9000, false, 0), None);
    // A string whose NUL ends exactly at the room's end is served; one byte longer is refused,
    // while bytes of that length still fit.
    write_count(&m, 1);
    write_slot(&m, 0, 0x1000, 7, (ROOM - 8) as u32);
    assert_eq!(lookup(&m, 82, 0x1000, true, 0), Some((2040, 7)));
    write_slot(&m, 0, 0x1000, 8, (ROOM - 8) as u32);
    assert_eq!(lookup(&m, 82, 0x1000, true, 0), None);
    assert_eq!(lookup(&m, 271, 0x1000, false, 8), Some((2040, 8)));
    // ppoll (271): two byte copies, both slots served.
    write_slot(&m, 0, 0x1000, 5, 0);
    write_slot(&m, 1, 0x2000, 9, 8);
    write_count(&m, 2);
    assert_eq!(lookup(&m, 271, 0x2000, false, 9), Some((8, 9)));
    assert_eq!(lookup(&m, 271, 0x1000, false, 5), Some((0, 5)));
    assert_eq!(lookup(&m, 271, 0x1000, false, 6), None);
    assert_eq!(lookup(&m, 271, 0x1000, true, 0), None);
}
