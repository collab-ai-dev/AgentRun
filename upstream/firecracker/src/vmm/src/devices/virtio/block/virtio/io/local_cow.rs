// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! The local COW engine of a drive: `io_engine: "LocalCow"`.
//!
//! The drive's path is a symlink to the writer of a local delta; the first-party engine
//! (`agentrun-cow`) opens the writer read-write and locks it (`flock(LOCK_EX | LOCK_NB)`), opens
//! its direct descriptor where its header says so, and reads each parent of its chain by name. The
//! drive's size is the delta header's. A read, a write, a flush, a discard and a write of zeros
//! each map to one engine operation, run on the thread that serves the queue, each kernel call
//! through that thread's ring. A read marks the guest pages it names dirty when the engine admits
//! it and again when it completes, whether it succeeded or not.
//!
//! The drive's descriptor is its current writer's, the one that holds the writer's lock: after a
//! switch the drive's queries name the new writer, and the drive keeps no descriptor of the writer
//! it left, which only the chain reading it holds.

use std::fs::File;
use std::io::{IoSlice, IoSliceMut};
use std::path::Path;
use std::sync::Arc;

use agentrun_cow::{CowEngine, EngineOptions, EngineRequest};
use vm_memory::GuestMemoryBackend;

use crate::vstate::memory::{GuestAddress, GuestMemoryExtension, GuestMemoryMmap};

/// Errors of the local COW engine.
#[derive(Debug, thiserror::Error, displaydoc::Display)]
pub enum LocalCowError {
    /// The local COW engine: {0}
    Engine(String),
    /// No io_uring for the local COW engine: {0}
    NoRing(std::io::Error),
    /// A request names guest memory outside the guest: {0}
    GuestMemory(vm_memory::GuestMemoryError),
    /// The local COW engine takes no {0}
    Unsupported(&'static str),
}

/// A drive's local COW engine.
#[derive(Debug)]
pub struct LocalCowEngine {
    engine: CowEngine,
}

fn engine_err(err: agentrun_cow::EngineError) -> LocalCowError {
    LocalCowError::Engine(err.to_string())
}

/// The options of every engine a VMM runs: each kernel call through the calling thread's ring
/// (the seccomp filters of the VMM and of the block workers allow io_uring and no positional
/// call).
pub fn engine_options() -> Result<EngineOptions, LocalCowError> {
    let factory =
        agentrun_cow::engine::uring::UringFactory::probe().map_err(LocalCowError::NoRing)?;
    Ok(EngineOptions {
        factory: Arc::new(factory),
        ..EngineOptions::default()
    })
}

/// The guest memory of `segments`, as slices the engine reads into.
fn guest_slices_mut<'m>(
    mem: &'m GuestMemoryMmap,
    segments: &[(GuestAddress, u32)],
) -> Result<Vec<IoSliceMut<'m>>, LocalCowError> {
    segments
        .iter()
        .map(|&(addr, len)| {
            let slice = mem
                .get_slice(addr, len as usize)
                .map_err(LocalCowError::GuestMemory)?;
            // SAFETY: `get_slice` checked that the range is guest memory of one region, which
            // the VMM keeps mapped while a request runs; the guest gave the buffer to the device
            // for the request, and the engine writes it before the request completes.
            let bytes = unsafe {
                std::slice::from_raw_parts_mut(slice.ptr_guard_mut().as_ptr(), len as usize)
            };
            Ok(IoSliceMut::new(bytes))
        })
        .collect()
}

/// The guest memory of `segments`, as slices the engine writes from.
fn guest_slices<'m>(
    mem: &'m GuestMemoryMmap,
    segments: &[(GuestAddress, u32)],
) -> Result<Vec<IoSlice<'m>>, LocalCowError> {
    segments
        .iter()
        .map(|&(addr, len)| {
            let slice = mem
                .get_slice(addr, len as usize)
                .map_err(LocalCowError::GuestMemory)?;
            // SAFETY: as above; the engine only reads the buffer.
            let bytes =
                unsafe { std::slice::from_raw_parts(slice.ptr_guard().as_ptr(), len as usize) };
            Ok(IoSlice::new(bytes))
        })
        .collect()
}

fn total(segments: &[(GuestAddress, u32)]) -> u32 {
    segments
        .iter()
        .fold(0u32, |sum, &(_, len)| sum.saturating_add(len))
}

impl LocalCowEngine {
    /// Opens the writer the drive at `path` names. `file` is the drive as the device opened it:
    /// it is closed here, so the drive pins no writer but the one its engine serves.
    pub fn open(path: &Path, file: File) -> Result<Self, LocalCowError> {
        let engine = CowEngine::open(path, engine_options()?).map_err(engine_err)?;
        drop(file);
        Ok(LocalCowEngine { engine })
    }

    /// The engine of another queue of the drive, over the same image.
    pub fn attach(&self) -> Result<Self, LocalCowError> {
        let engine = self.engine.attach().map_err(engine_err)?;
        Ok(LocalCowEngine { engine })
    }

    /// The drive's size in bytes: the delta header's.
    pub fn size(&self) -> u64 {
        self.engine.size()
    }

    /// The path of the writer the engine serves.
    #[cfg(test)]
    pub fn writer_path(&self) -> &Path {
        self.engine.writer_path()
    }

    /// The writer the engine serves now, as the descriptor that holds its lock.
    pub fn file(&self) -> &File {
        self.engine.writer_file()
    }

    /// The engine.
    pub fn engine(&mut self) -> &mut CowEngine {
        &mut self.engine
    }

