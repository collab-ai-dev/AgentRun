//! Transfer credit: the receiver of a file's bytes grants the offset the sender may send up to.
//!
//! An upload's credit is the agent's: raised by each byte written, never past the upload's
//! window ahead of what is written, and drawn from one budget of bytes credited and unwritten
//! over every upload, so a slow filesystem stalls its uploads and nothing else. A download's
//! credit is the host's: the open's window, then each `FileCredit` the host sends.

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
    /// An upload from offset `start` (0, or the bytes held of one taken over), with a window of
    /// `window` bytes. Grant its first credit with [`UploadCredit::grant`].
    pub fn new(start: u64, window: u64) -> UploadCredit {
        UploadCredit {
            window,
            received: start,
            written: start,
            granted: start,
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

    /// Bytes written.
    pub fn written(&self) -> u64 {
        self.written
    }

    /// Bytes received and not yet written.
    pub fn queued(&self) -> u64 {
        self.received - self.written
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

    /// `bytes` more were written; they leave the budget of bytes credited and unwritten.
    pub fn wrote(&mut self, bytes: u64, budget: &ByteBudget) {
        let bytes = bytes.min(self.received - self.written);
        self.written += bytes;
        budget.give(bytes);
    }

    /// Raises the credit toward the window ahead of what is written, as far as `budget` has
    /// room; answers whether it rose.
    pub fn grant(&mut self, budget: &ByteBudget) -> bool {
        let target = self.written.saturating_add(self.window);
        if target <= self.granted {
            return false;
        }
        let taken = budget.take_up_to(target - self.granted);
        self.granted += taken;
        taken > 0
    }

    /// The upload ended: its credit not yet written goes back to the budget.
    pub fn release(&mut self, budget: &ByteBudget) {
        budget.give(self.granted - self.written);
        self.granted = self.written;
        self.received = self.written;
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

#[cfg(test)]
#[path = "credit.test.rs"]
mod tests;
