//! A `userfaultfd` crossing processes: received over a Unix socket with its peer checked, or
//! taken from a live process by its descriptor number.

use std::io::{self, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};

use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags};
use rustix::process::{Pid, PidfdFlags, PidfdGetfdFlags};

/// The most descriptors one message may carry.
pub const MAX_PASSED_DESCRIPTORS: usize = 4;

/// What one `recvmsg` took.
#[derive(Debug)]
pub struct Received {
    /// The body's bytes.
    pub bytes: usize,
    /// The descriptors that came, each close-on-exec.
    pub descriptors: Vec<OwnedFd>,
    /// Whether the body or the descriptors did not fit.
    pub truncated: bool,
}

/// Receives one message into `buf` from a connected Unix stream socket, with room for
/// [`MAX_PASSED_DESCRIPTORS`] descriptors, made close-on-exec as they arrive.
pub fn receive(socket: impl AsFd, buf: &mut [u8]) -> io::Result<Received> {
    let mut space =
        [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(MAX_PASSED_DESCRIPTORS))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let mut iov = [IoSliceMut::new(buf)];
    let msg = loop {
        match rustix::net::recvmsg(&socket, &mut iov, &mut control, RecvFlags::CMSG_CLOEXEC) {
            Err(rustix::io::Errno::INTR) => continue,
            other => break other?,
        }
    };
    let mut descriptors = Vec::new();
    for message in control.drain() {
        if let RecvAncillaryMessage::ScmRights(fds) = message {
            descriptors.extend(fds);
        }
    }
    let truncated = msg
        .flags
        .intersects(ReturnFlags::TRUNC | ReturnFlags::CTRUNC);
    Ok(Received {
        bytes: msg.bytes,
        descriptors,
        truncated,
    })
}

/// The credentials of a Unix socket's peer (`SO_PEERCRED`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeerCredentials {
    pub pid: i32,
    pub uid: u32,
    pub gid: u32,
}

/// The peer of the connected Unix socket `socket`.
pub fn peer_credentials(socket: impl AsFd) -> io::Result<PeerCredentials> {
    let cred = rustix::net::sockopt::socket_peercred(socket)?;
    Ok(PeerCredentials {
        pid: cred.pid.as_raw_nonzero().get(),
        uid: cred.uid.as_raw(),
        gid: cred.gid.as_raw(),
    })
}

/// A copy of descriptor `target` of process `pid` (`pidfd_open`, then `pidfd_getfd`), made
/// close-on-exec. Needs leave to trace the process.
pub fn take_descriptor(pid: i32, target: i32) -> io::Result<OwnedFd> {
    let pid = Pid::from_raw(pid).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let pidfd = rustix::process::pidfd_open(pid, PidfdFlags::empty())?;
    Ok(rustix::process::pidfd_getfd(
        &pidfd,
        target,
        PidfdGetfdFlags::empty(),
    )?)
}

/// What `/proc/<pid>/fd/<n>` of a `userfaultfd` links to.
pub const USERFAULTFD_LINK: &str = "anon_inode:[userfaultfd]";

/// The descriptor number of process `pid`'s one `userfaultfd`, found among `/proc/<pid>/fd`.
/// None is `NotFound`; more than one is `InvalidData`.
pub fn find_userfaultfd(pid: i32) -> io::Result<i32> {
    find_link(&format!("/proc/{pid}/fd"), USERFAULTFD_LINK)
}

/// The one entry of directory `dir` whose link reads `target`. Where none does and a link could not
/// be read, that is the error: a process that may not trace another is told of no link of its.
pub(crate) fn find_link(dir: &str, target: &str) -> io::Result<i32> {
    let (mut found, mut unread) = (None, None);
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let Ok(number) = entry.file_name().to_string_lossy().parse::<i32>() else {
            continue;
        };
        let link = match std::fs::read_link(entry.path()) {
            Ok(link) => link,
            // A descriptor closed while the directory is read has no link to read.
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                unread = Some(error);
                continue;
            }
        };
        if link.as_os_str() == target {
            if found.is_some() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "more than one userfaultfd",
                ));
            }
            found = Some(number);
        }
    }
    found.ok_or_else(|| {
        unread.unwrap_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no userfaultfd"))
    })
}

#[cfg(test)]
#[path = "passing.test.rs"]
mod tests;
