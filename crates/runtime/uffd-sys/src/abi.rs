//! The ioctls, structures, flags and messages of `userfaultfd`, as the kernel's user API header
//! defines them. Every structure is `#[repr(C)]` with the header's field order; a message is
//! decoded from its 32 bytes in the host's byte order.

use std::mem::{offset_of, size_of};

const IOC_NRSHIFT: u32 = 0;
const IOC_TYPESHIFT: u32 = 8;
const IOC_SIZESHIFT: u32 = 16;
const IOC_DIRSHIFT: u32 = 30;
const IOC_WRITE: u32 = 1;
const IOC_READ: u32 = 2;

const fn ioc(dir: u32, nr: u8, size: usize) -> u32 {
    (dir << IOC_DIRSHIFT)
        | ((UFFDIO as u32) << IOC_TYPESHIFT)
        | ((nr as u32) << IOC_NRSHIFT)
        | ((size as u32) << IOC_SIZESHIFT)
}

/// The ioctl type of `userfaultfd`.
pub const UFFDIO: u8 = 0xAA;
/// The API version `UFFDIO_API` asks for.
pub const UFFD_API: u64 = 0xAA;
/// `USERFAULTFD_IOC_NEW` on `/dev/userfaultfd`: `_IO(0xAA, 0x00)`.
pub const USERFAULTFD_IOC_NEW: u32 = (UFFDIO as u32) << IOC_TYPESHIFT;
/// The descriptor handles only faults from user mode.
pub const UFFD_USER_MODE_ONLY: i32 = 1;

/// Bit numbers of the `ioctls` words `UFFDIO_API` and `UFFDIO_REGISTER` answer.
pub const _UFFDIO_REGISTER: u8 = 0x00;
pub const _UFFDIO_UNREGISTER: u8 = 0x01;
pub const _UFFDIO_WAKE: u8 = 0x02;
pub const _UFFDIO_COPY: u8 = 0x03;
pub const _UFFDIO_ZEROPAGE: u8 = 0x04;
pub const _UFFDIO_MOVE: u8 = 0x05;
pub const _UFFDIO_WRITEPROTECT: u8 = 0x06;
pub const _UFFDIO_CONTINUE: u8 = 0x07;
pub const _UFFDIO_POISON: u8 = 0x08;
pub const _UFFDIO_API: u8 = 0x3F;

pub const UFFDIO_API: u32 = ioc(IOC_READ | IOC_WRITE, _UFFDIO_API, size_of::<UffdioApi>());
pub const UFFDIO_REGISTER: u32 = ioc(
    IOC_READ | IOC_WRITE,
    _UFFDIO_REGISTER,
    size_of::<UffdioRegister>(),
);
pub const UFFDIO_UNREGISTER: u32 = ioc(IOC_READ, _UFFDIO_UNREGISTER, size_of::<UffdioRange>());
pub const UFFDIO_WAKE: u32 = ioc(IOC_READ, _UFFDIO_WAKE, size_of::<UffdioRange>());
pub const UFFDIO_COPY: u32 = ioc(IOC_READ | IOC_WRITE, _UFFDIO_COPY, size_of::<UffdioCopy>());
pub const UFFDIO_ZEROPAGE: u32 = ioc(
    IOC_READ | IOC_WRITE,
    _UFFDIO_ZEROPAGE,
    size_of::<UffdioZeropage>(),
);
pub const UFFDIO_MOVE: u32 = ioc(IOC_READ | IOC_WRITE, _UFFDIO_MOVE, size_of::<UffdioMove>());
pub const UFFDIO_WRITEPROTECT: u32 = ioc(
    IOC_READ | IOC_WRITE,
    _UFFDIO_WRITEPROTECT,
    size_of::<UffdioWriteprotect>(),
);
pub const UFFDIO_CONTINUE: u32 = ioc(
    IOC_READ | IOC_WRITE,
    _UFFDIO_CONTINUE,
    size_of::<UffdioContinue>(),
);
pub const UFFDIO_POISON: u32 = ioc(
    IOC_READ | IOC_WRITE,
    _UFFDIO_POISON,
    size_of::<UffdioPoison>(),
);

/// Events a message carries.
pub const UFFD_EVENT_PAGEFAULT: u8 = 0x12;
pub const UFFD_EVENT_FORK: u8 = 0x13;
pub const UFFD_EVENT_REMAP: u8 = 0x14;
pub const UFFD_EVENT_REMOVE: u8 = 0x15;
pub const UFFD_EVENT_UNMAP: u8 = 0x16;

/// Flags of a page fault.
pub const UFFD_PAGEFAULT_FLAG_WRITE: u64 = 1 << 0;
pub const UFFD_PAGEFAULT_FLAG_WP: u64 = 1 << 1;
pub const UFFD_PAGEFAULT_FLAG_MINOR: u64 = 1 << 2;

