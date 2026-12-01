//! A `userfaultfd` descriptor and its safe calls.

use std::fs::OpenOptions;
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::Arc;

use tokio::io::Interest;
use tokio::io::unix::AsyncFd;

use crate::abi::{
    UFFD_API, UFFD_MSG_LEN, UFFDIO_API, UFFDIO_COPY, UFFDIO_REGISTER, UFFDIO_UNREGISTER,
    UFFDIO_WAKE, UFFDIO_ZEROPAGE, USERFAULTFD_IOC_NEW, UffdMsg, UffdioApi, UffdioCopy, UffdioRange,
    UffdioRegister, UffdioZeropage,
};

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

/// A `userfaultfd` descriptor: made here, or received from the process whose address space it
/// serves.
#[derive(Debug)]
pub struct Userfaultfd {
    fd: OwnedFd,
}

impl Userfaultfd {
    /// Takes a descriptor received from another process (or made by [`Userfaultfd::open`]).
    pub fn from_fd(fd: OwnedFd) -> Self {
        Userfaultfd { fd }
    }

    /// Makes a descriptor for this process, with `O_CLOEXEC | O_NONBLOCK` and `flags` (for
    /// example [`crate::UFFD_USER_MODE_ONLY`]): through `/dev/userfaultfd` where it opens, else
    /// through the system call.
    #[allow(unsafe_code)]
    pub fn open(flags: i32) -> io::Result<Self> {
        let all = libc::O_CLOEXEC | libc::O_NONBLOCK | flags;
        if let Ok(device) = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_CLOEXEC)
            .open("/dev/userfaultfd")
        {
            // SAFETY: `device` is open for the call; USERFAULTFD_IOC_NEW takes its flags by
            // value and returns a new descriptor or -1.
            let raw =
                unsafe { libc::ioctl(device.as_raw_fd(), USERFAULTFD_IOC_NEW as libc::Ioctl, all) };
            if raw >= 0 {
                // SAFETY: the ioctl returned a new descriptor that nothing else owns.
                let fd = unsafe { OwnedFd::from_raw_fd(raw) };
                return Ok(Userfaultfd { fd });
            }
        }
        // SAFETY: the system call takes its flags by value and returns a new descriptor or -1.
        let raw = unsafe { libc::syscall(libc::SYS_userfaultfd, all) };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        let raw = RawFd::try_from(raw).map_err(|_| io::Error::other("a descriptor past i32"))?;
        // SAFETY: the system call returned a new descriptor that nothing else owns.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        Ok(Userfaultfd { fd })
    }

    /// The API handshake, once per descriptor: asks for `features` and answers what the kernel
    /// offers (with no features asked, every feature it has).
    pub fn api(&self, features: u64) -> io::Result<UffdioApi> {
        let mut api = UffdioApi {
            api: UFFD_API,
            features,
            ioctls: 0,
        };
        self.ioctl(UFFDIO_API, &raw mut api)?;
        Ok(api)
    }

    /// Registers `[start, start + len)` of the served address space in `mode`
    /// (`UFFDIO_REGISTER_MODE_*`); answers the range ioctls the registration offers.
    pub fn register(&self, start: u64, len: u64, mode: u64) -> io::Result<u64> {
        let mut register = UffdioRegister {
            range: UffdioRange { start, len },
            mode,
            ioctls: 0,
        };
        self.ioctl(UFFDIO_REGISTER, &raw mut register)?;
        Ok(register.ioctls)
    }

    /// Unregisters `[start, start + len)`.
    pub fn unregister(&self, start: u64, len: u64) -> io::Result<()> {
        let mut range = UffdioRange { start, len };
        self.ioctl(UFFDIO_UNREGISTER, &raw mut range)
    }

    /// Wakes the threads faulting in `[start, start + len)`.
    pub fn wake(&self, start: u64, len: u64) -> io::Result<()> {
        let mut range = UffdioRange { start, len };
        self.ioctl(UFFDIO_WAKE, &raw mut range)
    }

    /// Installs `src` at `dst` of the served address space (`UFFDIO_COPY` with `mode`).
    ///
    /// The kernel copies from `src`, which the borrow keeps valid for the call, and installs only
    /// pages that are missing in a registered range: no page any thread has read changes.
    pub fn copy(&self, dst: u64, src: &[u8], mode: u64) -> Install {
        let mut copy = UffdioCopy {
            dst,
            src: src.as_ptr() as u64,
            len: src.len() as u64,
            mode,
            copy: 0,
        };
        let result = self.ioctl(UFFDIO_COPY, &raw mut copy);
        outcome(result, copy.copy)
    }

    /// Installs zero pages over `[start, start + len)` (`UFFDIO_ZEROPAGE` with `mode`).
    pub fn zeropage(&self, start: u64, len: u64, mode: u64) -> Install {
        let mut zero = UffdioZeropage {
            range: UffdioRange { start, len },
            mode,
            zeropage: 0,
        };
        let result = self.ioctl(UFFDIO_ZEROPAGE, &raw mut zero);
        outcome(result, zero.zeropage)
    }

    /// Reads up to `max` messages into `out` without blocking where the descriptor is
    /// non-blocking. `Ok(0)` is a read of no message; `WouldBlock` is an empty queue.
    pub fn read_events(&self, out: &mut Vec<UffdMsg>, max: usize) -> io::Result<usize> {
        let mut buf = vec![0u8; max.max(1) * UFFD_MSG_LEN];
        let n = loop {
            match rustix::io::read(&self.fd, &mut buf) {
                Err(rustix::io::Errno::INTR) => continue,
                Err(e) => return Err(io::Error::from(e)),
                Ok(n) => break n,
            }
        };
        let before = out.len();
        out.extend(
            buf.get(..n)
                .unwrap_or_default()
                .chunks_exact(UFFD_MSG_LEN)
                .filter_map(UffdMsg::decode),
        );
        Ok(out.len() - before)
    }

    /// Makes the descriptor non-blocking, whatever flags its maker set.
    pub fn set_nonblocking(&self) -> io::Result<()> {
        let flags = rustix::fs::fcntl_getfl(&self.fd)?;
        rustix::fs::fcntl_setfl(&self.fd, flags | rustix::fs::OFlags::NONBLOCK)?;
        Ok(())
    }

    #[allow(unsafe_code)]
    fn ioctl<T>(&self, request: u32, arg: *mut T) -> io::Result<()> {
        // SAFETY: every caller passes a pointer to a live `#[repr(C)]` structure of the size the
        // request encodes, which outlives the call; the kernel reads and writes only that
        // structure (and, for a copy, reads the source the structure names, which the caller
        // borrows for the call).
        let r = unsafe { libc::ioctl(self.fd.as_raw_fd(), request as libc::Ioctl, arg) };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

fn outcome(result: io::Result<()>, written: i64) -> Install {
    let done = u64::try_from(written).unwrap_or(0);
    match result {
        Ok(()) => Install { done, errno: None },
        Err(e) => Install {
            done,
            errno: e.raw_os_error().or(Some(libc::EIO)),
        },
    }
}

/// A descriptor shared between its fault loop and its fault tasks, as the runtime's reactor
/// holds it.
#[derive(Clone, Debug)]
pub struct SharedUserfaultfd(Arc<Userfaultfd>);

impl SharedUserfaultfd {
    /// The descriptor.
    pub fn get(&self) -> &Arc<Userfaultfd> {
        &self.0
    }
}

impl AsRawFd for SharedUserfaultfd {
    fn as_raw_fd(&self) -> RawFd {
        self.0.as_raw_fd()
    }
}

/// Registers `uffd` with the current runtime's reactor for readability. Must run inside a
/// runtime.
#[allow(unsafe_code)]
pub fn register_readable(uffd: &Arc<Userfaultfd>) -> io::Result<AsyncFd<SharedUserfaultfd>> {
    let shared = SharedUserfaultfd(Arc::clone(uffd));
    // SAFETY: the registration holds an `Arc` of the descriptor, which owns it: the descriptor
    // stays open and names the same file for as long as the `AsyncFd` lives, and `as_raw_fd`
    // always answers that one number.
    unsafe { AsyncFd::register_with_interest(shared, Interest::READABLE) }
        .map_err(|e| e.into_parts().1)
}

impl AsFd for Userfaultfd {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

impl AsRawFd for Userfaultfd {
    fn as_raw_fd(&self) -> RawFd {
        self.fd.as_raw_fd()
    }
}

#[cfg(test)]
#[path = "uffd.test.rs"]
mod tests;
