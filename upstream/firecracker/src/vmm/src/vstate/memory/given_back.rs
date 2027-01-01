// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! Guest memory that a guest gives back really leaves the host.
//!
//! On a host whose transparent huge pages are `always`, a guest's anonymous memory comes in pages
//! of 2 MiB, and what the balloon gives back of one part of such a page frees nothing until the
//! host runs short: the kernel unmaps the part and keeps the page whole. Two cases:
//!
//! - A **booted** guest's memory is anonymous from the start. `MADV_FREE` over a part of a huge
//!   page has the kernel split it at once, and the `MADV_DONTNEED` after it frees the part. A range
//!   of whole huge pages needs no split.
//! - A **restored** guest's memory is a private mapping of the snapshot's file, so what it gives
//!   back is mapped anew, and the new mapping has none of the advice of the one before it. It
//!   takes `MADV_NOHUGEPAGE`, as the file's holes did at the load: the guest's next writes there
//!   take one page each. Neighbouring ranges of one advice are one mapping.
//!
//! `--given-back-huge-pages` leaves both to the host: the process runs one guest, so the choice is
//! the process's, in no snapshot and in no answer.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::logger::warn;

/// A transparent huge page.
const HUGE_PAGE: usize = 2 << 20;

/// Whether the host keeps its huge pages in what the guest gives back.
static LEFT_TO_HOST: AtomicBool = AtomicBool::new(false);
/// Whether a refused advice was logged.
static LOGGED: AtomicBool = AtomicBool::new(false);

/// Leaves the huge pages of what the guest gives back to the host.
pub fn leave_huge_pages() {
    LEFT_TO_HOST.store(true, Ordering::Relaxed);
}

/// Splits the huge pages that `len` bytes at `host` hold a part of, before the caller discards
/// the range. A page that the kernel cannot split now stays whole, as it would without the call.
pub fn split_huge_pages(host: *mut u8, len: usize) {
    let whole = (host as usize).is_multiple_of(HUGE_PAGE) && len.is_multiple_of(HUGE_PAGE);
    if whole || LEFT_TO_HOST.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: the caller names a range of private guest memory that it discards next.
    let _ = unsafe { libc::madvise(host.cast(), len, libc::MADV_FREE) };
}

