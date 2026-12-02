// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A pagemap's private ranges from `PAGEMAP_SCAN`, and a pagemap a manager
//! lent.
//!
//! Reading the pagemap costs one 8-byte entry a guest page; `PAGEMAP_SCAN`
//! (Linux 6.7) answers the ranges of the categories asked in one call per
//! batch, and tells the shared zero page from a written page. A kernel
//! without it answers `EINVAL` or `ENOTTY`, and the reader reads entries as
//! upstream does. Found ranges join over gaps of at most 8 pages, and over
//! none when the memory is chained from a device whose pages the gap would
//! fault in from afar.
//!
//! A VMM confined before it ran cannot open its own `/proc/<pid>/pagemap`;
//! its manager opens it with `CAP_SYS_ADMIN` lowered (so it shows no page
//! frame number) and lends it. The VMM checks the descriptor is its own on the
//! VMM thread: a fresh anonymous page reads neither present nor swapped, and
//! present once written.

use std::fs::File;
use std::io;
use std::ops::Range;
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileExt;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{MERGE_GAP_PAGES, PageMap};

pub(crate) const PAGEMAP_SCAN: u64 = 0xC060_6610; // _IOWR('f', 16, struct pm_scan_arg)
const PAGE_IS_FILE: u64 = 1 << 2;
const PAGE_IS_PRESENT: u64 = 1 << 3;
const PAGE_IS_SWAPPED: u64 = 1 << 4;
const PAGE_IS_PFNZERO: u64 = 1 << 5;
const PRESENT: u64 = 1 << 63;
const SWAPPED: u64 = 1 << 62;
/// Regions a call answers at most.
const BATCH: usize = 4096;

static CHAINED: AtomicBool = AtomicBool::new(false);

/// The guest's memory is chained from a device: found ranges join no gap.
pub(crate) fn set_chained(chained: bool) {
    CHAINED.store(chained, Ordering::SeqCst);
}

/// The largest gap of pages two found ranges join over.
pub(super) fn merge_gap() -> u64 {
    if CHAINED.load(Ordering::SeqCst) {
        0
    } else {
        MERGE_GAP_PAGES
    }
}

#[repr(C)]
#[derive(Default)]
struct ScanArg {
    size: u64,
    flags: u64,
    start: u64,
    end: u64,
    walk_end: u64,
    vec: u64,
    vec_len: u64,
    max_pages: u64,
    category_inverted: u64,
    category_mask: u64,
    category_anyof_mask: u64,
    return_mask: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PageRegion {
    start: u64,
    end: u64,
    categories: u64,
}

/// What a scan finds: the pages a private mapping of a file no longer reads
/// from it, or the pages of anonymous memory other than the zero page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Find {
    Private,
    NotZero,
}

/// The ranges of `[addr, addr + len)` that `find` finds, relative to `addr`,
/// joined over small gaps; none where the kernel has no `PAGEMAP_SCAN`.
pub(crate) fn scan(
    file: &File,
    addr: u64,
    len: u64,
    find: Find,
    page: u64,
) -> io::Result<Option<Vec<Range<u64>>>> {
    let not = match find {
        Find::Private => PAGE_IS_FILE,
        Find::NotZero => PAGE_IS_FILE | PAGE_IS_PFNZERO,
    };
    let mut regions = vec![PageRegion::default(); BATCH];
    let mut ranges: Vec<Range<u64>> = Vec::new();
    let gap = merge_gap() * page;
    let end = addr + len;
    let mut at = addr;
    while at < end {
        let mut arg = ScanArg {
            size: size_of::<ScanArg>() as u64,
            start: at,
            end,
            vec: regions.as_mut_ptr() as u64,
            vec_len: BATCH as u64,
            category_inverted: not,
            category_mask: not,
            category_anyof_mask: PAGE_IS_PRESENT | PAGE_IS_SWAPPED,
            return_mask: PAGE_IS_PRESENT | PAGE_IS_SWAPPED,
            ..Default::default()
        };
        // SAFETY: the argument names a vector of BATCH regions this frame
        // owns, which the kernel fills; the descriptor is a live pagemap.
        let ret = unsafe { libc::ioctl(file.as_raw_fd(), PAGEMAP_SCAN as _, &mut arg) };
        if ret < 0 {
            let e = io::Error::last_os_error();
            return match e.raw_os_error() {
                Some(libc::EINVAL | libc::ENOTTY) if ranges.is_empty() && at == addr => Ok(None),
                _ => Err(e),
            };
        }
        for region in &regions[..ret as usize] {
            let found = region.start - addr..region.end - addr;
            match ranges.last_mut() {
                Some(last) if found.start - last.end <= gap => last.end = found.end,
                _ => ranges.push(found),
            }
        }
        if arg.walk_end <= at {
            return Err(io::Error::other("PAGEMAP_SCAN made no progress"));
        }
        at = arg.walk_end;
    }
    Ok(Some(ranges))
}

