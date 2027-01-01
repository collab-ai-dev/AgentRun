//! The sentry's end of its maker's channel (to its broker, or to the launcher's factory) and of
//! each helper's. The maker's lock covers a whole exchange (a `MAKE` up to its answer, before the
//! helper's ready wait; a whole tmpfs or mount exchange).
//!
//! An answer is waited for as long as the peer lives: a guest whose vCPUs the host took away for a
//! while makes every process of it late, and none of them broken. A wait that passes 10 s is
//! logged. Only a peer that ended, or that answered what no answer is, leaves the maker gone for
//! good, and every later request answers `ENOMEM`.

use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};

use agentrun_sentry_kernel::log::{Level, Limit, LogSink, Value};
use agentrun_sentry_kernel::platform::{Errno, POLLIN, PollEntry, SysResult};
use parking_lot::Mutex;

use super::broker::{receive, send};
use super::sys::{self, args, call};
use crate::maker::{
    LATE_ANSWER_NS, MAKE, MountRequest, Outcome, TmpfsOp, TmpfsRequest, outcome, socket_request,
};

/// `POLLOUT`.
const POLLOUT: i16 = 4;
/// How often a full broker is asked again for a namespace, 10 ms apart: the helper of a namespace
/// that was just dropped ends a moment after it.
const FULL_TRIES: u32 = 10;
/// The wait between two of them.
const FULL_WAIT_NS: u64 = 10_000_000;

/// The maker as the sentry holds it.
#[derive(Debug)]
pub struct Maker {
    /// The channel; `None` once the maker is gone.
    channel: Mutex<Option<OwnedFd>>,
    /// The sentry's mount namespace, which every tmpfs and mount request carries; none without
    /// the confinement.
    mount_ns: Option<OwnedFd>,
}

impl Maker {
    pub fn new(channel: Option<OwnedFd>, mount_ns: Option<OwnedFd>) -> Maker {
        Maker {
            channel: Mutex::new(channel),
            mount_ns,
        }
    }

    /// Waits for the word of the sentry's own broker that it is confined and serves. The broker's
    /// errno where a step of its confinement failed, `ENOMEM` where it ended without a word.
    pub fn ready(&self) -> SysResult<()> {
        let channel = self.channel.lock();
        let ch = channel.as_ref().ok_or(Errno::ENOMEM)?;
        match answer(ch.as_fd(), false) {
            (Outcome::Done, _) => Ok(()),
            (Outcome::Refused(e), _) => Err(Errno(e)),
            (Outcome::Broken, _) => Err(Errno::ENOMEM),
        }
    }

    /// `MAKE`: a network namespace's helper, once it said it is ready. `ENOMEM` when the maker
    /// is gone or its answer broke; the maker's or the helper's errno where either refused. A
    /// maker with no place for a helper is asked again for 100 ms.
    pub fn make_netns(&self) -> SysResult<OwnedFd> {
        let mut tries = 1;
        loop {
            match self.make_one_netns() {
                Err(e) if e == Errno::ENOSPC && tries < FULL_TRIES => {
                    tries += 1;
                    pause(FULL_WAIT_NS);
                }
                made => return made,
            }
        }
    }

    fn make_one_netns(&self) -> SysResult<OwnedFd> {
        let helper = {
            let mut channel = self.channel.lock();
            let ch = channel.as_ref().ok_or(Errno::ENOMEM)?;
            let (o, fd) = exchange(ch.as_fd(), &MAKE, &[], true);
            match (o, fd) {
                (Outcome::Done, Some(fd)) => fd,
                (Outcome::Refused(e), _) => return Err(Errno(e)),
                _ => {
                    *channel = None;
                    return Err(Errno::ENOMEM);
                }
            }
        };
        match answer(helper.as_fd(), false) {
            (Outcome::Done, _) => Ok(helper),
            (Outcome::Refused(e), _) => Err(Errno(e)),
            (Outcome::Broken, _) => Err(Errno::ENOMEM),
        }
    }

    /// Whether the sentry has a mount namespace of its own: its mount and tmpfs requests can be
    /// served.
    pub fn confined(&self) -> bool {
        self.mount_ns.is_some()
    }

    /// A tmpfs request: the mount's root for a mount, nothing for an unmount or a reconfigure.
    pub fn tmpfs(&self, r: &TmpfsRequest) -> SysResult<Option<OwnedFd>> {
        let msg = r.encode().ok_or(Errno::EINVAL)?;
        let ns = self.mount_ns.as_ref().ok_or(Errno::ENODEV)?;
        self.request(&msg, &[ns.as_fd()], r.op == TmpfsOp::Mount)
    }

