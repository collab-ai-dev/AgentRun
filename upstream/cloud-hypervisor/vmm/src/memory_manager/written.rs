// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The pages a guest wrote, for a capture into a layer and for rounds.
//!
//! A capture writes into a layer the pages the guest wrote over a baseline:
//! the memory file a copy-on-write restore maps (the pages its pagemap shows
//! as private copies), or, for a guest booted with private memory, zero (the
//! pages present or swapped other than the shared zero page), installed by
//! the guest's first cold capture or round. Once the manager starts the dirty
//! log of a paused guest, each later capture takes every slot's KVM log ORed
//! with the region's bitmap, taken and cleared word by word, instead of
//! scanning: the pagemap would show every page written since the restore.
//! Pages a capture takes and does not keep go back into the bitmaps, so no
//! page leaves both records.

use std::ops::Range;
use std::sync::{Mutex, MutexGuard};
use std::{io, iter};

use log::info;
use vm_allocator::page_size::get_page_size;
use vm_memory::{Address, GuestAddress, GuestAddressSpace, GuestMemoryBackend, GuestMemoryRegion};
use vm_migration::protocol::MemoryRangeTable;

use super::file_layout::{Layout, merged};
use super::{MemoryManager, MemoryRangePolicy};
use crate::pagemap::PageMap;
use crate::pagemap::scan::{Find, scan};
use crate::restore_options;

struct State {
    /// The dirty log runs: captures and rounds take it.
    dirty_log: bool,
    /// A cold guest's zero baseline: the saved ranges its first capture or
    /// round laid out.
    zero: Option<MemoryRangeTable>,
}

static STATE: Mutex<State> = Mutex::new(State {
    dirty_log: false,
    zero: None,
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|p| p.into_inner())
}

/// The pagemap a restore keeps for its captures: the one the request lent,
/// checked to be this process's, or this process's own.
pub(crate) fn restore_pagemap() -> Result<io::Result<PageMap>, super::Error> {
    let Some(lent) = restore_options::with(|o| o.pagemap.take()).flatten() else {
        return Ok(PageMap::open());
    };
    let pagemap = PageMap::lent(lent);
    pagemap
        .check_own(get_page_size())
        .map_err(super::Error::SnapshotMmap)?;
    Ok(Ok(pagemap))
}

/// Forgets the baseline and the log: a new restore lays out its own.
pub(crate) fn reset() {
    let mut state = state();
    state.dirty_log = false;
    state.zero = None;
}

pub(crate) fn dirty_log_runs() -> bool {
    state().dirty_log
}

pub(crate) fn zero_baseline() -> Option<MemoryRangeTable> {
    state().zero.clone()
}

fn bitmap_ranges(bitmap: &[u64], base: u64, page: u64) -> Vec<Range<u64>> {
    let mut out: Vec<Range<u64>> = Vec::new();
    for (w, word) in bitmap.iter().enumerate() {
        let mut word = *word;
        while word != 0 {
            let bit = u64::from(word.trailing_zeros());
            word &= word - 1;
            let at = base + (w as u64 * 64 + bit) * page;
            match out.last_mut() {
                Some(last) if last.end == at => last.end = at + page,
                _ => out.push(at..at + page),
            }
        }
    }
    out
}

impl MemoryManager {
    /// Guest memory is shared: no capture into a layer takes it.
    pub(crate) fn has_shared_ram(&self) -> bool {
        self.guest_memory
            .memory()
            .iter()
            .any(|r| r.flags() & libc::MAP_SHARED != 0)
    }

    /// The baseline a capture compares against, as the memory file's layout.
    pub(crate) fn baseline(&self) -> Option<Layout> {
        if let Some(source) = &self.cow_source {
            return Some(Layout::of(&source.ranges));
        }
        zero_baseline().as_ref().map(Layout::of)
    }

    /// Starts the dirty log, all or nothing, and clears the bitmaps.
    pub(crate) fn start_written_log(&mut self) -> io::Result<()> {
        if dirty_log_runs() {
            return Ok(());
        }
        if self.has_shared_ram() {
            return Err(io::Error::other("the guest's memory is shared"));
        }
        if self.baseline().is_none() {
            return Err(io::Error::other(
                "the guest has no copy-on-write or zero baseline",
            ));
        }
        if let Err(e) = self.vm.start_dirty_log() {
            // Slots switched before the one KVM refused go back.
            self.vm.stop_dirty_log().ok();
            return Err(io::Error::other(format!(
                "Error starting the dirty log: {e}"
            )));
        }
        for region in self.guest_memory.memory().iter() {
            (**region).bitmap().reset();
        }
        state().dirty_log = true;
        info!("The dirty log runs: captures take the pages it holds");
        Ok(())
    }

