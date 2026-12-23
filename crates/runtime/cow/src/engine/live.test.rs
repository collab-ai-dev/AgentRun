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
fn a_map_loads_from_an_ownership_map() {
    let mut map = OwnershipMap::new(100 * 4096).unwrap();
    map.set(3, Ownership::Data).unwrap();
    map.set(99, Ownership::Zero).unwrap();
    let live = LiveMap::from_map(&map);
    assert_eq!(live.get(3), Ownership::Data);
    assert_eq!(live.get(99), Ownership::Zero);
    assert_eq!(live.get(4), Ownership::Inherit);
    assert_eq!(live.changed_pages().collect::<Vec<_>>(), vec![0]);
    assert_eq!(live.to_map(100 * 4096).unwrap(), map);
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

/// The resident KiB of the pages `words` lies on. Linux only: it reads `/proc/self/pagemap`, a
/// word a page. The mapping's own count in `smaps` would add its neighbours': the kernel joins
/// adjacent anonymous mappings into one, whoever allocated them.
#[cfg(target_os = "linux")]
fn resident_kib_of(words: &[AtomicU64]) -> usize {
    use std::os::unix::fs::FileExt;
    const PRESENT: u64 = 1 << 63;
    let page = rustix::param::page_size();
    let range = words.as_ptr_range();
    let (first, end) = (
        range.start as usize / page,
        (range.end as usize).div_ceil(page),
    );
    let mut entries = vec![0u8; (end - first) * 8];
    std::fs::File::open("/proc/self/pagemap")
        .unwrap()
        .read_exact_at(&mut entries, first as u64 * 8)
        .unwrap();
    let present = entries
        .chunks_exact(8)
        .filter(|entry| u64::from_ne_bytes((*entry).try_into().unwrap()) & PRESENT != 0)
        .count();
    present * page / 1024
}

/// A drive costs no memory for blocks no one touched: the live map of a 256 GiB disk (64 MiB,
/// one byte a block) stays unresident until its blocks change. Linux only: it reads the
/// residency of the map's own pages.
#[cfg(target_os = "linux")]
#[test]
fn an_untouched_live_map_costs_no_resident_memory() {
    let blocks = (256u64 << 30) / 4096;
    let map = LiveMap::new(blocks);
    // Resident memory beside the maps is not theirs. An allocation this large is a mapping of its
    // own, which the kernel often places beside the last one and joins with it.
    let mut neighbour = vec![0u8; 40 << 20];
    neighbour[..4 << 20].fill(1);
    neighbour[36 << 20..].fill(1);
    let empty = OwnershipMap::new(256 << 30).unwrap();
    let opened = LiveMap::from_map(&empty);
    for live in [&map, &opened] {
        let resident = resident_kib_of(&live.words);
        // At most one transparent huge page, which the allocator's own header faults in.
        assert!(
            resident <= 2048 + 64,
            "a map of 64 MiB holds {resident} KiB resident"
        );
    }
    drop(std::hint::black_box(neighbour));
    // What the blocks changed is counted: a byte a block.
    map.set(0..4 << 20, Ownership::Data);
    assert!(resident_kib_of(&map.words) >= 4 << 10);
    assert_eq!(map.get(5), Ownership::Data);
    assert_eq!(opened.get(blocks - 1), Ownership::Inherit);
}
