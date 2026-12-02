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
//! engine runs every admitted request in order, one kernel operation in
//! flight at a time, on the queue's own ring; each request's completion waits
//! for the device to take it. A queue holds at most [`QUEUE_SLOTS`] requests
//! admitted or completed and not taken: with every slot held, the next
//! request stays in the guest's available ring until a completion is taken.

use std::collections::VecDeque;
use std::io::{self, IoSlice, IoSliceMut};
use std::slice;
use std::sync::Arc;

use agentrun_cow::engine::uring::UringFactory;
use agentrun_cow::{CowEngine, EngineError, EngineRequest};
use log::{error, warn};
use smallvec::SmallVec;
use vmm_sys_util::eventfd::{EFD_NONBLOCK, EventFd};

use super::update::Membership;
use super::{MAX_REQUEST, QUEUE_SLOTS, Shared};
use crate::async_io::{AsyncIo, AsyncIoCompletion, AsyncIoError, AsyncIoOperation, AsyncIoResult};

/// A request admitted and not yet run.
enum Work {
    Data(AsyncIoOperation),
    Flush {
        user_data: u64,
    },
    Zero {
        offset: u64,
        len: u64,
        discard: bool,
        user_data: u64,
    },
}

/// The engine of one queue, on the queue's worker thread.
pub(super) struct LocalCowQueue {
    engine: CowEngine,
    shared: Arc<Shared>,
    admitted: VecDeque<Work>,
    completed: VecDeque<AsyncIoCompletion>,
    notifier: EventFd,
    /// The thread's ring is set up.
    ring: bool,
    /// The drive update this queue joined.
    member: Membership,
}

/// The completion result of an engine call: the bytes it moved, or a
/// negative errno.
fn result_of(result: Result<u64, EngineError>) -> i32 {
    match result {
        Ok(bytes) => i32::try_from(bytes).unwrap_or(i32::MAX),
        Err(e) => {
            warn!("Local COW request failed: {e}");
            -e.raw_os_error().unwrap_or(libc::EIO)
        }
    }
}

impl LocalCowQueue {
    pub(super) fn new(engine: CowEngine, shared: Arc<Shared>) -> io::Result<Self> {
        Ok(LocalCowQueue {
            engine,
            shared,
            admitted: VecDeque::with_capacity(QUEUE_SLOTS),
            completed: VecDeque::with_capacity(QUEUE_SLOTS),
            notifier: EventFd::new(EFD_NONBLOCK)?,
            ring: false,
            member: Membership::default(),
        })
    }

    /// The requests the queue holds: admitted, or completed and not taken.
    pub(super) fn held(&self) -> usize {
        self.admitted.len() + self.completed.len()
    }

    fn admit(&mut self, work: Work, refused: fn(io::Error) -> AsyncIoError) -> AsyncIoResult<()> {
        if self.held() >= QUEUE_SLOTS {
            return Err(refused(io::Error::from(io::ErrorKind::WouldBlock)));
        }
        self.admitted.push_back(work);
        Ok(())
    }

    /// Sets up the thread's ring once. A thread that cannot have one fails
    /// the drive: every request it holds fails, and so does the next pause.
    fn ring_ready(&mut self) -> bool {
        if !self.ring {
            match UringFactory::probe() {
                Ok(_) => self.ring = true,
                Err(e) => {
                    if !self.shared.failed() {
                        error!("Local COW: the queue's thread has no io_uring: {e}");
                    }
                    self.shared.fail();
                }
            }
        }
        self.ring
    }

