// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! Rounds of the pages a running guest wrote.
//!
//! A running migration copies memory in rounds while the guest runs; a round needs the set of
//! pages written since the round before, taken and cleared at one instant without a pause.
//!
//! `PUT /dirty-pages/harvest` takes, for each plugged memory slot, KVM's dirty log (cleared by
//! the read) joined with the device dirty record, which the devices first commit their used-ring
//! pages to, and which is taken and cleared one 64-bit word at a time with an atomic swap, so no
//! mark a device makes meanwhile is lost. The set is written whole, in place, into the file the
//! request names (a dirty set file: magic `ARDIRTY1`, little-endian, with each slot's host
//! address, where a copy reads its pages). A write that fails first gives the set back to the
//! device record, so no page leaves both records. `PUT /dirty-pages/restore` reads such a file and
//! ORs each slot's bitmap back into the device record.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use agentrun_cow::{DirtySet, DirtySlot};
use serde::{Deserialize, Serialize};
use vm_memory::{GuestMemoryBackend, GuestMemoryRegion};

use crate::Vmm;
use crate::arch::host_page_size;
use crate::utils::{u64_to_usize, usize_to_u64};
use crate::vstate::memory::GuestRegionMmapExt;
use crate::vstate::vm::KvmVm;

/// The body of `PUT /dirty-pages/harvest` and `PUT /dirty-pages/restore`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DirtyPagesConfig {
    /// The dirty set file: written by a harvest, read by a restore.
    pub bitmap_path: PathBuf,
}

/// Errors of a round.
#[derive(Debug, thiserror::Error, displaydoc::Display)]
pub enum DirtyRoundsError {
    /// The VM does not track dirty pages
    NoTracking,
    /// The VM is not a KVM VM
    NoKvm,
    /// KVM_GET_DIRTY_LOG of slot {0}: {1}
    GetDirtyLog(u32, kvm_ioctls::Error),
    /// The dirty set names slot {0}, which the VM does not have plugged
    UnknownSlot(u32),
    /// Slot {0} of the dirty set does not match the VM's slot of that number
    SlotMismatch(u32),
    /// The dirty set's page size {0} is not the host's {1}
    PageSize(u64, u64),
    /// The dirty set file: {0}
    Format(String),
    /// The dirty set file {0}: {1}
    Io(String, io::Error),
    /// Written pages: {0}
    WrittenPages(#[from] crate::vstate::written_pages::WrittenPagesError),
}

/// The words of a region's device dirty record, taken and cleared one word at a time.
fn take_record(region: &GuestRegionMmapExt) -> Option<Vec<u64>> {
    (**region)
        .bitmap()
        .as_ref()
        .map(|bitmap| bitmap.get_and_reset())
}

/// ORs `words`, the bitmap of the pages of a slot that starts `first_page` pages into `region`,
/// into the region's device dirty record.
fn give_back_words(region: &GuestRegionMmapExt, first_page: usize, words: &[u64]) {
    let Some(bitmap) = (**region).bitmap().as_ref() else {
        return;
    };
    for (w, word) in words.iter().enumerate() {
        let mut bits = *word;
        while bits != 0 {
            let bit = bits.trailing_zeros() as usize;
            bitmap.set_bit(first_page + w * 64 + bit);
            bits &= bits - 1;
        }
    }
}

/// The words of `words` for the `pages` pages from `first_page` on.
fn slot_words(words: &[u64], first_page: usize, pages: usize) -> Vec<u64> {
    let mut out = vec![0u64; pages.div_ceil(64)];
    if first_page.is_multiple_of(64) {
        let first = first_page / 64;
        for (i, word) in out.iter_mut().enumerate() {
            *word = words.get(first + i).copied().unwrap_or(0);
        }
    } else {
        for page in 0..pages {
            let at = first_page + page;
            if words.get(at / 64).is_some_and(|w| w >> (at % 64) & 1 == 1) {
                out[page / 64] |= 1 << (page % 64);
            }
        }
    }
    if pages % 64 != 0
        && let Some(last) = out.last_mut()
    {
        *last &= (1u64 << (pages % 64)) - 1;
    }
    out
}

/// Takes and clears the set of pages the guest and the devices wrote since the last harvest or
/// diff snapshot, slot by slot.
pub fn take_set(vm: &KvmVm) -> Result<DirtySet, DirtyRoundsError> {
    let page_size = host_page_size();
    // A VM on its pagemap moves to the log, and its first set holds every page its pagemap finds.
    let scanned = crate::vstate::written_pages::first_harvest(vm)?.unwrap_or_default();
    let mut slots = Vec::new();
    for region in vm.guest_memory().iter() {
        let plugged: Vec<_> = region.plugged_slots().collect();
        let mut logs = Vec::with_capacity(plugged.len());
        for mem_slot in &plugged {
            let log = vm
                .fd()
                .get_dirty_log(mem_slot.slot, mem_slot.slice.len())
                .map_err(|err| DirtyRoundsError::GetDirtyLog(mem_slot.slot, err))?;
            logs.push(log);
        }
        let record = take_record(region).unwrap_or_default();
        for (mem_slot, log) in plugged.iter().zip(logs) {
            let offset = mem_slot.guest_addr.0 - region.start_addr().0;
            let pages = mem_slot.slice.len() / page_size;
            let first_page = u64_to_usize(offset) / page_size;
            let mut words = slot_words(&record, first_page, pages);
            for (word, kvm) in words.iter_mut().zip(log) {
                *word |= kvm;
            }
            if let Some(found) = scanned.get(&mem_slot.slot) {
                for (word, page) in words.iter_mut().zip(found) {
                    *word |= page;
                }
            }
            slots.push(DirtySlot {
                slot: mem_slot.slot,
                guest_address: mem_slot.guest_addr.0,
                size: usize_to_u64(mem_slot.slice.len()),
                host_address: mem_slot.slice.ptr_guard().as_ptr() as u64,
                words,
            });
        }
    }
    Ok(DirtySet {
        page_size: usize_to_u64(page_size),
        slots,
    })
}

/// ORs each slot's bitmap of `set` back into the device dirty record. Every slot is checked
/// before any is given back.
pub fn give_back_set(vm: &KvmVm, set: &DirtySet) -> Result<(), DirtyRoundsError> {
    let page_size = host_page_size();
    if set.page_size != usize_to_u64(page_size) {
        return Err(DirtyRoundsError::PageSize(
            set.page_size,
            usize_to_u64(page_size),
        ));
    }
    let mut targets = Vec::with_capacity(set.slots.len());
    for slot in &set.slots {
        let found = vm.guest_memory().iter().find_map(|region| {
            region
                .plugged_slots()
                .find(|mem_slot| mem_slot.slot == slot.slot)
                .map(|mem_slot| (region, mem_slot.guest_addr.0, mem_slot.slice.len()))
        });
        let Some((region, guest_address, len)) = found else {
            return Err(DirtyRoundsError::UnknownSlot(slot.slot));
        };
        if guest_address != slot.guest_address || usize_to_u64(len) != slot.size {
            return Err(DirtyRoundsError::SlotMismatch(slot.slot));
        }
        let first_page = u64_to_usize(guest_address - region.start_addr().0) / page_size;
        targets.push((region, first_page, &slot.words));
    }
    for (region, first_page, words) in targets {
        give_back_words(region, first_page, words);
    }
    Ok(())
}

fn open_lent(path: &Path, write: bool) -> Result<File, DirtyRoundsError> {
    OpenOptions::new()
        .read(!write)
        .write(write)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|err| DirtyRoundsError::Io(path.display().to_string(), err))
}

