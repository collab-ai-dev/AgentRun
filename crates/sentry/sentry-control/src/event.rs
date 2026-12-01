//! The events the sentry broadcasts, kinds 201 to 203. An event carries ID 0.

use crate::error::{Error, UnknownCauseSnafu, UnknownKindSnafu};
use crate::frame::encode_frame;
use crate::wire::{Decoder, Encoder};

/// How a process ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitStatus {
    /// It exited with this code (tag 0).
    Exited(i32),
    /// A signal of this number ended it (any other tag).
    Signaled(i32),
}

impl ExitStatus {
    /// The code a launcher reports: an exit is its code, a signal `128 + N`.
    pub fn code(self) -> i32 {
        match self {
            ExitStatus::Exited(code) => code,
            ExitStatus::Signaled(signo) => 128 + signo,
        }
    }
}

/// Why the memory watch ended a process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryCause {
    /// Memory the kernel cannot reclaim reached the soft limit (0).
    Wall = 0,
    /// File pages kept faulting back in there (1).
    Churn = 1,
}

/// An event of the control channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The process's program is about to run (after `Release` for a held one).
    Started { pid: i32 },
    Exited {
        pid: i32,
        status: ExitStatus,
        core: bool,
    },
    /// Comes before the `SIGKILL` of its process, so before that process's `Exited`.
    EndedForMemory {
        pid: i32,
        cause: MemoryCause,
        comm: String,
        resident_pages: u64,
    },
}

impl Event {
    pub const STARTED: u8 = 201;
    pub const EXITED: u8 = 202;
    pub const ENDED_FOR_MEMORY: u8 = 203;

    /// The kind on the wire.
    pub fn kind(&self) -> u8 {
        match self {
            Event::Started { .. } => Self::STARTED,
            Event::Exited { .. } => Self::EXITED,
            Event::EndedForMemory { .. } => Self::ENDED_FOR_MEMORY,
        }
    }

    /// Whether `kind` is an event's.
    pub fn is_event(kind: u8) -> bool {
        (Self::STARTED..=Self::ENDED_FOR_MEMORY).contains(&kind)
    }

    /// The payload.
    pub fn encode_payload(&self, e: &mut Encoder) {
        match self {
            Event::Started { pid } => e.i32(*pid),
            Event::Exited { pid, status, core } => {
                e.i32(*pid);
                match status {
                    ExitStatus::Exited(code) => {
                        e.u8(0);
                        e.i32(*code);
                    }
                    ExitStatus::Signaled(signo) => {
                        e.u8(1);
                        e.i32(*signo);
                    }
                }
                e.bool(*core);
            }
            Event::EndedForMemory {
                pid,
                cause,
                comm,
                resident_pages,
            } => {
                e.i32(*pid);
                e.u8(*cause as u8);
                e.str(comm);
                e.u64(*resident_pages);
            }
        }
    }

    /// The whole frame of this event, with ID 0.
    pub fn encode(&self) -> Vec<u8> {
        encode_frame(0, self.kind(), |e| self.encode_payload(e))
    }

    /// Decodes an event of `kind`; any kind but an event's is refused.
    pub fn decode(kind: u8, payload: &[u8]) -> Result<Event, Error> {
        let d = &mut Decoder::new(payload);
        Ok(match kind {
            Self::STARTED => Event::Started { pid: d.i32()? },
            Self::EXITED => {
                let pid = d.i32()?;
                let tag = d.u8()?;
                let value = d.i32()?;
                let status = if tag == 0 {
                    ExitStatus::Exited(value)
                } else {
                    ExitStatus::Signaled(value)
                };
                Event::Exited {
                    pid,
                    status,
                    core: d.bool()?,
                }
            }
            Self::ENDED_FOR_MEMORY => {
                let pid = d.i32()?;
                let cause = match d.u8()? {
                    0 => MemoryCause::Wall,
                    1 => MemoryCause::Churn,
                    cause => return UnknownCauseSnafu { cause }.fail(),
                };
                Event::EndedForMemory {
                    pid,
                    cause,
                    comm: d.string()?,
                    resident_pages: d.u64()?,
                }
            }
            kind => return UnknownKindSnafu { kind }.fail(),
        })
    }
}
