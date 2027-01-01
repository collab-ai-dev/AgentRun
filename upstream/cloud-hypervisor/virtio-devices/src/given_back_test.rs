// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! What the balloon releases of a huge page leaves the host at once.

use super::*;

const HUGE_PAGE: usize = 2 << 20;
const PART: usize = 16 << 10;

/// The anonymous huge pages of this process, in KiB.
fn huge_kib() -> usize {
    let smaps = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let line = smaps
        .lines()
        .find_map(|line| line.strip_prefix("AnonHugePages:"));
    let kib = line.unwrap().trim().trim_end_matches(" kB");
    kib.parse().unwrap()
}

fn split_pages() -> u64 {
    let vmstat = std::fs::read_to_string("/proc/vmstat").unwrap();
    let line = vmstat
        .lines()
        .find_map(|line| line.strip_prefix("thp_split_page "));
    line.unwrap().parse().unwrap()
}

/// Releases a part of each of eight huge pages: how many of those splits the
/// kernel counted at once. `None` where the host gave no huge page.
fn release_parts() -> Option<usize> {
    let len = 17 * HUGE_PAGE;
    let mapped = GuestMemory::from_ranges(&[(GuestAddress(0), len)]).unwrap();
    let base = mapped.get_host_address(GuestAddress(0)).unwrap();
    // SAFETY: the range is the region's own mapping.
    unsafe { libc::madvise(base.cast(), len, libc::MADV_HUGEPAGE) };
    let before = huge_kib();
    mapped.write_slice(&vec![7; len], GuestAddress(0)).unwrap();
    if huge_kib() < before + 9 * (HUGE_PAGE >> 10) {
        return None;
    }
    let base = base as usize;
    let to_whole = base.next_multiple_of(HUGE_PAGE) - base;
    let mut splits = 0;
    for page in 0..8 {
        let at = GuestAddress((to_whole + page * HUGE_PAGE + PART) as u64);
        let before = split_pages();
        BalloonEpollHandler::release_memory_range(&mapped, at, PART).unwrap();
        splits += usize::from(split_pages() > before);
        let mut bytes = vec![1; PART + 1];
        mapped.read_slice(&mut bytes, at).unwrap();
        assert!(bytes[..PART].iter().all(|byte| *byte == 0));
        assert_eq!(bytes[PART], 7);
    }
    Some(splits)
}

// The choice is the process's: one test holds both.
#[test]
fn test_a_part_given_back_splits_its_huge_page_unless_it_is_left_whole() {
    let split = release_parts();
    crate::given_back::leave_huge_pages();
    let left = release_parts();
    match (split, left) {
        (Some(split), Some(left)) => {
            assert_eq!(split, 8);
            assert!(left < 8, "{left}");
        }
        _ => println!("Skipping: the host gave no huge page"),
    }
}
