//! The interface revision, the ioctl encoding, every request with its number, direction and
//! argument size, and the two system calls of a thread's page.

use std::mem::size_of;

use crate::abi::{
    Atomic, Attach, Create, Exe, Fpu, Io, Kick, Madvise, Map, Mremap, OpenStatx, PathAccess,
    PathListxattr, PathReadlink, PathStatx, Prot, Rw, Stat, TaskState, Unmap,
};

/// The one interface revision this crate describes. The sentry refuses any other.
pub const REVISION: u32 = 30;

/// The device's path. A misc device, mode 0600; only root opens it.
pub const DEVICE_PATH: &str = "/dev/aspace";

/// The ioctl type of every request.
pub const IOC_TYPE: u8 = 0xAE;

const IOC_NRSHIFT: u32 = 0;
const IOC_TYPESHIFT: u32 = 8;
const IOC_SIZESHIFT: u32 = 16;
const IOC_DIRSHIFT: u32 = 30;
const IOC_SIZEMASK: u32 = (1 << 14) - 1;

/// The direction of a request's argument: W is user to kernel, R kernel to user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// No argument structure (`_IO`).
    None,
    /// User to kernel (`_IOW`).
    W,
    /// Kernel to user (`_IOR`).
    R,
    /// Both ways (`_IOWR`).
    WR,
}

impl Dir {
    const fn bits(self) -> u32 {
        match self {
            Dir::None => 0,
            Dir::W => 1,
            Dir::R => 2,
            Dir::WR => 3,
        }
    }

    /// The direction of an encoded request.
    pub const fn of(value: u32) -> Dir {
        match value >> IOC_DIRSHIFT {
            0 => Dir::None,
            1 => Dir::W,
            2 => Dir::R,
            _ => Dir::WR,
        }
    }
}

/// Encodes a request as Linux's `_IOC(dir, 0xAE, nr, size)`.
pub const fn encode(dir: Dir, nr: u8, size: usize) -> u32 {
    (dir.bits() << IOC_DIRSHIFT)
        | ((size as u32 & IOC_SIZEMASK) << IOC_SIZESHIFT)
        | ((IOC_TYPE as u32) << IOC_TYPESHIFT)
        | ((nr as u32) << IOC_NRSHIFT)
}

/// The request number (the low byte) of an encoded request.
pub const fn nr_of(value: u32) -> u8 {
    (value >> IOC_NRSHIFT) as u8
}

/// The argument size of an encoded request.
pub const fn size_of_request(value: u32) -> usize {
    ((value >> IOC_SIZESHIFT) & IOC_SIZEMASK) as usize
}

pub const CREATE: u32 = encode(Dir::WR, 0x01, size_of::<Create>());
pub const MMAP: u32 = encode(Dir::WR, 0x02, size_of::<Map>());
pub const MPROTECT: u32 = encode(Dir::W, 0x03, size_of::<Prot>());
pub const MUNMAP: u32 = encode(Dir::W, 0x04, size_of::<Unmap>());
pub const READ: u32 = encode(Dir::W, 0x05, size_of::<Rw>());
pub const WRITE: u32 = encode(Dir::W, 0x06, size_of::<Rw>());
pub const CLONE: u32 = encode(Dir::None, 0x08, 0);
pub const STAT: u32 = encode(Dir::R, 0x09, size_of::<Stat>());
pub const KICK: u32 = encode(Dir::W, 0x0a, size_of::<Kick>());
pub const MADVISE: u32 = encode(Dir::W, 0x0b, size_of::<Madvise>());
pub const MREMAP: u32 = encode(Dir::W, 0x0c, size_of::<Mremap>());
pub const FPU_GET: u32 = encode(Dir::WR, 0x0d, size_of::<Fpu>());
pub const FPU_SET: u32 = encode(Dir::W, 0x0e, size_of::<Fpu>());
pub const IO: u32 = encode(Dir::WR, 0x0f, size_of::<Io>());
pub const ATOMIC: u32 = encode(Dir::WR, 0x10, size_of::<Atomic>());
pub const SET_EXE: u32 = encode(Dir::W, 0x11, size_of::<Exe>());
pub const HANDLE: u32 = encode(Dir::None, 0x12, 0);
pub const PATH_STATX: u32 = encode(Dir::W, 0x13, size_of::<PathStatx>());
pub const ATTACH: u32 = encode(Dir::W, 0x14, size_of::<Attach>());
pub const BIND: u32 = encode(Dir::None, 0x15, 0);
pub const FUTEX_TABLE: u32 = encode(Dir::None, 0x16, 0);
pub const REVISION_REQUEST: u32 = encode(Dir::None, 0x17, 0);
pub const OPEN_STATX: u32 = encode(Dir::W, 0x18, size_of::<OpenStatx>());
pub const PATH_ACCESS: u32 = encode(Dir::WR, 0x19, size_of::<PathAccess>());
pub const PATH_READLINK: u32 = encode(Dir::W, 0x1a, size_of::<PathReadlink>());
pub const PATH_LISTXATTR: u32 = encode(Dir::W, 0x1b, size_of::<PathListxattr>());
pub const PLACEHOLDER: u32 = encode(Dir::None, 0x1e, 0);
pub const TASK_STATE: u32 = encode(Dir::WR, 0x20, size_of::<TaskState>());

