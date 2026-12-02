// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! Direct I/O of the async engine: the bounce buffers it lends to requests in flight, the
//! requests it transfers on the device's thread, and the barrier before its ring is replaced or
//! dropped.
//!
//! A request whose guest buffer does not meet the alignment of an `O_DIRECT` file borrows one of
//! seven bounce buffers of 2 MiB: a write copies the guest's bytes into it before it is pushed, a
//! read copies the bytes it read out of it when it is popped (a copy that fails answers
//! `-EFAULT`). A request larger than a buffer, or one that finds none free, is transferred on the
//! device's thread through an eighth buffer, in 2 MiB pieces, and completes through a queue the
//! engine pops before its ring.
//!
//! Before its ring is replaced or dropped, the engine submits and waits until no submission is in
//! flight, at most sixteen times. If the wait fails, the buffers lent to requests in flight are
//! leaked rather than freed while the kernel may still use them.

use std::collections::VecDeque;

use vm_memory::{Bytes, GuestMemoryBackend};

use super::super::direct::{
    Alignment, BARRIER_TRIES, BOUNCE_LEN, Buffer, LENT_BUFFERS, SyncDirect,
};
use super::{AsyncFileEngine, AsyncIoError, WrappedRequest};
use crate::devices::virtio::block::virtio::PendingRequest;
use crate::devices::virtio::block::virtio::io::RequestError;
use crate::io_uring::operation::{Cqe, Operation};
use crate::logger::error;
use crate::vstate::memory::{GuestAddress, GuestMemoryMmap};

/// An entry of a vectored transfer's `iovec` array (the layout of `struct iovec` on a 64-bit host).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct IoVec {
    base: u64,
    len: u64,
}

/// What a request in flight borrowed: a bounce buffer, or the segments and the `iovec` array of a
/// vectored transfer straight through guest memory, kept until the kernel completes it.
#[derive(Debug)]
pub struct Lent {
    index: Option<usize>,
    addr: GuestAddress,
    read: bool,
    segments: Vec<(GuestAddress, u32)>,
    iovecs: Box<[IoVec]>,
}

/// The direct I/O of an async engine.
#[derive(Debug)]
pub struct AsyncDirect {
    sync: SyncDirect,
    lent: Vec<Option<Buffer>>,
    busy: [bool; LENT_BUFFERS],
    /// Requests transferred on the device's thread, popped before the ring.
    local: VecDeque<Cqe<WrappedRequest>>,
}

impl AsyncDirect {
    fn new(align: Alignment) -> Self {
        AsyncDirect {
            sync: SyncDirect::new(align),
            lent: (0..LENT_BUFFERS).map(|_| None).collect(),
            busy: [false; LENT_BUFFERS],
            local: VecDeque::new(),
        }
    }

    /// A free buffer to lend, allocated on its first use.
    fn borrow(&mut self) -> Option<usize> {
        let index = self.busy.iter().position(|busy| !busy)?;
        if self.lent[index].is_none() {
            self.lent[index] = Some(Buffer::new().ok()?);
        }
        self.busy[index] = true;
        Some(index)
    }

    fn buffer(&mut self, index: usize) -> &mut Buffer {
        // A borrowed index always holds a buffer.
        self.lent[index].as_mut().unwrap()
    }

    /// The number of buffers lent to requests in flight.
    pub fn lent(&self) -> usize {
        self.busy.iter().filter(|busy| **busy).count()
    }
}

/// What the direct I/O of an engine made of a request.
pub(super) enum Bounced {
    /// The request takes direct I/O as it is: the upstream path pushes it.
    Direct(PendingRequest),
    /// The request was pushed through a bounce buffer, or transferred on the device's thread.
    Done(Result<(), RequestError<AsyncIoError>>),
}

fn raw_result(cqe: &Cqe<WrappedRequest>) -> i32 {
    match cqe.result() {
        Ok(count) => i32::try_from(count).unwrap_or(i32::MAX),
        // The ring's error carries the negative result as it came.
        Err(err) => err.raw_os_error().unwrap_or(-libc::EIO),
    }
}

impl AsyncFileEngine {
    /// Sets the alignment of the engine's `O_DIRECT` file, or none for a buffered file. The
    /// buffers already allocated are kept.
    pub(crate) fn set_direct(&mut self, align: Option<Alignment>) {
        match (align, self.direct.as_mut()) {
            (None, _) => {
                if self.direct.as_ref().is_some_and(|d| d.lent() == 0) {
                    self.direct = None;
                }
            }
            (Some(align), Some(direct)) if direct.sync.align() == align => {}
            (Some(align), _) => {
                let mut fresh = AsyncDirect::new(align);
                if let Some(old) = self.direct.take() {
                    fresh.lent = old.lent;
                    fresh.busy = old.busy;
                    fresh.local = old.local;
                }
                self.direct = Some(fresh);
            }
        }
    }

