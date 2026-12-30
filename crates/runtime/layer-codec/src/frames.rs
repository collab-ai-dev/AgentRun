//! Threads that compress the frames of files.
//!
//! A frame is compressed alone, so the frames of one file may be compressed at once: what is
//! serial is who packs the bytes, and who puts the frames into the file in their order. A
//! [`FramePool`] is a fixed set of threads for every file of a process. A file has at most as
//! many frames in flight as the pool has threads, counted until each is *in the file*, not until
//! its thread is done: so one slow frame holds the file's memory at that many frames. The file is
//! the same bytes as one that a single thread wrote.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use parking_lot::{Condvar, Mutex};
use snafu::ResultExt;

use crate::error::{Result, ThreadsSnafu, bad_input};
use crate::zfile::{BlockCompressor, encode_frame, max_frame};

/// A fixed set of threads that compress frames. Dropping it, or [`FramePool::close`], ends them;
/// a file whose frames wait there fails.
pub struct FramePool {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    ready: Condvar,
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    closed: bool,
}

impl FramePool {
    /// Starts `threads` threads, at least one.
    pub fn new(threads: usize) -> Result<Arc<Self>> {
        let mut pool = FramePool {
            shared: Arc::default(),
            threads: Vec::new(),
        };
        for n in 0..threads.max(1) {
            let shared = Arc::clone(&pool.shared);
            let thread = std::thread::Builder::new()
                .name(format!("frames-{n}"))
                .spawn(move || shared.serve())
                .context(ThreadsSnafu)?;
            pool.threads.push(thread);
        }
        Ok(Arc::new(pool))
    }

    /// The threads, and so the most frames that one file has in flight.
    pub fn threads(&self) -> usize {
        self.threads.len()
    }

    /// Ends the threads once each finished the frame it is at. Frames that wait, and every later
    /// one, are errors of their files.
    pub fn close(&self) {
        let left = {
            let mut queue = self.shared.queue.lock();
            queue.closed = true;
            std::mem::take(&mut queue.jobs)
        };
        self.shared.ready.notify_all();
        // Each answers its file as it is dropped.
        drop(left);
    }

    fn give(&self, job: Job) {
        let mut queue = self.shared.queue.lock();
        if queue.closed {
            drop(queue);
            // It answers its file as it is dropped.
            drop(job);
            return;
        }
        queue.jobs.push_back(job);
        drop(queue);
        self.shared.ready.notify_one();
    }
}

impl std::fmt::Debug for FramePool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FramePool")
            .field("threads", &self.threads.len())
            .finish_non_exhaustive()
    }
}

