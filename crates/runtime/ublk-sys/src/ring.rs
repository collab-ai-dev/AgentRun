//! The `io_uring` submissions of ublk commands: one control ring of 128-byte submissions on the
//! control device, and I/O rings whose 64-byte submissions fetch and commit tags on the
//! character devices.
//!
//! Neither ring lends the kernel memory it may free: a control command's buffer is held until
//! its completion is reaped (and kept for the rest of the process where the ring is dropped
//! first), and an I/O command carries no buffer at all (data moves by user copy).

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::Arc;

use io_uring::{IoUring, cqueue, opcode, squeue, types};

use crate::abi::{
    ControlCompletion, IoCompletion, UBLK_CONTROL_PATH, UBLK_U_IO_COMMIT_AND_FETCH_REQ,
    UBLK_U_IO_FETCH_REQ, UblkControlCommand, UblkIoCommand,
};

struct Pending {
    token: u64,
    buffer: Option<Vec<u8>>,
    // A polled descriptor, kept open until its poll completes.
    _hold: Option<Arc<OwnedFd>>,
}

/// The process's one control ring over `/dev/ublk-control`.
///
/// Each command is forced onto the ring's io-wq workers (`IOSQE_ASYNC`): a driver that would
/// answer `EAGAIN` to a command handed over without leave to block runs it there instead.
pub struct ControlRing {
    ring: IoUring<squeue::Entry128, cqueue::Entry>,
    control: File,
    pending: HashMap<u64, Pending>,
    next: u64,
}

impl std::fmt::Debug for ControlRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ControlRing")
            .field("control", &self.control.as_raw_fd())
            .field("in_flight", &self.pending.len())
            .finish()
    }
}

impl ControlRing {
    /// Opens the control device and a ring of `entries` submissions. `max_workers`, where
    /// given, bounds the ring's io-wq workers (both kinds), once, before the first command.
    pub fn open(entries: u32, max_workers: Option<u32>) -> io::Result<Self> {
        let control = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_CLOEXEC)
            .open(UBLK_CONTROL_PATH)?;
        let ring = IoUring::<squeue::Entry128, cqueue::Entry>::builder().build(entries)?;
        if let Some(max) = max_workers {
            ring.submitter()
                .register_iowq_max_workers(&mut [max, max])?;
        }
        Ok(ControlRing {
            ring,
            control,
            pending: HashMap::new(),
            next: 0,
        })
    }

    /// Whether the ring takes one more entry before it is submitted.
    pub fn has_room(&mut self) -> bool {
        !self.ring.submission().is_full()
    }

    /// Queues command `op` (`UBLK_U_CMD_*`) with `buffer` as its in or out buffer (its address
    /// and length replace the command's), answered later under `token`. The buffer is at most
    /// 65,535 bytes.
    #[allow(unsafe_code)]
    pub fn push(
        &mut self,
        op: u32,
        mut cmd: UblkControlCommand,
        mut buffer: Option<Vec<u8>>,
        token: u64,
    ) -> io::Result<()> {
        if let Some(buf) = buffer.as_mut() {
            cmd.len = u16::try_from(buf.len()).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidInput, "a control buffer above 64 KiB")
            })?;
            cmd.addr = buf.as_mut_ptr() as u64;
        } else {
            cmd.len = 0;
            cmd.addr = 0;
        }
        let id = self.next;
        self.next = self.next.wrapping_add(1);
        let entry = opcode::UringCmd80::new(types::Fd(self.control.as_raw_fd()), op)
            .cmd(cmd.sqe_bytes())
            .build()
            .flags(squeue::Flags::ASYNC)
            .user_data(id);
        // The buffer moves into the pending table before the kernel can see its address; a
        // `Vec`'s heap block does not move with the `Vec`.
        self.pending.insert(
            id,
            Pending {
                token,
                buffer,
                _hold: None,
            },
        );
        // SAFETY: the entry names the control device, which `self` holds open, and at most the
        // buffer now held in `self.pending` under the entry's user data: it stays allocated
        // until the completion is reaped, or for the rest of the process if the ring is dropped
        // first (see `Drop`).
        let pushed = unsafe { self.ring.submission().push(&entry) };
        if pushed.is_err() {
            self.pending.remove(&id);
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "the control ring is full",
            ));
        }
        Ok(())
    }

    /// Queues a one-shot poll for readability of `fd` (the control thread's wake descriptor),
    /// answered under `token`.
    #[allow(unsafe_code)]
    pub fn push_poll(&mut self, fd: &Arc<OwnedFd>, token: u64) -> io::Result<()> {
        let id = self.next;
        self.next = self.next.wrapping_add(1);
        let entry: squeue::Entry128 =
            opcode::PollAdd::new(types::Fd(fd.as_raw_fd()), libc::POLLIN as u32)
                .build()
                .user_data(id)
                .into();
        self.pending.insert(
            id,
            Pending {
                token,
                buffer: None,
                _hold: Some(Arc::clone(fd)),
            },
        );
        // SAFETY: the entry references no memory and names `fd`, which the pending table keeps
        // open until the poll completes.
        if unsafe { self.ring.submission().push(&entry) }.is_err() {
            self.pending.remove(&id);
            return Err(full());
        }
        Ok(())
    }

    /// Submits what is queued and waits for at least `want` completions.
    pub fn submit_and_wait(&mut self, want: usize) -> io::Result<usize> {
        loop {
            match self.ring.submit_and_wait(want) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                other => return other,
            }
        }
    }

    /// The next completion, if one is ready.
    pub fn reap(&mut self) -> Option<ControlCompletion> {
        let cqe = self.ring.completion().next()?;
        let pending = self.pending.remove(&cqe.user_data());
        Some(match pending {
            Some(p) => ControlCompletion {
                token: p.token,
                result: cqe.result(),
                buffer: p.buffer,
            },
            None => ControlCompletion {
                token: u64::MAX,
                result: cqe.result(),
                buffer: None,
            },
        })
    }

    /// The commands handed to the kernel and not reaped.
    pub fn in_flight(&self) -> usize {
        self.pending.len()
    }
}