    fn complete_locally(&mut self, res: i32, req: PendingRequest) {
        let Some(direct) = self.direct.as_mut() else {
            return;
        };
        direct
            .local
            .push_back(Cqe::new(res, WrappedRequest::new(req)));
        if let Err(err) = self.completion_evt.write(1) {
            error!("Failed to signal a block request transferred on the device's thread: {err}");
        }
    }

    fn fits(&self, mem: &GuestMemoryMmap, addr: GuestAddress, count: u32) -> bool {
        self.direct
            .as_ref()
            .is_none_or(|direct| direct.sync.fits(mem, addr, count))
    }

    /// A read whose buffer does not fit the file's alignment: through a lent buffer, else on the
    /// device's thread.
    pub(super) fn bounce_read(
        &mut self,
        offset: u64,
        mem: &GuestMemoryMmap,
        addr: GuestAddress,
        count: u32,
        req: PendingRequest,
    ) -> Bounced {
        if self.fits(mem, addr, count) {
            return Bounced::Direct(req);
        }
        let Some(direct) = self.direct.as_mut() else {
            return Bounced::Direct(req);
        };
        let lent = (count as usize <= BOUNCE_LEN)
            .then(|| direct.borrow())
            .flatten();
        let Some(index) = lent else {
            let res = match direct.sync.read(&mut self.file, offset, mem, addr, count) {
                Ok(count) => i32::try_from(count).unwrap_or(i32::MAX),
                Err(err) => {
                    error!("Failed to read a block request on the device's thread: {err}");
                    -libc::EIO
                }
            };
            self.complete_locally(res, req);
            return Bounced::Done(Ok(()));
        };
        let buf = direct.buffer(index).addr();
        let mut wrapped = WrappedRequest::new(req);
        wrapped.bounce = Some(Lent {
            index: Some(index),
            addr,
            read: true,
            segments: Vec::new(),
            iovecs: Box::new([]),
        });
        let pushed = self
            .ring
            .push(Operation::read(0, buf, count, offset, wrapped))
            .map_err(|(io_uring_error, data)| {
                if let Some(direct) = self.direct.as_mut() {
                    direct.busy[index] = false;
                }
                RequestError {
                    req: data.req,
                    error: AsyncIoError::IoUring(io_uring_error),
                }
            });
        Bounced::Done(pushed)
    }

    /// A write whose buffer does not fit the file's alignment: through a lent buffer, else on the
    /// device's thread.
    pub(super) fn bounce_write(
        &mut self,
        offset: u64,
        mem: &GuestMemoryMmap,
        addr: GuestAddress,
        count: u32,
        req: PendingRequest,
    ) -> Bounced {
        if self.fits(mem, addr, count) {
            return Bounced::Direct(req);
        }
        let Some(direct) = self.direct.as_mut() else {
            return Bounced::Direct(req);
        };
        let lent = (count as usize <= BOUNCE_LEN)
            .then(|| direct.borrow())
            .flatten();
        let Some(index) = lent else {
            let res = match direct.sync.write(&mut self.file, offset, mem, addr, count) {
                Ok(count) => i32::try_from(count).unwrap_or(i32::MAX),
                Err(err) => {
                    error!("Failed to write a block request on the device's thread: {err}");
                    -libc::EIO
                }
            };
            self.complete_locally(res, req);
            return Bounced::Done(Ok(()));
        };
        let buffer = direct.buffer(index);
        if let Err(err) = mem.read_slice(buffer.slice_mut(count as usize), addr) {
            direct.busy[index] = false;
            return Bounced::Done(Err(RequestError {
                req,
                error: AsyncIoError::GuestMemory(err),
            }));
        }
        let buf = buffer.addr();
        let mut wrapped = WrappedRequest::new(req);
        wrapped.bounce = Some(Lent {
            index: Some(index),
            addr,
            read: false,
            segments: Vec::new(),
            iovecs: Box::new([]),
        });
        let pushed = self
            .ring
            .push(Operation::write(0, buf, count, offset, wrapped))
            .map_err(|(io_uring_error, data)| {
                if let Some(direct) = self.direct.as_mut() {
                    direct.busy[index] = false;
                }
                RequestError {
                    req: data.req,
                    error: AsyncIoError::IoUring(io_uring_error),
                }
            });
        Bounced::Done(pushed)
    }

