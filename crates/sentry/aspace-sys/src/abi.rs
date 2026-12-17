//! The structure of every request, as the switcher reads and writes it: little-endian, `u64`
//! unless marked, `#[repr(C)]` in the interface's field order. Every size, offset and alignment
//! is asserted at compile time.

/// The application's registers: 20 `u64` in the switcher's order. At an enter the switcher
/// ignores the GS base; at an exit it leaves it untouched.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RegisterFile {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub rbp: u64,
    pub rbx: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rax: u64,
    pub rcx: u64,
    pub rdx: u64,
    pub rsi: u64,
    pub rdi: u64,
    pub rip: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub fsbase: u64,
    pub gsbase: u64,
}

impl RegisterFile {
    /// The six argument registers of a system call, in order: `rdi rsi rdx r10 r8 r9`.
    pub const fn args(&self) -> [u64; 6] {
        [self.rdi, self.rsi, self.rdx, self.r10, self.r8, self.r9]
    }

    /// Sets the six argument registers of a system call.
    pub fn set_args(&mut self, args: [u64; 6]) {
        [self.rdi, self.rsi, self.rdx, self.r10, self.r8, self.r9] = args;
    }

    /// The 20 words in the switcher's order.
    #[inline(always)]
    pub const fn words(&self) -> [u64; 20] {
        [
            self.r15,
            self.r14,
            self.r13,
            self.r12,
            self.rbp,
            self.rbx,
            self.r11,
            self.r10,
            self.r9,
            self.r8,
            self.rax,
            self.rcx,
            self.rdx,
            self.rsi,
            self.rdi,
            self.rip,
            self.rflags,
            self.rsp,
            self.fsbase,
            self.gsbase,
        ]
    }

    /// Hands each of the 20 words to `put` with its index in the switcher's order, with no
    /// array built first.
    #[inline(always)]
    pub fn store(&self, mut put: impl FnMut(usize, u64)) {
        put(0, self.r15);
        put(1, self.r14);
        put(2, self.r13);
        put(3, self.r12);
        put(4, self.rbp);
        put(5, self.rbx);
        put(6, self.r11);
        put(7, self.r10);
        put(8, self.r9);
        put(9, self.r8);
        put(10, self.rax);
        put(11, self.rcx);
        put(12, self.rdx);
        put(13, self.rsi);
        put(14, self.rdi);
        put(15, self.rip);
        put(16, self.rflags);
        put(17, self.rsp);
        put(18, self.fsbase);
        put(19, self.gsbase);
    }

    /// Sets each register from `word` of its index in the switcher's order.
    #[inline(always)]
    pub fn load(&mut self, word: impl Fn(usize) -> u64) {
        self.r15 = word(0);
        self.r14 = word(1);
        self.r13 = word(2);
        self.r12 = word(3);
        self.rbp = word(4);
        self.rbx = word(5);
        self.r11 = word(6);
        self.r10 = word(7);
        self.r9 = word(8);
        self.r8 = word(9);
        self.rax = word(10);
        self.rcx = word(11);
        self.rdx = word(12);
        self.rsi = word(13);
        self.rdi = word(14);
        self.rip = word(15);
        self.rflags = word(16);
        self.rsp = word(17);
        self.fsbase = word(18);
        self.gsbase = word(19);
    }

    /// The registers from 20 words in the switcher's order.
    pub const fn from_words(w: [u64; 20]) -> Self {
        RegisterFile {
            r15: w[0],
            r14: w[1],
            r13: w[2],
            r12: w[3],
            rbp: w[4],
            rbx: w[5],
            r11: w[6],
            r10: w[7],
            r9: w[8],
            r8: w[9],
            rax: w[10],
            rcx: w[11],
            rdx: w[12],
            rsi: w[13],
            rdi: w[14],
            rip: w[15],
            rflags: w[16],
            rsp: w[17],
            fsbase: w[18],
            gsbase: w[19],
        }
    }
}

/// The flag bits an enter loads from `rflags`: carry, parity, adjust, zero, sign, trap,
/// direction, overflow, resume, alignment check and ID. The switcher adds bit 1 and `IF`.
pub const RFLAGS_PASSED: u64 = 0x25_0dd5;
/// The always-set bit 1 and the interrupt flag the switcher adds at an enter.
pub const RFLAGS_FORCED: u64 = 0x2 | 0x200;

