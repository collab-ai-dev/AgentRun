// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! The local COW engine of a drive: `io_engine: "LocalCow"`.
//!
//! The drive's path is a symlink to the writer of a local delta; the first-party engine
//! (`agentrun-cow`) opens the writer read-write and locks it (`flock(LOCK_EX | LOCK_NB)`), opens
//! its direct descriptor where its header says so, and reads each parent of its chain by name. The
//! drive's size is the delta header's. A read, a write, a flush, a discard and a write of zeros
//! each map to one engine request.
//!
//! The engine runs up to 128 requests at once on a ring of its own. The drain of the guest's queue
//! hands it each request, which starts nothing, and dispatches it once at its end: one entry into
//! the kernel starts everything that waits for no other. No request holds the thread that serves
//! the queue, which on a drive of one queue also serves the rest of the VMM. The engine's eventfd
//! wakes that thread as requests end, in whatever order they do; requests that change the same
//! blocks keep the guest's order. A queue holds at most 128 requests: the next stays in the guest's
//! available ring until one was taken.
//!
//! A read marks the guest pages it names dirty when the engine admits it and again when it ended,
//! whether it succeeded or not.
//!
//! The drive's descriptor is its current writer's, the one that holds the writer's lock: after a
//! switch the drive's queries name the new writer, and the drive keeps no descriptor of the writer
//! it left, which only the chain reading it holds.

use std::fs::File;
use std::os::fd::{FromRawFd, IntoRawFd};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agentrun_cow::engine::{Admission, Drain, Segment};
use agentrun_cow::{CowEngine, EngineError, EngineOptions};
use vm_memory::GuestMemoryBackend;
use vmm_sys_util::eventfd::EventFd;

use super::{BlockIoError, FileEngineOk, RequestError};
use crate::devices::virtio::block::virtio::PendingRequest;
use crate::utils::{u64_to_usize, usize_to_u64};
use crate::vstate::memory::{GuestAddress, GuestMemoryExtension, GuestMemoryMmap};

/// The most bytes of one read or write.
const MAX_REQUEST: u64 = 64 << 20;
/// The segments a slot keeps room for between requests.
const KEPT_SEGMENTS: usize = 16;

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
    /// The local COW engine holds as many requests as it can
    Full,
}

/// A request's place while the engine holds it.
#[derive(Debug, Default)]
struct Slot {
    /// There while the engine holds the request.
    req: Option<PendingRequest>,
    /// The guest memory that a read writes.
    target: Vec<(GuestAddress, u32)>,
}

/// A drive's local COW engine, or that of one of its queues.
#[derive(Debug)]
pub struct LocalCowEngine {
    /// Dropped before the guest memory: its drop waits for what the kernel still runs.
    engine: CowEngine,
    /// The guest memory that the requests move, from the first of them to the queue's reset.
    memory: Option<GuestMemoryMmap>,
    /// The engine knows a request by its place here.
    slots: Vec<Slot>,
    free: Vec<usize>,
    /// The segments of the request being handed over.
    segments: Vec<Segment>,
    /// The engine's eventfd.
    completion_evt: EventFd,
}

fn engine_err(err: EngineError) -> LocalCowError {
    LocalCowError::Engine(err.to_string())
}

/// The options of every engine a VMM runs: each kernel call through a ring (the seccomp filters of
/// the VMM and of the block workers allow io_uring and no positional call).
pub fn engine_options() -> Result<EngineOptions, LocalCowError> {
    let factory =
        agentrun_cow::engine::uring::UringFactory::probe().map_err(LocalCowError::NoRing)?;
    Ok(EngineOptions {
        factory: Arc::new(factory),
        ..EngineOptions::default()
    })
}

fn mark_dirty(mem: &GuestMemoryMmap, segments: &[(GuestAddress, u32)]) {
    for &(addr, len) in segments {
        mem.mark_dirty(addr, len as usize);
    }
}

impl LocalCowEngine {
    /// Opens the writer the drive at `path` names. `file` is the drive as the device opened it:
    /// it is closed here, so the drive pins no writer but the one its engine serves.
    pub fn open(path: &Path, file: File) -> Result<Self, LocalCowError> {
        let engine = Self::open_with(path, engine_options()?)?;
        drop(file);
        Ok(engine)
    }