    /// Pops the next completion: first a request transferred on the device's thread, then the
    /// ring's. A request that borrowed a buffer gives it back, and a read copies what it read to
    /// the guest (a copy that fails answers `-EFAULT`).
    pub(super) fn pop_bounced(
        &mut self,
        mem: &GuestMemoryMmap,
    ) -> Result<Option<Cqe<WrappedRequest>>, AsyncIoError> {
        if let Some(cqe) = self.direct.as_mut().and_then(|d| d.local.pop_front()) {
            return Ok(Some(cqe));
        }
        let Some(cqe) = self.do_pop()? else {
            return Ok(None);
        };
        let mut res = raw_result(&cqe);
        let mut wrapped = cqe.user_data();
        if let Some(lent) = wrapped.bounce.take() {
            let len = usize::try_from(res).unwrap_or(0);
            match (lent.index, self.direct.as_mut()) {
                (Some(index), Some(direct)) => {
                    direct.busy[index] = false;
                    if lent.read && res > 0 {
                        let buffer = direct.buffer(index);
                        let copied = if lent.segments.is_empty() {
                            mem.write_slice(buffer.slice(len), lent.addr).is_ok()
                        } else {
                            scatter(mem, buffer.slice(len), &lent.segments)
                        };
                        if !copied {
                            res = -libc::EFAULT;
                        }
                    }
                }
                // A vectored read straight into guest memory: each segment it wrote is dirty.
                (None, _) if lent.read && res > 0 => mark_written(mem, &lent.segments, len),
                _ => {}
            }
            drop(lent.iovecs);
        }
        Ok(Some(Cqe::new(res, wrapped)))
    }

    /// A read or a write of several segments, which a drive's guest sends where it negotiated
    /// `SEG_MAX` with a local COW drive this drive restored from: one `IORING_OP_READV` or
    /// `IORING_OP_WRITEV` straight through guest memory where direct I/O takes every segment (or
    /// the file takes no direct I/O); else one lent bounce buffer, filled or copied segment by
    /// segment; else, where no buffer holds the request, the transfer on the device's thread.
    pub(crate) fn push_segments(
        &mut self,
        to_memory: bool,
        offset: u64,
        mem: &GuestMemoryMmap,
        segments: &[(GuestAddress, u32)],
        req: PendingRequest,
    ) -> Result<(), RequestError<AsyncIoError>> {
        let total: u32 = segments.iter().map(|s| s.1).sum();
        let fits = self.direct.as_ref().is_none_or(|direct| {
            segments
                .iter()
                .all(|&(addr, len)| direct.sync.fits(mem, addr, len))
        });
        if fits {
            let mut iovecs = Vec::with_capacity(segments.len());
            for &(addr, len) in segments {
                match mem.get_slice(addr, len as usize) {
                    Ok(slice) => iovecs.push(IoVec {
                        base: slice.ptr_guard_mut().as_ptr() as u64,
                        len: u64::from(len),
                    }),
                    Err(err) => {
                        return Err(RequestError {
                            req,
                            error: AsyncIoError::GuestMemory(err),
                        });
                    }
                }
            }
            let iovecs = iovecs.into_boxed_slice();
            let (ptr, count) = (
                iovecs.as_ptr() as usize,
                u32::try_from(iovecs.len()).unwrap_or(0),
            );
            let mut wrapped = WrappedRequest::new(req);
            wrapped.bounce = Some(Lent {
                index: None,
                addr: segments[0].0,
                read: to_memory,
                segments: segments.to_vec(),
                iovecs,
            });
            let op = if to_memory {
                Operation::readv(0, ptr, count, offset, wrapped)
            } else {
                Operation::writev(0, ptr, count, offset, wrapped)
            };
            return self
                .ring
                .push(op)
                .map_err(|(io_uring_error, data)| RequestError {
                    req: data.req,
                    error: AsyncIoError::IoUring(io_uring_error),
                });
        }
        // Not aligned: through a lent buffer, else on the device's thread.
        let direct = self
            .direct
            .as_mut()
            .expect("a misaligned segment needs direct I/O");
        let lent = (total as usize <= BOUNCE_LEN)
            .then(|| direct.borrow())
            .flatten();
        let Some(index) = lent else {
            let res = match direct.sync.transfer_segments(
                &mut self.file,
                offset,
                mem,
                segments,
                to_memory,
            ) {
                Ok(count) => i32::try_from(count).unwrap_or(i32::MAX),
                Err(err) => {
                    error!("Failed to transfer a block request on the device's thread: {err}");
                    -libc::EIO
                }
            };
            self.complete_locally(res, req);
            return Ok(());
        };
        let buffer = direct.buffer(index);
        if !to_memory && !gather(mem, buffer.slice_mut(total as usize), segments) {
            direct.busy[index] = false;
            return Err(RequestError {
                req,
                error: AsyncIoError::IO(std::io::Error::from_raw_os_error(libc::EFAULT)),
            });
        }
        let buf = buffer.addr();
        let mut wrapped = WrappedRequest::new(req);
        wrapped.bounce = Some(Lent {
            index: Some(index),
            addr: segments[0].0,
            read: to_memory,
            segments: segments.to_vec(),
            iovecs: Box::new([]),
        });
        let op = if to_memory {
            Operation::read(0, buf, total, offset, wrapped)
        } else {
            Operation::write(0, buf, total, offset, wrapped)
        };
        self.ring.push(op).map_err(|(io_uring_error, data)| {
            if let Some(direct) = self.direct.as_mut() {
                direct.busy[index] = false;
            }
            RequestError {
                req: data.req,
                error: AsyncIoError::IoUring(io_uring_error),
            }
        })
    }