/// The `rflags` an enter loads from a given value.
pub const fn loaded_rflags(rflags: u64) -> u64 {
    (rflags & RFLAGS_PASSED) | RFLAGS_FORCED
}

/// The first address past the user half that the switcher accepts for `rip`, `rsp` and the FS
/// base: 2^47 less one page.
pub const USER_TOP: u64 = (1 << 47) - 4096;

/// `CREATE`'s argument.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Create {
    /// Bit 0: map a vDSO.
    pub flags: u64,
    /// In: the first vDSO page. Out: the vDSO text, or 0.
    pub vdso_addr: u64,
}

/// `CREATE` maps a vDSO at `vdso_addr`.
pub const CREATE_VDSO: u64 = 1;
/// At most this many vDSO mappings.
pub const CREATE_MAX_VDSO_MAPPINGS: usize = 8;

/// `MMAP`'s argument. Fixed placement only.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Map {
    /// In and out.
    pub addr: u64,
    pub length: u64,
    pub offset: u64,
    pub prot: u32,
    pub flags: u32,
    pub fd: i32,
    pub pad: u32,
}

pub const PROT_READ: u32 = 1;
pub const PROT_WRITE: u32 = 2;
pub const PROT_EXEC: u32 = 4;
/// Every protection bit a request takes.
pub const PROT_ALL: u32 = PROT_READ | PROT_WRITE | PROT_EXEC;

pub const MAP_ANONYMOUS: u32 = 1;
pub const MAP_FIXED: u32 = 2;
pub const MAP_SHARED: u32 = 4;
pub const MAP_NORESERVE: u32 = 8;
pub const MAP_POPULATE: u32 = 16;
/// Every flag `MMAP` takes.
pub const MAP_ALL: u32 = MAP_ANONYMOUS | MAP_FIXED | MAP_SHARED | MAP_NORESERVE | MAP_POPULATE;

/// `MPROTECT`'s argument.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Prot {
    pub addr: u64,
    pub length: u64,
    pub prot: u32,
    pub pad: u32,
}

/// `MUNMAP`'s argument.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unmap {
    pub addr: u64,
    pub length: u64,
}

/// `READ`'s and `WRITE`'s argument.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rw {
    /// The address in the space.
    pub space_addr: u64,
    /// The address in the sentry.
    pub sentry_addr: u64,
    pub length: u64,
}

/// `STAT`'s answer, as the kernel counts a process's `status`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stat {
    /// The sum of the three kinds below.
    pub resident: u64,
    pub swapped: u64,
    pub resident_anon: u64,
    pub resident_file: u64,
    pub resident_shmem: u64,
    pub page_table_bytes: u64,
}

/// `KICK`'s argument.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kick {
    pub tid: i32,
    /// Must be 0.
    pub flags: u32,
}

/// `MADVISE`'s argument.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Madvise {
    pub addr: u64,
    pub length: u64,
    pub advice: i32,
    pub pad: u32,
}

/// Every advice `MADVISE` takes: normal, random, sequential, will-need, don't-need, free,
/// don't-fork, do-fork, huge page, no huge page, don't-dump, do-dump, wipe-on-fork,
/// keep-on-fork, cold, page-out, populate-read, populate-write.
pub const MADVISE_ADVICE: [i32; 18] = [
    0, 1, 2, 3, 4, 8, 10, 11, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
];

/// `MREMAP`'s argument. Success answers 0, never an address.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mremap {
    pub old_addr: u64,
    pub old_length: u64,
    pub new_addr: u64,
    pub new_length: u64,
    pub flags: u32,
    pub pad: u32,
}

/// `MREMAP` may move, forced fixed at `new_addr`.
pub const MREMAP_MAY_MOVE: u32 = 1;

/// `FPU_GET`'s and `FPU_SET`'s argument. A set of address 0 and size 0 resets the state.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fpu {
    pub addr: u64,
    pub size: u32,
    pub pad: u32,
}

/// One range of an `IO` request.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Iovec {
    pub addr: u64,
    pub length: u64,
}

