//! Linux only: the device's calls, each a thin typed wrapper of one request with no policy of
//! its own. Which way a request goes (through the thread's page or by `ioctl`), when it flushes
//! deferred writes and what a failure means is the platform's choice.
//!
//! Every pointer a request carries into the guest kernel is made here from a borrowed slice, so
//! each wrapper is safe to call.

use std::ffi::{CStr, c_void};
use std::fs::OpenOptions;
use std::mem::size_of;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::abi::{
    ATOMIC_ADD, ATOMIC_ANDNOT, ATOMIC_CMPXCHG, ATOMIC_OR, ATOMIC_SET, ATOMIC_XOR, Atomic, Attach,
    CREATE_VDSO, Create, Exe, Fpu, IO_RECVMSG, IO_SENDMSG, Io, Iovec, Kick, Madvise, Map, Mremap,
    OpenStatx, PathAccess, PathListxattr, PathReadlink, PathStatx, Prot, Rw, STATX_SIZE, Stat,
    TaskState, ThreadState, Unmap,
};
use crate::errno::Errno;
use crate::numbers::{WAITER_TABLE_OFFSET, page_offset};
use crate::page::{PAGE_SIZE, THREAD_PAGES_SIZE};
use crate::request::{self, DEVICE_PATH};

fn last_errno() -> Errno {
    Errno(
        std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(Errno::EIO.0),
    )
}

/// How a space request reaches the switcher.
#[derive(Clone, Copy, Debug)]
pub enum Via<'a> {
    /// An `ioctl` on this space descriptor.
    Ioctl(BorrowedFd<'a>),
    /// The request call through the calling thread's page, on the space it bound last.
    Page,
}

/// Makes one request.
///
/// # Safety
///
/// `arg` is null for a request with no structure, or points to a live structure of the size the
/// request encodes, and every pointer that structure holds names memory of the sentry that is
/// valid for the reads and writes that request makes.
#[allow(unsafe_code)]
unsafe fn raw(via: Via<'_>, value: u32, arg: *mut c_void) -> Result<i64, Errno> {
    match via {
        Via::Ioctl(fd) => {
            // SAFETY: the caller's contract covers `arg`; `fd` is open for the call.
            let r = unsafe { libc::ioctl(fd.as_raw_fd(), value as libc::Ioctl, arg) };
            if r < 0 {
                Err(last_errno())
            } else {
                Ok(i64::from(r))
            }
        }
        Via::Page => {
            // SAFETY: the caller's contract covers `arg`.
            unsafe { page_request(value, arg) }
        }
    }
}

/// The request call through the thread's page.
///
/// # Safety
///
/// As [`raw`].
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
unsafe fn page_request(value: u32, arg: *mut c_void) -> Result<i64, Errno> {
    let ret: i64;
    // SAFETY: the request call reads and writes only the structure at `arg` and the memory its
    // pointers name, which the caller's contract makes valid; like every system call it keeps
    // each register but `rax`, `rcx` and `r11`, and it uses no stack of the caller.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") request::REQUEST_SYSCALL as i64 => ret,
            in("rdi") u64::from(value),
            in("rsi") arg,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
    request::answer(ret)
}

/// The switcher exists on x86_64 only.
///
/// # Safety
///
/// None needed: nothing is called.
#[cfg(not(target_arch = "x86_64"))]
#[allow(unsafe_code)]
unsafe fn page_request(_value: u32, _arg: *mut c_void) -> Result<i64, Errno> {
    Err(Errno::ENOSYS)
}

/// Makes a request whose structure holds no pointer of the sentry.
#[allow(unsafe_code)]
fn plain<T>(via: Via<'_>, value: u32, arg: &mut T) -> Result<i64, Errno> {
    debug_assert_eq!(size_of::<T>(), request::size_of_request(value));
    // SAFETY: `arg` is a live structure of the request's size, and holds no pointer.
    unsafe { raw(via, value, (arg as *mut T).cast()) }
}

/// Makes a request with no structure.
#[allow(unsafe_code)]
fn bare(fd: BorrowedFd<'_>, value: u32) -> Result<i64, Errno> {
    // SAFETY: the request takes no structure; its argument is 0.
    unsafe { raw(Via::Ioctl(fd), value, std::ptr::null_mut()) }
}