/// Request numbers the switcher once had and never gives a meaning again: each answers `ENOTTY`,
/// and the sentry's own filter refuses them.
pub const REMOVED: [u8; 4] = [0x07, 0x1c, 0x1d, 0x1f];

/// What a request acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The device descriptor.
    Device,
    /// A space descriptor, whose owner must be the caller's mm.
    Space,
}

/// One row of the request table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestInfo {
    pub name: &'static str,
    pub nr: u8,
    pub dir: Dir,
    pub size: usize,
    pub value: u32,
    pub target: Target,
    /// The request call through the thread's page also serves it.
    pub page: bool,
}

const fn row(name: &'static str, value: u32, target: Target, page: bool) -> RequestInfo {
    RequestInfo {
        name,
        nr: nr_of(value),
        dir: Dir::of(value),
        size: size_of_request(value),
        value,
        target,
        page,
    }
}

/// Every request of the revision, in number order.
pub const REQUESTS: [RequestInfo; 28] = [
    row("CREATE", CREATE, Target::Device, false),
    row("MMAP", MMAP, Target::Space, true),
    row("MPROTECT", MPROTECT, Target::Space, true),
    row("MUNMAP", MUNMAP, Target::Space, true),
    row("READ", READ, Target::Space, true),
    row("WRITE", WRITE, Target::Space, true),
    row("CLONE", CLONE, Target::Space, false),
    row("STAT", STAT, Target::Space, false),
    row("KICK", KICK, Target::Space, false),
    row("MADVISE", MADVISE, Target::Space, true),
    row("MREMAP", MREMAP, Target::Space, true),
    row("FPU_GET", FPU_GET, Target::Space, false),
    row("FPU_SET", FPU_SET, Target::Space, false),
    row("IO", IO, Target::Space, true),
    row("ATOMIC", ATOMIC, Target::Space, true),
    row("SET_EXE", SET_EXE, Target::Space, false),
    row("HANDLE", HANDLE, Target::Space, false),
    row("PATH_STATX", PATH_STATX, Target::Space, true),
    row("ATTACH", ATTACH, Target::Space, false),
    row("BIND", BIND, Target::Space, false),
    row("FUTEX_TABLE", FUTEX_TABLE, Target::Space, false),
    row("REVISION", REVISION_REQUEST, Target::Device, false),
    row("OPEN_STATX", OPEN_STATX, Target::Space, true),
    row("PATH_ACCESS", PATH_ACCESS, Target::Space, true),
    row("PATH_READLINK", PATH_READLINK, Target::Space, true),
    row("PATH_LISTXATTR", PATH_LISTXATTR, Target::Space, true),
    row("PLACEHOLDER", PLACEHOLDER, Target::Device, false),
    row("TASK_STATE", TASK_STATE, Target::Device, false),
];

/// The row of an encoded request, if the revision has it.
pub fn info(value: u32) -> Option<&'static RequestInfo> {
    REQUESTS.iter().find(|r| r.value == value)
}

/// The 14 requests the request call through the page serves.
pub const PAGE_REQUESTS: [u32; 14] = [
    READ,
    WRITE,
    IO,
    ATOMIC,
    MMAP,
    MUNMAP,
    MPROTECT,
    MADVISE,
    MREMAP,
    PATH_STATX,
    OPEN_STATX,
    PATH_ACCESS,
    PATH_READLINK,
    PATH_LISTXATTR,
];

/// The system call that enters an application through the calling thread's page, with no argument.
/// It is the only way into an application.
pub const ENTER_SYSCALL: u64 = 0x2153_5001;
/// The system call that runs a request through the page: `rdi` the request's full ioctl value
/// (compared as 32 bits), `rsi` its argument.
pub const REQUEST_SYSCALL: u64 = 0x2153_5002;

/// The enter's answer when an armed call failed, moved less than its least count, or did not
/// run; the call state and result are in the page.
pub const ENTER_CALL: i64 = 1;
/// The enter's answer when the FPU frame operation failed; the operation stays in the page.
pub const ENTER_FPU: i64 = 2;

/// The offset of a space descriptor's mapping of the thread's two pages.
pub const THREAD_PAGES_OFFSET: u64 = 0;

/// Decodes a raw answer of a request or of the enter: a value from -4,095 to -1 is an errno.
pub fn answer(raw: i64) -> Result<i64, crate::Errno> {
    if (-4095..0).contains(&raw) {
        Err(crate::Errno(-raw as i32))
    } else {
        Ok(raw)
    }
}

#[cfg(test)]
#[path = "request.test.rs"]
mod tests;
