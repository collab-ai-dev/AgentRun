// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! A diff snapshot into a new memory file that leaves a hole for each page that reads as zero.
//!
//! A booted guest's first snapshot writes each page its dirty log or the device record names into
//! a new file whose holes read as zero. A page the guest wrote and then gave back (free page
//! hinting or reporting discarded it) is still named there and now reads as zero, as does a page
//! the guest zeroed. With `mem_file_skip_zero` such a page is left a hole rather than written, so
//! the file holds only data. The check reads each named page once, in memory, and stops at its
//! first byte that is not zero; a page the guest gave back maps the host's zero page on that read
//! and allocates nothing. The caller asserts the file reads as zero where the memory lies: never
//! ask for it over a layer whose holes mean the page beneath.

use std::io::{Seek, SeekFrom};

use vm_memory::bitmap::{Bitmap, BitmapSlice};
use vm_memory::{GuestMemoryBackend, VolatileMemoryError, VolatileSlice, WriteVolatile};

use crate::DirtyBitmap;
use crate::arch::host_page_size;
use crate::vstate::memory::{GuestMemoryExtension, GuestMemoryMmap, GuestMemorySlot, MemoryError};

/// The bytes the zero check reads at a time.
const CHUNK: usize = 512;

/// Whether every byte of `page` is zero.
fn reads_zero<B: BitmapSlice>(page: &VolatileSlice<'_, B>) -> Result<bool, VolatileMemoryError> {
    let mut chunk = [0u8; CHUNK];
    let mut at = 0;
    while at < page.len() {
        let len = (page.len() - at).min(CHUNK);
        let read = page.subslice(at, len)?.copy_to(&mut chunk[..len]);
        if chunk[..read].iter().any(|byte| *byte != 0) {
            return Ok(false);
        }
        at += len;
    }
    Ok(true)
}

/// Moves the writer `len` bytes on.
fn skip<T: Seek>(writer: &mut T, len: usize) -> Result<(), MemoryError> {
    if len == 0 {
        return Ok(());
    }
    let len = i64::try_from(len).map_err(|_| MemoryError::SlotSizeTooLarge)?;
    writer
        .seek(SeekFrom::Current(len))
        .map(|_| ())
        .map_err(MemoryError::SeekError)
}

/// Writes the pages of `slot` that `kvm_bitmap` or the device record names and that do not read
/// as zero; every other page is skipped by seeking.
fn dump_slot<T: WriteVolatile + Seek>(
    slot: &GuestMemorySlot<'_>,
    writer: &mut T,
    kvm_bitmap: &[u64],
    page_size: usize,
) -> Result<(), MemoryError> {
    let pages = slot.slice.len() / page_size;
    let words = pages.div_ceil(64);
    if kvm_bitmap.len() > words {
        return Err(MemoryError::DirtyBitmapTooLarge);
    } else if kvm_bitmap.len() < words {
        return Err(MemoryError::DirtyBitmapTooSmall);
    }
    // Bits past the slot's last page name nothing.
    if pages % 64 != 0 && kvm_bitmap[words - 1] >> (pages % 64) != 0 {
        return Err(MemoryError::DirtyBitmapTooLarge);
    }
    let record = slot.slice.bitmap();
    // The run of pages to write, and the bytes to skip before it.
    let mut run_start = 0;
    let mut run_len = 0;
    let mut skipped = 0;
    for page in 0..pages {
        let offset = page * page_size;
        let named = (kvm_bitmap[page / 64] >> (page % 64)) & 1 == 1 || record.dirty_at(offset);
        let write = named && !reads_zero(&slot.slice.subslice(offset, page_size)?)?;
        if write {
            if run_len == 0 {
                skip(writer, skipped)?;
                skipped = 0;
                run_start = offset;
            }
            run_len += page_size;
        } else {
            if run_len > 0 {
                writer.write_all_volatile(&slot.slice.subslice(run_start, run_len)?)?;
                run_len = 0;
            }
            skipped += page_size;
        }
    }
    if run_len > 0 {
        writer.write_all_volatile(&slot.slice.subslice(run_start, run_len)?)?;
    }
    // Leave the cursor at the slot's end, so that the next slot starts at its own offset.
    skip(writer, skipped + (slot.slice.len() - pages * page_size))
}