/// Takes ownership of a descriptor a request answered.
#[allow(unsafe_code)]
fn owned(raw_fd: i64) -> Result<OwnedFd, Errno> {
    let fd = i32::try_from(raw_fd).map_err(|_| Errno::EBADF)?;
    if fd < 0 {
        return Err(Errno::EBADF);
    }
    // SAFETY: the request answered a new descriptor that nothing else owns.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// The switcher's device, `/dev/aspace`.
#[derive(Debug)]
pub struct Device {
    fd: OwnedFd,
}

impl Device {
    /// Opens the device read-write and close-on-exec.
    pub fn open() -> Result<Device, Errno> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(DEVICE_PATH)
            .map_err(|e| Errno(e.raw_os_error().unwrap_or(Errno::EIO.0)))?;
        Ok(Device { fd: file.into() })
    }

    /// The device of a descriptor another process opened and passed.
    pub fn from_fd(fd: OwnedFd) -> Device {
        Device { fd }
    }

    /// `REVISION`: the interface revision the switcher answers.
    pub fn revision(&self) -> Result<u32, Errno> {
        let r = bare(self.fd.as_fd(), request::REVISION_REQUEST)?;
        u32::try_from(r).map_err(|_| Errno::EINVAL)
    }

    /// `CREATE`: a new empty address space, with a vDSO at `vdso` when one is named. Answers the
    /// space descriptor and the vDSO text (0 for none).
    pub fn create(&self, vdso: Option<u64>) -> Result<(OwnedFd, u64), Errno> {
        let mut arg = Create {
            flags: if vdso.is_some() { CREATE_VDSO } else { 0 },
            vdso_addr: vdso.unwrap_or(0),
        };
        let fd = owned(plain(
            Via::Ioctl(self.fd.as_fd()),
            request::CREATE,
            &mut arg,
        )?)?;
        Ok((fd, arg.vdso_addr))
    }

    /// `PLACEHOLDER`: a new placeholder file.
    pub fn placeholder(&self) -> Result<OwnedFd, Errno> {
        owned(bare(self.fd.as_fd(), request::PLACEHOLDER)?)
    }

    /// `TASK_STATE`: how a thread of the caller's process sleeps.
    pub fn task_state(&self, tid: i32) -> Result<ThreadState, Errno> {
        let mut arg = TaskState { tid, state: 0 };
        plain(Via::Ioctl(self.fd.as_fd()), request::TASK_STATE, &mut arg)?;
        Ok(ThreadState::from_raw(arg.state))
    }
}

