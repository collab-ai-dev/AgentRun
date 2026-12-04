// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! Where a VM finds the pages its guest wrote: KVM's dirty log, or the VMM's pagemap.
//!
//! A slot with `KVM_MEM_LOG_DIRTY_PAGES` is mapped by KVM in 4 KiB pages, an exit for each 4 KiB
//! first touched. In memory mapped privately from a file, every page the guest wrote is an
//! anonymous copy that the VMM's pagemap finds (`PAGEMAP_SCAN`, Linux 6.7). A VM whose source is
//! `pagemap` registers its slots without the log flag, and a read of a slot's dirty bitmap answers
//! the slot's scan: the pages present or swapped that are neither file pages nor the zero page.
//!
//! `PUT /written-pages {"source": "pagemap"}`, before a load or a boot, lends the VMM its own
//! `/proc/<pid>/pagemap` (a descriptor its parent opened with `CAP_SYS_ADMIN` lowered, so it shows
//! no page frame number). The VMM arms it first: it maps two private anonymous pages, writes the
//! first, reads the second, and scans them; exactly page 0 must be found, which proves the scan and
//! that the descriptor is this process's. It keeps the descriptor for its life.
//!
//! The first harvest of a round moves the VM to the log: it swaps `pagemap` for
//! `pagemap_then_log`, registers each slot again with the log flag, then scans and joins the pages
//! into the set; a scan that fails after the switch puts the VM back on `pagemap`.

use std::collections::HashMap;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};
use vm_memory::GuestMemoryBackend;

use crate::arch::host_page_size;
use crate::logger::warn;
use crate::vstate::memory::GuestMemorySlot;
use crate::vstate::vm::KvmVm;

/// `PAGEMAP_SCAN`: `_IOWR('f', 16, struct pm_scan_arg)`.
const PAGEMAP_SCAN: u64 = 0xc060_6610;
const PAGE_IS_FILE: u64 = 1 << 2;
const PAGE_IS_PRESENT: u64 = 1 << 3;
const PAGE_IS_SWAPPED: u64 = 1 << 4;
const PAGE_IS_PFNZERO: u64 = 1 << 5;
/// The regions one scan call returns at most.
const SCAN_VEC: usize = 512;

const DIRTY_LOG: u8 = 0;
const PAGEMAP: u8 = 1;
const PAGEMAP_THEN_LOG: u8 = 2;

static SOURCE: AtomicU8 = AtomicU8::new(DIRTY_LOG);
static PAGEMAP_FILE: Mutex<Option<File>> = Mutex::new(None);

/// Where a VM finds the pages its guest wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WrittenPagesSource {
    /// KVM's dirty log of each slot.
    DirtyLog,
    /// The VMM's pagemap, lent with the request.
    Pagemap,
}

/// The body of `PUT /written-pages`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WrittenPagesConfig {
    /// The source of the written pages.
    pub source: WrittenPagesSource,
}

/// A request of `PUT /written-pages` with the descriptors it lent.
#[derive(Debug)]
pub struct WrittenPagesRequest {
    /// The request's body.
    pub config: WrittenPagesConfig,
    /// The descriptors lent with the request, duplicated close-on-exec.
    pub files: Vec<File>,
}

impl PartialEq for WrittenPagesRequest {
    fn eq(&self, other: &Self) -> bool {
        self.config == other.config
            && self.files.len() == other.files.len()
            && self
                .files
                .iter()
                .zip(&other.files)
                .all(|(a, b)| a.as_raw_fd() == b.as_raw_fd())
    }
}

impl Eq for WrittenPagesRequest {}

