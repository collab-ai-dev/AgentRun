//! The log of the agent's sentry: a pipe the sentry writes one JSON line a record to, drained by a
//! thread of its own (64 KiB stack) in 4 KiB pieces into a ring of 64 KiB of whole lines. The
//! ring outlives its sentry, so a drain after the sentry ended still reads its last lines.
//!
//! - Positions count from the sentry's first byte; the ring holds the newest bytes and the
//!   position of the first it holds.
//! - Past the bound the oldest whole lines leave, so the ring begins on a line; a line longer than
//!   the ring keeps its end.

use std::collections::VecDeque;
use std::io::Read;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};

/// The bytes the ring holds at most.
pub const RING_BYTES: usize = 64 << 10;
/// The bytes one read of the pipe asks for.
pub const PIECE: usize = 4 << 10;
/// The drain thread's stack.
pub const DRAIN_STACK: usize = 64 << 10;

#[derive(Debug, Default)]
struct Held {
    /// Every byte the sentry wrote.
    total: u64,
    bytes: VecDeque<u8>,
    /// No more comes.
    is_whole: bool,
}

/// One sentry's log ring.
#[derive(Debug)]
pub struct LogRing {
    serial: u64,
    capacity: usize,
    held: Mutex<Held>,
    ended: Condvar,
}

impl LogRing {
    /// The ring of the sentry start numbered `serial`.
    pub fn new(serial: u64) -> LogRing {
        LogRing::with_capacity(serial, RING_BYTES)
    }

    /// A ring of `capacity` bytes.
    pub fn with_capacity(serial: u64, capacity: usize) -> LogRing {
        LogRing {
            serial,
            capacity: capacity.max(1),
            held: Mutex::new(Held::default()),
            ended: Condvar::new(),
        }
    }

    /// The sentry start the ring belongs to.
    pub fn serial(&self) -> u64 {
        self.serial
    }

    /// Adds bytes the sentry wrote. Past the bound the oldest whole lines leave; where the line
    /// that would go is the newest, the newest bytes stay instead (a long line keeps its end).
    pub fn push(&self, bytes: &[u8]) {
        let mut held = self.held.lock();
        held.total = held
            .total
            .saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        held.bytes.extend(bytes);
        let length = held.bytes.len();
        let excess = length.saturating_sub(self.capacity);
        if excess == 0 {
            return;
        }
        // The first line that starts at or past the bytes that must go.
        let line = held
            .bytes
            .iter()
            .skip(excess - 1)
            .position(|byte| *byte == b'\n')
            .map(|at| excess + at);
        let cut = match line {
            Some(start) if start < length => start,
            _ => excess,
        };
        held.bytes.drain(..cut);
    }

    /// The pipe ended.
    fn end(&self) {
        self.held.lock().is_whole = true;
        self.ended.notify_all();
    }

    /// The bytes held once the sentry's last one came, or after `most`.
    pub fn last_lines(&self, most: Duration) -> Vec<u8> {
        let until = Instant::now() + most;
        let mut held = self.held.lock();
        while !held.is_whole && !self.ended.wait_until(&mut held, until).timed_out() {}
        held.bytes.iter().copied().collect()
    }

    /// The position of the first byte held, and the bytes held.
    pub fn snapshot(&self) -> (u64, Vec<u8>) {
        let held = self.held.lock();
        let kept = u64::try_from(held.bytes.len()).unwrap_or(u64::MAX);
        (
            held.total.saturating_sub(kept),
            held.bytes.iter().copied().collect(),
        )
    }
}

/// Reads `source` in pieces into `ring` until its end or an error.
pub fn drain(ring: &LogRing, source: impl Read) {
    read_all(ring, source);
    ring.end();
}

fn read_all(ring: &LogRing, mut source: impl Read) {
    let mut piece = vec![0u8; PIECE];
    loop {
        match source.read(&mut piece) {
            Ok(0) => return,
            Ok(read) => ring.push(&piece[..read]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

#[cfg(test)]
#[path = "ring.test.rs"]
mod tests;
