use std::sync::Arc;

use agentrun_aspace_sys::numbers::Named;

use super::*;

#[test]
fn serials_come_in_blocks_from_one_counter() {
    let counter = AtomicU64::new(1);
    let a = SerialBlock::default();
    let b = SerialBlock::default();
    assert_eq!(a.take(&counter), Some(1));
    assert_eq!(a.take(&counter), Some(2));
    // A second thread's block starts past the first's whole block.
    assert_eq!(b.take(&counter), Some(1 + SERIAL_BLOCK));
    for want in 3..=SERIAL_BLOCK {
        assert_eq!(a.take(&counter), Some(want));
    }
    // The first block is used up: the next comes after the second thread's.
    assert_eq!(a.take(&counter), Some(1 + 2 * SERIAL_BLOCK));
}

#[test]
fn serials_run_out_below_44_bits() {
    let counter = AtomicU64::new(SERIAL_LIMIT - SERIAL_BLOCK);
    let block = SerialBlock::default();
    let first = block.take(&counter);
    assert_eq!(first, Some(SERIAL_LIMIT - SERIAL_BLOCK));
    let mut last = 0;
    for _ in 1..SERIAL_BLOCK {
        last = block.take(&counter).unwrap_or(0);
    }
    assert_eq!(last, SERIAL_LIMIT - 1);
    assert!(last <= MAX_SERIAL);
    // The next block would start at the limit: nothing more, even after the counter moved.
    assert_eq!(block.take(&counter), None);
    assert_eq!(block.take(&counter), None);
    let other = SerialBlock::default();
    assert_eq!(other.take(&counter), None);
}

#[test]
fn a_file_and_a_sink_are_named_with_fresh_serials() {
    let pages = NumberPages::new(HeapPage::new());
    assert_eq!(pages.name_file(3, 40), Naming::Named);
    let Some(Named::File { fd, serial: s1 }) = pages.read(3).map(NumberSlot::named) else {
        panic!("slot 3 names a file");
    };
    assert_eq!(fd, 40);
    assert_eq!(pages.name_sink(3), Naming::Named);
    let Some(Named::Sink { serial: s2 }) = pages.read(3).map(NumberSlot::named) else {
        panic!("slot 3 names a sink");
    };
    assert_ne!(s1, s2);
    assert_eq!(pages.name_file(3, 40), Naming::Named);
    let Some(Named::File { serial: s3, .. }) = pages.read(3).map(NumberSlot::named) else {
        panic!("slot 3 names the file again");
    };
    assert!(s3 != s1 && s3 != s2, "a serial is never used twice");
    pages.clear(3);
    assert_eq!(pages.read(3), Some(NumberSlot::EMPTY));
}

#[test]
fn numbers_and_descriptors_without_a_slot_are_refused() {
    let pages = NumberPages::new(HeapPage::new());
    assert_eq!(pages.name_file(-1, 4), Naming::Refused);
    assert_eq!(pages.name_file(262_144, 4), Naming::Refused);
    assert_eq!(pages.name_sink(262_144), Naming::Refused);
    // A real descriptor whose number plus one is not below the sink value.
    assert_eq!(pages.name_file(0, 0xF_FFFE), Naming::Refused);
    assert_eq!(pages.name_file(0, -1), Naming::Refused);
    assert_eq!(pages.read(0), Some(NumberSlot::EMPTY));
    // A clear of a number with no slot or no page does nothing.
    pages.clear(-5);
    pages.clear(262_144);
    pages.clear(1000);
}

#[test]
fn a_later_page_is_mapped_once_at_its_first_number() {
    let pages = NumberPages::new(HeapPage::new());
    assert_eq!(pages.name_file(511, 9), Naming::Named);
    assert_eq!(pages.name_file(512, 9), Naming::NoPage);
    assert_eq!(pages.mapped(), 1);
    let mut made = Vec::new();
    assert!(pages.more(1000, |k| {
        made.push(k);
        Some(HeapPage::new())
    }));
    assert_eq!(made, [1]);
    // A mapped page maps nothing again; page 0 needs nothing.
    assert!(pages.more(1023, |_| panic!("page 1 is mapped")));
    assert!(pages.more(3, |_| panic!("page 0 is the first")));
    assert_eq!(pages.name_file(1000, 9), Naming::Named);
    assert_eq!(pages.name_file(1024, 9), Naming::NoPage);
    assert!(!pages.more(1024, |_| None), "a failed mapping");
    assert!(!pages.more(262_144, |_| Some(HeapPage::new())));
    assert!(pages.more(262_143, |k| {
        assert_eq!(k, 511);
        Some(HeapPage::new())
    }));
    assert_eq!(pages.name_sink(262_143), Naming::Named);
    assert_eq!(pages.mapped(), 3);
}

#[test]
fn two_threads_that_map_one_page_keep_one() {
    let pages = Arc::new(NumberPages::new(HeapPage::new()));
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let pages = Arc::clone(&pages);
            std::thread::spawn(move || pages.more(600, |_| Some(HeapPage::new())))
        })
        .collect();
    for t in threads {
        assert!(t.join().unwrap_or(false));
    }
    assert_eq!(pages.mapped(), 2);
    assert_eq!(pages.name_file(600, 1), Naming::Named);
    assert!(matches!(
        pages.read(600).map(NumberSlot::named),
        Some(Named::File { fd: 1, .. })
    ));
}

#[test]
fn heap_numbers_end_and_fail_as_told() {
    let n = HeapNumbers::new();
    assert!(!n.ended());
    assert_eq!(n.name_file(700, 3), Naming::NoPage);
    n.fail_more();
    assert!(!n.more(700));
    n.end();
    assert!(n.ended());
}
