// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! A diff snapshot written into a memory layer at an offset.
//!
//! A pause writes a checkpoint's memory as a layer whose header and map come before its pages, so
//! `PUT /snapshot/create` takes `mem_file_offset`: a diff snapshot then writes each page the guest
//! wrote at that offset plus the page's own offset in the memory file, into a file that already
//! holds at least the offset plus the memory. The VMM opens the file write-only and never creates,
//! truncates or resizes it; it skips clean ranges and unplugged slots by seeking. With
//! `mem_file_direct` the file is opened with `O_DIRECT`, so the VMM's cgroup holds no page cache of
//! the capture. Each write is at most 16 MiB: a direct write pins what it names. The file is synced
//! only with `sync_snapshot_files`.

use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom};
use std::os::unix::fs::OpenOptionsExt;

use vm_memory::bitmap::BitmapSlice;
use vm_memory::{
    GuestMemoryBackend, GuestMemoryRegion, VolatileMemoryError, VolatileSlice, WriteVolatile,
};

use crate::arch::host_page_size;
use crate::persist::CreateSnapshotError;
use crate::utils::file_size::backing_size;
use crate::vmm_config::snapshot::{CreateSnapshotParams, SnapshotType};
use crate::vstate::memory::GuestMemoryExtension;
use crate::vstate::vm::KvmVm;

/// The largest write of a snapshot's memory.
pub const MAX_WRITE: usize = 16 << 20;

/// Errors of a snapshot into a layer.
#[derive(Debug, thiserror::Error, displaydoc::Display)]
pub enum SnapshotLayerError {
    /// A memory file at an offset or with direct I/O takes a diff snapshot only
    NotDiff,
    /// The memory file holds {len} bytes, fewer than the offset {offset} plus the memory {memory}
    TooShort {
        /// The file's length.
        len: u64,
        /// The offset asked.
        offset: u64,
        /// The memory's size.
        memory: u64,
    },
    /// The offset {0} of a direct write is not a multiple of the page size
    Unaligned(u64),
}

/// Whether a snapshot writes its memory into a layer: at an offset, with direct I/O, or into a
/// new file that leaves zero pages as holes.
pub fn into_layer(params: &CreateSnapshotParams) -> bool {
    params.mem_file_offset.is_some() || params.mem_file_direct || params.mem_file_skip_zero
}

/// A writer that writes at most 16 MiB at a time.
#[derive(Debug)]
struct BoundedWriter<'a>(&'a mut File);

impl WriteVolatile for BoundedWriter<'_> {
    fn write_volatile<B: BitmapSlice>(
        &mut self,
        buf: &VolatileSlice<B>,
    ) -> Result<usize, VolatileMemoryError> {
        let piece = buf.subslice(0, buf.len().min(MAX_WRITE))?;
        self.0.write_volatile(&piece)
    }
}

impl Seek for BoundedWriter<'_> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(pos)
    }
}