/// Advises `len` bytes at `host`, just mapped in the place of what the guest gave back. The range
/// is free whether the kernel takes the advice or not.
pub fn advise_mapped_anew(host: *mut u8, len: usize) {
    if LEFT_TO_HOST.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: the caller names a range that it mapped.
    let refused = unsafe { libc::madvise(host.cast(), len, libc::MADV_NOHUGEPAGE) } != 0;
    // A guest gives back thousands of ranges.
    if refused && !LOGGED.swap(true, Ordering::Relaxed) {
        warn!(
            "Memory that the guest gave back takes huge pages again: {}",
            std::io::Error::last_os_error()
        );
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use vm_memory::{Bytes, GuestAddress, GuestMemoryBackend};
    use vmm_sys_util::tempfile::TempFile;

    use super::*;
    use crate::vmm_config::machine_config::HugePageConfig;
    use crate::vstate::memory::test_utils::into_region_ext;
    use crate::vstate::memory::{GuestMemoryExtension, GuestMemoryMmap, anonymous, pieces};

    const PAGE: usize = 4096;
    const BLOCK: usize = 4 * PAGE;

    fn host_address(mem: &GuestMemoryMmap, at: usize) -> usize {
        mem.get_host_address(GuestAddress(at as u64)).unwrap() as usize
    }

    /// The mapping that holds `address`: its range, whether it is advised against huge pages, and
    /// its anonymous huge pages in KiB.
    fn mapping(address: usize) -> (usize, usize, bool, usize) {
        let smaps = std::fs::read_to_string("/proc/self/smaps").unwrap();
        let mut found = None;
        for line in smaps.lines() {
            let mut words = line.split_ascii_whitespace();
            let first = words.next().unwrap_or_default();
            let bounds = first.split_once('-').and_then(|(start, end)| {
                let hex = |text| usize::from_str_radix(text, 16).ok();
                Some((hex(start)?, hex(end)?))
            });
            match (bounds, &mut found) {
                (Some((start, end)), None) if (start..end).contains(&address) => {
                    found = Some((start, end, false, 0));
                }
                (Some(_), Some(found)) => return *found,
                (None, Some(found)) if first == "AnonHugePages:" => {
                    found.3 = words.next().unwrap().parse().unwrap();
                }
                (None, Some(found)) if first == "VmFlags:" => {
                    found.2 = words.any(|flag| flag == "nh");
                }
                _ => {}
            }
        }
        found.unwrap()
    }

    fn split_pages() -> u64 {
        let vmstat = std::fs::read_to_string("/proc/vmstat").unwrap();
        let line = vmstat
            .lines()
            .find_map(|line| line.strip_prefix("thp_split_page "));
        line.unwrap().parse().unwrap()
    }

    /// A restored guest gives back two blocks side by side and one apart.
    fn give_back_mapped_anew() {
        let len = 8 << 20;
        let mut file = TempFile::new().unwrap().into_file();
        file.write_all(&vec![0x5a; len]).unwrap();
        let regions = [(GuestAddress(0), len)];
        let mem = into_region_ext(
            pieces::snapshot_file_in_pieces(file, &regions, false, libc::MADV_NORMAL, None, None)
                .unwrap(),
        );
        let (first, second, apart) = (4 * BLOCK, 5 * BLOCK, 20 * BLOCK);
        for at in [first, second, apart] {
            mem.discard_range(GuestAddress(at as u64), BLOCK).unwrap();
        }
        let left = LEFT_TO_HOST.load(Ordering::Relaxed);
        for at in [first, second, apart] {
            assert_eq!(mapping(host_address(&mem, at)).2, !left, "{at:#x}");
            let mut block = vec![1; BLOCK];
            mem.read_slice(&mut block, GuestAddress(at as u64)).unwrap();
            assert!(block.iter().all(|byte| *byte == 0), "{at:#x}");
        }
        // Neighbours are one mapping.
        let (start, end, ..) = mapping(host_address(&mem, first));
        assert_eq!(start, host_address(&mem, first));
        assert_eq!(end, start + 2 * BLOCK);
        let mut byte = [0];
        let beside = GuestAddress((second + BLOCK) as u64);
        mem.read_slice(&mut byte, beside).unwrap();
        assert_eq!(byte, [0x5a]);
    }

    /// A booted guest gives back a part of each of eight huge pages: how many of those splits the
    /// kernel counted at once. `None` where the host gave no huge page.
    fn give_back_parts() -> Option<usize> {
        let len = 17 * HUGE_PAGE;
        let regions = [(GuestAddress(0), len)];
        let mem = into_region_ext(anonymous(&regions, false, HugePageConfig::Transparent).unwrap());
        mem.write_slice(&vec![7; len], GuestAddress(0)).unwrap();
        let base = host_address(&mem, 0);
        if mapping(base).3 < 9 * (HUGE_PAGE >> 10) {
            return None;
        }
        let to_whole = base.next_multiple_of(HUGE_PAGE) - base;
        let mut splits = 0;
        for page in 0..8 {
            let at = to_whole + page * HUGE_PAGE + BLOCK;
            let before = split_pages();
            mem.discard_range(GuestAddress(at as u64), BLOCK).unwrap();
            splits += usize::from(split_pages() > before);
            let mut bytes = vec![1; BLOCK + 1];
            mem.read_slice(&mut bytes, GuestAddress(at as u64)).unwrap();
            assert!(bytes[..BLOCK].iter().all(|byte| *byte == 0));
            assert_eq!(bytes[BLOCK], 7);
        }
        Some(splits)
    }

    // The choice is the process's, so one test holds every case that reads it.
    #[test]
    fn test_what_a_guest_gives_back_is_freed_unless_it_is_left_to_the_host() {
        give_back_mapped_anew();
        let split = give_back_parts();
        leave_huge_pages();
        give_back_mapped_anew();
        let left = give_back_parts();
        LEFT_TO_HOST.store(false, Ordering::Relaxed);
        match (split, left) {
            (Some(split), Some(left)) => {
                assert_eq!(split, 8);
                assert!(left < 8, "{left}");
            }
            _ => println!("Skipping the splits: the host gave no huge page"),
        }
    }
}
