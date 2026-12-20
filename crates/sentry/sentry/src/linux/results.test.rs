use std::os::fd::AsFd;

use super::*;

/// Two thread pages over a memory file of their size, as a space's mapping would be.
fn pages() -> PageMapping {
    let fd =
        rustix::fs::memfd_create("pages", rustix::fs::MemfdFlags::CLOEXEC).expect("memfd_create");
    rustix::fs::ftruncate(&fd, THREAD_PAGES_SIZE as u64).expect("ftruncate");
    PageMapping::thread_pages(fd.as_fd()).expect("mapping")
}

/// `defer` on pages no enter or other thread touches.
#[allow(unsafe_code)]
fn keep(m: &PageMapping, p: &mut Pending, serial: u64, addr: u64, bytes: &[u8]) -> bool {
    // SAFETY: the test's own pages, which no other thread and no enter touch.
    unsafe { defer(m, p, serial, addr, bytes) }
}

#[test]
fn results_take_four_slots_and_2048_bytes_of_one_space() {
    let mut p = Pending::NONE;
    assert_eq!(place(&p, 7, 0), None);
    assert_eq!(place(&p, 7, 13), Some(2048));
    p = Pending {
        count: 1,
        used: 16,
        serial: 7,
    };
    assert_eq!(place(&p, 7, 8), Some(2064));
    // Another space's results wait: nothing of this one joins them.
    assert_eq!(place(&p, 8, 8), None);
    assert_eq!(place(&p, 7, 2032), Some(2064));
    assert_eq!(place(&p, 7, 2033), None);
    p.count = 4;
    assert_eq!(place(&p, 7, 8), None);
}

#[test]
fn results_kept_are_the_results_that_wait() {
    let m = pages();
    // Bytes past a result's end keep their old value.
    assert!(m.store_bytes(DATA_PAGE_OFFSET + RESULT_COPY_START, &[0xEE; 64]));
    let mut p = Pending::NONE;
    let results: [(u64, Vec<u8>); 4] = [
        (0x1000, (0..13).collect()),
        (0x2000, (0..144).map(|i| i as u8).collect()),
        (0x3000, vec![9]),
        (0x4000, (1..=8).collect()),
    ];
    // The count rises with each kept result; each takes its length rounded up to 8.
    let totals = [16, 160, 168, 176];
    for (k, (addr, bytes)) in results.iter().enumerate() {
        assert!(keep(&m, &mut p, 7, *addr, bytes));
        assert_eq!(
            p,
            Pending {
                count: k as u32 + 1,
                used: totals[k],
                serial: 7
            },
            "keep {k}"
        );
        let count = m
            .word32(offsets::RESULT_COPY_COUNT)
            .expect("count")
            .load(Ordering::Acquire);
        assert_eq!(count, k as u32 + 1, "keep {k}");
    }
    assert_eq!(
        p,
        Pending {
            count: 4,
            used: 16 + 144 + 8 + 8,
            serial: 7
        }
    );
    assert_eq!(waiting(&m, &p).expect("waiting"), results.to_vec());
    let mut word = [0u8; 8];
    assert!(m.load_bytes(DATA_PAGE_OFFSET + RESULT_COPY_START + 8, &mut word));
    assert_eq!(word[..5], [8, 9, 10, 11, 12]);
    assert_eq!(word[5..], [0xEE; 3]);
    // A full room reads back: an empty result, another space's and one past what is left are
    // refused.
    let mut f = Pending::NONE;
    assert!(!keep(&m, &mut f, 7, 0x5000, &[]));
    assert!(keep(&m, &mut f, 7, 0x5000, &[1; 2040]));
    assert!(!keep(&m, &mut f, 8, 0x6000, &[2; 8]));
    // 9 bytes need 16, and only 8 are left.
    assert!(!keep(&m, &mut f, 7, 0x6000, &[2; 9]));
    assert!(keep(&m, &mut f, 7, 0x6000, &[2; 8]));
    assert_eq!((f.count, f.used), (2, 2048));
    assert_eq!(
        waiting(&m, &f).expect("waiting"),
        [(0x5000, vec![1; 2040]), (0x6000, vec![2; 8])]
    );
    // A fifth result, an empty one, another space's and one past the room are refused.
    assert!(!keep(&m, &mut p, 7, 0x5000, &[1]));
    let mut q = Pending::NONE;
    assert!(!keep(&m, &mut q, 7, 0x5000, &[]));
    assert!(keep(&m, &mut q, 7, 0x5000, &[1]));
    assert!(!keep(&m, &mut q, 8, 0x6000, &[1]));
    assert!(!keep(&m, &mut q, 7, 0x6000, &[0; 2041]));
    // 2,040 + 8 bytes fill the room exactly.
    assert!(keep(&m, &mut q, 7, 0x6000, &[0; 2040]));
    assert_eq!(q.used, 2048);
    assert!(!keep(&m, &mut q, 7, 0x7000, &[1]));
    clear(&m, &mut q);
    assert_eq!(q, Pending::NONE);
    let count = m
        .word32(offsets::RESULT_COPY_COUNT)
        .expect("count")
        .load(Ordering::Acquire);
    assert_eq!(count, 0);
}
