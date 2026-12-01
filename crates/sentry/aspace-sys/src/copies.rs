//! The argument-copy descriptor of each call number (a `u16` of page 0) and the answer marks.
//!
//! Each byte of a descriptor, low byte first, names one argument the switcher copies into the
//! data page at a system call exit: bits 0 to 2 are the argument index plus one (0 ends the list;
//! 7, valid in the low byte only, means the bytes at the stack pointer), bits 3 and 4 the kind,
//! bits 5 to 7 the size class of a fixed copy. A high byte whose low three bits are 7 is no
//! argument: it marks an answer kind.

/// The highest size class of a fixed copy: `8 << 7` bytes.
pub const MAX_SIZE_CLASS: u8 = 7;
/// The bytes of a sized copy at most; a longer or empty one is not copied.
pub const SIZED_MAX: u64 = 256;
/// An argument address below this is not copied.
pub const MIN_COPY_ADDR: u64 = 4096;
/// Call numbers at or above this have no descriptor and process no copy.
pub const DESCRIBED_CALLS: u32 = 512;
/// The argument registers in order: `rdi rsi rdx r10 r8 r9`.
pub const ARG_REGISTERS: [&str; 6] = ["rdi", "rsi", "rdx", "r10", "r8", "r9"];

const STACK: u8 = 7;
const ANSWER: u8 = 7;

/// Where a copied argument's bytes are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgSource {
    /// The argument register of this index (0 to 5): the bytes at its address.
    Arg(u8),
    /// The bytes at the stack pointer (low byte only).
    Stack,
}

/// What a copy holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyKind {
    /// A NUL-terminated string, copied with its NUL; the recorded length excludes the NUL.
    String,
    /// `8 << class` bytes, copied only whole.
    Fixed { class: u8 },
    /// As many bytes as the next argument's value, at most [`SIZED_MAX`].
    Sized,
    /// Kind 3: never copied.
    None,
}

impl CopyKind {
    /// The bytes of a fixed copy, or `None` for any other kind.
    pub const fn fixed_bytes(self) -> Option<u64> {
        match self {
            CopyKind::Fixed { class } => Some(8 << class),
            _ => None,
        }
    }
}

/// One byte of a descriptor: an argument and how it is copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArgCopy {
    pub source: ArgSource,
    pub kind: CopyKind,
}

impl ArgCopy {
    /// A string at argument `index` (0 to 5).
    pub const fn string(index: u8) -> ArgCopy {
        ArgCopy {
            source: ArgSource::Arg(index),
            kind: CopyKind::String,
        }
    }

    /// `8 << class` bytes at argument `index`.
    pub const fn fixed(index: u8, class: u8) -> ArgCopy {
        ArgCopy {
            source: ArgSource::Arg(index),
            kind: CopyKind::Fixed { class },
        }
    }

    /// As many bytes at argument `index` as argument `index + 1` says.
    pub const fn sized(index: u8) -> ArgCopy {
        ArgCopy {
            source: ArgSource::Arg(index),
            kind: CopyKind::Sized,
        }
    }

    /// `8 << class` bytes at the stack pointer.
    pub const fn stack(class: u8) -> ArgCopy {
        ArgCopy {
            source: ArgSource::Stack,
            kind: CopyKind::Fixed { class },
        }
    }

    /// The descriptor byte.
    pub const fn encode(self) -> u8 {
        let index = match self.source {
            ArgSource::Arg(i) => (i & 7) + 1,
            ArgSource::Stack => STACK,
        };
        let (kind, class) = match self.kind {
            CopyKind::String => (0, 0),
            CopyKind::Fixed { class } => (1, class & MAX_SIZE_CLASS),
            CopyKind::Sized => (2, 0),
            CopyKind::None => (3, 0),
        };
        index | (kind << 3) | (class << 5)
    }

    /// The argument a byte names, or `None` for a byte whose bits 0 to 2 are 0.
    pub const fn decode(byte: u8) -> Option<ArgCopy> {
        let index = byte & 7;
        if index == 0 {
            return None;
        }
        let source = if index == STACK {
            ArgSource::Stack
        } else {
            ArgSource::Arg(index - 1)
        };
        let kind = match (byte >> 3) & 3 {
            0 => CopyKind::String,
            1 => CopyKind::Fixed { class: byte >> 5 },
            2 => CopyKind::Sized,
            _ => CopyKind::None,
        };
        Some(ArgCopy { source, kind })
    }
}