    /// A mount request with its descriptors after the mount namespace (the source's place and the
    /// mount point of a copy, the mount's root of a change): the copy's root for a copy.
    pub fn mount(&self, r: &MountRequest, fds: &[BorrowedFd<'_>]) -> SysResult<Option<OwnedFd>> {
        let msg = r.encode().ok_or(Errno::EINVAL)?;
        if fds.len() + 1 != r.descriptors() {
            return Err(Errno::EINVAL);
        }
        let ns = self.mount_ns.as_ref().ok_or(Errno::ENODEV)?;
        let mut all = vec![ns.as_fd()];
        all.extend_from_slice(fds);
        self.request(&msg, &all, r.copy)
    }

    fn request(
        &self,
        msg: &[u8],
        fds: &[BorrowedFd<'_>],
        fd_due: bool,
    ) -> SysResult<Option<OwnedFd>> {
        let mut channel = self.channel.lock();
        let ch = channel.as_ref().ok_or(Errno::ENOMEM)?;
        match exchange(ch.as_fd(), msg, fds, fd_due) {
            (Outcome::Done, fd) => Ok(fd),
            (Outcome::Refused(e), _) => Err(Errno(e)),
            (Outcome::Broken, _) => {
                *channel = None;
                Err(Errno::ENOMEM)
            }
        }
    }
}

/// A socket of a made namespace from its helper; a helper that ended or broke answers `ENETDOWN`,
/// a refusal the helper's errno.
pub fn helper_socket(channel: i32, family: i32, ty: i32, protocol: i32) -> SysResult<OwnedFd> {
    #[allow(unsafe_code)]
    // SAFETY: the kernel's namespace record holds the channel open for this call.
    let ch = unsafe { BorrowedFd::borrow_raw(channel) };
    match exchange(ch, &socket_request(family, ty, protocol), &[], true) {
        (Outcome::Done, Some(fd)) => Ok(fd),
        (Outcome::Refused(e), _) => Err(Errno(e)),
        _ => Err(Errno::ENETDOWN),
    }
}

/// One exchange: the message and its descriptors, then a 4-byte status with a descriptor beside
/// it where `fd_due`.
fn exchange(
    ch: BorrowedFd<'_>,
    msg: &[u8],
    fds: &[BorrowedFd<'_>],
    fd_due: bool,
) -> (Outcome, Option<OwnedFd>) {
    if wait(ch, POLLOUT).and_then(|()| send(ch, msg, fds)).is_err() {
        return (Outcome::Broken, None);
    }
    answer(ch, fd_due)
}

/// The next answer of a channel. One whose descriptor found no number in the sentry's table is a
/// refusal of this call and leaves the channel as it is.
fn answer(ch: BorrowedFd<'_>, fd_due: bool) -> (Outcome, Option<OwnedFd>) {
    let mut buf = [0u8; 16];
    match wait(ch, POLLIN).and_then(|()| receive(ch, &mut buf)) {
        Ok((n, fds)) => {
            let o = outcome(Some(&buf[..n]), !fds.is_empty(), fd_due);
            (o, fds.into_iter().next())
        }
        Err(e) if e == Errno::EMFILE => (Outcome::Refused(e.0), None),
        Err(_) => (Outcome::Broken, None),
    }
}

/// Waits for `events` on a channel while its peer lives; `EPIPE` for a hang-up with nothing to
/// read. A wait that passes 10 s is logged once.
fn wait(fd: BorrowedFd<'_>, events: i16) -> SysResult<()> {
    let mut set = [PollEntry {
        fd: fd.as_raw_fd(),
        events,
        revents: 0,
    }];
    let mut late = false;
    loop {
        match poll(&mut set, (!late).then_some(LATE_ANSWER_NS)) {
            Ok(0) => {
                late = true;
                if let Some(log) = super::start::log() {
                    let waited = Value::Uint(LATE_ANSWER_NS / 1_000_000_000);
                    let fields = [("waited_s", waited)];
                    log.record(Level::Warn, Limit::Control, "maker is late", &fields);
                }
            }
            Ok(_) if set[0].revents & events != 0 => return Ok(()),
            Ok(_) => return Err(Errno::EPIPE),
            Err(e) if e == Errno::EINTR => {}
            Err(e) => return Err(e),
        }
    }
}

/// Lets `ns` nanoseconds pass.
fn pause(ns: u64) {
    let _ = poll(&mut [], Some(ns));
}

/// `ppoll` with no signal mask, without an end where `timeout` is none.
#[allow(unsafe_code)]
fn poll(set: &mut [PollEntry], timeout: Option<u64>) -> SysResult<u64> {
    let ts = timeout.map(sys::timespec);
    // SAFETY: each entry is laid out as `struct pollfd`, and the timeout is a `timespec` on this
    // stack; both are borrowed for the call.
    unsafe {
        call(
            libc::SYS_ppoll,
            args(&[
                set.as_mut_ptr() as u64,
                set.len() as u64,
                ts.as_ref()
                    .map_or(0, |ts| ts as *const libc::timespec as u64),
                0,
                8,
            ]),
        )
    }
}

#[cfg(test)]
#[path = "channel.test.rs"]
mod tests;
