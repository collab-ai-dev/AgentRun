//! Input taken once, by offset: a frame names the offset of its first byte; bytes already
//! accepted are skipped, and a gap is refused.

/// What the agent takes of one input frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputTake {
    /// Leading bytes already accepted, skipped.
    pub skip: usize,
    /// Bytes taken after them.
    pub take: usize,
    /// Whether the frame's end of input was taken: only with every byte of the frame.
    pub eof: bool,
    /// Whether room ended before the frame did: the bytes from `accepted` on were refused.
    pub short: bool,
    /// The offset after the last byte taken.
    pub accepted: u64,
}

/// The ledger's answer to one input frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputOffer {
    /// Bytes to take.
    Take(InputTake),
    /// The frame starts past the bytes accepted.
    Gap {
        /// The offset the next frame must start at or before.
        accepted: u64,
    },
    /// The input already ended, and the frame carries bytes past its end.
    Closed {
        /// Where the input ended.
        accepted: u64,
    },
}

/// One process's input: the bytes accepted, and whether the input ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputLedger {
    accepted: u64,
    eof: bool,
}

impl InputLedger {
    /// A ledger with nothing accepted.
    pub fn new() -> InputLedger {
        InputLedger::default()
    }

    /// The offset after the last byte accepted.
    pub fn accepted(&self) -> u64 {
        self.accepted
    }

    /// Whether the input ended.
    pub fn ended(&self) -> bool {
        self.eof
    }

    /// Offers a frame of `len` bytes at `offset`, with `eof` where it ends the input, and room
    /// for `room` more bytes. Bytes the ledger takes count as accepted.
    pub fn offer(&mut self, offset: u64, len: usize, eof: bool, room: u64) -> InputOffer {
        if offset > self.accepted {
            return InputOffer::Gap {
                accepted: self.accepted,
            };
        }
        let skip = usize::try_from(self.accepted - offset)
            .unwrap_or(usize::MAX)
            .min(len);
        let fresh = len - skip;
        if self.eof {
            if fresh > 0 {
                return InputOffer::Closed {
                    accepted: self.accepted,
                };
            }
            return InputOffer::Take(InputTake {
                skip,
                take: 0,
                eof: false,
                short: false,
                accepted: self.accepted,
            });
        }
        let take = fresh.min(usize::try_from(room).unwrap_or(usize::MAX));
        let short = take < fresh;
        self.accepted += take as u64;
        let eof = eof && !short;
        if eof {
            self.eof = true;
        }
        InputOffer::Take(InputTake {
            skip,
            take,
            eof,
            short,
            accepted: self.accepted,
        })
    }
}

#[cfg(test)]
#[path = "input.test.rs"]
mod tests;