impl AsFd for Device {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

/// `MMAP`: writes the address back into `arg`.
pub fn map(via: Via<'_>, arg: &mut Map) -> Result<(), Errno> {
    plain(via, request::MMAP, arg).map(drop)
}

/// `MPROTECT`.
pub fn protect(via: Via<'_>, mut arg: Prot) -> Result<(), Errno> {
    plain(via, request::MPROTECT, &mut arg).map(drop)
}

/// `MUNMAP`.
pub fn unmap(via: Via<'_>, mut arg: Unmap) -> Result<(), Errno> {
    plain(via, request::MUNMAP, &mut arg).map(drop)
}

/// `MADVISE`.
pub fn madvise(via: Via<'_>, mut arg: Madvise) -> Result<(), Errno> {
    plain(via, request::MADVISE, &mut arg).map(drop)
}

/// `MREMAP`.
pub fn mremap(via: Via<'_>, mut arg: Mremap) -> Result<(), Errno> {
    plain(via, request::MREMAP, &mut arg).map(drop)
}

/// `READ`: all of `buf` from the space at `space_addr`, or an error (a prefix may have been
/// copied).
#[allow(unsafe_code)]
pub fn read(via: Via<'_>, space_addr: u64, buf: &mut [u8]) -> Result<(), Errno> {
    let mut arg = Rw {
        space_addr,
        sentry_addr: buf.as_mut_ptr() as u64,
        length: buf.len() as u64,
    };
    // SAFETY: the request writes at most `buf.len()` bytes at `buf`, which is borrowed mutably.
    unsafe { raw(via, request::READ, (&mut arg as *mut Rw).cast()) }.map(drop)
}

/// `WRITE`: all of `buf` into the space at `space_addr`, or an error.
#[allow(unsafe_code)]
pub fn write(via: Via<'_>, space_addr: u64, buf: &[u8]) -> Result<(), Errno> {
    let mut arg = Rw {
        space_addr,
        sentry_addr: buf.as_ptr() as u64,
        length: buf.len() as u64,
    };
    // SAFETY: the request reads at most `buf.len()` bytes at `buf`, which is borrowed.
    unsafe { raw(via, request::WRITE, (&mut arg as *mut Rw).cast()) }.map(drop)
}

/// `CLONE`: a copy of the space, as a fork makes it.
pub fn clone_space(space: BorrowedFd<'_>) -> Result<OwnedFd, Errno> {
    owned(bare(space, request::CLONE)?)
}

/// `HANDLE`: a new descriptor of the same space, so threads share no file reference count.
pub fn handle(space: BorrowedFd<'_>) -> Result<OwnedFd, Errno> {
    owned(bare(space, request::HANDLE)?)
}

/// `STAT`: the space's pages by kind.
pub fn stat(space: BorrowedFd<'_>) -> Result<Stat, Errno> {
    let mut arg = Stat::default();
    plain(Via::Ioctl(space), request::STAT, &mut arg)?;
    Ok(arg)
}

/// `KICK`: makes host thread `tid` return from its enter of this space.
pub fn kick(space: BorrowedFd<'_>, tid: i32) -> Result<(), Errno> {
    let mut arg = Kick { tid, flags: 0 };
    plain(Via::Ioctl(space), request::KICK, &mut arg).map(drop)
}

/// `FPU_GET`: the calling thread's application FPU image into `buf`. A buffer smaller than the
/// state answers `EINVAL` with the needed size.
#[allow(unsafe_code)]
pub fn fpu_get(space: BorrowedFd<'_>, buf: &mut [u8]) -> Result<(), (Errno, u32)> {
    let mut arg = Fpu {
        addr: buf.as_mut_ptr() as u64,
        size: u32::try_from(buf.len()).unwrap_or(u32::MAX),
        pad: 0,
    };
    // SAFETY: the request writes at most `size` bytes at `buf`, which is borrowed mutably, and
    // `size` is at most its length.
    let r = unsafe {
        raw(
            Via::Ioctl(space),
            request::FPU_GET,
            (&mut arg as *mut Fpu).cast(),
        )
    };
    r.map(drop).map_err(|e| (e, arg.size))
}

/// `FPU_SET`: the calling thread's application FPU image from `buf`; `None` resets the state.
#[allow(unsafe_code)]
pub fn fpu_set(space: BorrowedFd<'_>, buf: Option<&[u8]>) -> Result<(), Errno> {
    let mut arg = match buf {
        Some(b) => Fpu {
            addr: b.as_ptr() as u64,
            size: u32::try_from(b.len()).map_err(|_| Errno::EINVAL)?,
            pad: 0,
        },
        None => Fpu::default(),
    };
    // SAFETY: the request reads at most `size` bytes at `buf`, which is borrowed, or nothing.
    unsafe {
        raw(
            Via::Ioctl(space),
            request::FPU_SET,
            (&mut arg as *mut Fpu).cast(),
        )
    }
    .map(drop)
}

/// `IO` of a file operation (read, write, pread, pwrite) on sentry descriptor `fd`, with
/// application ranges as the buffer. Answers the bytes moved.
#[allow(unsafe_code)]
pub fn io_file(
    via: Via<'_>,
    op: u32,
    fd: i32,
    ranges: &[Iovec],
    offset: i64,
) -> Result<u64, Errno> {
    if op >= IO_RECVMSG {
        return Err(Errno::EINVAL);
    }
    let mut arg = Io {
        op,
        fd,
        iov: ranges.as_ptr() as u64,
        count: u32::try_from(ranges.len()).map_err(|_| Errno::EINVAL)?,
        offset,
        ..Io::default()
    };
    // SAFETY: the request reads `count` ranges at `iov`, which is borrowed; the ranges name
    // application memory, which the switcher checks itself.
    let r = unsafe { raw(via, request::IO, (&mut arg as *mut Io).cast()) }?;
    Ok(r as u64)
}

/// What a received message answered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Received {
    pub bytes: u64,
    /// The address's size as received, which may exceed the room given.
    pub name_len: u32,
    /// The bytes of control messages written.
    pub control_len: u32,
    pub msg_flags: u32,
}