    /// Takes and clears every slot's KVM log ORed with its region's bitmap,
    /// as guest ranges. A failure gives back every page taken.
    pub(crate) fn take_written(&self) -> io::Result<Vec<Range<u64>>> {
        let page = get_page_size();
        let memory = self.guest_memory.memory();
        let mut taken: Vec<Range<u64>> = Vec::new();
        for mapping in &self.guest_ram_mappings {
            let region = memory.find_region(GuestAddress(mapping.gpa));
            let logged = match self
                .vm
                .get_dirty_log(mapping.slot, mapping.gpa, mapping.size)
            {
                Ok(logged) => logged,
                Err(e) => {
                    self.give_back(&taken);
                    return Err(io::Error::other(format!(
                        "Error reading the dirty log: {e}"
                    )));
                }
            };
            let Some(region) = region else {
                self.give_back(&taken);
                return Err(io::Error::other(format!(
                    "no guest memory at {:#x}",
                    mapping.gpa
                )));
            };
            let device = (**region).bitmap().get_and_reset();
            let words: Vec<u64> = logged
                .iter()
                .zip(device.iter().chain(iter::repeat(&0)))
                .map(|(a, b)| a | b)
                .collect();
            taken.extend(bitmap_ranges(&words, mapping.gpa, page));
        }
        Ok(merged(taken))
    }

    /// Puts guest ranges back into the bitmaps, for a later take.
    pub(crate) fn give_back(&self, guest: &[Range<u64>]) {
        let memory = self.guest_memory.memory();
        for range in guest {
            let mut at = range.start;
            while at < range.end {
                let Some(region) = memory.find_region(GuestAddress(at)) else {
                    break;
                };
                let start = region.start_addr().raw_value();
                let end = range.end.min(start + region.len());
                (**region)
                    .bitmap()
                    .set_addr_range((at - start) as usize, (end - at) as usize);
                at = end;
            }
        }
    }

    /// The pages a pagemap finds in each saved range of `layout`, as file
    /// ranges.
    pub(crate) fn found(
        &self,
        pagemap: &PageMap,
        layout: &Layout,
        find: Find,
    ) -> io::Result<Vec<Range<u64>>> {
        let page = get_page_size();
        let memory = self.guest_memory.memory();
        let mut out = Vec::new();
        for (gpa, len, file) in layout.ranges() {
            let host = memory
                .get_host_address(GuestAddress(*gpa))
                .map_err(io::Error::other)? as u64;
            let ranges = match scan(pagemap.file(), host, *len, find, page)? {
                Some(ranges) => ranges,
                // Without PAGEMAP_SCAN a page's entry does not tell the zero
                // page from a written one: every present page is taken.
                None => pagemap.private_ranges(host, *len)?,
            };
            out.extend(ranges.into_iter().map(|r| file + r.start..file + r.end));
        }
        Ok(merged(out))
    }

    /// The pages the restore source's pagemap finds private, as file ranges.
    pub(crate) fn found_private(&self, layout: &Layout) -> io::Result<Vec<Range<u64>>> {
        let source = self
            .cow_source
            .as_ref()
            .ok_or_else(|| io::Error::other("the guest has no copy-on-write source"))?;
        self.found(&source.pagemap, layout, Find::Private)
    }

    /// Installs a cold guest's zero baseline: the saved ranges it lays out.
    pub(crate) fn install_zero_baseline(&self, ranges: MemoryRangeTable) -> io::Result<()> {
        if self.cow_source.is_some() {
            return Err(io::Error::other(
                "a guest restored copy-on-write has its restore's baseline",
            ));
        }
        if self.has_shared_ram() {
            return Err(io::Error::other("the guest's memory is shared"));
        }
        state().zero = Some(ranges);
        Ok(())
    }

    /// The saved ranges the memory file lays out now.
    pub(crate) fn saved_ranges(&self) -> io::Result<MemoryRangeTable> {
        self.memory_range_table(MemoryRangePolicy::SkipPersisted)
            .map_err(|e| io::Error::other(format!("{e:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bitmap_gives_page_runs() {
        assert_eq!(
            bitmap_ranges(&[0b1011, 1 << 63, 1], 0x1000, 0x1000),
            vec![0x1000..0x3000, 0x4000..0x5000, 0x80000..0x82000]
        );
    }
}
