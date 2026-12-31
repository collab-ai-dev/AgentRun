//! Transfer credit: the receiver of a file's bytes grants the offset the sender may send up to.
//!
//! An upload's credit is the agent's: a window ahead of what is written, raised by each byte
//! written, so a slow filesystem stalls its uploads and nothing else. Every open upload has its
//! whole window, and the count of open transfers bounds what they all hold. A download's credit is
//! the host's: the open's window, then each `FileCredit` the host sends.

use crate::budget::ByteBudget;

/// Why a file frame breaks its transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreditError {
    /// The frame carries bytes past the credit.
    PastCredit {
        /// The credit.
        credit: u64,
    },
    /// The frame starts past the bytes received.
    Gap {
        /// The offset of the next byte expected.
        received: u64,
    },
}

/// An upload's credit, as the agent grants it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UploadCredit {
    window: u64,
    received: u64,
    written: u64,
    granted: u64,
}

impl UploadCredit {
    /// An upload that may hold at most `window` bytes that are not written.
    pub fn new(window: u64) -> UploadCredit {
        UploadCredit {
            window,
            received: 0,
            written: 0,
            granted: window,
        }
    }

    /// The offset the host may send up to.
    pub fn granted(&self) -> u64 {
        self.granted
    }

    /// The offset of the next byte the agent takes.
    pub fn received(&self) -> u64 {
        self.received
    }

    /// Takes a frame of `len` bytes at `offset`: answers the leading bytes already received,
    /// which are skipped. A frame past the credit, or one that leaves a gap, breaks the upload.
    pub fn receive(&mut self, offset: u64, len: u64) -> Result<u64, CreditError> {
        if offset > self.received {
            return Err(CreditError::Gap {
                received: self.received,
            });
        }
        let end = offset.saturating_add(len);
        if end > self.granted {
            return Err(CreditError::PastCredit {
                credit: self.granted,
            });
        }
        let skip = (self.received - offset).min(len);
        self.received = self.received.max(end);
        Ok(skip)
    }

    /// `bytes` more were written, and as many are granted.
    pub fn wrote(&mut self, bytes: u64) {
        self.written += bytes.min(self.received - self.written);
        self.granted = self.written.saturating_add(self.window);
    }
}

/// A download's credit, as the host grants it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadCredit {
    sent: u64,
    granted: u64,
    end: u64,
}

impl DownloadCredit {
    /// A download of the bytes from `offset` to `end`, with a first credit of `window` bytes.
    pub fn new(offset: u64, end: u64, window: u64) -> DownloadCredit {
        DownloadCredit {
            sent: offset,
            granted: offset.saturating_add(window),
            end: end.max(offset),
        }
    }

    /// The offset of the next byte to send.
    pub fn sent(&self) -> u64 {
        self.sent
    }

    /// The offset the agent may send up to.
    pub fn granted(&self) -> u64 {
        self.granted
    }

    /// Whether every byte was sent.
    pub fn done(&self) -> bool {
        self.sent >= self.end
    }

    /// The host raised its credit to `up_to`; a lower credit changes nothing.
    pub fn grant(&mut self, up_to: u64) {
        self.granted = self.granted.max(up_to);
    }

    /// How many bytes may go now, at most `chunk`.
    pub fn sendable(&self, chunk: u64) -> u64 {
        self.granted
            .min(self.end)
            .saturating_sub(self.sent)
            .min(chunk)
    }

    /// `bytes` were sent.
    pub fn sent_bytes(&mut self, bytes: u64) {
        self.sent = (self.sent + bytes).min(self.end);
    }

    /// The file ended early, at `end`.
    pub fn truncate(&mut self, end: u64) {
        self.end = end.max(self.sent).min(self.end);
    }
}

/// What the input of a process may hold of the agent's memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputLimits {
    /// The bytes that belong to each process for its life.
    pub floor: u64,
    /// The most bytes of one process.
    pub max: u64,
}

/// The credit of a process's input, as the agent grants it: the offset that a client may send up
/// to. It counts from what the process has read of its input, so every byte that waits for the
/// process has its place. A floor belongs to each process; what a window holds past it comes from
/// one pool, on demand, and goes back when it is not used. So a process that does not read holds
/// one window at most, and an empty pool slows a stream and never stops it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputCredit {
    limits: InputLimits,
    written: u64,
    granted: u64,
    /// Taken from the pool: what the window holds past the floor.
    borrowed: u64,
    window: u64,
    released: bool,
}

impl InputCredit {
    /// The credit of a process that starts: its floor.
    pub fn new(limits: InputLimits) -> InputCredit {
        let floor = limits.floor.min(limits.max);
        InputCredit {
            limits: InputLimits { floor, ..limits },
            written: 0,
            granted: floor,
            borrowed: 0,
            window: floor,
            released: false,
        }
    }

    /// The offset a client may send up to.
    pub fn granted(&self) -> u64 {
        self.granted
    }

    /// A client sent up to `end`, past its credit: one that knows of no credit. It is granted what
    /// the pool has, as far as the process may hold.
    pub fn sent_past(&mut self, end: u64, pool: &ByteBudget) {
        let most = self.written.saturating_add(self.limits.max);
        let more = end.min(most).saturating_sub(self.granted);
        if more > 0 && !self.released {
            let taken = pool.take_up_to(more);
            self.borrowed += taken;
            self.granted += taken;
        }
    }

    /// The process took `bytes` more, of `accepted` that the client sent so far. Answers whether
    /// the credit rose: by half a window at least, so that a client hears of it seldom. A client
    /// that used all it had is given twice the window.
    pub fn wrote(&mut self, bytes: u64, accepted: u64, pool: &ByteBudget) -> bool {
        self.written = self.written.saturating_add(bytes).min(self.granted);
        self.settle(pool);
        if self.released {
            return false;
        }
        let wanted = match accepted >= self.granted {
            true => (self.window.saturating_mul(2)).min(self.limits.max),
            false => self.window,
        };
        let holds = self.limits.floor + self.borrowed;
        let taken = pool.take_up_to(wanted.saturating_sub(holds));
        let window = holds + taken;
        let rise = (self.written.saturating_add(window)).saturating_sub(self.granted);
        if rise == 0 || rise < window / 2 {
            pool.give(taken);
            return false;
        }
        self.borrowed += taken;
        self.window = window;
        self.granted += rise;
        true
    }

    /// The input ended at `accepted`: what no queued byte uses goes back.
    pub fn ended(&mut self, accepted: u64, pool: &ByteBudget) {
        self.released = true;
        self.granted = self.granted.min(accepted.max(self.written));
        self.settle(pool);
    }

    /// Nobody reads the input any more: everything goes back.
    pub fn release(&mut self, pool: &ByteBudget) {
        self.released = true;
        self.granted = self.written;
        self.settle(pool);
    }

    /// Gives back what the pool lent past what the credit can still bring.
    fn settle(&mut self, pool: &ByteBudget) {
        let open = self.granted - self.written;
        let held = open.saturating_sub(self.limits.floor);
        if held < self.borrowed {
            pool.give(self.borrowed - held);
            self.borrowed = held;
        }
    }
}

#[cfg(test)]
#[path = "credit.test.rs"]
mod tests;
