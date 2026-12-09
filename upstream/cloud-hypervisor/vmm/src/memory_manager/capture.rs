// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A capture writes the pages the guest wrote into a memory layer.
//!
//! A manager keeps a template's memory once on a host, and a checkpoint as
//! the pages written over it in a layer. `vm.snapshot` with
//! `memory_layer_offset` lends the layer: the capture writes each page the
//! guest wrote at the offset plus the page's offset in the memory file,
//! into a layer that already holds at least the offset plus the guest's
//! memory, which it never creates, truncates or resizes. It requires a
//! baseline whose saved ranges equal the snapshot's, so that each page keeps
//! one offset for the guest's life. A write of guest memory covers at most
//! 16 MiB.
//!
//! With `memory_skip_zero` a cold guest's first capture into a new image
//! leaves each page that reads as zero a hole.

use std::fs::File;
use std::io;
use std::ops::Range;
use std::os::fd::{AsFd, AsRawFd};

use anyhow::anyhow;
use vm_allocator::page_size::get_page_size;
use vm_memory::{GuestAddress, GuestAddressSpace, GuestMemoryBackend};
use vm_migration::MigratableError;

use super::MemoryManager;
use super::file_layout::{Layout, merged};
use super::pieces::file_size;
use super::written;
use crate::GuestMemory;
use crate::pagemap::PageMap;
use crate::pagemap::scan::Find;
use crate::snapshot_options::{self, Layer};
use crate::sparse::next_data_extent;

mod zero_pages;

/// The most bytes one write of guest memory covers: a direct write pins
/// what it names.
pub(crate) const MAX_WRITE: u64 = 16 << 20;

/// The capture of a snapshot that lent a layer; none for one that lent none.
pub(super) fn send(mm: &MemoryManager) -> Option<Result<(), MigratableError>> {
    let layer = snapshot_options::with(|o| o.layer.take()).flatten()?;
    let result = capture(mm, &layer)
        .map_err(|e| MigratableError::MigrateSend(anyhow!("Error capturing into the layer: {e}")));
    if result.is_ok() {
        snapshot_options::with(|o| o.layer_written = true);
    }
    Some(result)
}

fn capture(mm: &MemoryManager, layer: &Layer) -> io::Result<()> {
    let layout = Layout::of(&mm.snapshot_memory_ranges);
    let need = layer
        .offset
        .checked_add(layout.total())
        .ok_or_else(|| io::Error::other("the layer's offset overflows"))?;
    let size = file_size(&layer.file)?;
    if size < need {
        return Err(io::Error::other(format!(
            "the layer holds {size} bytes, fewer than its offset and the guest's memory ({need})"
        )));
    }
    set_direct(&layer.file)?;
    let skip_zero = snapshot_options::with(|o| o.named.memory_skip_zero) == Some(true);
    if skip_zero {
        zero_pages::check_new(&layer.file, layer.offset, layout.total())?;
    }
    let (written, taken) = written_pages(mm, &layout)?;
    write_pages(mm, layer, &layout, &written, skip_zero).inspect_err(|_| mm.give_back(&taken))
}

/// The file ranges of the pages the guest wrote over its baseline, and the
/// guest ranges taken from the dirty log, which a failure gives back.
type Taken = (Vec<Range<u64>>, Vec<Range<u64>>);

fn written_pages(mm: &MemoryManager, layout: &Layout) -> io::Result<Taken> {
    if let Some(pagemap) = snapshot_options::with(|o| o.pagemap.take()).flatten() {
        // A cold private guest's first capture: the zero baseline, and every
        // page present or swapped but the zero page.
        let pagemap = PageMap::lent(pagemap);
        pagemap.check_own(get_page_size())?;
        mm.install_zero_baseline(mm.snapshot_memory_ranges.clone())?;
        return Ok((mm.found(&pagemap, layout, Find::NotZero)?, Vec::new()));
    }
    if written::dirty_log_runs() {
        let baseline = mm
            .baseline()
            .ok_or_else(|| io::Error::other("the guest has no baseline"))?;
        if baseline != *layout {
            return Err(io::Error::other(
                "the baseline's ranges differ from the snapshot's",
            ));
        }
        let taken = mm.take_written()?;
        return match baseline.to_file(&taken) {
            Ok(file) => Ok((file, taken)),
            Err(e) => {
                mm.give_back(&taken);
                Err(e)
            }
        };
    }
    let source = mm.cow_source.as_ref().ok_or_else(|| {
        io::Error::other("a capture into a layer requires a copy-on-write source")
    })?;
    if Layout::of(&source.ranges) != *layout {
        return Err(io::Error::other(
            "the restore source's ranges differ from the snapshot's",
        ));
    }
    let memory = mm.guest_memory.memory();
    let mut found = Vec::new();
    for (gpa, len, file) in layout.ranges() {
        let host = memory
            .get_host_address(GuestAddress(*gpa))
            .map_err(io::Error::other)? as u64;
        for range in source.pagemap.private_ranges(host, *len)? {
            found.push(file + range.start..file + range.end);
        }
    }
    Ok((merged(found), Vec::new()))
}