/// Errors of the written pages.
#[derive(Debug, thiserror::Error, displaydoc::Display)]
pub enum WrittenPagesError {
    /// The source {0:?} takes exactly {1} descriptor(s), and the request lent {2}
    Descriptors(WrittenPagesSource, usize, usize),
    /// The source {0:?} is not taken here
    WrongTime(WrittenPagesSource),
    /// The pagemap descriptor failed its check: {0}
    Arming(String),
    /// PAGEMAP_SCAN: {0}
    Scan(std::io::Error),
    /// KVM refused to change the log flag of slot {0}: {1}
    SetSlot(u32, String),
    /// A VM that finds its written pages in its pagemap must load with dirty tracking on
    NoTracking,
    /// The dirty log starts only while the VM is paused
    NotPaused,
}

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
struct PmScanArg {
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
#[derive(Debug, Default, Clone, Copy)]
struct PageRegion {
    start: u64,
    end: u64,
    categories: u64,
}

/// The ranges of `[start, end)` whose pages are present or swapped and neither file pages nor the
/// zero page: the pages written in memory mapped privately from a file, or anonymous.
fn scan(pagemap: &File, start: u64, end: u64) -> Result<Vec<(u64, u64)>, std::io::Error> {
    let mut found = Vec::new();
    let mut vec = [PageRegion::default(); SCAN_VEC];
    let mut at = start;
    while at < end {
        let mut arg = PmScanArg {
            size: std::mem::size_of::<PmScanArg>() as u64,
            start: at,
            end,
            vec: vec.as_mut_ptr() as u64,
            vec_len: SCAN_VEC as u64,
            category_inverted: PAGE_IS_FILE | PAGE_IS_PFNZERO,
            category_mask: PAGE_IS_FILE | PAGE_IS_PFNZERO,
            category_anyof_mask: PAGE_IS_PRESENT | PAGE_IS_SWAPPED,
            return_mask: PAGE_IS_PRESENT | PAGE_IS_SWAPPED,
            ..Default::default()
        };
        // SAFETY: the argument and the vector it names live for the call, and the kernel writes
        // at most `vec_len` regions into the vector.
        #[allow(clippy::cast_possible_truncation, clippy::useless_conversion)]
        let ret = unsafe { libc::ioctl(pagemap.as_raw_fd(), PAGEMAP_SCAN as _, &mut arg) };
        if ret < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let count = usize::try_from(ret).unwrap_or(0).min(SCAN_VEC);
        found.extend(vec[..count].iter().map(|r| (r.start, r.end)));
        if arg.walk_end <= at {
            break;
        }
        at = arg.walk_end;
    }
    Ok(found)
}

/// Checks a lent pagemap: two private anonymous pages, the first written and the second read,
/// must scan as exactly the first.
fn arm(pagemap: &File) -> Result<(), WrittenPagesError> {
    let page = host_page_size();
    // SAFETY: a fresh private anonymous mapping of two pages, unmapped below.
    let addr = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            2 * page,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        )
    };
    if addr == libc::MAP_FAILED {
        return Err(WrittenPagesError::Arming(
            std::io::Error::last_os_error().to_string(),
        ));
    }
    let base = addr as usize;
    // SAFETY: both pages are mapped readable and writable.
    unsafe {
        std::ptr::write_volatile(base as *mut u8, 1);
        std::ptr::read_volatile((base + page) as *const u8);
    }
    let result = scan(pagemap, base as u64, (base + 2 * page) as u64);
    // SAFETY: the mapping made above.
    unsafe { libc::munmap(addr, 2 * page) };
    match result {
        Ok(found) if found == [(base as u64, (base + page) as u64)] => Ok(()),
        Ok(found) => Err(WrittenPagesError::Arming(format!(
            "the scan found {found:x?} for one written page at {base:#x}: not this process's \
             pagemap"
        ))),
        Err(err) => Err(WrittenPagesError::Arming(err.to_string())),
    }
}

/// `PUT /written-pages` before a load or a boot.
pub fn set_before_load(request: WrittenPagesRequest) -> Result<(), WrittenPagesError> {
    match request.config.source {
        WrittenPagesSource::Pagemap => {
            let [pagemap]: [File; 1] = request.files.try_into().map_err(|files: Vec<File>| {
                WrittenPagesError::Descriptors(WrittenPagesSource::Pagemap, 1, files.len())
            })?;
            arm(&pagemap)?;
            *PAGEMAP_FILE.lock().expect("Poisoned lock") = Some(pagemap);
            SOURCE.store(PAGEMAP, Ordering::Release);
            Ok(())
        }
        WrittenPagesSource::DirtyLog => {
            Err(WrittenPagesError::WrongTime(WrittenPagesSource::DirtyLog))
        }
    }
}

/// `PUT /written-pages {"source": "dirty_log"}` after boot, while the VM is paused: every slot
/// moves to the log, with no scan, so the next capture holds only the pages written from now on.
/// A VM already on the log is left as it is. All or nothing: where KVM refuses a slot, the slots
/// switched before it go back, and the VM stays on its pagemap.
pub fn set_after_boot(
    vm: &KvmVm,
    paused: bool,
    request: WrittenPagesRequest,
) -> Result<(), WrittenPagesError> {
    match request.config.source {
        WrittenPagesSource::Pagemap => {
            Err(WrittenPagesError::WrongTime(WrittenPagesSource::Pagemap))
        }
        WrittenPagesSource::DirtyLog => {
            if !request.files.is_empty() {
                return Err(WrittenPagesError::Descriptors(
                    WrittenPagesSource::DirtyLog,
                    0,
                    request.files.len(),
                ));
            }
            if !paused {
                return Err(WrittenPagesError::NotPaused);
            }
            if !on_pagemap() {
                return Ok(());
            }
            set_slots_log(vm, true)?;
            SOURCE.store(DIRTY_LOG, Ordering::Release);
            Ok(())
        }
    }
}