/// Features `UFFDIO_API` negotiates.
pub const UFFD_FEATURE_PAGEFAULT_FLAG_WP: u64 = 1 << 0;
pub const UFFD_FEATURE_EVENT_FORK: u64 = 1 << 1;
pub const UFFD_FEATURE_EVENT_REMAP: u64 = 1 << 2;
/// Discarded ranges (`MADV_DONTNEED`, `MADV_REMOVE`) are reported.
pub const UFFD_FEATURE_EVENT_REMOVE: u64 = 1 << 3;
pub const UFFD_FEATURE_MISSING_HUGETLBFS: u64 = 1 << 4;
pub const UFFD_FEATURE_MISSING_SHMEM: u64 = 1 << 5;
pub const UFFD_FEATURE_EVENT_UNMAP: u64 = 1 << 6;
pub const UFFD_FEATURE_SIGBUS: u64 = 1 << 7;
/// A fault carries the faulting thread's ID.
pub const UFFD_FEATURE_THREAD_ID: u64 = 1 << 8;
pub const UFFD_FEATURE_MINOR_HUGETLBFS: u64 = 1 << 9;
pub const UFFD_FEATURE_MINOR_SHMEM: u64 = 1 << 10;
pub const UFFD_FEATURE_EXACT_ADDRESS: u64 = 1 << 11;
pub const UFFD_FEATURE_WP_HUGETLBFS_SHMEM: u64 = 1 << 12;
pub const UFFD_FEATURE_WP_UNPOPULATED: u64 = 1 << 13;
pub const UFFD_FEATURE_POISON: u64 = 1 << 14;
pub const UFFD_FEATURE_WP_ASYNC: u64 = 1 << 15;
pub const UFFD_FEATURE_MOVE: u64 = 1 << 16;

/// Registration modes.
pub const UFFDIO_REGISTER_MODE_MISSING: u64 = 1 << 0;
pub const UFFDIO_REGISTER_MODE_WP: u64 = 1 << 1;
pub const UFFDIO_REGISTER_MODE_MINOR: u64 = 1 << 2;

/// Copy modes: install without waking the faulting threads; install write-protected.
pub const UFFDIO_COPY_MODE_DONTWAKE: u64 = 1 << 0;
pub const UFFDIO_COPY_MODE_WP: u64 = 1 << 1;
pub const UFFDIO_ZEROPAGE_MODE_DONTWAKE: u64 = 1 << 0;
pub const UFFDIO_WRITEPROTECT_MODE_WP: u64 = 1 << 0;
pub const UFFDIO_WRITEPROTECT_MODE_DONTWAKE: u64 = 1 << 1;
pub const UFFDIO_CONTINUE_MODE_DONTWAKE: u64 = 1 << 0;
pub const UFFDIO_CONTINUE_MODE_WP: u64 = 1 << 1;
pub const UFFDIO_POISON_MODE_DONTWAKE: u64 = 1 << 0;
pub const UFFDIO_MOVE_MODE_DONTWAKE: u64 = 1 << 0;
pub const UFFDIO_MOVE_MODE_ALLOW_SRC_HOLES: u64 = 1 << 1;

/// `struct uffdio_api`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UffdioApi {
    pub api: u64,
    pub features: u64,
    pub ioctls: u64,
}

/// `struct uffdio_range`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UffdioRange {
    pub start: u64,
    pub len: u64,
}

/// `struct uffdio_register`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UffdioRegister {
    pub range: UffdioRange,
    pub mode: u64,
    /// Written by the kernel: the range ioctls the registration offers.
    pub ioctls: u64,
}

/// `struct uffdio_copy`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UffdioCopy {
    pub dst: u64,
    pub src: u64,
    pub len: u64,
    pub mode: u64,
    /// Written by the kernel: the bytes copied, or a negative errno.
    pub copy: i64,
}

/// `struct uffdio_zeropage`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UffdioZeropage {
    pub range: UffdioRange,
    pub mode: u64,
    /// Written by the kernel: the bytes zeroed, or a negative errno.
    pub zeropage: i64,
}

/// `struct uffdio_writeprotect`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UffdioWriteprotect {
    pub range: UffdioRange,
    pub mode: u64,
}

/// `struct uffdio_continue`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UffdioContinue {
    pub range: UffdioRange,
    pub mode: u64,
    pub mapped: i64,
}

/// `struct uffdio_poison`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UffdioPoison {
    pub range: UffdioRange,
    pub mode: u64,
    pub updated: i64,
}

/// `struct uffdio_move`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UffdioMove {
    pub dst: u64,
    pub src: u64,
    pub len: u64,
    pub mode: u64,
    pub moved: i64,
}