    pub(crate) fn open_with(path: &Path, options: EngineOptions) -> Result<Self, LocalCowError> {
        Self::over(CowEngine::open(path, options).map_err(engine_err)?)
    }

    /// The engine of another queue of the drive, over the same image.
    pub fn attach(&self) -> Result<Self, LocalCowError> {
        Self::over(self.engine.attach().map_err(engine_err)?)
    }

    fn over(engine: CowEngine) -> Result<Self, LocalCowError> {
        let notifier = engine
            .notifier()
            .ok_or(LocalCowError::Unsupported("factory without a ring"))?
            .try_clone_to_owned()
            .map_err(LocalCowError::NoRing)?;
        // SAFETY: a new descriptor of the engine's eventfd, which the EventFd owns from here on.
        let completion_evt = unsafe { EventFd::from_raw_fd(notifier.into_raw_fd()) };
        Ok(LocalCowEngine {
            engine,
            memory: None,
            slots: Vec::new(),
            free: Vec::new(),
            segments: Vec::new(),
            completion_evt,
        })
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

    /// Readable once a request may have ended. It is read before the first [`Self::pop`] of a
    /// wake and never after the last, so that no end goes unseen.
    pub fn completion_evt(&self) -> &EventFd {
        &self.completion_evt
    }

    /// Whether the queue may hand over another request. It may not while every slot is held, nor
    /// while the drive's writer is sealed: a write into it fails, and the drive is given another
    /// writer before its guest runs on, so what the guest asked waits in its ring.
    pub fn has_room(&mut self) -> bool {
        self.engine.leave();
        self.engine.has_capacity() && !self.engine.is_sealed()
    }

    /// Hands over a read into the guest's `segments` from `offset`.
    pub fn push_read(
        &mut self,
        offset: u64,
        mem: &GuestMemoryMmap,
        segments: &[(GuestAddress, u32)],
        req: PendingRequest,
    ) -> Result<FileEngineOk, RequestError<BlockIoError>> {
        self.push_transfer(true, offset, mem, segments, req)
    }

    /// Hands over a write of the guest's `segments` to `offset`.
    pub fn push_write(
        &mut self,
        offset: u64,
        mem: &GuestMemoryMmap,
        segments: &[(GuestAddress, u32)],
        req: PendingRequest,
    ) -> Result<FileEngineOk, RequestError<BlockIoError>> {
        self.push_transfer(false, offset, mem, segments, req)
    }

    /// Hands over a read (`to_memory`) or a write of the guest's `segments` at `offset`.
    pub fn push_transfer(
        &mut self,
        to_memory: bool,
        offset: u64,
        mem: &GuestMemoryMmap,
        segments: &[(GuestAddress, u32)],
        req: PendingRequest,
    ) -> Result<FileEngineOk, RequestError<BlockIoError>> {
        if let Err(error) = self.gather(mem, segments) {
            return Err(RequestError {
                req,
                error: BlockIoError::LocalCow(error),
            });
        }
        if self.memory.is_none() {
            self.memory = Some(mem.clone());
        }
        let slot = self.slot();
        if to_memory {
            mark_dirty(mem, segments);
            self.slots[slot].target.extend_from_slice(segments);
        }
        let id = usize_to_u64(slot);
        let memory = self.segments.iter().copied();
        // SAFETY: `gather` took each segment from the guest's memory, which `self.memory` keeps
        // mapped until the queue's reset, after every request ended, and the engine is dropped
        // before it. This process borrows none of it; the guest owns the bytes meanwhile, as with
        // every device.
        let admitted = unsafe {
            if to_memory {
                self.engine.enqueue_read(id, offset, memory)
            } else {
                self.engine.enqueue_write(id, offset, memory)
            }
        };
        self.keep(slot, admitted, req)
    }

    /// Hands over a flush.
    pub fn push_flush(
        &mut self,
        req: PendingRequest,
    ) -> Result<FileEngineOk, RequestError<BlockIoError>> {
        let slot = self.slot();
        let admitted = self.engine.enqueue_flush(usize_to_u64(slot));
        self.keep(slot, admitted, req)
    }

    /// Hands over an owned zero of `range` (byte offset, byte length): a discard or a write of
    /// zeros.
    pub fn push_zero(
        &mut self,
        range: (u64, u32),
        req: PendingRequest,
    ) -> Result<FileEngineOk, RequestError<BlockIoError>> {
        let slot = self.slot();
        let (offset, len) = range;
        let admitted = self
            .engine
            .enqueue_zero(usize_to_u64(slot), offset, u64::from(len));
        self.keep(slot, admitted, req)
    }

    /// Starts everything handed over that waits for no other request, with one entry into the
    /// kernel.
    pub fn dispatch(&mut self) {
        self.engine.dispatch();
    }

    /// The next request that ended, and the bytes it moved.
    pub fn pop(&mut self) -> Option<(PendingRequest, Result<u32, LocalCowError>)> {
        loop {
            let ended = self.engine.next_completion()?;
            let slot = u64_to_usize(ended.id);
            let Some(req) = self.slots.get_mut(slot).and_then(|slot| slot.req.take()) else {
                // Every id is a slot's.
                continue;
            };
            if let Some(mem) = &self.memory {
                mark_dirty(mem, &self.slots[slot].target);
            }
            self.release(slot);
            let result = ended
                .result
                .map(|bytes| u32::try_from(bytes).unwrap_or(u32::MAX))
                .map_err(engine_err);
            return Some((req, result));
        }
    }

    /// Waits until every request ended; they are still to be taken. With `discard` nobody takes
    /// them: those that did not start never do, and the queue may serve another guest memory.
    pub fn drain(&mut self, discard: bool) {
        if !discard {
            self.engine.drain(Drain::Finish);
            return;
        }
        self.engine.drain(Drain::Discard);
        while self.pop().is_some() {}
        self.memory = None;
    }

    /// Waits at most `wait` until every request ended, and answers whether they did.
    pub fn drain_within(&mut self, wait: Duration) -> bool {
        self.engine.drain_within(wait)
    }

    /// Flushes what completed, where the drive's policy asks for it.
    pub fn flush(&mut self) -> Result<(), LocalCowError> {
        self.engine.flush_completed().map_err(engine_err)
    }

    /// Finds the memory of `segments` in the guest's.
    fn gather(
        &mut self,
        mem: &GuestMemoryMmap,
        segments: &[(GuestAddress, u32)],
    ) -> Result<(), LocalCowError> {
        let total: u64 = segments.iter().map(|&(_, len)| u64::from(len)).sum();
        if total > MAX_REQUEST {
            return Err(LocalCowError::Unsupported("request of more than 64 MiB"));
        }
        self.segments.clear();
        for &(addr, len) in segments {
            let len = len as usize;
            let slice = mem
                .get_slice(addr, len)
                .map_err(LocalCowError::GuestMemory)?;
            self.segments
                .push(Segment::new(slice.ptr_guard_mut().as_ptr(), len));
        }
        Ok(())
    }

    /// A free slot for the next request.
    fn slot(&mut self) -> usize {
        self.free.pop().unwrap_or_else(|| {
            self.slots.push(Slot::default());
            self.slots.len() - 1
        })
    }

    /// Keeps `req` in `slot` where the engine admitted it, and gives it back where it did not.
    fn keep(
        &mut self,
        slot: usize,
        admitted: Result<Admission, EngineError>,
        req: PendingRequest,
    ) -> Result<FileEngineOk, RequestError<BlockIoError>> {
        let error = match admitted {
            Ok(Admission::Queued) => {
                self.slots[slot].req = Some(req);
                return Ok(FileEngineOk::Submitted);
            }
            Ok(Admission::Full) => LocalCowError::Full,
            Err(err) => engine_err(err),
        };
        self.release(slot);
        Err(RequestError {
            req,
            error: BlockIoError::LocalCow(error),
        })
    }

    fn release(&mut self, slot: usize) {
        let target = &mut self.slots[slot].target;
        if target.capacity() > KEPT_SEGMENTS {
            *target = Vec::new();
        }
        target.clear();
        self.free.push(slot);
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

    pub(crate) fn mem(len: usize) -> GuestMemoryMmap {
        GuestMemoryMmap::from_regions(
            memory::anonymous(&[(GuestAddress(0), len)], true, HugePageConfig::None)
                .unwrap()
                .into_iter()
                .map(|region| GuestRegionMmapExt::dram_from_mmap_region(region, 0))
                .collect(),
        )
        .unwrap()
    }

    /// Dispatches `engine` and waits for the request that it holds, on its event as the device does.
    fn run(
        engine: &mut LocalCowEngine,
        pushed: Result<FileEngineOk, RequestError<BlockIoError>>,
    ) -> Result<u32, String> {
        match pushed {
            Ok(FileEngineOk::Submitted) => {}
            Ok(done) => panic!("{done:?} did not wait for its dispatch"),
            Err(err) => return Err(err.error.to_string()),
        }
        assert!(engine.pop().is_none(), "nothing runs before the dispatch");
        engine.dispatch();
        next(engine)
    }

    /// The next end of a request of `engine`, waited for on its event.
    fn next(engine: &mut LocalCowEngine) -> Result<u32, String> {
        loop {
            wait_for(engine.completion_evt());
            engine.completion_evt().read().unwrap();
            if let Some((_, result)) = engine.pop() {
                // What is left is still to be woken for.
                engine.completion_evt().write(1).unwrap();
                return result.map_err(|err| err.to_string());
            }
        }
    }

    /// Waits until `event` is readable, 10 s at most.
    pub(crate) fn wait_for(event: &EventFd) {
        use std::os::fd::AsRawFd;

        let mut poll = libc::pollfd {
            fd: event.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one pollfd of this frame.
        assert_eq!(unsafe { libc::poll(&raw mut poll, 1, 10_000) }, 1);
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
        let pushed = engine.push_write(65536, &mem, &segments, PendingRequest::default());
        assert_eq!(run(&mut engine, pushed), Ok(8192));
        let back = [(GuestAddress(0x10000), 8192)];
        let pushed = engine.push_read(65536, &mem, &back, PendingRequest::default());
        assert_eq!(run(&mut engine, pushed), Ok(8192));
        let mut bytes = vec![0u8; 8192];
        mem.read_slice(&mut bytes, GuestAddress(0x10000)).unwrap();
        assert!(bytes.iter().all(|&b| b == 0xab));
        for range in [(65536, 4096), (69632, 4096)] {
            let pushed = engine.push_zero(range, PendingRequest::default());
            assert_eq!(run(&mut engine, pushed), Ok(4096));
        }
        let pushed = engine.push_read(65536, &mem, &back, PendingRequest::default());
        assert_eq!(run(&mut engine, pushed), Ok(8192));
        mem.read_slice(&mut bytes, GuestAddress(0x10000)).unwrap();
        assert!(bytes.iter().all(|&b| b == 0));
        let pushed = engine.push_flush(PendingRequest::default());
        assert_eq!(run(&mut engine, pushed), Ok(0));
        engine.flush().unwrap();
    }

    #[test]
    fn test_second_engine_refused_by_the_lock() {
        let (_dir, drive) = delta_drive(1 << 20);
        let _first = LocalCowEngine::open(&drive, File::open(&drive).unwrap()).unwrap();
        LocalCowEngine::open(&drive, File::open(&drive).unwrap()).unwrap_err();
    }

    #[test]
    fn test_a_refused_request_takes_no_slot() {
        let (_dir, drive) = delta_drive(1 << 20);
        let mut engine = LocalCowEngine::open(&drive, File::open(&drive).unwrap()).unwrap();
        let mem = mem(1 << 20);
        for _ in 0..200 {
            // Past the guest's memory, past the disk, and more than a request may move.
            engine
                .push_read(
                    0,
                    &mem,
                    &[(GuestAddress(1 << 20), 4096)],
                    PendingRequest::default(),
                )
                .unwrap_err();
            engine
                .push_read(
                    1 << 20,
                    &mem,
                    &[(GuestAddress(0), 4096)],
                    PendingRequest::default(),
                )
                .unwrap_err();
            engine
                .push_write(
                    0,
                    &mem,
                    &[(GuestAddress(0), 1 << 20); 65],
                    PendingRequest::default(),
                )
                .unwrap_err();
        }
        assert!(engine.has_room());
        assert!(engine.slots.len() <= 1);
        let good = engine.push_read(
            0,
            &mem,
            &[(GuestAddress(0), 4096)],
            PendingRequest::default(),
        );
        assert_eq!(run(&mut engine, good), Ok(4096));
    }

    #[test]
    fn test_a_drain_enters_the_kernel_once_and_a_full_engine_takes_no_more() {
        let (_dir, drive) = delta_drive(8 << 20);
        let mut engine = LocalCowEngine::open(&drive, File::open(&drive).unwrap()).unwrap();
        let mem = mem(1 << 20);
        for block in 0..128u32 {
            assert!(engine.has_room());
            let at = u64::from(block) * 4096;
            mem.write_slice(&[u8::try_from(block).unwrap(); 4096], GuestAddress(at))
                .unwrap();
            let segments = [(GuestAddress(at), 4096)];
            engine
                .push_write(at, &mem, &segments, PendingRequest::default())
                .unwrap();
        }
        assert!(!engine.has_room());
        let full = engine
            .push_flush(PendingRequest::default())
            .unwrap_err()
            .error;
        assert!(full.is_throttling_err(), "{full}");
        let before = engine.engine().submit_counts();
        engine.dispatch();
        let after = engine.engine().submit_counts();
        assert_eq!(after.enters - before.enters, 1);
        assert_eq!(after.operations - before.operations, 128);
        for _ in 0..128 {
            assert_eq!(next(&mut engine), Ok(4096));
        }
        assert!(engine.has_room());
    }

    #[test]
    fn test_a_read_marks_its_memory_at_its_start_and_at_its_end() {
        use vm_memory::GuestMemoryRegion;

        use crate::vstate::memory::Bitmap;

        let (_dir, drive) = delta_drive(1 << 20);
        let mut engine = LocalCowEngine::open(&drive, File::open(&drive).unwrap()).unwrap();
        let mem = mem(1 << 20);
        let dirty = |page: usize| {
            let region = mem.iter().next().unwrap();
            region.bitmap().dirty_at(page * 4096)
        };
        mem.reset_dirty();
        let segments = [(GuestAddress(0x3000), 4096)];
        engine
            .push_read(0, &mem, &segments, PendingRequest::default())
            .unwrap();
        assert!(dirty(3) && !dirty(4));
        // A capture took the marks while the read ran.
        mem.reset_dirty();
        engine.dispatch();
        assert_eq!(next(&mut engine), Ok(4096));
        assert!(dirty(3) && !dirty(4));
    }

    #[test]
    fn test_a_reset_ends_what_runs_and_lets_the_guest_memory_go() {
        let (_dir, drive) = delta_drive(8 << 20);
        let mut engine = LocalCowEngine::open(&drive, File::open(&drive).unwrap()).unwrap();
        let first = mem(1 << 20);
        for block in 0..64u64 {
            let segments = [(GuestAddress(block * 4096), 4096)];
            engine
                .push_write(block * 4096, &first, &segments, PendingRequest::default())
                .unwrap();
        }
        engine.dispatch();
        // One more that was never dispatched.
        engine.push_flush(PendingRequest::default()).unwrap();
        engine.drain(true);
        assert!(engine.pop().is_none());
        assert!(engine.engine().is_idle() && engine.memory.is_none());
        // The next guest memory of the drive.
        let other = mem(1 << 20);
        let read = engine.push_read(
            0,
            &other,
            &[(GuestAddress(0), 4096)],
            PendingRequest::default(),
        );
        assert_eq!(run(&mut engine, read), Ok(4096));
    }

    #[test]
    fn test_a_sealed_drive_takes_nothing_until_it_has_a_writer() {
        let (_dir, drive) = delta_drive(1 << 20);
        let mut engine = LocalCowEngine::open(&drive, File::open(&drive).unwrap()).unwrap();
        assert!(engine.has_room());
        engine.engine().seal().unwrap();
        assert!(!engine.has_room());
    }
}
