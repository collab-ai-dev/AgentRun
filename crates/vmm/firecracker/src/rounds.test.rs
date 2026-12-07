use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;

use agentrun_vmm_ir::GuestArch;

use super::*;

fn set(page_size: u64, pages: &[u64]) -> DirtySet {
    let mut slot = DirtySlot::new(0, 0, 2 << 30, 0x7000_0000_0000, page_size).unwrap();
    for page in pages {
        slot.mark(*page).unwrap();
    }
    DirtySet {
        page_size,
        slots: vec![slot],
    }
}

#[test]
fn a_lent_set_is_journaled_by_rename() {
    let dir = tempfile::tempdir().unwrap();
    let lent = LentSet::prepare(dir.path(), None, &[]).unwrap();
    let file = dir.path().join(ROUND_SET_DIR).join(SET_FILE);
    assert!(file.exists());
    let bytes = set(4096, &[1, 2]).encode().unwrap();
    fs::write(&file, &bytes).unwrap();
    assert_eq!(lent.read().unwrap(), set(4096, &[1, 2]));
    let journaled = lent.journal(dir.path(), 7).unwrap();
    assert_eq!(journaled, dir.path().join(JOURNAL_DIR).join("00000007.set"));
    lent.remove().unwrap();
    assert!(LentSet::left_in(dir.path()).is_none());
    assert_eq!(read_journal(dir.path()).unwrap(), vec![journaled.clone()]);
    let rounds = Rounds {
        journal: vec![journaled],
        ..Rounds::default()
    };
    assert_eq!(next_number(&rounds), 8);
}

#[test]
fn a_set_that_does_not_decode_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let lent = LentSet::prepare(dir.path(), None, b"short").unwrap();
    assert!(lent.read().is_err());
    assert!(LentSet::left_in(dir.path()).is_some());
}

#[test]
fn runs_join_adjacent_pages_in_image_order() {
    let layout = MemoryLayout::derive(GuestArch::X86_64, 2048, 0, 4096).unwrap();
    let runs = page_runs(&set(4096, &[1, 2, 5]), &layout).unwrap();
    assert_eq!(
        runs,
        vec![
            PageRun {
                host_address: 0x7000_0000_1000,
                file_offset: 4096,
                len: 8192
            },
            PageRun {
                host_address: 0x7000_0000_5000,
                file_offset: 5 * 4096,
                len: 4096
            },
        ]
    );
}

#[test]
fn a_page_outside_the_layout_refuses_the_set() {
    let layout = MemoryLayout::derive(GuestArch::X86_64, 1024, 0, 4096).unwrap();
    assert!(page_runs(&set(4096, &[(1 << 30) / 4096 + 1]), &layout).is_err());
}

struct FakeMemory {
    pages: HashMap<u64, u8>,
    reads: RefCell<usize>,
}

impl RemoteMemory for FakeMemory {
    fn read(&self, remote: &[(u64, usize)], local: &mut [u8]) -> io::Result<usize> {
        *self.reads.borrow_mut() += 1;
        let mut at = 0;
        for (address, len) in remote {
            for page in 0..(*len / 4096) {
                let byte = *self
                    .pages
                    .get(&(address + (page * 4096) as u64))
                    .ok_or_else(|| io::Error::from_raw_os_error(14))?;
                local[at..at + 4096].fill(byte);
                at += 4096;
            }
        }
        Ok(at)
    }
}

#[test]
fn copies_place_pages_at_their_image_offsets_and_count_faults() {
    let dir = tempfile::tempdir().unwrap();
    let out = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(dir.path().join("m"))
        .unwrap();
    let base = 0x7000_0000_0000u64;
    let memory = FakeMemory {
        pages: HashMap::from([(base + 4096, 0xAA), (base + 8192, 0xBB)]),
        reads: RefCell::new(0),
    };
    let runs = vec![
        PageRun {
            host_address: base + 4096,
            file_offset: 4096,
            len: 8192,
        },
        PageRun {
            host_address: base + 0x9000,
            file_offset: 0x9000,
            len: 4096,
        },
    ];
    let report = copy_runs(&memory, &runs, 4096, &out).unwrap();
    assert_eq!((report.pages, report.unreadable), (2, 1));
    // The page that faulted is in no owned run: it keeps the page beneath.
    assert_eq!(
        report.owned.into_runs(),
        vec![Range {
            start: 4096,
            end: 12288
        }]
    );
    let bytes = fs::read(dir.path().join("m")).unwrap();
    assert_eq!(bytes[4096], 0xAA);
    assert_eq!(bytes[8192], 0xBB);
}

#[test]
fn a_set_of_a_files_extents_marks_its_pages() {
    let layout = MemoryLayout::derive(GuestArch::X86_64, 2048, 0, 4096).unwrap();
    let slots = set(4096, &[]).slots;
    let derived = set_of_extents(4096, &slots, &layout, &[4096..12288, 40960..40961]).unwrap();
    let pages: Vec<u64> = derived.slots[0].written_pages().collect();
    assert_eq!(pages, vec![1, 2, 10]);
    assert_eq!(derived.slots[0].host_address, 0x7000_0000_0000);
}
