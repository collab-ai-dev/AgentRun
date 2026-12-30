// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The engine of one queue of a local COW drive, behind the device's I/O
//! trait.
//!
//! A drain of the virtqueue admits its requests in guest order (data, flush
//! and zero alike): admission retains the request's guest memory and issues
//! no I/O. At the end of the drain the device dispatches the queue, and the
//! engine starts every admitted request that waits for no other, with one
//! entry into the kernel. The engine's eventfd is the queue's notifier: it
//! wakes the worker as requests end, in whatever order they do. A queue holds
//! at most [`QUEUE_SLOTS`] requests, one that ended and was not taken among
//! them: with every slot held, the next request stays in the guest's
//! available ring until a completion is taken.

use std::io;
use std::os::fd::{FromRawFd, IntoRawFd};
use std::sync::Arc;

use agentrun_cow::engine::{Admission, Segment};
use agentrun_cow::{CowEngine, EngineError};
use log::warn;
use vmm_sys_util::eventfd::EventFd;

use super::update::Membership;
use super::{MAX_REQUEST, QUEUE_SLOTS, Shared};
use crate::async_io::{AsyncIo, AsyncIoCompletion, AsyncIoError, AsyncIoOperation, AsyncIoResult};

/// A request the engine holds.
enum Held {
    /// A read or a write, with the memory it moves.
    Data(AsyncIoOperation),
    /// A flush or a zero: it answers no bytes.
    Other { user_data: u64 },
}

/// The engine of one queue, on the queue's worker thread.
pub(super) struct LocalCowQueue {
    /// Dropped before the memory of its requests: its drop waits for those
    /// the kernel still runs.
    engine: CowEngine,
    /// The requests the engine holds, each at the place it knows it by.
    slots: Vec<Option<Held>>,
    free: Vec<usize>,
    shared: Arc<Shared>,
    /// The engine's eventfd.
    notifier: EventFd,
    /// The drive update this queue joined.
    member: Membership,
}

/// The errno a request that failed answers.
fn errno_of(error: &EngineError) -> i32 {
    warn!("Local COW request failed: {error}");
    error.raw_os_error().unwrap_or(libc::EIO)
}

impl LocalCowQueue {
    pub(super) fn new(engine: CowEngine, shared: Arc<Shared>) -> io::Result<Self> {
        let notifier = engine
            .notifier()
            .ok_or_else(|| io::Error::other("the engine has no ring"))?
            .try_clone_to_owned()?;
        // SAFETY: a new descriptor of the engine's eventfd, which the EventFd
        // owns from here on.
        let notifier = unsafe { EventFd::from_raw_fd(notifier.into_raw_fd()) };
        Ok(LocalCowQueue {
            engine,
            slots: Vec::new(),
            free: Vec::new(),
            shared,
            notifier,
            member: Membership::default(),
        })
    }

    /// The requests the queue holds, those that ended and were not taken
    /// among them.
    pub(super) fn held(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    /// A free slot for the next request, once the queue left the drive update
    /// it joined.
    fn slot(&mut self, refused: fn(io::Error) -> AsyncIoError) -> AsyncIoResult<usize> {
        if self.held() >= QUEUE_SLOTS {
            return Err(refused(io::Error::from(io::ErrorKind::WouldBlock)));
        }
        self.shared.slot.leave(&mut self.engine, &mut self.member);
        Ok(self.free.pop().unwrap_or_else(|| {
            self.slots.push(None);
            self.slots.len() - 1
        }))
    }

    /// Keeps `held` in `slot` where the engine admitted it. A request that it
    /// refused it kept nothing of.
    fn keep(
        &mut self,
        slot: usize,
        admitted: Result<Admission, EngineError>,
        held: Held,
        refused: fn(io::Error) -> AsyncIoError,
    ) -> AsyncIoResult<()> {
        let error = match admitted {
            Ok(Admission::Queued) => {
                self.slots[slot] = Some(held);
                return Ok(());
            }
            Ok(Admission::Full) => io::Error::from(io::ErrorKind::WouldBlock),
            Err(e) => io::Error::from_raw_os_error(errno_of(&e)),
        };
        self.free.push(slot);
        self.watch();
        Err(refused(error))
    }

    fn zero(
        &mut self,
        offset: u64,
        length: u64,
        user_data: u64,
        refused: fn(io::Error) -> AsyncIoError,
    ) -> AsyncIoResult<()> {
        let slot = self.slot(refused)?;
        let admitted = self.engine.enqueue_zero(slot as u64, offset, length);
        self.keep(slot, admitted, Held::Other { user_data }, refused)
    }

    /// Fails the drive once its engine did in a way no request answers for.
    fn watch(&self) {
        if self.engine.is_fatal() {
            self.shared.fail();
        }
    }
}

/// The memory `op` moves, as the engine takes it.
fn segments(op: &AsyncIoOperation) -> impl Iterator<Item = Segment> + '_ {
    op.iovecs()
        .iter()
        .map(|iov| Segment::new(iov.iov_base.cast::<u8>(), iov.iov_len))
}