/// `IO`'s argument.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Io {
    /// One of the `IO_*` operations.
    pub op: u32,
    pub fd: i32,
    /// The address of the [`Iovec`] array.
    pub iov: u64,
    pub count: u32,
    pub flags: u32,
    pub offset: i64,
    pub name: u64,
    pub control: u64,
    /// In: the room at `name`. Out of a receive: the address's size.
    pub name_len: u32,
    /// In: the room at `control`. Out of a receive: the bytes of control messages written.
    pub control_len: u32,
    /// Out of a receive only; no operation reads it.
    pub msg_flags: u32,
    pub pad: u32,
}

pub const IO_READ: u32 = 1;
pub const IO_WRITE: u32 = 2;
pub const IO_PREAD: u32 = 3;
pub const IO_PWRITE: u32 = 4;
pub const IO_RECVMSG: u32 = 5;
pub const IO_SENDMSG: u32 = 6;
/// The bytes one `IO` request moves at most.
pub const IO_MAX_BYTES: u64 = 1 << 20;
/// The ranges of one `IO` request at most; more answer `EINVAL`.
pub const IO_MAX_RANGES: usize = 64;

/// `ATOMIC`'s argument: an aligned `u32` in a writable page of the space.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Atomic {
    pub addr: u64,
    /// One of the `ATOMIC_*` operations.
    pub op: u32,
    pub arg: u32,
    pub expected: u32,
    /// Out: the word before the operation.
    pub old: u32,
}

pub const ATOMIC_CMPXCHG: u32 = 0;
pub const ATOMIC_SET: u32 = 1;
pub const ATOMIC_ADD: u32 = 2;
pub const ATOMIC_OR: u32 = 3;
pub const ATOMIC_ANDNOT: u32 = 4;
pub const ATOMIC_XOR: u32 = 5;

/// `SET_EXE`'s argument.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Exe {
    pub fd: i32,
    /// Must be 0.
    pub flags: u32,
}

/// `PATH_STATX`'s argument.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PathStatx {
    pub dirfd: i32,
    pub flags: u32,
    pub path: u64,
    pub resolve: u64,
    pub mask: u32,
    pub pad: u32,
    /// The kernel's 256-byte `struct statx`.
    pub statx: u64,
}

/// `PATH_ACCESS`'s argument.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PathAccess {
    pub dirfd: i32,
    pub flags: u32,
    pub path: u64,
    pub resolve: u64,
    pub mode: u32,
    /// Out: the inode's whole mode, type and permission bits.
    pub kind: u32,
    /// Out: a positive errno, or 0.
    pub denied: u32,
    pub pad: u32,
}

/// `PATH_READLINK`'s argument.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PathReadlink {
    pub dirfd: i32,
    /// 1 to `INT_MAX`.
    pub size: u32,
    pub path: u64,
    pub resolve: u64,
    pub buffer: u64,
}

/// `PATH_LISTXATTR`'s argument.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PathListxattr {
    pub dirfd: i32,
    pub flags: u32,
    pub path: u64,
    pub resolve: u64,
    pub buffer: u64,
    pub size: u32,
    pub pad: u32,
}

/// The kernel's buffer of `PATH_LISTXATTR` at most.
pub const LISTXATTR_MAX: usize = 65_536;

/// `OPEN_STATX`'s argument.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenStatx {
    pub dirfd: i32,
    pub mask: u32,
    pub path: u64,
    pub flags: u64,
    pub mode: u64,
    pub resolve: u64,
    pub statx: u64,
}

/// The size of the kernel's `struct statx`.
pub const STATX_SIZE: usize = 256;

/// `TASK_STATE`'s argument.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskState {
    pub tid: i32,
    /// In: 0. Out: a [`ThreadState`] value.
    pub state: u32,
}

/// How a thread of the caller's process sleeps, as `TASK_STATE` answers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadState {
    /// Running, or ready to run.
    Running = 0,
    /// A sleep that a signal ends.
    Interruptible = 1,
    /// A sleep that only a fatal signal ends.
    Killable = 2,
    /// A sleep that no signal ends.
    Uninterruptible = 3,
    /// Stopped, traced or ending.
    Other = 4,
}

impl ThreadState {
    /// The state of a raw answer; an unknown value is `Other`.
    pub const fn from_raw(raw: u32) -> ThreadState {
        match raw {
            0 => ThreadState::Running,
            1 => ThreadState::Interruptible,
            2 => ThreadState::Killable,
            3 => ThreadState::Uninterruptible,
            _ => ThreadState::Other,
        }
    }
}