    /// After a drain that discarded every completion: no buffer is lent and no request waits.
    pub(super) fn drained(&mut self) {
        if let Some(direct) = self.direct.as_mut() {
            direct.busy = [false; LENT_BUFFERS];
            direct.local.clear();
        }
    }

    /// Submits and waits until no submission is in flight, before the ring is replaced or
    /// dropped. If the wait fails, the buffers lent to requests in flight are leaked.
    pub(super) fn barrier(&mut self) {
        if self.ring.num_ops() == 0 {
            return;
        }
        let mut last = None;
        for _ in 0..BARRIER_TRIES {
            match self.ring.submit_and_wait_all() {
                Ok(_) => return,
                Err(err) => last = Some(err),
            }
        }
        error!(
            "Failed to wait for the block requests in flight before releasing their ring: {:?}; \
             their buffers are leaked",
            last
        );
        if let Some(direct) = self.direct.as_mut() {
            for (index, busy) in direct.busy.iter_mut().enumerate() {
                if *busy && let Some(buffer) = direct.lent[index].take() {
                    std::mem::forget(buffer);
                }
                *busy = false;
            }
        }
    }
}

/// Copies `bytes` into the guest's `segments`, in order; false where guest memory refuses a copy.
fn scatter(mem: &GuestMemoryMmap, bytes: &[u8], segments: &[(GuestAddress, u32)]) -> bool {
    let mut at = 0usize;
    for &(addr, len) in segments {
        let end = (at + len as usize).min(bytes.len());
        if at >= end {
            break;
        }
        if mem.write_slice(&bytes[at..end], addr).is_err() {
            return false;
        }
        at = end;
    }
    true
}

/// Copies the guest's `segments`, in order, into `bytes`; false where guest memory refuses a copy.
fn gather(mem: &GuestMemoryMmap, bytes: &mut [u8], segments: &[(GuestAddress, u32)]) -> bool {
    let mut at = 0usize;
    for &(addr, len) in segments {
        let end = at + len as usize;
        if end > bytes.len() || mem.read_slice(&mut bytes[at..end], addr).is_err() {
            return false;
        }
        at = end;
    }
    true
}

/// Marks dirty the first `count` bytes a vectored read wrote into the guest's `segments`.
fn mark_written(mem: &GuestMemoryMmap, segments: &[(GuestAddress, u32)], count: usize) {
    use crate::vstate::memory::GuestMemoryExtension;
    let mut left = count;
    for &(addr, len) in segments {
        let n = left.min(len as usize);
        if n == 0 {
            break;
        }
        mem.mark_dirty(addr, n);
        left -= n;
    }
}

impl Drop for AsyncFileEngine {
    fn drop(&mut self) {
        self.barrier();
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Seek, SeekFrom};

    use vm_memory::Bytes;
    use vmm_sys_util::tempfile::TempFile;

    use super::*;
    use crate::vmm_config::machine_config::HugePageConfig;
    use crate::vstate::memory::{self, GuestRegionMmapExt};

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

    fn engine(len: u64) -> (AsyncFileEngine, std::fs::File) {
        let file = TempFile::new().unwrap().into_file();
        file.set_len(len).unwrap();
        let mut engine = AsyncFileEngine::from_file(file.try_clone().unwrap()).unwrap();
        // The bounce path is the same whatever the file's flags: a buffered file shows it.
        engine.set_direct(Some(Alignment {
            logical: 512,
            memory: 4096,
        }));
        (engine, file)
    }