impl AsyncIo for LocalCowQueue {
    fn notifier(&self) -> &EventFd {
        &self.notifier
    }

    fn submit_data_operation(&mut self, op: AsyncIoOperation) -> AsyncIoResult<()> {
        let read = op.is_read();
        let refused = if read {
            AsyncIoError::ReadVectored
        } else {
            AsyncIoError::WriteVectored
        };
        if op.total_len() > MAX_REQUEST {
            return Err(refused(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Local COW: a request is at most 64 MiB",
            )));
        }
        // A negative offset reads as one past every disk: the engine refuses it.
        let offset = u64::try_from(op.offset()).unwrap_or(u64::MAX);
        let slot = self.slot(refused)?;
        // SAFETY: the operation retains the guest memory (or owns the buffer)
        // each iovec names, valid for its length, for as long as it lives. It
        // is kept in its slot until its completion is taken, and the engine is
        // dropped before the slots. The guest owns the bytes meanwhile, as with
        // every device.
        let admitted = unsafe {
            if read {
                self.engine.enqueue_read(slot as u64, offset, segments(&op))
            } else {
                self.engine
                    .enqueue_write(slot as u64, offset, segments(&op))
            }
        };
        self.keep(slot, admitted, Held::Data(op), refused)
    }

    fn fsync(&mut self, user_data: Option<u64>) -> AsyncIoResult<()> {
        let Some(user_data) = user_data else {
            // A write-through flush after a write completed runs at once.
            let flushed = self.engine.flush_completed();
            self.watch();
            return flushed
                .map_err(|e| AsyncIoError::Fsync(io::Error::from_raw_os_error(errno_of(&e))));
        };
        let slot = self.slot(AsyncIoError::Fsync)?;
        let admitted = self.engine.enqueue_flush(slot as u64);
        self.keep(
            slot,
            admitted,
            Held::Other { user_data },
            AsyncIoError::Fsync,
        )
    }

    fn punch_hole(&mut self, offset: u64, length: u64, user_data: u64) -> AsyncIoResult<()> {
        self.zero(offset, length, user_data, AsyncIoError::PunchHole)
    }

    fn write_zeroes(&mut self, offset: u64, length: u64, user_data: u64) -> AsyncIoResult<()> {
        self.zero(offset, length, user_data, AsyncIoError::WriteZeroes)
    }

    fn next_completed_request(&mut self) -> Option<AsyncIoCompletion> {
        loop {
            let ended = self.engine.next_completion();
            self.watch();
            let ended = ended?;
            let slot = ended.id as usize;
            // Every id is a slot's.
            let Some(held) = self.slots.get_mut(slot).and_then(Option::take) else {
                continue;
            };
            self.free.push(slot);
            let result = match &ended.result {
                Ok(bytes) => i32::try_from(*bytes).unwrap_or(i32::MAX),
                Err(e) => -errno_of(e),
            };
            return Some(match held {
                Held::Data(op) => AsyncIoCompletion::from_operation(op, result),
                Held::Other { user_data } => AsyncIoCompletion::new(user_data, result.min(0), None),
            });
        }
    }

    /// The engine finds the direct I/O alignment of each request itself.
    fn alignment(&self) -> Option<u64> {
        None
    }

    fn dispatch(&mut self) {
        self.engine.dispatch();
        self.watch();
    }

    fn has_room(&self) -> bool {
        self.held() < QUEUE_SLOTS
    }

    fn parked(&mut self) {
        let held = self.held();
        self.shared
            .slot
            .serve(&mut self.engine, &mut self.member, held);
    }
}