/// `ATTACH`'s argument: the sentry's text range, the only code that may enter.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attach {
    pub text_start: u64,
    pub text_end: u64,
    /// Must be 0.
    pub flags: u64,
}

/// One result or argument copy slot of the thread's page.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CopySlot {
    pub addr: u64,
    /// `0xFFFF_FFFF` for an argument slot not copied.
    pub length: u32,
    /// The offset in the data page.
    pub offset: u32,
}

macro_rules! layout {
    ($ty:ty, $size:expr, $align:expr $(, $field:ident @ $off:expr)* $(,)?) => {
        const _: () = assert!(::core::mem::size_of::<$ty>() == $size);
        const _: () = assert!(::core::mem::align_of::<$ty>() == $align);
        $(const _: () = assert!(::core::mem::offset_of!($ty, $field) == $off);)*
    };
}
pub(crate) use layout;

layout!(RegisterFile, 160, 8, r15 @ 0, r14 @ 8, r13 @ 16, r12 @ 24, rbp @ 32, rbx @ 40, r11 @ 48,
    r10 @ 56, r9 @ 64, r8 @ 72, rax @ 80, rcx @ 88, rdx @ 96, rsi @ 104, rdi @ 112, rip @ 120,
    rflags @ 128, rsp @ 136, fsbase @ 144, gsbase @ 152);
layout!(Create, 16, 8, flags @ 0, vdso_addr @ 8);
layout!(Map, 40, 8, addr @ 0, length @ 8, offset @ 16, prot @ 24, flags @ 28, fd @ 32, pad @ 36);
layout!(Prot, 24, 8, addr @ 0, length @ 8, prot @ 16, pad @ 20);
layout!(Unmap, 16, 8, addr @ 0, length @ 8);
layout!(Rw, 24, 8, space_addr @ 0, sentry_addr @ 8, length @ 16);
layout!(Stat, 48, 8, resident @ 0, swapped @ 8, resident_anon @ 16, resident_file @ 24,
    resident_shmem @ 32, page_table_bytes @ 40);
layout!(Kick, 8, 4, tid @ 0, flags @ 4);
layout!(Madvise, 24, 8, addr @ 0, length @ 8, advice @ 16, pad @ 20);
layout!(Mremap, 40, 8, old_addr @ 0, old_length @ 8, new_addr @ 16, new_length @ 24, flags @ 32,
    pad @ 36);
layout!(Fpu, 16, 8, addr @ 0, size @ 8, pad @ 12);
layout!(Iovec, 16, 8, addr @ 0, length @ 8);
layout!(Io, 64, 8, op @ 0, fd @ 4, iov @ 8, count @ 16, flags @ 20, offset @ 24, name @ 32,
    control @ 40, name_len @ 48, control_len @ 52, msg_flags @ 56, pad @ 60);
layout!(Atomic, 24, 8, addr @ 0, op @ 8, arg @ 12, expected @ 16, old @ 20);
layout!(Exe, 8, 4, fd @ 0, flags @ 4);
layout!(PathStatx, 40, 8, dirfd @ 0, flags @ 4, path @ 8, resolve @ 16, mask @ 24, pad @ 28,
    statx @ 32);
layout!(PathAccess, 40, 8, dirfd @ 0, flags @ 4, path @ 8, resolve @ 16, mode @ 24, kind @ 28,
    denied @ 32, pad @ 36);
layout!(PathReadlink, 32, 8, dirfd @ 0, size @ 4, path @ 8, resolve @ 16, buffer @ 24);
layout!(PathListxattr, 40, 8, dirfd @ 0, flags @ 4, path @ 8, resolve @ 16, buffer @ 24,
    size @ 32, pad @ 36);
layout!(OpenStatx, 48, 8, dirfd @ 0, mask @ 4, path @ 8, flags @ 16, mode @ 24, resolve @ 32,
    statx @ 40);
layout!(TaskState, 8, 4, tid @ 0, state @ 4);
layout!(Attach, 24, 8, text_start @ 0, text_end @ 8, flags @ 16);
layout!(CopySlot, 16, 8, addr @ 0, length @ 8, offset @ 12);

#[cfg(test)]
#[path = "abi.test.rs"]
mod tests;
