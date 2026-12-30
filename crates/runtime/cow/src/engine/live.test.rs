use std::sync::{Arc, Barrier};

use super::*;

#[test]
fn ownership_changes_keep_holds_and_report_data() {
    let map = LiveMap::new(20);
    assert!(map.try_hold(3..13, Hold::Shared));
    assert!(!map.set(0..10, Ownership::Data));
    assert_eq!(map.get(0), Ownership::Data);
    assert_eq!(map.get(9), Ownership::Data);
    assert_eq!(map.get(10), Ownership::Inherit);
    assert!(map.set(8..12, Ownership::Zero));
    assert!(!map.set(10..11, Ownership::Zero));
    assert_eq!(map.get(8), Ownership::Zero);
    // The holds are intact: an alone hold still conflicts until they are released.
    assert!(!map.try_hold(12..13, Hold::Alone));
    map.release(3..13, Hold::Shared);
    assert!(map.try_hold(3..13, Hold::Alone));
    assert_eq!(map.get(8), Ownership::Zero);
    assert_eq!(map.get(99), Ownership::Inherit);
}

#[test]
fn all_are_and_any_is_look_at_the_range_only() {
    let map = LiveMap::new(40);
    map.set(5..21, Ownership::Zero);
    assert!(map.all_are(5..21, Ownership::Zero));
    assert!(!map.all_are(4..21, Ownership::Zero));
    assert!(!map.all_are(5..22, Ownership::Zero));
    assert!(map.all_are(30..30, Ownership::Data));
    assert!(!map.any_is(0..40, Ownership::Data));
    map.set(23..24, Ownership::Data);
    assert!(map.any_is(16..24, Ownership::Data));
    assert!(!map.any_is(16..23, Ownership::Data));
    assert!(!map.any_is(24..40, Ownership::Data));
}

#[test]
fn holds_are_whole_or_nothing() {
    let map = LiveMap::new(64);
    assert!(map.try_hold(10..12, Hold::Alone));
    // Shared across 0..30 conflicts at block 10 and takes nothing.
    assert!(!map.try_hold(0..30, Hold::Shared));
    assert!(map.try_hold(0..10, Hold::Alone));
    assert!(map.try_hold(12..30, Hold::Alone));
    map.release(0..30, Hold::Alone);
    // Shared holds stack; an alone hold waits for every one of them.
    assert!(map.try_hold(0..64, Hold::Shared));
    assert!(map.try_hold(0..64, Hold::Shared));
    assert!(!map.try_hold(63..64, Hold::Alone));
    map.release(0..64, Hold::Shared);
    assert!(!map.try_hold(63..64, Hold::Alone));
    map.release(0..64, Hold::Shared);
    assert!(map.try_hold(63..64, Hold::Alone));
}

#[test]
fn a_block_counts_at_most_31_shared_holds() {
    let map = LiveMap::new(8);
    for _ in 0..31 {
        assert!(map.try_hold(0..8, Hold::Shared));
    }
    assert!(!map.try_hold(0..8, Hold::Shared));
    map.set(0..8, Ownership::Data);
    for _ in 0..31 {
        map.release(0..8, Hold::Shared);
    }
    assert!(map.try_hold(0..8, Hold::Alone));
    assert!(map.all_are(0..8, Ownership::Data));
}