fn checked_vm(vmm: &Vmm) -> Result<&KvmVm, DirtyRoundsError> {
    let vm = vmm.vm.as_kvm().ok_or(DirtyRoundsError::NoKvm)?;
    if !vmm.machine_config.track_dirty_pages {
        return Err(DirtyRoundsError::NoTracking);
    }
    Ok(vm)
}

/// `PUT /dirty-pages/harvest`: takes the set and writes it whole into the file the node lent.
pub fn harvest(vmm: &Vmm, config: &DirtyPagesConfig) -> Result<(), DirtyRoundsError> {
    let vm = checked_vm(vmm)?;
    // The file is opened before the set is taken: a path the VMM cannot open takes nothing.
    let mut file = open_lent(&config.bitmap_path, true)?;
    vmm.device_manager.commit_dirty();
    let set = take_set(vm)?;
    let written = set
        .encode()
        .map_err(|err| DirtyRoundsError::Format(err.to_string()))
        .and_then(|bytes| {
            file.write_all(&bytes)
                .and_then(|()| file.set_len(usize_to_u64(bytes.len())))
                .map_err(|err| DirtyRoundsError::Io(config.bitmap_path.display().to_string(), err))
        });
    if let Err(err) = written {
        // The set goes back to the device record: no page leaves both records.
        give_back_set(vm, &set)?;
        return Err(err);
    }
    Ok(())
}