/// `struct uffd_msg`: one event read from the descriptor. Its argument union is kept as bytes
/// and decoded by [`UffdMsg::event`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UffdMsg {
    pub event: u8,
    pub reserved1: u8,
    pub reserved2: u16,
    pub reserved3: u32,
    pub arg: [u8; 24],
}

/// The bytes of one message.
pub const UFFD_MSG_LEN: usize = size_of::<UffdMsg>();

/// A decoded event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UffdEvent {
    /// A fault on `address` (`UFFD_PAGEFAULT_FLAG_*` in `flags`); `thread` where the thread ID
    /// feature was negotiated, else 0.
    Pagefault {
        flags: u64,
        address: u64,
        thread: u32,
    },
    /// The faulting address space forked; `ufd` is the child's descriptor.
    Fork { ufd: u32 },
    /// A registered range moved.
    Remap { from: u64, to: u64, len: u64 },
    /// `[start, end)` was discarded (`MADV_DONTNEED`, `MADV_REMOVE`).
    Remove { start: u64, end: u64 },
    /// `[start, end)` was unmapped.
    Unmap { start: u64, end: u64 },
    /// An event this interface does not know.
    Other { event: u8 },
}

impl UffdMsg {
    /// Decodes a message from its 32 bytes; `None` where fewer came.
    pub fn decode(b: &[u8]) -> Option<Self> {
        let b = b.get(..UFFD_MSG_LEN)?;
        let mut arg = [0u8; 24];
        arg.copy_from_slice(&b[offset_of!(UffdMsg, arg)..]);
        Some(UffdMsg {
            event: b[offset_of!(UffdMsg, event)],
            reserved1: b[offset_of!(UffdMsg, reserved1)],
            reserved2: u16::from_ne_bytes([b[2], b[3]]),
            reserved3: u32::from_ne_bytes([b[4], b[5], b[6], b[7]]),
            arg,
        })
    }

    /// The message's bytes.
    pub fn encode(&self) -> [u8; UFFD_MSG_LEN] {
        let mut b = [0u8; UFFD_MSG_LEN];
        b[0] = self.event;
        b[1] = self.reserved1;
        b[2..4].copy_from_slice(&self.reserved2.to_ne_bytes());
        b[4..8].copy_from_slice(&self.reserved3.to_ne_bytes());
        b[8..].copy_from_slice(&self.arg);
        b
    }

    /// A message of `event` whose argument words are `words`.
    pub fn with_words(event: u8, words: [u64; 3]) -> Self {
        let mut arg = [0u8; 24];
        for (slot, word) in arg.chunks_exact_mut(8).zip(words) {
            slot.copy_from_slice(&word.to_ne_bytes());
        }
        UffdMsg {
            event,
            arg,
            ..UffdMsg::default()
        }
    }

    fn word(&self, i: usize) -> u64 {
        self.arg
            .get(i * 8..i * 8 + 8)
            .and_then(|s| s.try_into().ok())
            .map_or(0, u64::from_ne_bytes)
    }

    fn half(&self, at: usize) -> u32 {
        self.arg
            .get(at..at + 4)
            .and_then(|s| s.try_into().ok())
            .map_or(0, u32::from_ne_bytes)
    }

    /// The event the message carries.
    pub fn event(&self) -> UffdEvent {
        match self.event {
            UFFD_EVENT_PAGEFAULT => UffdEvent::Pagefault {
                flags: self.word(0),
                address: self.word(1),
                thread: self.half(16),
            },
            UFFD_EVENT_FORK => UffdEvent::Fork { ufd: self.half(0) },
            UFFD_EVENT_REMAP => UffdEvent::Remap {
                from: self.word(0),
                to: self.word(1),
                len: self.word(2),
            },
            UFFD_EVENT_REMOVE => UffdEvent::Remove {
                start: self.word(0),
                end: self.word(1),
            },
            UFFD_EVENT_UNMAP => UffdEvent::Unmap {
                start: self.word(0),
                end: self.word(1),
            },
            event => UffdEvent::Other { event },
        }
    }
}

/// The outcome of an install (`UFFDIO_COPY`, `UFFDIO_ZEROPAGE`): the bytes installed before it
/// stopped, and the error that stopped it, if one did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Install {
    /// Bytes installed, from the range's first byte.
    pub done: u64,
    /// The errno that stopped the install early (`EAGAIN` while a removal is unread, `EEXIST`
    /// at a present page, `ESRCH` or `ENOENT` once the address space is gone).
    pub errno: Option<i32>,
}

impl Install {
    /// Whether the whole range was installed.
    pub fn is_whole(&self, len: u64) -> bool {
        self.errno.is_none() && self.done == len
    }
}

/// The ioctls bit `bit` of an `ioctls` word names.
pub const fn offers(ioctls: u64, bit: u8) -> bool {
    ioctls & (1 << bit) != 0
}

#[cfg(test)]
#[path = "abi.test.rs"]
mod tests;