#[test]
fn pages_and_their_crcs_follow_the_owned_blocks() {
    let size = 2 * MAP_PAGE * 4096 + 4096;
    let layout = DeltaLayout::new(size);
    let map = LiveMap::new(layout.blocks);
    map.set(MAP_PAGE + 7..MAP_PAGE + 9, Ownership::Data);
    map.set(2 * MAP_PAGE..2 * MAP_PAGE + 1, Ownership::Zero);
    assert_eq!(map.owned_pages().collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(map.changed_pages().collect::<Vec<_>>(), vec![1, 2]);
    let mut page = vec![0u8; MAP_PAGE as usize];
    map.page_bytes(1, &mut page);
    assert_eq!(&page[6..10], &[0, 1, 1, 0]);
    map.page_bytes(2, &mut page);
    assert_eq!(page[0], 2);
    assert!(page[1..].iter().all(|b| *b == 0));
    let reference = map.to_map(size).unwrap();
    assert_eq!(map.crc_table(&layout), reference.encode_crc_table());
    map.clear_changed();
    assert_eq!(map.changed_pages().count(), 0);
    assert_eq!(map.owned_pages().count(), 2);
}

#[test]
fn a_page_takes_memory_with_its_first_change_or_hold() {
    let map = LiveMap::new(4 * MAP_PAGE);
    let there = |map: &LiveMap| -> Vec<usize> {
        (0..map.pages.len())
            .filter(|page| map.pages[*page].get().is_some())
            .collect()
    };
    assert_eq!(map.get(5), Ownership::Inherit);
    assert!(map.all_are(0..4 * MAP_PAGE, Ownership::Inherit));
    assert!(!map.any_is(0..4 * MAP_PAGE, Ownership::Data));
    let mut page = vec![1u8; MAP_PAGE as usize];
    map.page_bytes(1, &mut page);
    assert!(page.iter().all(|b| *b == 0));
    // A look at a map takes nothing.
    assert!(there(&map).is_empty());
    map.set(MAP_PAGE + 5..MAP_PAGE + 6, Ownership::Data);
    assert_eq!(there(&map), vec![1]);
    // A hold is no ownership.
    assert!(map.try_hold(3 * MAP_PAGE - 1..3 * MAP_PAGE + 1, Hold::Alone));
    assert_eq!(there(&map), vec![1, 2, 3]);
    map.release(3 * MAP_PAGE - 1..3 * MAP_PAGE + 1, Hold::Alone);
    assert_eq!(map.owned_pages().collect::<Vec<_>>(), vec![1]);
}

#[test]
fn a_run_ends_where_the_ownership_changes_or_the_page_ends() {
    let map = LiveMap::new(3 * MAP_PAGE + 10);
    // A page nothing owns is one step, whatever the limit within it.
    assert_eq!(map.run(7, u64::MAX), (Ownership::Inherit, MAP_PAGE));
    assert_eq!(map.run(7, 100), (Ownership::Inherit, 100));
    let first = MAP_PAGE;
    map.set(first + 5..first + 30, Ownership::Data);
    map.set(first + 30..first + 31, Ownership::Zero);
    let runs = |from: u64, limit: u64| {
        let mut at = from;
        std::iter::from_fn(|| {
            (at < limit).then(|| {
                let (ownership, end) = map.run(at, limit);
                assert!(end > at && end <= limit);
                at = end;
                (ownership, end)
            })
        })
        .collect::<Vec<_>>()
    };
    assert_eq!(
        runs(0, 3 * MAP_PAGE),
        vec![
            (Ownership::Inherit, first),
            (Ownership::Inherit, first + 5),
            (Ownership::Data, first + 30),
            (Ownership::Zero, first + 31),
            (Ownership::Inherit, 2 * MAP_PAGE),
            (Ownership::Inherit, 3 * MAP_PAGE),
        ]
    );
    // Every start and every limit of the neighbourhood agree with a look at each block.
    for start in first..first + 40 {
        for limit in start + 1..first + 41 {
            let (ownership, end) = map.run(start, limit);
            let mut expected = start;
            while expected < limit && map.get(expected) == map.get(start) {
                expected += 1;
            }
            assert_eq!(
                (ownership, end),
                (map.get(start), expected),
                "{start}..{limit}"
            );
        }
    }
    // Holds change no run.
    assert!(map.try_hold(first..first + 12, Hold::Shared));
    assert_eq!(
        map.run(first, 2 * MAP_PAGE),
        (Ownership::Inherit, first + 5)
    );
    assert_eq!(
        map.run(first + 5, 2 * MAP_PAGE),
        (Ownership::Data, first + 30)
    );
}

#[test]
fn concurrent_alone_holds_never_overlap() {
    let map = Arc::new(LiveMap::new(64));
    let inside = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let barrier = Arc::new(Barrier::new(4));
    let threads: Vec<_> = (0..4u64)
        .map(|t| {
            let (map, inside, barrier) = (map.clone(), inside.clone(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                for i in 0..2000u64 {
                    // Overlapping ranges of different lengths, across word boundaries.
                    let start = (t * 3 + i) % 40;
                    let range = start..start + 1 + (i % 17);
                    let hold = if i % 3 == 0 {
                        Hold::Alone
                    } else {
                        Hold::Shared
                    };
                    while !map.try_hold(range.clone(), hold) {
                        std::thread::yield_now();
                    }
                    if hold == Hold::Alone {
                        // Within an alone hold of block 39..40 nothing else holds it.
                        let mark = 1u64 << t;
                        if range.contains(&39) {
                            assert_eq!(inside.fetch_or(mark, Ordering::SeqCst), 0);
                            inside.fetch_and(!mark, Ordering::SeqCst);
                        }
                    }
                    map.set(range.clone(), Ownership::Data);
                    map.release(range, hold);
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    // Every hold is released.
    assert!(map.try_hold(0..64, Hold::Alone));
}