/// `PUT /dirty-pages/restore`: reads a set whole and gives it back to the device record.
pub fn restore(vmm: &Vmm, config: &DirtyPagesConfig) -> Result<(), DirtyRoundsError> {
    let vm = checked_vm(vmm)?;
    let mut bytes = Vec::new();
    open_lent(&config.bitmap_path, false)?
        .read_to_end(&mut bytes)
        .map_err(|err| DirtyRoundsError::Io(config.bitmap_path.display().to_string(), err))?;
    let set = DirtySet::decode(&bytes).map_err(|err| DirtyRoundsError::Format(err.to_string()))?;
    give_back_set(vm, &set)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use vm_memory::Bytes;
    use vmm_sys_util::tempfile::TempFile;

    use super::*;
    use crate::vstate::memory::{GuestAddress, GuestMemoryExtension};
    use crate::vstate::vm::tests::setup_vm;

    fn tracked_vm(len: usize) -> KvmVm {
        let mut vm = setup_vm();
        let regions = crate::vstate::memory::anonymous(
            &[(GuestAddress(0), len)],
            true,
            crate::vmm_config::machine_config::HugePageConfig::None,
        )
        .unwrap();
        vm.register_dram_memory_regions(regions).unwrap();
        vm
    }

    #[test]
    fn test_slot_words() {
        let words = [0b1011u64, u64::MAX];
        assert_eq!(slot_words(&words, 0, 64), vec![0b1011]);
        assert_eq!(slot_words(&words, 64, 3), vec![0b111]);
        assert_eq!(slot_words(&words, 1, 3), vec![0b101]);
    }

    #[test]
    fn test_take_set_joins_the_device_record_and_clears_it() {
        let vm = tracked_vm(1 << 20);
        let page = host_page_size();
        vm.guest_memory()
            .mark_dirty(GuestAddress(3 * page as u64), 1);
        vm.guest_memory()
            .write_slice(&[1u8; 8], GuestAddress(5 * page as u64))
            .unwrap();
        let set = take_set(&vm).unwrap();
        assert_eq!(set.slots.len(), 1);
        let slot = &set.slots[0];
        assert!(slot.is_written(3) && slot.is_written(5));
        assert!(!slot.is_written(4));
        assert_eq!(
            slot.host_address,
            vm.guest_memory().iter().next().unwrap().as_ptr() as u64
        );
        // Taken and cleared.
        let again = take_set(&vm).unwrap();
        assert_eq!(again.slots[0].written_count(), 0);

        // Given back, the next take holds the pages again.
        give_back_set(&vm, &set).unwrap();
        let back = take_set(&vm).unwrap();
        assert_eq!(back.slots[0].words, slot.words);
    }

    #[test]
    fn test_give_back_refuses_unknown_slots_and_page_sizes() {
        let vm = tracked_vm(1 << 20);
        let mut set = take_set(&vm).unwrap();
        set.slots[0].slot = 77;
        assert!(matches!(
            give_back_set(&vm, &set),
            Err(DirtyRoundsError::UnknownSlot(77))
        ));
        let mut set = take_set(&vm).unwrap();
        set.slots[0].guest_address += 4096;
        assert!(matches!(
            give_back_set(&vm, &set),
            Err(DirtyRoundsError::SlotMismatch(_))
        ));
        let mut set = take_set(&vm).unwrap();
        set.page_size *= 2;
        assert!(matches!(
            give_back_set(&vm, &set),
            Err(DirtyRoundsError::PageSize(..))
        ));
    }

    #[test]
    fn test_no_mark_is_lost_to_concurrent_producers() {
        // Producers mark pages while harvests run; every mark is in exactly one harvested set or
        // in the record at the end.
        let vm = Arc::new(tracked_vm(4 << 20));
        let page = host_page_size() as u64;
        let pages = (4u64 << 20) / page;
        let stop = Arc::new(AtomicBool::new(false));
        let producers: Vec<_> = (0..4)
            .map(|t| {
                let vm = vm.clone();
                let stop = stop.clone();
                std::thread::spawn(move || {
                    let mut marked = std::collections::BTreeSet::new();
                    let mut p = t;
                    while !stop.load(Ordering::Relaxed) {
                        vm.guest_memory()
                            .mark_dirty(GuestAddress((p % pages) * page), 1);
                        marked.insert(p % pages);
                        p += 4;
                    }
                    marked
                })
            })
            .collect();
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..200 {
            let set = take_set(&vm).unwrap();
            seen.extend(set.slots[0].written_pages());
        }
        stop.store(true, Ordering::Relaxed);
        let mut marked = std::collections::BTreeSet::new();
        for producer in producers {
            marked.extend(producer.join().unwrap());
        }
        seen.extend(take_set(&vm).unwrap().slots[0].written_pages());
        assert_eq!(seen, marked);
    }

    #[test]
    fn test_file_round_trip() {
        let vm = tracked_vm(1 << 20);
        vm.guest_memory().mark_dirty(GuestAddress(0), 1);
        let set = take_set(&vm).unwrap();
        let file = TempFile::new().unwrap();
        let mut writer = file.as_file();
        writer.write_all(&set.encode().unwrap()).unwrap();
        let mut bytes = Vec::new();
        open_lent(file.as_path(), false)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(DirtySet::decode(&bytes).unwrap(), set);
    }
}