impl Drop for ControlRing {
    fn drop(&mut self) {
        // A command the kernel still runs may write its buffer after the ring closes: those
        // buffers are kept for the rest of the process.
        for (_, pending) in self.pending.drain() {
            std::mem::forget(pending.buffer);
        }
    }
}

/// An I/O ring of a ring thread: it fetches and commits the tags of any number of queues, each
/// on its device's character device, and polls the thread's wake descriptor.
///
/// Only `FETCH_REQ` and `COMMIT_AND_FETCH_REQ` with no buffer address are accepted: request data
/// moves by user copy, so no submission lends the kernel memory.
pub struct IoRing {
    ring: IoUring<squeue::Entry, cqueue::Entry>,
    holds: Vec<Arc<OwnedFd>>,
    /// What was queued is forgotten, and nothing enters the ring again.
    is_given_up: bool,
}

impl std::fmt::Debug for IoRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IoRing")
            .field("ring", &self.ring.as_raw_fd())
            .finish()
    }
}

impl IoRing {
    /// A ring of `entries` submissions and `completions` completions.
    pub fn new(entries: u32, completions: u32) -> io::Result<Self> {
        let ring = IoUring::builder()
            .setup_cqsize(completions)
            .build(entries)?;
        Ok(IoRing {
            ring,
            holds: Vec::new(),
            is_given_up: false,
        })
    }

    /// Queues a fetch or a commit-and-fetch (`op`) of `cmd`'s tag on `device`, the queue's
    /// character device, answered under `user_data`.
    #[allow(unsafe_code)]
    pub fn push_command(
        &mut self,
        device: &Arc<OwnedFd>,
        op: u32,
        cmd: &UblkIoCommand,
        user_data: u64,
    ) -> io::Result<()> {
        if op != UBLK_U_IO_FETCH_REQ && op != UBLK_U_IO_COMMIT_AND_FETCH_REQ {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "an I/O ring carries only fetches and commits",
            ));
        }
        if cmd.addr != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "an I/O command names no buffer: data moves by user copy",
            ));
        }
        let entry = opcode::UringCmd16::new(types::Fd(device.as_raw_fd()), op)
            .cmd(cmd.encode())
            .build()
            .user_data(user_data);
        // SAFETY: the entry references no memory (its address is zero) and names `device`,
        // whose descriptor `self.holds` keeps open until the entry is submitted.
        unsafe { self.ring.submission().push(&entry) }.map_err(|_| full())?;
        self.holds.push(Arc::clone(device));
        Ok(())
    }

    /// Queues a one-shot poll for readability of `fd` (a wake descriptor), answered under
    /// `user_data`.
    #[allow(unsafe_code)]
    pub fn push_poll(&mut self, fd: &Arc<OwnedFd>, user_data: u64) -> io::Result<()> {
        let entry = opcode::PollAdd::new(types::Fd(fd.as_raw_fd()), libc::POLLIN as u32)
            .build()
            .user_data(user_data);
        // SAFETY: the entry references no memory and names `fd`, which `self.holds` keeps open
        // until the entry is submitted.
        unsafe { self.ring.submission().push(&entry) }.map_err(|_| full())?;
        self.holds.push(Arc::clone(fd));
        Ok(())
    }

    /// The submissions that fit before the ring is full.
    pub fn room(&mut self) -> usize {
        let sq = self.ring.submission();
        sq.capacity() - sq.len()
    }

    /// The submissions that the kernel has yet to take.
    pub fn queued(&mut self) -> usize {
        self.ring.submission().len()
    }

    /// Submits what is queued and waits for at least `want` completions.
    pub fn submit_and_wait(&mut self, want: usize) -> io::Result<usize> {
        if self.is_given_up {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "the ring was given up",
            ));
        }
        let submitted = loop {
            match self.ring.submit_and_wait(want) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                other => break other,
            }
        };
        if submitted.is_ok() && self.queued() == 0 {
            // The kernel holds each submitted request's file now. Short of memory it takes a
            // part of them, and the rest still names its files by their numbers.
            self.holds.clear();
        }
        submitted
    }

    /// Gives the ring up: what it has queued never reaches the kernel, and its files are held
    /// open no longer. What the kernel holds of the ring stays until the ring closes.
    pub fn forget_queued(&mut self) {
        self.is_given_up = true;
        self.holds.clear();
    }

    /// Moves every ready completion into `out`.
    pub fn reap(&mut self, out: &mut Vec<IoCompletion>) {
        out.extend(self.ring.completion().map(|cqe| IoCompletion {
            user_data: cqe.user_data(),
            result: cqe.result(),
        }));
    }

    /// Whether completions wait in the kernel because the ring had no room for them.
    pub fn has_overflowed(&mut self) -> bool {
        self.ring.submission().cq_overflow()
    }
}

fn full() -> io::Error {
    io::Error::new(io::ErrorKind::WouldBlock, "the ring is full")
}

#[cfg(test)]
#[path = "ring.test.rs"]
mod tests;