    fn pop_all(engine: &mut AsyncFileEngine, mem: &GuestMemoryMmap) -> Vec<i32> {
        engine.ring.submit_and_wait_all().unwrap();
        let mut results = Vec::new();
        while let Some(cqe) = engine.pop_bounced(mem).unwrap() {
            results.push(raw_result(&cqe));
        }
        results
    }

    #[test]
    fn test_lent_buffer_round_trip() {
        let mem = mem(4 << 20);
        let (mut engine, mut file) = engine(1 << 20);
        let pattern: Vec<u8> = (0..4096u32).map(|i| (i % 253) as u8).collect();
        mem.write_slice(&pattern, GuestAddress(0x200)).unwrap();

        let done = engine.bounce_write(
            8192,
            &mem,
            GuestAddress(0x200),
            4096,
            PendingRequest::default(),
        );
        assert!(matches!(done, Bounced::Done(Ok(()))));
        assert_eq!(engine.direct.as_ref().unwrap().lent(), 1);
        assert_eq!(pop_all(&mut engine, &mem), vec![4096]);
        assert_eq!(engine.direct.as_ref().unwrap().lent(), 0);

        let mut on_disk = vec![0u8; 4096];
        file.seek(SeekFrom::Start(8192)).unwrap();
        file.read_exact(&mut on_disk).unwrap();
        assert_eq!(on_disk, pattern);

        let done = engine.bounce_read(
            8192,
            &mem,
            GuestAddress(0x10200),
            4096,
            PendingRequest::default(),
        );
        assert!(matches!(done, Bounced::Done(Ok(()))));
        assert_eq!(pop_all(&mut engine, &mem), vec![4096]);
        let mut back = vec![0u8; 4096];
        mem.read_slice(&mut back, GuestAddress(0x10200)).unwrap();
        assert_eq!(back, pattern);
    }

    #[test]
    fn test_aligned_request_takes_the_upstream_path() {
        let mem = mem(1 << 20);
        let (mut engine, _file) = engine(1 << 20);
        assert!(matches!(
            engine.bounce_read(
                0,
                &mem,
                GuestAddress(0x1000),
                4096,
                PendingRequest::default()
            ),
            Bounced::Direct(_)
        ));
    }

    #[test]
    fn test_large_request_transfers_on_the_device_thread() {
        let mem = mem(8 << 20);
        let (mut engine, _file) = engine(8 << 20);
        let count = u32::try_from(BOUNCE_LEN + 4096).unwrap();
        let done = engine.bounce_write(
            0,
            &mem,
            GuestAddress(0x200),
            count,
            PendingRequest::default(),
        );
        assert!(matches!(done, Bounced::Done(Ok(()))));
        assert_eq!(engine.direct.as_ref().unwrap().lent(), 0);
        // Signalled through the completion eventfd and popped before the ring.
        assert_eq!(engine.completion_evt.read().unwrap(), 1);
        let cqe = engine.pop_bounced(&mem).unwrap().unwrap();
        assert_eq!(raw_result(&cqe), i32::try_from(count).unwrap());
    }

    #[test]
    fn test_requests_beyond_the_lent_buffers_transfer_on_the_device_thread() {
        let mem = mem(4 << 20);
        let (mut engine, _file) = engine(4 << 20);
        for i in 0..LENT_BUFFERS + 2 {
            let done = engine.bounce_write(
                (i as u64) * 4096,
                &mem,
                GuestAddress(0x200),
                4096,
                PendingRequest::default(),
            );
            assert!(matches!(done, Bounced::Done(Ok(()))));
        }
        assert_eq!(engine.direct.as_ref().unwrap().lent(), LENT_BUFFERS);
        assert_eq!(engine.direct.as_ref().unwrap().local.len(), 2);
        let results = pop_all(&mut engine, &mem);
        assert_eq!(results.len(), LENT_BUFFERS + 2);
        assert!(results.iter().all(|&r| r == 4096));
        assert_eq!(engine.direct.as_ref().unwrap().lent(), 0);
    }

    #[test]
    fn test_drop_waits_for_requests_in_flight() {
        let mem = mem(1 << 20);
        let (mut engine, _file) = engine(1 << 20);
        let done = engine.bounce_write(
            0,
            &mem,
            GuestAddress(0x200),
            4096,
            PendingRequest::default(),
        );
        assert!(matches!(done, Bounced::Done(Ok(()))));
        engine.ring.submit().unwrap();
        engine.barrier();
        assert_eq!(
            engine.ring.num_ops(),
            1,
            "the completion waits in the queue, popped by nobody"
        );
        drop(engine);
    }
}