impl Drop for FramePool {
    fn drop(&mut self) {
        self.close();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

impl Shared {
    fn serve(&self) {
        while let Some(job) = self.next() {
            job.run();
        }
    }

    fn next(&self) -> Option<Job> {
        let mut queue = self.queue.lock();
        loop {
            if let Some(job) = queue.jobs.pop_front() {
                return Some(job);
            }
            if queue.closed {
                return None;
            }
            self.ready.wait(&mut queue);
        }
    }
}

/// A compressor and the buffers of one frame: they go to a thread and come back with the frame.
pub(crate) struct Slot {
    compressor: Box<dyn BlockCompressor + Send>,
    /// The decoded bytes.
    pub(crate) block: Vec<u8>,
    /// The frame as the file has it.
    pub(crate) frame: Vec<u8>,
}

/// A frame that waits for a thread.
struct Job {
    index: u64,
    block_size: u32,
    /// None once it was answered.
    slot: Option<Slot>,
    reply: Sender<Done>,
}

/// What became of a frame.
struct Done {
    index: u64,
    slot: Result<Slot>,
}

impl Job {
    fn run(mut self) {
        let Some(mut slot) = self.slot.take() else {
            return;
        };
        let block_size = self.block_size;
        // A codec that panics fails this file, and the thread serves the next one.
        let encoded = catch_unwind(AssertUnwindSafe(|| {
            let Slot {
                compressor,
                block,
                frame,
            } = &mut slot;
            encode_frame(compressor.as_mut(), block_size, block, frame)
        }));
        let slot = match encoded {
            Ok(Ok(())) => Ok(slot),
            Ok(Err(error)) => Err(error),
            Err(_) => bad_input("a block on which its codec panicked"),
        };
        self.answer(slot);
    }

    fn answer(&self, slot: Result<Slot>) {
        // Nobody listens where the file was given up.
        let _ = self.reply.send(Done {
            index: self.index,
            slot,
        });
    }
}

impl Drop for Job {
    /// A file holds a sender of its own, so the end of the threads would not end its wait: each
    /// frame is answered, whatever becomes of it.
    fn drop(&mut self) {
        if self.slot.take().is_some() {
            self.answer(bad_input(
                "a block for compression threads that have stopped",
            ));
        }
    }
}

/// The frames of one file on their way through a pool.
pub(crate) struct Frames {
    pool: Arc<FramePool>,
    block_size: u32,
    reply: Sender<Done>,
    done: Receiver<Done>,
    /// The frames given to the pool.
    sent: u64,
    /// The frames taken back in their order.
    taken: u64,
    /// The frames that came back ahead of an earlier one, each at its number modulo the window.
    early: Vec<Option<Done>>,
    spare: Vec<Slot>,
}

impl Frames {
    /// The frames of a file whose blocks have `block_size` bytes, compressed by compressors like
    /// `compressor`.
    pub(crate) fn new<C>(pool: &Arc<FramePool>, block_size: u32, compressor: &C) -> Result<Self>
    where
        C: BlockCompressor + Send + 'static,
    {
        let window = pool.threads();
        let mut spare = Vec::with_capacity(window);
        for _ in 0..window {
            spare.push(Slot {
                compressor: Box::new(compressor.another()?),
                block: Vec::with_capacity(block_size as usize),
                frame: Vec::with_capacity(max_frame(block_size) as usize),
            });
        }
        let (reply, done) = channel();
        Ok(Frames {
            pool: Arc::clone(pool),
            block_size,
            reply,
            done,
            sent: 0,
            taken: 0,
            early: (0..window).map(|_| None).collect(),
            spare,
        })
    }

    /// Whether the file has a window of frames on their way: one is taken before the next.
    pub(crate) fn is_full(&self) -> bool {
        self.spare.is_empty()
    }

    /// Whether every frame was taken.
    pub(crate) fn is_empty(&self) -> bool {
        self.sent == self.taken
    }

    /// The frames given to the pool so far.
    pub(crate) fn sent(&self) -> u64 {
        self.sent
    }

    /// Gives `block` to the pool as the file's next frame, and leaves an empty buffer in its
    /// place.
    pub(crate) fn send(&mut self, block: &mut Vec<u8>) -> Result<()> {
        let Some(mut slot) = self.spare.pop() else {
            return bad_input("more blocks at once than it has compression threads");
        };
        std::mem::swap(block, &mut slot.block);
        block.clear();
        self.pool.give(Job {
            index: self.sent,
            block_size: self.block_size,
            slot: Some(slot),
            reply: self.reply.clone(),
        });
        self.sent += 1;
        Ok(())
    }

    /// The next frame in the file's order, once a thread compressed it.
    pub(crate) fn take(&mut self) -> Result<Slot> {
        let window = self.early.len() as u64;
        let place = |index: u64| usize::try_from(index % window.max(1)).unwrap_or(0);
        loop {
            let next = self.early.get_mut(place(self.taken));
            if let Some(done) = next.and_then(Option::take) {
                self.taken += 1;
                return done.slot;
            }
            let Ok(done) = self.done.recv() else {
                return bad_input("a block whose frame never came");
            };
            if let Some(early) = self.early.get_mut(place(done.index)) {
                *early = Some(done);
            }
        }
    }

    /// Gives a taken frame's buffers back once the file has it.
    pub(crate) fn put_back(&mut self, slot: Slot) {
        self.spare.push(slot);
    }
}

impl std::fmt::Debug for Frames {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frames")
            .field("pool", &self.pool)
            .field("sent", &self.sent)
            .field("taken", &self.taken)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "frames.test.rs"]
mod tests;