/// Whether the VM takes its written pages from its pagemap (and not yet from the log).
pub fn on_pagemap() -> bool {
    SOURCE.load(Ordering::Acquire) == PAGEMAP
}

/// Whether the slots of a VM that tracks dirty pages log them in KVM.
pub fn slots_log() -> bool {
    !on_pagemap()
}

/// Refuses a load that tracks no dirty pages where the VM takes its written pages from its
/// pagemap.
pub fn check_load(track_dirty_pages: bool) -> Result<(), WrittenPagesError> {
    if on_pagemap() && !track_dirty_pages {
        return Err(WrittenPagesError::NoTracking);
    }
    Ok(())
}

/// The bitmap of the pages of `slot` its pagemap finds.
fn slot_bitmap(pagemap: &File, slot: &GuestMemorySlot<'_>) -> Result<Vec<u64>, std::io::Error> {
    let page = host_page_size() as u64;
    let start = slot.slice.ptr_guard().as_ptr() as u64;
    let len = slot.slice.len() as u64;
    let pages = len / page;
    let mut words = vec![0u64; usize::try_from(pages.div_ceil(64)).unwrap_or(0)];
    for (from, to) in scan(pagemap, start, start + len)? {
        let (first, last) = (
            (from - start) / page,
            (to - start).div_ceil(page).min(pages),
        );
        for p in first..last {
            words[usize::try_from(p / 64).unwrap_or(0)] |= 1 << (p % 64);
        }
    }
    Ok(words)
}

/// The dirty bitmap of every plugged slot from the pagemap, where the VM takes its written pages
/// from it; none otherwise.
pub fn pagemap_dirty_bitmap(
    vm: &KvmVm,
) -> Result<Option<HashMap<u32, Vec<u64>>>, WrittenPagesError> {
    if !on_pagemap() {
        return Ok(None);
    }
    let guard = PAGEMAP_FILE.lock().expect("Poisoned lock");
    let Some(pagemap) = guard.as_ref() else {
        return Ok(None);
    };
    let mut bitmaps = HashMap::new();
    for slot in vm.guest_memory().iter().flat_map(|r| r.plugged_slots()) {
        bitmaps.insert(
            slot.slot,
            slot_bitmap(pagemap, &slot).map_err(WrittenPagesError::Scan)?,
        );
    }
    Ok(Some(bitmaps))
}

/// Registers every plugged slot of `vm` again, with the log flag where `log` says. All or
/// nothing: where KVM refuses a slot, the slots changed before it go back.
pub(crate) fn set_slots_log(vm: &KvmVm, log: bool) -> Result<(), WrittenPagesError> {
    let slots: Vec<_> = vm
        .guest_memory()
        .iter()
        .flat_map(|r| r.plugged_slots())
        .filter(|slot| slot.slice.bitmap().is_some())
        .collect();
    let flags = |on: bool| {
        if on {
            kvm_bindings::KVM_MEM_LOG_DIRTY_PAGES
        } else {
            0
        }
    };
    for (i, slot) in slots.iter().enumerate() {
        let mut region = kvm_bindings::kvm_userspace_memory_region::from(slot);
        region.flags = flags(log);
        if let Err(err) = vm.set_user_memory_region(region) {
            for done in &slots[..i] {
                let mut back = kvm_bindings::kvm_userspace_memory_region::from(done);
                back.flags = flags(!log);
                if let Err(back_err) = vm.set_user_memory_region(back) {
                    warn!("Slot {} kept its new log flag: {back_err}", done.slot);
                }
            }
            return Err(WrittenPagesError::SetSlot(slot.slot, err.to_string()));
        }
    }
    Ok(())
}