/// `IO` of `recvmsg` on socket `fd`: the address and control messages land in the sentry's
/// buffers, the bytes in the application's ranges.
#[allow(unsafe_code)]
pub fn recvmsg(
    via: Via<'_>,
    fd: i32,
    ranges: &[Iovec],
    name: &mut [u8],
    control: &mut [u8],
    flags: u32,
) -> Result<Received, Errno> {
    let mut arg = Io {
        op: IO_RECVMSG,
        fd,
        iov: ranges.as_ptr() as u64,
        count: u32::try_from(ranges.len()).map_err(|_| Errno::EINVAL)?,
        flags,
        name: if name.is_empty() {
            0
        } else {
            name.as_mut_ptr() as u64
        },
        control: if control.is_empty() {
            0
        } else {
            control.as_mut_ptr() as u64
        },
        name_len: u32::try_from(name.len()).map_err(|_| Errno::EINVAL)?,
        control_len: u32::try_from(control.len()).map_err(|_| Errno::EINVAL)?,
        ..Io::default()
    };
    // SAFETY: the request reads the ranges at `iov` and writes at most `name_len` bytes at
    // `name` and `control_len` bytes at `control`, each borrowed for the call (an empty one is
    // passed as address 0).
    let r = unsafe { raw(via, request::IO, (&mut arg as *mut Io).cast()) }?;
    Ok(Received {
        bytes: r as u64,
        name_len: arg.name_len,
        control_len: arg.control_len,
        msg_flags: arg.msg_flags,
    })
}

/// `IO` of `sendmsg` on socket `fd`.
#[allow(unsafe_code)]
pub fn sendmsg(
    via: Via<'_>,
    fd: i32,
    ranges: &[Iovec],
    name: &[u8],
    control: &[u8],
    flags: u32,
) -> Result<u64, Errno> {
    let mut arg = Io {
        op: IO_SENDMSG,
        fd,
        iov: ranges.as_ptr() as u64,
        count: u32::try_from(ranges.len()).map_err(|_| Errno::EINVAL)?,
        flags,
        name: if name.is_empty() {
            0
        } else {
            name.as_ptr() as u64
        },
        control: if control.is_empty() {
            0
        } else {
            control.as_ptr() as u64
        },
        name_len: u32::try_from(name.len()).map_err(|_| Errno::EINVAL)?,
        control_len: u32::try_from(control.len()).map_err(|_| Errno::EINVAL)?,
        ..Io::default()
    };
    // SAFETY: the request reads the ranges at `iov`, `name_len` bytes at `name` and
    // `control_len` bytes at `control`, each borrowed for the call.
    let r = unsafe { raw(via, request::IO, (&mut arg as *mut Io).cast()) }?;
    Ok(r as u64)
}

/// An operation of `ATOMIC` on an aligned `u32` of the space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtomicOp {
    CompareExchange { expected: u32, new: u32 },
    Set(u32),
    Add(u32),
    Or(u32),
    AndNot(u32),
    Xor(u32),
}

/// `ATOMIC`: answers the word before the operation.
pub fn atomic(via: Via<'_>, addr: u64, op: AtomicOp) -> Result<u32, Errno> {
    let (op, arg, expected) = match op {
        AtomicOp::CompareExchange { expected, new } => (ATOMIC_CMPXCHG, new, expected),
        AtomicOp::Set(v) => (ATOMIC_SET, v, 0),
        AtomicOp::Add(v) => (ATOMIC_ADD, v, 0),
        AtomicOp::Or(v) => (ATOMIC_OR, v, 0),
        AtomicOp::AndNot(v) => (ATOMIC_ANDNOT, v, 0),
        AtomicOp::Xor(v) => (ATOMIC_XOR, v, 0),
    };
    let mut a = Atomic {
        addr,
        op,
        arg,
        expected,
        old: 0,
    };
    plain(via, request::ATOMIC, &mut a)?;
    Ok(a.old)
}

/// `SET_EXE`: makes file `fd` the space's executable.
pub fn set_exe(space: BorrowedFd<'_>, fd: i32) -> Result<(), Errno> {
    let mut arg = Exe { fd, flags: 0 };
    plain(Via::Ioctl(space), request::SET_EXE, &mut arg).map(drop)
}