/// What the switcher answers for a call whose descriptor's high byte marks a kind, while the
/// thread's answers are enabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerKind {
    /// Kinds 0 to 7: the value in that answer slot (`getpid`, `gettid`).
    Slot(u8),
    /// Kind 8: `sched_yield` only, the kernel's own yield.
    Yield,
    /// Kind 9: `futex` only, an uncontended private wake answers 0.
    Futex,
    /// Kind 10: `read`, `pread64`, `lseek`, `fstat` on a named regular file; `write` to a sink.
    File,
    /// Kinds 11 to 31: no answer, the call exits.
    None(u8),
}

impl AnswerKind {
    /// The kind's number.
    pub const fn kind(self) -> u8 {
        match self {
            AnswerKind::Slot(k) => k & 7,
            AnswerKind::Yield => 8,
            AnswerKind::Futex => 9,
            AnswerKind::File => 10,
            AnswerKind::None(k) => k & 31,
        }
    }

    /// The kind of a number (0 to 31).
    pub const fn from_kind(k: u8) -> AnswerKind {
        match k & 31 {
            k @ 0..=7 => AnswerKind::Slot(k),
            8 => AnswerKind::Yield,
            9 => AnswerKind::Futex,
            10 => AnswerKind::File,
            k => AnswerKind::None(k),
        }
    }

    /// The high byte that marks this kind: `7 | (k << 3)`.
    pub const fn mark(self) -> u8 {
        ANSWER | (self.kind() << 3)
    }
}

/// A call number's argument-copy descriptor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CopyDescriptor(pub u16);

impl CopyDescriptor {
    /// Nothing copied, nothing answered.
    pub const NONE: CopyDescriptor = CopyDescriptor(0);

    /// Up to two copies; a second with no first is dropped.
    pub const fn new(first: Option<ArgCopy>, second: Option<ArgCopy>) -> CopyDescriptor {
        let low = match first {
            Some(a) => a.encode(),
            None => return CopyDescriptor::NONE,
        };
        let high = match second {
            // The stack index is valid in the low byte only.
            Some(ArgCopy {
                source: ArgSource::Stack,
                ..
            })
            | None => 0,
            Some(a) => a.encode(),
        };
        CopyDescriptor(low as u16 | ((high as u16) << 8))
    }

    /// One copy (or none) and an answer kind in the high byte.
    pub const fn answered(first: Option<ArgCopy>, answer: AnswerKind) -> CopyDescriptor {
        let low = match first {
            Some(a) => a.encode(),
            None => 0,
        };
        CopyDescriptor(low as u16 | ((answer.mark() as u16) << 8))
    }

    const fn low(self) -> u8 {
        self.0 as u8
    }

    const fn high(self) -> u8 {
        (self.0 >> 8) as u8
    }

    /// The answer kind the high byte marks, if it marks one.
    pub const fn answer(self) -> Option<AnswerKind> {
        let high = self.high();
        if high & 7 == ANSWER {
            Some(AnswerKind::from_kind(high >> 3))
        } else {
            None
        }
    }

    /// The copies the switcher processes, in order, by the stopping rules: the low byte, then the
    /// high byte, stopping at a byte whose bits 0 to 2 are 0 or at a high byte whose bits 0 to 2
    /// are 7.
    pub const fn copies(self) -> [Option<ArgCopy>; 2] {
        let first = match ArgCopy::decode(self.low()) {
            Some(a) => a,
            None => return [None, None],
        };
        let high = self.high();
        let second = if high & 7 == ANSWER {
            None
        } else {
            ArgCopy::decode(high)
        };
        [Some(first), second]
    }

    /// The argument copy count the switcher writes at a system call exit of call `nr`: the
    /// descriptor bytes processed, copied or not. A call number of 512 or more processes none.
    pub const fn processed(self, nr: u32) -> u32 {
        if nr >= DESCRIBED_CALLS {
            return 0;
        }
        match self.copies() {
            [None, _] => 0,
            [Some(_), None] => 1,
            [Some(_), Some(_)] => 2,
        }
    }
}

/// How far a copy of `length` bytes advances the room: the length plus one, rounded up to 8.
pub const fn copy_advance(length: u64) -> u64 {
    (length + 1).next_multiple_of(8)
}

#[cfg(test)]
#[path = "copies.test.rs"]
mod tests;
