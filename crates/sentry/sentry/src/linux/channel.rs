//! The sentry's end of its maker's channel (to its broker, or to the launcher's factory) and of
//! each helper's. The maker's lock covers a whole exchange (a `MAKE` up to its answer, before the
//! helper's ready wait; a whole tmpfs or mount exchange). Each send and each answer is waited for
//! at most 10 s. A broken exchange leaves the maker gone for good, and every later request answers
//! `ENOMEM`.

use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};

use agentrun_sentry_kernel::platform::{Errno, POLLIN, PollEntry, SysResult};
use parking_lot::Mutex;

use super::broker::{receive, send};
use super::sys::{self, args, call};
use crate::maker::{
    EXCHANGE_TIMEOUT_NS, MAKE, MountRequest, Outcome, TmpfsOp, TmpfsRequest, outcome,
    socket_request,
};

/// `POLLOUT`.
const POLLOUT: i16 = 4;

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

    /// `MAKE`: a network namespace's helper, once it said it is ready. `ENOMEM` when the maker
    /// is gone or its answer broke; the maker's or the helper's errno where either refused.
    pub fn make_netns(&self) -> SysResult<OwnedFd> {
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
        let mut buf = [0u8; 16];
        let ready = wait(helper.as_fd(), POLLIN)
            .and_then(|()| receive(helper.as_fd(), &mut buf))
            .ok()
            .map(|(n, fds)| (n, !fds.is_empty()));
        match ready.map(|(n, has)| outcome(Some(&buf[..n]), has, false)) {
            Some(Outcome::Done) => Ok(helper),
            Some(Outcome::Refused(e)) => Err(Errno(e)),
            _ => Err(Errno::ENOMEM),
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

/// A socket of a made namespace from its helper; any failed exchange answers `ENETDOWN`, a
/// refusal the helper's errno.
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
/// it where `fd_due`; each waited for at most 10 s.
fn exchange(
    ch: BorrowedFd<'_>,
    msg: &[u8],
    fds: &[BorrowedFd<'_>],
    fd_due: bool,
) -> (Outcome, Option<OwnedFd>) {
    if wait(ch, POLLOUT).and_then(|()| send(ch, msg, fds)).is_err() {
        return (Outcome::Broken, None);
    }
    let mut buf = [0u8; 16];
    let got = wait(ch, POLLIN).and_then(|()| receive(ch, &mut buf));
    match got {
        Ok((n, fds)) => {
            let o = outcome(Some(&buf[..n]), !fds.is_empty(), fd_due);
            (o, fds.into_iter().next())
        }
        Err(_) => (Outcome::Broken, None),
    }
}

/// Waits up to 10 s for `events` on a channel; `ETIMEDOUT` past it, `EPIPE` for a hang-up with
/// nothing to read.
#[allow(unsafe_code)]
fn wait(fd: BorrowedFd<'_>, events: i16) -> SysResult<()> {
    let mut set = [PollEntry {
        fd: fd.as_raw_fd(),
        events,
        revents: 0,
    }];
    let ts = sys::timespec(EXCHANGE_TIMEOUT_NS);
    loop {
        // SAFETY: the entry is laid out as `struct pollfd` and the timeout is a `timespec`, both
        // on this stack and borrowed for the call; no signal mask is passed.
        let r = unsafe {
            call(
                libc::SYS_ppoll,
                args(&[
                    set.as_mut_ptr() as u64,
                    1,
                    &ts as *const libc::timespec as u64,
                    0,
                    8,
                ]),
            )
        };
        match r {
            Ok(0) => return Err(Errno::ETIMEDOUT),
            Ok(_) if set[0].revents & events != 0 => return Ok(()),
            Ok(_) => return Err(Errno::EPIPE),
            Err(e) if e == Errno::EINTR => {}
            Err(e) => return Err(e),
        }
    }
}