/// `PATH_STATX`: a `statx` of `path` from `dirfd` under the resolve rules.
#[allow(unsafe_code)]
pub fn path_statx(
    via: Via<'_>,
    dirfd: i32,
    path: &CStr,
    flags: u32,
    resolve: u64,
    mask: u32,
    statx: &mut [u8; STATX_SIZE],
) -> Result<(), Errno> {
    let mut arg = PathStatx {
        dirfd,
        flags,
        path: path.as_ptr() as u64,
        resolve,
        mask,
        pad: 0,
        statx: statx.as_mut_ptr() as u64,
    };
    // SAFETY: the request reads the NUL-terminated `path` and writes 256 bytes at `statx`, both
    // borrowed for the call.
    unsafe {
        raw(
            via,
            request::PATH_STATX,
            (&mut arg as *mut PathStatx).cast(),
        )
    }
    .map(drop)
}

/// `PATH_ACCESS`: answers the inode's whole mode and the denial (a positive errno, or 0).
#[allow(unsafe_code)]
pub fn path_access(
    via: Via<'_>,
    dirfd: i32,
    path: &CStr,
    flags: u32,
    resolve: u64,
    mode: u32,
) -> Result<(u32, u32), Errno> {
    let mut arg = PathAccess {
        dirfd,
        flags,
        path: path.as_ptr() as u64,
        resolve,
        mode,
        ..PathAccess::default()
    };
    // SAFETY: the request reads the NUL-terminated `path`, borrowed for the call.
    unsafe {
        raw(
            via,
            request::PATH_ACCESS,
            (&mut arg as *mut PathAccess).cast(),
        )
    }?;
    Ok((arg.kind, arg.denied))
}

/// `PATH_READLINK`: the link's target into `buf`; answers its byte count (no NUL). An empty
/// buffer answers `EINVAL`, as the switcher does.
#[allow(unsafe_code)]
pub fn path_readlink(
    via: Via<'_>,
    dirfd: i32,
    path: &CStr,
    resolve: u64,
    buf: &mut [u8],
) -> Result<usize, Errno> {
    let mut arg = PathReadlink {
        dirfd,
        size: u32::try_from(buf.len().min(i32::MAX as usize)).map_err(|_| Errno::EINVAL)?,
        path: path.as_ptr() as u64,
        resolve,
        buffer: buf.as_mut_ptr() as u64,
    };
    // SAFETY: the request reads `path` and writes at most `size` bytes at `buf`, at most its
    // length, both borrowed for the call.
    let r = unsafe {
        raw(
            via,
            request::PATH_READLINK,
            (&mut arg as *mut PathReadlink).cast(),
        )
    }?;
    usize::try_from(r).map_err(|_| Errno::EINVAL)
}

/// `PATH_LISTXATTR`: the names into `buf`; an empty buffer answers the count alone.
#[allow(unsafe_code)]
pub fn path_listxattr(
    via: Via<'_>,
    dirfd: i32,
    path: &CStr,
    flags: u32,
    resolve: u64,
    buf: &mut [u8],
) -> Result<usize, Errno> {
    let mut arg = PathListxattr {
        dirfd,
        flags,
        path: path.as_ptr() as u64,
        resolve,
        buffer: if buf.is_empty() {
            0
        } else {
            buf.as_mut_ptr() as u64
        },
        size: u32::try_from(buf.len()).map_err(|_| Errno::EINVAL)?,
        pad: 0,
    };
    // SAFETY: the request reads `path` and writes at most `size` bytes at `buf`, both borrowed
    // for the call.
    let r = unsafe {
        raw(
            via,
            request::PATH_LISTXATTR,
            (&mut arg as *mut PathListxattr).cast(),
        )
    }?;
    usize::try_from(r).map_err(|_| Errno::EINVAL)
}

/// The open of `OPEN_STATX`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenHow {
    pub flags: u64,
    pub mode: u64,
    pub resolve: u64,
}

/// `OPEN_STATX`: opens `path` from `dirfd` under `openat2`'s rules and fills `statx`; answers
/// the new descriptor.
#[allow(unsafe_code)]
pub fn open_statx(
    via: Via<'_>,
    dirfd: i32,
    path: &CStr,
    how: OpenHow,
    mask: u32,
    statx: &mut [u8; STATX_SIZE],
) -> Result<OwnedFd, Errno> {
    let mut arg = OpenStatx {
        dirfd,
        mask,
        path: path.as_ptr() as u64,
        flags: how.flags,
        mode: how.mode,
        resolve: how.resolve,
        statx: statx.as_mut_ptr() as u64,
    };
    // SAFETY: the request reads `path` and writes 256 bytes at `statx`, both borrowed for the
    // call.
    let r = unsafe {
        raw(
            via,
            request::OPEN_STATX,
            (&mut arg as *mut OpenStatx).cast(),
        )
    }?;
    owned(r)
}