/// Writes the pages of `memory` that `dirty_bitmap` or the device record names and that do not
/// read as zero, slot after slot, seeking over the rest and over unplugged slots. On success the
/// device record is reset; on failure `dirty_bitmap` is stored back into it, so that no page it
/// named is lost to a later snapshot.
pub(crate) fn dump_dirty_skipping_zero<T: WriteVolatile + Seek>(
    memory: &GuestMemoryMmap,
    writer: &mut T,
    dirty_bitmap: &DirtyBitmap,
) -> Result<(), MemoryError> {
    let page_size = host_page_size();
    let result = memory
        .iter()
        .flat_map(|region| region.slots())
        .try_for_each(|(slot, plugged)| {
            if !plugged {
                return skip(writer, slot.slice.len());
            }
            let kvm_bitmap = dirty_bitmap
                .get(&slot.slot)
                .ok_or(MemoryError::DirtyBitmapNotFound(slot.slot))?;
            dump_slot(&slot, writer, kvm_bitmap, page_size)
        });
    if result.is_err() {
        memory.store_dirty_bitmap(dirty_bitmap, page_size);
    } else {
        memory.reset_dirty();
    }
    result
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::Read;
    use std::os::fd::AsRawFd;

    use vm_memory::{Bytes, GuestAddress};
    use vmm_sys_util::tempfile::TempFile;

    use super::*;
    use crate::vmm_config::machine_config::HugePageConfig;
    use crate::vmm_config::snapshot::{CreateSnapshotParams, SnapshotType};
    use crate::vstate::snapshot_layer::snapshot_memory_into_layer;
    use crate::vstate::vm::KvmVm;
    use crate::vstate::vm::tests::setup_vm;

    const LEN: usize = 1 << 20;

    fn tracked_vm() -> KvmVm {
        let mut vm = setup_vm();
        let regions =
            crate::vstate::memory::anonymous(&[(GuestAddress(0), LEN)], true, HugePageConfig::None)
                .unwrap();
        vm.register_dram_memory_regions(regions).unwrap();
        vm
    }

    /// A VM whose page 2 holds data, page 3 was written with zeros, and page 5 was written and
    /// then given back.
    fn written_vm(page: u64) -> KvmVm {
        let vm = tracked_vm();
        let memory = vm.guest_memory();
        memory
            .write_slice(&[0xab; 16], GuestAddress(2 * page))
            .unwrap();
        memory
            .write_slice(&vec![0; page as usize], GuestAddress(3 * page))
            .unwrap();
        memory
            .write_slice(&[0xcd; 16], GuestAddress(5 * page))
            .unwrap();
        memory
            .discard_range(GuestAddress(5 * page), page as usize)
            .unwrap();
        vm
    }

    fn snapshot(vm: &KvmVm, file: &TempFile, skip_zero: bool) {
        file.as_file().set_len(LEN as u64).unwrap();
        let params = CreateSnapshotParams {
            snapshot_type: SnapshotType::Diff,
            snapshot_path: file.as_path().to_path_buf(),
            mem_file_path: file.as_path().to_path_buf(),
            sync_snapshot_files: false,
            mem_file_offset: None,
            mem_file_direct: false,
            mem_file_skip_zero: skip_zero,
        };
        snapshot_memory_into_layer(vm, &params).unwrap();
    }

    /// The data ranges of `file`, by `SEEK_DATA` and `SEEK_HOLE`.
    fn data(file: &TempFile) -> Vec<(u64, u64)> {
        let fd = file.as_file().as_raw_fd();
        let mut ranges = Vec::new();
        let mut at = 0;
        loop {
            // SAFETY: `fd` is an open file; lseek reads no memory.
            let start = unsafe { libc::lseek(fd, at, libc::SEEK_DATA) };
            if start < 0 {
                return ranges;
            }
            // SAFETY: as above.
            let end = unsafe { libc::lseek(fd, start, libc::SEEK_HOLE) };
            ranges.push((start as u64, end as u64));
            at = end;
        }
    }

    #[test]
    fn test_zero_pages_are_holes() {
        let page = host_page_size() as u64;
        let vm = written_vm(page);
        let file = TempFile::new().unwrap();
        snapshot(&vm, &file, true);
        assert_eq!(data(&file), vec![(2 * page, 3 * page)]);
        let mut bytes = Vec::new();
        File::open(file.as_path())
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes.len(), LEN);
        let at = 2 * page as usize;
        assert_eq!(&bytes[at..at + 16], &[0xab; 16]);
        assert!(bytes[..at].iter().all(|&b| b == 0));
        assert!(bytes[at + 16..].iter().all(|&b| b == 0));
    }

    #[test]
    fn test_without_skip_zero_every_named_page_is_written() {
        let page = host_page_size() as u64;
        let vm = written_vm(page);
        let file = TempFile::new().unwrap();
        snapshot(&vm, &file, false);
        assert_eq!(
            data(&file),
            vec![(2 * page, 4 * page), (5 * page, 6 * page)]
        );
    }

    #[test]
    fn test_a_page_written_after_a_skip_zero_snapshot_is_named_again() {
        let page = host_page_size() as u64;
        let vm = written_vm(page);
        let first = TempFile::new().unwrap();
        snapshot(&vm, &first, true);
        // The device record was reset: a second snapshot names only what was written since.
        vm.guest_memory()
            .write_slice(&[0xef; 16], GuestAddress(7 * page))
            .unwrap();
        let second = TempFile::new().unwrap();
        snapshot(&vm, &second, true);
        assert_eq!(data(&second), vec![(7 * page, 8 * page)]);
    }

    #[test]
    fn test_skip_zero_is_asked_by_name_and_off_by_default() {
        let asked: CreateSnapshotParams = serde_json::from_str(
            r#"{"snapshot_type":"Diff","snapshot_path":"s","mem_file_path":"m","mem_file_skip_zero":true}"#,
        )
        .unwrap();
        assert!(asked.mem_file_skip_zero);
        assert!(crate::vstate::snapshot_layer::into_layer(&asked));
        let plain: CreateSnapshotParams = serde_json::from_str(
            r#"{"snapshot_type":"Diff","snapshot_path":"s","mem_file_path":"m"}"#,
        )
        .unwrap();
        assert!(!plain.mem_file_skip_zero);
        assert!(!crate::vstate::snapshot_layer::into_layer(&plain));
    }

    #[test]
    fn test_reads_zero() {
        let page = host_page_size();
        let vm = tracked_vm();
        let memory = vm.guest_memory();
        memory
            .write_slice(&[1], GuestAddress((page - 1) as u64))
            .unwrap();
        let slot = memory
            .iter()
            .flat_map(|region| region.plugged_slots())
            .next()
            .unwrap();
        assert!(!reads_zero(&slot.slice.subslice(0, page).unwrap()).unwrap());
        assert!(reads_zero(&slot.slice.subslice(page, page).unwrap()).unwrap());
    }
}