/// Turns direct I/O on for a lent layer: the pages are resident in the
/// VMM's memory already, and the page cache would charge a second copy of
/// each to the VMM. A file that refuses direct I/O fails the capture.
fn set_direct(file: &File) -> io::Result<()> {
    // SAFETY: fcntl on a borrowed live descriptor, with no pointer.
    let ret = unsafe {
        let flags = libc::fcntl(file.as_raw_fd(), libc::F_GETFL);
        if flags < 0 || flags & libc::O_DIRECT != 0 {
            flags
        } else {
            libc::fcntl(file.as_raw_fd(), libc::F_SETFL, flags | libc::O_DIRECT)
        }
    };
    if ret < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Writes a shared region's range to the memory file from guest memory,
/// only where its backing file holds data, so the file keeps the region's
/// sparse layout. Every write is direct from page-aligned guest memory.
pub(super) fn write_shared_sparse(
    guest_memory: &GuestMemory,
    gpa: u64,
    src: &File,
    src_offset: u64,
    dst: &File,
    dst_offset: u64,
    len: u64,
) -> io::Result<bool> {
    let page = get_page_size();
    let end = src_offset + len;
    let mut cursor = src_offset;
    loop {
        let next = match next_data_extent(src.as_fd(), cursor, end) {
            Ok(next) => next,
            // A filesystem that cannot tell its holes takes the dense write.
            Err(_) if cursor == src_offset => return Ok(false),
            Err(e) => return Err(e),
        };
        let Some((data, extent)) = next else {
            break;
        };
        let first = (data - src_offset) / page * page;
        let last = (data + extent - src_offset).next_multiple_of(page).min(len);
        let host = guest_memory
            .get_host_address(GuestAddress(gpa + first))
            .map_err(io::Error::other)?;
        pwrite_all(dst, host, last - first, dst_offset + first)?;
        cursor = src_offset + last;
        if cursor >= end {
            break;
        }
    }
    Ok(true)
}

fn pwrite_all(file: &File, mut host: *const u8, mut len: u64, mut offset: u64) -> io::Result<()> {
    while len > 0 {
        let chunk = len.min(MAX_WRITE);
        // SAFETY: `host` names `chunk` bytes of mapped guest memory; the
        // descriptor is borrowed live.
        let ret = unsafe {
            libc::pwrite(
                file.as_raw_fd(),
                host.cast(),
                chunk as usize,
                offset as libc::off_t,
            )
        };
        if ret < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        if ret == 0 {
            return Err(io::Error::from(io::ErrorKind::WriteZero));
        }
        let wrote = ret as u64;
        // SAFETY: still inside the same mapped range.
        host = unsafe { host.add(wrote as usize) };
        len -= wrote;
        offset += wrote;
    }
    Ok(())
}

/// Writes each written page at the layer's offset plus its file offset.
/// With `skip_zero` a page that reads as zero is left unwritten.
pub(super) fn write_pages(
    mm: &MemoryManager,
    layer: &Layer,
    layout: &Layout,
    written: &[Range<u64>],
    skip_zero: bool,
) -> io::Result<()> {
    let memory = mm.guest_memory.memory();
    for (file, gpa, len) in layout.place(written)? {
        if skip_zero {
            zero_pages::write_data(&memory, &layer.file, layer.offset + file, gpa, len)?;
            continue;
        }
        let host = memory
            .get_host_address(GuestAddress(gpa))
            .map_err(io::Error::other)?;
        pwrite_all(&layer.file, host, len, layer.offset + file)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::FileExt;

    use super::*;

    #[test]
    fn a_long_write_is_cut_and_lands_whole() {
        let file = tempfile::tempfile().unwrap();
        let data = vec![7u8; (MAX_WRITE + 8192) as usize];
        pwrite_all(&file, data.as_ptr(), data.len() as u64, 4096).unwrap();
        let mut back = vec![0u8; data.len()];
        file.read_exact_at(&mut back, 4096).unwrap();
        assert_eq!(back, data);
    }
}