    /// Runs a read or a write straight through the memory the operation
    /// retains.
    fn run_data(&mut self, op: &AsyncIoOperation) -> Result<u64, EngineError> {
        // A negative offset reads as one past every disk: the engine refuses it.
        let offset = u64::try_from(op.offset()).unwrap_or(u64::MAX);
        let iovecs = op.iovecs();
        if op.is_read() {
            let mut bufs: SmallVec<[IoSliceMut<'_>; 8]> = iovecs
                .iter()
                .map(|iov| {
                    // SAFETY: the operation retains the guest memory (or owns
                    // the buffer) each iovec names, valid for `iov_len` bytes,
                    // for as long as it lives, and it outlives this call. The
                    // engine hands the bytes to the kernel or fills them; the
                    // guest owns their contents while the request is in
                    // flight, as with every device.
                    IoSliceMut::new(unsafe {
                        slice::from_raw_parts_mut(iov.iov_base.cast::<u8>(), iov.iov_len)
                    })
                })
                .collect();
            self.engine.execute(EngineRequest::Read {
                offset,
                bufs: &mut bufs,
            })
        } else {
            let bufs: SmallVec<[IoSlice<'_>; 8]> = iovecs
                .iter()
                .map(|iov| {
                    // SAFETY: as for a read; the engine only reads the bytes.
                    IoSlice::new(unsafe {
                        slice::from_raw_parts(iov.iov_base.cast::<u8>().cast_const(), iov.iov_len)
                    })
                })
                .collect();
            self.engine.execute(EngineRequest::Write {
                offset,
                bufs: &bufs,
            })
        }
    }

    /// Runs one admitted request; a thread without a ring fails it.
    fn run(&mut self, work: Work, ready: bool) -> AsyncIoCompletion {
        let failed = -libc::EIO;
        match work {
            Work::Data(op) => {
                let result = if ready {
                    result_of(self.run_data(&op))
                } else {
                    failed
                };
                AsyncIoCompletion::from_operation(op, result)
            }
            Work::Flush { user_data } => {
                let result = if ready {
                    result_of(self.engine.flush().map(|()| 0))
                } else {
                    failed
                };
                AsyncIoCompletion::new(user_data, result, None)
            }
            Work::Zero {
                offset,
                len,
                discard,
                user_data,
            } => {
                let result = if ready {
                    let request = if discard {
                        EngineRequest::Discard { offset, len }
                    } else {
                        EngineRequest::WriteZeroes { offset, len }
                    };
                    // A zero answers no bytes.
                    result_of(self.engine.execute(request).map(|_| 0))
                } else {
                    failed
                };
                AsyncIoCompletion::new(user_data, result, None)
            }
        }
    }
}

impl AsyncIo for LocalCowQueue {
    fn notifier(&self) -> &EventFd {
        &self.notifier
    }

    fn submit_data_operation(&mut self, op: AsyncIoOperation) -> AsyncIoResult<()> {
        let refused = if op.is_read() {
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
        self.admit(Work::Data(op), refused)
    }

    fn fsync(&mut self, user_data: Option<u64>) -> AsyncIoResult<()> {
        match user_data {
            Some(user_data) => self.admit(Work::Flush { user_data }, AsyncIoError::Fsync),
            // A write-through flush after a write completed runs at once.
            None => {
                let ready = self.ring_ready();
                let result = if ready {
                    self.engine.flush().map_err(|e| {
                        io::Error::from_raw_os_error(e.raw_os_error().unwrap_or(libc::EIO))
                    })
                } else {
                    Err(io::Error::from_raw_os_error(libc::EIO))
                };
                if self.engine.is_fatal() {
                    self.shared.fail();
                }
                result.map_err(AsyncIoError::Fsync)
            }
        }
    }

    fn punch_hole(&mut self, offset: u64, length: u64, user_data: u64) -> AsyncIoResult<()> {
        self.admit(
            Work::Zero {
                offset,
                len: length,
                discard: true,
                user_data,
            },
            AsyncIoError::PunchHole,
        )
    }

    fn write_zeroes(&mut self, offset: u64, length: u64, user_data: u64) -> AsyncIoResult<()> {
        self.admit(
            Work::Zero {
                offset,
                len: length,
                discard: false,
                user_data,
            },
            AsyncIoError::WriteZeroes,
        )
    }

    fn next_completed_request(&mut self) -> Option<AsyncIoCompletion> {
        self.completed.pop_front()
    }

    /// The engine finds the direct I/O alignment of each request itself.
    fn alignment(&self) -> Option<u64> {
        None
    }

    fn dispatch(&mut self) {
        if self.admitted.is_empty() {
            return;
        }
        self.shared.slot.leave(&mut self.engine, &mut self.member);
        let ready = self.ring_ready();
        while let Some(work) = self.admitted.pop_front() {
            let completion = self.run(work, ready);
            self.completed.push_back(completion);
        }
        if self.engine.is_fatal() {
            self.shared.fail();
        }
        if let Err(e) = self.notifier.write(1) {
            error!("Local COW: cannot signal completions: {e}");
        }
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