/// Writes the pages the guest wrote into the existing memory file at `mem_file_offset`.
pub fn snapshot_memory_into_layer(
    vm: &KvmVm,
    params: &CreateSnapshotParams,
) -> Result<(), CreateSnapshotError> {
    use CreateSnapshotError::{Layer, MemoryBackingFile};

    if params.snapshot_type != SnapshotType::Diff {
        return Err(Layer(SnapshotLayerError::NotDiff));
    }
    let offset = params.mem_file_offset.unwrap_or(0);
    if params.mem_file_direct && !offset.is_multiple_of(host_page_size() as u64) {
        return Err(Layer(SnapshotLayerError::Unaligned(offset)));
    }
    let flags = libc::O_CLOEXEC
        | if params.mem_file_direct {
            libc::O_DIRECT
        } else {
            0
        };
    let mut file: File = OpenOptions::new()
        .write(true)
        .custom_flags(flags)
        .open(&params.mem_file_path)
        .map_err(|err| MemoryBackingFile("open", err))?;
    let len = backing_size(&file).map_err(|err| MemoryBackingFile("size", err))?;
    let memory = vm
        .guest_memory()
        .iter()
        .map(|region| region.len())
        .sum::<u64>();
    if offset.checked_add(memory).is_none_or(|end| len < end) {
        return Err(Layer(SnapshotLayerError::TooShort {
            len,
            offset,
            memory,
        }));
    }
    file.seek(SeekFrom::Start(offset))
        .map_err(|err| MemoryBackingFile("seek", err))?;
    let dirty_bitmap = vm.get_dirty_bitmap()?;
    // On success the device record is reset; on failure KVM's bitmap is stored back into it.
    if params.mem_file_skip_zero {
        crate::vstate::zero_pages::dump_dirty_skipping_zero(
            vm.guest_memory(),
            &mut BoundedWriter(&mut file),
            &dirty_bitmap,
        )?;
    } else {
        vm.guest_memory()
            .dump_dirty(&mut BoundedWriter(&mut file), &dirty_bitmap)?;
    }
    if params.sync_snapshot_files {
        file.sync_all()
            .map_err(|err| MemoryBackingFile("sync_all", err))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use vm_memory::{Bytes, GuestAddress};
    use vmm_sys_util::tempfile::TempFile;

    use super::*;
    use crate::vmm_config::machine_config::HugePageConfig;
    use crate::vstate::vm::tests::setup_vm;

    fn tracked_vm(len: usize) -> KvmVm {
        let mut vm = setup_vm();
        let regions =
            crate::vstate::memory::anonymous(&[(GuestAddress(0), len)], true, HugePageConfig::None)
                .unwrap();
        vm.register_dram_memory_regions(regions).unwrap();
        vm
    }

    fn params(
        path: &std::path::Path,
        offset: Option<u64>,
        kind: SnapshotType,
    ) -> CreateSnapshotParams {
        CreateSnapshotParams {
            snapshot_type: kind,
            snapshot_path: path.to_path_buf(),
            mem_file_path: path.to_path_buf(),
            sync_snapshot_files: false,
            mem_file_offset: offset,
            mem_file_direct: false,
            mem_file_skip_zero: false,
        }
    }

    #[test]
    fn test_diff_into_a_layer_at_an_offset() {
        let vm = tracked_vm(1 << 20);
        let page = host_page_size() as u64;
        vm.guest_memory()
            .write_slice(&[0xab; 16], GuestAddress(2 * page))
            .unwrap();
        let file = TempFile::new().unwrap();
        let offset = 8192;
        file.as_file().set_len(offset + (1 << 20) + 4096).unwrap();
        snapshot_memory_into_layer(
            &vm,
            &params(file.as_path(), Some(offset), SnapshotType::Diff),
        )
        .unwrap();
        // Never resized.
        assert_eq!(
            file.as_file().metadata().unwrap().len(),
            offset + (1 << 20) + 4096
        );
        let mut bytes = Vec::new();
        File::open(file.as_path())
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        let at = usize::try_from(offset + 2 * page).unwrap();
        assert_eq!(&bytes[at..at + 16], &[0xab; 16]);
        // A clean page is a hole: never written.
        assert!(bytes[..at].iter().all(|&b| b == 0));
    }

    #[test]
    fn test_full_into_a_layer_is_refused() {
        let vm = tracked_vm(1 << 20);
        let file = TempFile::new().unwrap();
        file.as_file().set_len(2 << 20).unwrap();
        assert!(matches!(
            snapshot_memory_into_layer(&vm, &params(file.as_path(), Some(0), SnapshotType::Full)),
            Err(CreateSnapshotError::Layer(SnapshotLayerError::NotDiff))
        ));
    }

    #[test]
    fn test_short_file_is_refused() {
        let vm = tracked_vm(1 << 20);
        let file = TempFile::new().unwrap();
        file.as_file().set_len(1 << 20).unwrap();
        assert!(matches!(
            snapshot_memory_into_layer(
                &vm,
                &params(file.as_path(), Some(4096), SnapshotType::Diff)
            ),
            Err(CreateSnapshotError::Layer(
                SnapshotLayerError::TooShort { .. }
            ))
        ));
    }

    #[test]
    fn test_missing_file_is_not_created() {
        let vm = tracked_vm(1 << 20);
        let dir = vmm_sys_util::tempdir::TempDir::new().unwrap();
        let path = dir.as_path().join("missing");
        snapshot_memory_into_layer(&vm, &params(&path, Some(0), SnapshotType::Diff)).unwrap_err();
        assert!(!path.exists());
    }

    #[test]
    fn test_bounded_writer_writes_at_most_16_mib() {
        let file = TempFile::new().unwrap();
        let mut handle = file.into_file();
        let mut data = vec![1u8; MAX_WRITE + 4096];
        // SAFETY: the buffer outlives the slice.
        let slice = unsafe { VolatileSlice::new(data.as_mut_ptr(), data.len()) };
        let written = BoundedWriter(&mut handle).write_volatile(&slice).unwrap();
        assert!(written <= MAX_WRITE);
        BoundedWriter(&mut handle)
            .write_all_volatile(&slice.offset(written).unwrap())
            .unwrap();
        assert_eq!(handle.metadata().unwrap().len(), data.len() as u64);
    }
}