/// `ATTACH`: makes the calling thread's two pages and records the sentry's text range.
pub fn attach(space: BorrowedFd<'_>, text_start: u64, text_end: u64) -> Result<(), Errno> {
    let mut arg = Attach {
        text_start,
        text_end,
        flags: 0,
    };
    plain(Via::Ioctl(space), request::ATTACH, &mut arg).map(drop)
}

/// `BIND`: names the space the calling thread's enters use.
pub fn bind(space: BorrowedFd<'_>) -> Result<(), Errno> {
    bare(space, request::BIND).map(drop)
}

/// `FUTEX_TABLE`: declares the space's waiter table after its first mapping.
pub fn futex_table(space: BorrowedFd<'_>) -> Result<(), Errno> {
    bare(space, request::FUTEX_TABLE).map(drop)
}

/// The enter through the calling thread's page: runs the application until its next system
/// call, fault, exception, signal or kick. Answers the raw `rax`: 0 with the exit in the page,
/// [`request::ENTER_CALL`], [`request::ENTER_FPU`], or `-errno`.
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
#[inline(always)]
pub fn enter_raw() -> i64 {
    let ret: i64;
    // SAFETY: the enter takes no argument and touches no memory of the sentry but the thread's
    // own page, which the kernel writes through its own mapping. It keeps every general register
    // but `rax`, `rcx` and `r11`, and of the vector state only the sentry's MXCSR and x87 control
    // word, so every caller-saved register and every vector register is declared clobbered. The
    // sentry's stack is not used.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") request::ENTER_SYSCALL as i64 => ret,
            clobber_abi("C"),
            options(nostack),
        );
    }
    ret
}

/// The switcher exists on x86_64 only.
#[cfg(not(target_arch = "x86_64"))]
#[inline(always)]
pub fn enter_raw() -> i64 {
    -i64::from(Errno::ENOSYS.0)
}

/// The enter as a `Result`: 0 with the exit in the page, [`request::ENTER_CALL`],
/// [`request::ENTER_FPU`], or an errno.
pub fn enter() -> Result<i64, Errno> {
    request::answer(enter_raw())
}

/// A shared mapping of a space descriptor: the thread's two pages, the waiter table or a page of
/// numbers. It covers at least one page, placed by the kernel at a page boundary. Its words are
/// read and written as atomics, so a value another thread or the kernel writes at once is a
/// value of a moment before, never undefined. The one exception is the plain copy of a range
/// of the calling thread's own page 1 that no other thread and no enter touches during the
/// copy ([`PageMapping::copy_private`], [`PageMapping::load_private`]).
#[derive(Debug)]
pub struct PageMapping {
    ptr: NonNull<u8>,
    len: usize,
}

// SAFETY: the mapping is plain shared memory owned by this value; every access goes through
// atomic word operations, which any thread may make, except the plain copies of a thread's own
// range, whose callers promise that no other thread touches it during the copy.
#[allow(unsafe_code)]
unsafe impl Send for PageMapping {}
// SAFETY: as above: shared access is atomic, and a plain copy is of a range no other thread
// touches while it runs.
#[allow(unsafe_code)]
unsafe impl Sync for PageMapping {}