    /// Reads into the guest's `segments` at `offset`; marks them dirty before and after.
    pub fn read(
        &mut self,
        offset: u64,
        mem: &GuestMemoryMmap,
        segments: &[(GuestAddress, u32)],
    ) -> Result<u32, LocalCowError> {
        let mark = || {
            for &(addr, len) in segments {
                mem.mark_dirty(addr, len as usize);
            }
        };
        mark();
        let result = guest_slices_mut(mem, segments).and_then(|mut bufs| {
            self.engine
                .execute(EngineRequest::Read {
                    offset,
                    bufs: &mut bufs,
                })
                .map_err(engine_err)
        });
        mark();
        result.map(|_| total(segments))
    }

    /// Writes the guest's `segments` at `offset`.
    pub fn write(
        &mut self,
        offset: u64,
        mem: &GuestMemoryMmap,
        segments: &[(GuestAddress, u32)],
    ) -> Result<u32, LocalCowError> {
        let bufs = guest_slices(mem, segments)?;
        self.engine
            .execute(EngineRequest::Write {
                offset,
                bufs: &bufs,
            })
            .map_err(engine_err)?;
        Ok(total(segments))
    }

    /// Flushes the drive.
    pub fn flush(&mut self) -> Result<(), LocalCowError> {
        self.engine.flush().map_err(engine_err)
    }

    /// An owned zero of `len` bytes at `offset`: a discard or a write of zeros.
    pub fn zero(&mut self, offset: u64, len: u32, discard: bool) -> Result<u32, LocalCowError> {
        let len_u64 = u64::from(len);
        let request = if discard {
            EngineRequest::Discard {
                offset,
                len: len_u64,
            }
        } else {
            EngineRequest::WriteZeroes {
                offset,
                len: len_u64,
            }
        };
        self.engine.execute(request).map_err(engine_err)?;
        Ok(len)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;

    use agentrun_cow::DeltaHeader;
    use agentrun_cow::delta::{FlushPolicy, ParentKind, PartKind, PayloadCache};
    use vm_memory::Bytes;
    use vmm_sys_util::tempdir::TempDir;

    use super::*;
    use crate::vmm_config::machine_config::HugePageConfig;
    use crate::vstate::memory::{self, GuestRegionMmapExt};

    /// A writer over a raw base of `size` bytes in a fresh directory, and the drive's symlink.
    pub(crate) fn delta_drive(size: u64) -> (TempDir, PathBuf) {
        let dir = TempDir::new().unwrap();
        let base = dir.as_path().join("base.raw");
        let base_file = File::create(&base).unwrap();
        base_file.set_len(size).unwrap();
        let writer = dir.as_path().join("disk.cow");
        let header = DeltaHeader {
            size,
            sealed: false,
            parent_kind: ParentKind::RawFile,
            parent_name: "base.raw".into(),
            flush_policy: FlushPolicy::Order,
            payload_cache: PayloadCache::PageCache,
            level: 0,
            part_kind: PartKind::Payload,
            allocate_ahead: 0,
            rebase: false,
            remote: None,
        };
        agentrun_cow::file::create_delta(&writer, &header).unwrap();
        let drive = dir.as_path().join("drive");
        std::os::unix::fs::symlink(&writer, &drive).unwrap();
        (dir, drive)
    }

    fn mem(len: usize) -> GuestMemoryMmap {
        GuestMemoryMmap::from_regions(
            memory::anonymous(&[(GuestAddress(0), len)], true, HugePageConfig::None)
                .unwrap()
                .into_iter()
                .map(|region| GuestRegionMmapExt::dram_from_mmap_region(region, 0))
                .collect(),
        )
        .unwrap()
    }

    #[test]
    fn test_write_read_zero_flush() {
        let (_dir, drive) = delta_drive(8 << 20);
        let file = File::open(&drive).unwrap();
        let mut engine = LocalCowEngine::open(&drive, file).unwrap();
        assert_eq!(engine.size(), 8 << 20);
        let mem = mem(1 << 20);
        mem.write_slice(&[0xab; 8192], GuestAddress(0x1000))
            .unwrap();
        // Two segments, one request.
        let segments = [(GuestAddress(0x1000), 4096), (GuestAddress(0x2000), 4096)];
        assert_eq!(engine.write(65536, &mem, &segments).unwrap(), 8192);
        assert_eq!(
            engine
                .read(65536, &mem, &[(GuestAddress(0x10000), 8192)])
                .unwrap(),
            8192
        );
        let mut back = vec![0u8; 8192];
        mem.read_slice(&mut back, GuestAddress(0x10000)).unwrap();
        assert!(back.iter().all(|&b| b == 0xab));
        engine.zero(65536, 4096, true).unwrap();
        engine.zero(69632, 4096, false).unwrap();
        engine
            .read(65536, &mem, &[(GuestAddress(0x10000), 8192)])
            .unwrap();
        mem.read_slice(&mut back, GuestAddress(0x10000)).unwrap();
        assert!(back.iter().all(|&b| b == 0));
        engine.flush().unwrap();
    }

    #[test]
    fn test_second_engine_refused_by_the_lock() {
        let (_dir, drive) = delta_drive(1 << 20);
        let _first = LocalCowEngine::open(&drive, File::open(&drive).unwrap()).unwrap();
        LocalCowEngine::open(&drive, File::open(&drive).unwrap()).unwrap_err();
    }

    #[test]
    fn test_read_outside_guest_memory_is_refused() {
        let (_dir, drive) = delta_drive(1 << 20);
        let mut engine = LocalCowEngine::open(&drive, File::open(&drive).unwrap()).unwrap();
        let mem = mem(1 << 20);
        engine
            .read(0, &mem, &[(GuestAddress(1 << 20), 4096)])
            .unwrap_err();
    }
}