impl PageMap {
    /// A pagemap a manager lent.
    pub(crate) fn lent(file: File) -> Self {
        PageMap { file }
    }

    fn entry(&self, addr: u64, page: u64) -> io::Result<u64> {
        let mut entry = [0u8; 8];
        self.file.read_exact_at(&mut entry, addr / page * 8)?;
        Ok(u64::from_ne_bytes(entry))
    }

    /// Checks a lent pagemap is this process's: a fresh anonymous page reads
    /// neither present nor swapped, and present once written.
    pub(crate) fn check_own(&self, page: u64) -> io::Result<()> {
        // SAFETY: a fresh private anonymous page of this frame's own; it is
        // unmapped before the function returns.
        let addr = unsafe {
            libc::mmap(
                ptr::null_mut(),
                page as usize,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        if addr == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let result = (|| {
            if self.entry(addr as u64, page)? & (PRESENT | SWAPPED) != 0 {
                return Err(io::Error::other(
                    "a fresh page reads present in the lent pagemap",
                ));
            }
            // SAFETY: the page is mapped writable above.
            unsafe { addr.cast::<u8>().write_volatile(0xA5) };
            if self.entry(addr as u64, page)? & PRESENT == 0 {
                return Err(io::Error::other(
                    "a written page does not read present: the pagemap is not this process's",
                ));
            }
            Ok(())
        })();
        // SAFETY: the page mapped above, which nothing else uses.
        unsafe { libc::munmap(addr, page as usize) };
        result
    }

    /// The pagemap's descriptor, for a scan.
    pub(crate) fn file(&self) -> &File {
        &self.file
    }
}

#[cfg(test)]
mod tests {
    use vm_allocator::page_size::get_page_size;

    use super::*;

    #[test]
    fn this_process_pagemap_passes_its_check() {
        let page = get_page_size();
        let pagemap = PageMap::lent(File::open("/proc/self/pagemap").unwrap());
        pagemap.check_own(page).unwrap();
    }

    #[test]
    fn a_scan_finds_written_pages_but_the_zero_page() {
        let page = get_page_size();
        let len = 64 * page;
        // SAFETY: a fresh anonymous mapping of this test's own.
        let addr = unsafe {
            libc::mmap(
                ptr::null_mut(),
                len as usize,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        } as *mut u8;
        for i in [3u64, 4, 40] {
            // SAFETY: inside the mapping above.
            unsafe { addr.add((i * page) as usize).write_volatile(1) };
        }
        // SAFETY: inside the mapping above: a read maps the zero page.
        let _ = unsafe { addr.add((20 * page) as usize).read_volatile() };
        let file = File::open("/proc/self/pagemap").unwrap();
        match scan(&file, addr as u64, len, Find::NotZero, page).unwrap() {
            None => eprintln!("skipped: the kernel has no PAGEMAP_SCAN"),
            Some(ranges) => assert_eq!(ranges, vec![3 * page..5 * page, 40 * page..41 * page]),
        }
        set_chained(false);
        // SAFETY: the mapping above.
        unsafe { libc::munmap(addr.cast(), len as usize) };
    }
}