impl PageMapping {
    #[allow(unsafe_code)]
    fn map(space: BorrowedFd<'_>, offset: u64, len: usize) -> Result<PageMapping, Errno> {
        // Every mapping holds at least one whole page: `head_words` rests on it.
        if len < PAGE_SIZE {
            return Err(Errno::EINVAL);
        }
        let offset = libc::off_t::try_from(offset).map_err(|_| Errno::EINVAL)?;
        // SAFETY: a new shared mapping at an address the kernel chooses; it aliases no memory of
        // the sentry, and this value owns it until its drop.
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                space.as_raw_fd(),
                offset,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(last_errno());
        }
        NonNull::new(ptr.cast::<u8>())
            .map(|ptr| PageMapping { ptr, len })
            .ok_or(Errno::ENOMEM)
    }

    /// The calling thread's two pages (8 KiB at offset 0), after its `ATTACH`.
    pub fn thread_pages(space: BorrowedFd<'_>) -> Result<PageMapping, Errno> {
        PageMapping::map(space, request::THREAD_PAGES_OFFSET, THREAD_PAGES_SIZE)
    }

    /// The space's waiter table.
    pub fn waiter_table(space: BorrowedFd<'_>) -> Result<PageMapping, Errno> {
        PageMapping::map(space, WAITER_TABLE_OFFSET, PAGE_SIZE)
    }

    /// Page `k` of the space's numbers.
    pub fn numbers_page(space: BorrowedFd<'_>, k: usize) -> Result<PageMapping, Errno> {
        PageMapping::map(space, page_offset(k), PAGE_SIZE)
    }

    /// The mapping's length in bytes.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the mapping is empty (never, once made).
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The mapping's first byte, for the platform's own word stores.
    pub fn as_ptr(&self) -> NonNull<u8> {
        self.ptr
    }

    /// The 32-bit word at `offset`, or `None` past the end or off its alignment.
    #[allow(unsafe_code)]
    pub fn word32(&self, offset: usize) -> Option<&AtomicU32> {
        if !offset.is_multiple_of(4) || offset.checked_add(4)? > self.len {
            return None;
        }
        // SAFETY: the word lies inside the mapping, which lives as long as `self`, and is
        // aligned; the mapping's memory is only ever accessed atomically.
        Some(unsafe { AtomicU32::from_ptr(self.ptr.as_ptr().add(offset).cast()) })
    }

    /// The 64-bit word at `offset`, or `None` past the end or off its alignment.
    #[allow(unsafe_code)]
    pub fn word64(&self, offset: usize) -> Option<&AtomicU64> {
        if !offset.is_multiple_of(8) || offset.checked_add(8)? > self.len {
            return None;
        }
        // SAFETY: as for `word32`, with an 8-aligned word.
        Some(unsafe { AtomicU64::from_ptr(self.ptr.as_ptr().add(offset).cast()) })
    }

    /// `N` 64-bit words from `offset`, checked once: `None` past the end or off a word.
    #[allow(unsafe_code)]
    #[inline]
    pub fn words64<const N: usize>(&self, offset: usize) -> Option<&[AtomicU64; N]> {
        let bytes = N.checked_mul(8)?;
        if !offset.is_multiple_of(8) || offset.checked_add(bytes)? > self.len {
            return None;
        }
        // SAFETY: the words lie inside the mapping, which lives as long as `self`, and are
        // 8-aligned (the mapping starts on a page); the memory is accessed atomically only.
        Some(unsafe { &*self.ptr.as_ptr().add(offset).cast::<[AtomicU64; N]>() })
    }

    /// The first `N` 64-bit words, with no check at run time: every mapping holds at least a
    /// page (`map` refuses less), and `N` words fit in a page, which the build asserts.
    #[allow(unsafe_code)]
    #[inline(always)]
    pub fn head_words<const N: usize>(&self) -> &[AtomicU64; N] {
        const { assert!(N * 8 <= PAGE_SIZE) };
        // SAFETY: the mapping holds at least `PAGE_SIZE` bytes from a page boundary, so the `N`
        // words lie inside it and are aligned; the memory is accessed atomically only.
        unsafe { &*self.ptr.as_ptr().cast::<[AtomicU64; N]>() }
    }

    /// The 32-bit word at the fixed `OFFSET` of the first page, with no check at run time.
    #[allow(unsafe_code)]
    #[inline(always)]
    pub fn head_word32<const OFFSET: usize>(&self) -> &AtomicU32 {
        const { assert!(OFFSET.is_multiple_of(4) && OFFSET + 4 <= PAGE_SIZE) };
        // SAFETY: as for `head_words`: the word lies in the first page and is aligned.
        unsafe { AtomicU32::from_ptr(self.ptr.as_ptr().add(OFFSET).cast()) }
    }

    /// Whether whole words from the 8-aligned `offset` covering `len` bytes lie inside.
    fn holds_words(&self, offset: usize, len: usize) -> bool {
        offset.is_multiple_of(8)
            && len
                .div_ceil(8)
                .checked_mul(8)
                .and_then(|n| offset.checked_add(n))
                .is_some_and(|end| end <= self.len)
    }

    /// Stores `bytes` from the 8-aligned `offset` by whole words with relaxed stores, the last
    /// partial word padded with zeros. `false`, with nothing stored, past the end or off a word.
    #[allow(unsafe_code)]
    pub fn store_bytes(&self, offset: usize, bytes: &[u8]) -> bool {
        if !self.holds_words(offset, bytes.len()) {
            return false;
        }
        let (words, rest) = bytes.as_chunks::<8>();
        let mut at = offset;
        for word in words {
            // SAFETY: `holds_words` proved the word inside the mapping and aligned.
            unsafe { AtomicU64::from_ptr(self.ptr.as_ptr().add(at).cast()) }
                .store(u64::from_le_bytes(*word), Ordering::Relaxed);
            at += 8;
        }
        if !rest.is_empty() {
            let mut last = [0u8; 8];
            last[..rest.len()].copy_from_slice(rest);
            // SAFETY: as above: the padded last word is inside.
            unsafe { AtomicU64::from_ptr(self.ptr.as_ptr().add(at).cast()) }
                .store(u64::from_le_bytes(last), Ordering::Relaxed);
        }
        true
    }

    /// Fills `buf` from the 8-aligned `offset` by whole words with relaxed loads, the last word
    /// cut. `false`, with `buf` untouched, past the end or off a word.
    #[allow(unsafe_code)]
    pub fn load_bytes(&self, offset: usize, buf: &mut [u8]) -> bool {
        if !self.holds_words(offset, buf.len()) {
            return false;
        }
        let mut at = offset;
        for chunk in buf.chunks_mut(8) {
            // SAFETY: `holds_words` proved the word inside the mapping and aligned.
            let word = unsafe { AtomicU64::from_ptr(self.ptr.as_ptr().add(at).cast()) }
                .load(Ordering::Relaxed)
                .to_le_bytes();
            chunk.copy_from_slice(&word[..chunk.len()]);
            at += 8;
        }
        true
    }

    /// Appends `len` bytes from the 8-aligned `offset` to `out` by whole words, checked once.
    /// `false`, with `out` untouched, past the end or off a word.
    #[allow(unsafe_code)]
    pub fn append_bytes(&self, offset: usize, len: usize, out: &mut Vec<u8>) -> bool {
        if !self.holds_words(offset, len) {
            return false;
        }
        let start = out.len();
        let words = len.div_ceil(8);
        out.reserve(words * 8);
        for k in 0..words {
            // SAFETY: `holds_words` proved every word inside the mapping and aligned.
            let word = unsafe { AtomicU64::from_ptr(self.ptr.as_ptr().add(offset + 8 * k).cast()) }
                .load(Ordering::Relaxed);
            out.extend_from_slice(&word.to_le_bytes());
        }
        out.truncate(start + len);
        true
    }

    /// Copies `bytes` to `offset` with one plain copy. `false`, with nothing copied, past the
    /// end.
    ///
    /// # Safety
    ///
    /// No other thread, and no enter, reads or writes the range during the call.
    #[allow(unsafe_code)]
    #[inline]
    pub unsafe fn copy_private(&self, offset: usize, bytes: &[u8]) -> bool {
        if offset
            .checked_add(bytes.len())
            .is_none_or(|end| end > self.len)
        {
            return false;
        }
        // SAFETY: the range lies inside the mapping, and the caller promises that nothing else
        // touches it during the copy; `bytes` is the sentry's own memory, not the mapping.
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                self.ptr.as_ptr().add(offset),
                bytes.len(),
            );
        }
        true
    }

    /// Fills `buf` from `offset` with one plain copy. `false`, with `buf` untouched, past the
    /// end.
    ///
    /// # Safety
    ///
    /// No other thread, and no enter, writes the range during the call.
    #[allow(unsafe_code)]
    #[inline]
    pub unsafe fn load_private(&self, offset: usize, buf: &mut [u8]) -> bool {
        if offset
            .checked_add(buf.len())
            .is_none_or(|end| end > self.len)
        {
            return false;
        }
        // SAFETY: the range lies inside the mapping, and the caller promises that nothing
        // writes it during the copy; `buf` is the sentry's own memory.
        unsafe {
            std::ptr::copy_nonoverlapping(
                self.ptr.as_ptr().add(offset),
                buf.as_mut_ptr(),
                buf.len(),
            );
        }
        true
    }
}

impl Drop for PageMapping {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the mapping was made by `map` with this length, and no reference into it
        // outlives `self`.
        unsafe {
            libc::munmap(self.ptr.as_ptr().cast(), self.len);
        }
    }
}