/// The first harvest of a VM on its pagemap: swaps `pagemap` for `pagemap_then_log`, registers
/// each slot again with the log flag, then answers the pages each slot's scan finds. A scan that
/// fails puts the VM back on its pagemap. Answers none where the VM is not on its pagemap.
pub fn first_harvest(vm: &KvmVm) -> Result<Option<HashMap<u32, Vec<u64>>>, WrittenPagesError> {
    if SOURCE
        .compare_exchange(
            PAGEMAP,
            PAGEMAP_THEN_LOG,
            Ordering::AcqRel,
            Ordering::Acquire,
        )
        .is_err()
    {
        return Ok(None);
    }
    let back_to_pagemap = || SOURCE.store(PAGEMAP, Ordering::Release);
    if let Err(err) = set_slots_log(vm, true) {
        back_to_pagemap();
        return Err(err);
    }
    let guard = PAGEMAP_FILE.lock().expect("Poisoned lock");
    let scanned = guard.as_ref().map_or_else(
        || Ok(HashMap::new()),
        |pagemap| {
            vm.guest_memory()
                .iter()
                .flat_map(|r| r.plugged_slots())
                .map(|slot| slot_bitmap(pagemap, &slot).map(|words| (slot.slot, words)))
                .collect::<Result<HashMap<_, _>, _>>()
        },
    );
    drop(guard);
    match scanned {
        Ok(bitmaps) => Ok(Some(bitmaps)),
        Err(err) => {
            if let Err(back) = set_slots_log(vm, false) {
                warn!("A failed first harvest left the slots on the log: {back}");
            }
            back_to_pagemap();
            Err(WrittenPagesError::Scan(err))
        }
    }
}

#[cfg(test)]
pub(crate) fn reset_for_tests() {
    SOURCE.store(DIRTY_LOG, Ordering::Release);
    *PAGEMAP_FILE.lock().unwrap() = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own_pagemap() -> File {
        File::open("/proc/self/pagemap").unwrap()
    }

    fn scan_supported() -> bool {
        let file = own_pagemap();
        scan(&file, 0, 0).is_ok() || {
            let page = host_page_size() as u64;
            !matches!(scan(&file, page, 2 * page), Err(e) if e.raw_os_error() == Some(libc::ENOTTY))
        }
    }

    #[test]
    fn test_arm_own_pagemap() {
        if !scan_supported() {
            return;
        }
        arm(&own_pagemap()).unwrap();
    }

    #[test]
    fn test_arm_refuses_another_file() {
        let file = File::open("/dev/null").unwrap();
        arm(&file).unwrap_err();
    }

    #[test]
    fn test_scan_finds_written_pages_only() {
        if !scan_supported() {
            return;
        }
        let page = host_page_size();
        let mut buf = vec![0u8; 16 * page + page];
        let start = (buf.as_mut_ptr() as usize).next_multiple_of(page);
        let base = start as *mut u8;
        // SAFETY: within the buffer.
        unsafe {
            std::ptr::write_volatile(base.add(3 * page), 7);
            std::ptr::write_volatile(base.add(4 * page), 7);
        }
        let found = scan(&own_pagemap(), start as u64, (start + 16 * page) as u64).unwrap();
        let written = (start + 3 * page) as u64;
        assert!(
            found
                .iter()
                .any(|&(from, to)| from <= written && written + 2 * page as u64 <= to)
        );
    }

    #[test]
    fn test_descriptor_count() {
        let request = WrittenPagesRequest {
            config: WrittenPagesConfig {
                source: WrittenPagesSource::Pagemap,
            },
            files: vec![],
        };
        assert!(matches!(
            set_before_load(request),
            Err(WrittenPagesError::Descriptors(
                WrittenPagesSource::Pagemap,
                1,
                0
            ))
        ));
    }

    #[test]
    fn test_start_dirty_log_while_paused() {
        reset_for_tests();
        let vm = crate::vstate::vm::tests::setup_vm_with_memory(1 << 20);
        let request = |files| WrittenPagesRequest {
            config: WrittenPagesConfig {
                source: WrittenPagesSource::DirtyLog,
            },
            files,
        };
        assert!(matches!(
            set_after_boot(&vm, false, request(vec![])),
            Err(WrittenPagesError::NotPaused)
        ));
        assert!(matches!(
            set_after_boot(&vm, true, request(vec![File::open("/dev/null").unwrap()])),
            Err(WrittenPagesError::Descriptors(..))
        ));
        // A VM already on the log is left as it is.
        set_after_boot(&vm, true, request(vec![])).unwrap();
        assert!(slots_log());

        // A VM on its pagemap moves every slot to the log.
        SOURCE.store(PAGEMAP, Ordering::Release);
        set_after_boot(&vm, true, request(vec![])).unwrap();
        assert!(!on_pagemap());
        reset_for_tests();
    }

    #[test]
    fn test_config_parse() {
        let config: WrittenPagesConfig = serde_json::from_str(r#"{"source": "pagemap"}"#).unwrap();
        assert_eq!(config.source, WrittenPagesSource::Pagemap);
        let config: WrittenPagesConfig =
            serde_json::from_str(r#"{"source": "dirty_log"}"#).unwrap();
        assert_eq!(config.source, WrittenPagesSource::DirtyLog);
        serde_json::from_str::<WrittenPagesConfig>(r#"{"source": "pagemap", "x": 1}"#).unwrap_err();
    }
}
