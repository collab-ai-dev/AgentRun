// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! Guest memory that a guest gives back in part really leaves the host.
//!
//! On a host whose transparent huge pages are `always`, a guest's anonymous
//! memory comes in pages of 2 MiB, and a discard of one part of such a page
//! frees nothing until the host runs short: the kernel unmaps the part and
//! keeps the page whole. `MADV_FREE` over the part has the kernel split the
//! page at once, and the discard after it frees the part. A range of whole
//! huge pages needs no split. A page mapped from a file has no such page
//! under it: the kernel refuses the advice there, and nothing is lost but the
//! call.
//!
//! `--given-back-huge-pages` leaves the pages whole: the process runs one
//! guest, so the choice is the process's, in no configuration and in no
//! snapshot.

use std::sync::atomic::{AtomicBool, Ordering};

/// A transparent huge page.
const HUGE_PAGE: usize = 2 << 20;

/// Whether the host keeps its huge pages in what the guest gives back.
static LEFT_TO_HOST: AtomicBool = AtomicBool::new(false);

/// Leaves the huge pages of what the guest gives back to the host.
pub fn leave_huge_pages() {
    LEFT_TO_HOST.store(true, Ordering::Relaxed);
}

/// Splits the huge pages that `len` bytes at `host` hold a part of, before
/// the caller discards the range. A page that the kernel cannot split now
/// stays whole, as it would without the call.
pub fn split_huge_pages(host: *mut u8, len: usize) {
    let whole = (host as usize).is_multiple_of(HUGE_PAGE) && len.is_multiple_of(HUGE_PAGE);
    if whole || LEFT_TO_HOST.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: the caller names a range of private guest memory that it
    // discards next.
    let _ = unsafe { libc::madvise(host.cast(), len, libc::MADV_FREE) };
}
