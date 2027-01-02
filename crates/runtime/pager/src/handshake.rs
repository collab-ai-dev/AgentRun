//! The VMM's side of a pager on Linux: the handshake that brings its `userfaultfd` and regions,
//! a replacement's takeover of the descriptor, and the descriptor as a pager's fault source.

use std::os::fd::{AsRawFd as _, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_uffd_sys::{Install, SharedUserfaultfd, UffdMsg, Userfaultfd};
use rustix::process::{Pid, PidfdFlags, pidfd_open};
use snafu::ResultExt;
use tokio::io::Interest;
use tokio::io::unix::AsyncFd;
use tokio::net::{UnixListener, UnixStream};

use crate::error::{IoSnafu, PagerError, Result};
use crate::fault::{FaultSource, HANDSHAKE_WAIT};
use crate::geometry::{MAX_HANDSHAKE_BYTES, Regions};
use crate::peer::{PeerIdentity, read_start_time, staging_name};

impl FaultSource for Userfaultfd {
    type Readiness = SharedUserfaultfd;

    fn readable(this: &Arc<Self>) -> std::io::Result<AsyncFd<SharedUserfaultfd>> {
        agentrun_uffd_sys::register_readable(this)
    }

    fn read_events(&self, out: &mut Vec<UffdMsg>, max: usize) -> std::io::Result<usize> {
        Userfaultfd::read_events(self, out, max)
    }

    fn copy(&self, dst: u64, src: &[u8], mode: u64) -> Install {
        Userfaultfd::copy(self, dst, src, mode)
    }

    fn zeropage(&self, start: u64, len: u64, mode: u64) -> Install {
        Userfaultfd::zeropage(self, start, len, mode)
    }

    fn wake(&self, start: u64, len: u64) -> std::io::Result<()> {
        Userfaultfd::wake(self, start, len)
    }
}

/// The VMM's end of the handshake: its descriptor, its regions, and the socket the pager keeps
/// open (closing it would tell the VMM its handler is gone).
#[derive(Debug)]
pub struct Armed {
    pub uffd: Userfaultfd,
    pub regions: Regions,
    pub socket: UnixStream,
}

/// The socket a VMM connects to: bound under its staging name, mode 0600, given to the VMM's
/// uid, then renamed into place; unlinked when dropped.
#[derive(Debug)]
pub struct HandshakeSocket {
    listener: UnixListener,
    path: PathBuf,
    expected: PeerIdentity,
}

impl HandshakeSocket {
    /// Binds the socket at `path` for the VMM `expected`; a stale file is removed first. The path may
    /// be longer than a socket's address: it is bound through its directory.
    pub fn bind(path: &Path, expected: PeerIdentity) -> Result<Self> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| PagerError::refused("a socket path", "no file name"))?;
        let staging = path.with_file_name(staging_name(name));
        let op = |what: &str| format!("{what} {}", staging.display());
        let _ = std::fs::remove_file(&staging);
        let _ = std::fs::remove_file(path);
        let dir = staging.parent().unwrap_or(Path::new("/"));
        let dir = std::fs::File::open(dir).context(IoSnafu { op: op("bind") })?;
        let near = format!("/proc/self/fd/{}/{}", dir.as_raw_fd(), staging_name(name));
        let listener = UnixListener::bind(near).context(IoSnafu { op: op("bind") })?;
        std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o600))
            .context(IoSnafu { op: op("chmod") })?;
        std::os::unix::fs::chown(&staging, Some(expected.uid), None)
            .context(IoSnafu { op: op("chown") })?;
        std::fs::rename(&staging, path).context(IoSnafu { op: op("rename") })?;
        Ok(HandshakeSocket {
            listener,
            path: path.to_path_buf(),
            expected,
        })
    }

    /// Takes the one connection on readiness, unlinks the path, checks the peer, and reads one
    /// message within 10 s: exactly one descriptor and the regions of an image of
    /// `image_bytes`. The descriptor is made non-blocking whatever flags the VMM set.
    pub async fn accept(self, image_bytes: u64) -> Result<Armed> {
        let (socket, _) = self.listener.accept().await.context(IoSnafu {
            op: "accept the VMM",
        })?;
        let _ = std::fs::remove_file(&self.path);
        let peer =
            agentrun_uffd_sys::peer_credentials(&socket).context(IoSnafu { op: "SO_PEERCRED" })?;
        self.expected
            .check(peer.pid, peer.uid, read_start_time(peer.pid)?)?;
        let mut body = vec![0u8; MAX_HANDSHAKE_BYTES];
        let received = tokio::time::timeout(HANDSHAKE_WAIT, async {
            loop {
                socket.readable().await?;
                match socket.try_io(Interest::READABLE, || {
                    agentrun_uffd_sys::receive(&socket, &mut body)
                }) {
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                    other => return other,
                }
            }
        })
        .await
        .map_err(|_| PagerError::refused("a handshake", "no message within 10 s"))?
        .context(IoSnafu {
            op: "receive the handshake",
        })?;
        if received.truncated || received.descriptors.len() != 1 {
            return Err(PagerError::refused(
                "a handshake",
                format!(
                    "{} descriptors{}",
                    received.descriptors.len(),
                    if received.truncated {
                        ", truncated"
                    } else {
                        ""
                    }
                ),
            ));
        }
        let regions = Regions::parse(body.get(..received.bytes).unwrap_or_default(), image_bytes)?;
        let Some(fd) = received.descriptors.into_iter().next() else {
            return Err(PagerError::refused("a handshake", "no descriptor"));
        };
        let uffd = Userfaultfd::from_fd(fd);
        uffd.set_nonblocking().context(IoSnafu {
            op: "make the userfaultfd non-blocking",
        })?;
        Ok(Armed {
            uffd,
            regions,
            socket,
        })
    }
}

impl Drop for HandshakeSocket {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// A VMM's process, watched for its end.
#[derive(Debug)]
pub struct VmmWatch(AsyncFd<OwnedFd>);

impl VmmWatch {
    /// The watch over the process of `vmm`: refused where it ended already.
    pub fn of(vmm: &PeerIdentity) -> Result<Self> {
        let pid = Pid::from_raw(vmm.pid)
            .ok_or_else(|| PagerError::refused("a VMM", format!("the process {}", vmm.pid)))?;
        let process = pidfd_open(pid, PidfdFlags::NONBLOCK)
            .map_err(std::io::Error::from)
            .context(IoSnafu {
                op: format!("watch the process {}", vmm.pid),
            })?;
        check_started(vmm.pid, vmm.start_time, "a VMM")?;
        let process = agentrun_uffd_sys::register_readable_fd(process).context(IoSnafu {
            op: "register a VMM's process",
        })?;
        Ok(VmmWatch(process))
    }

    /// Waits for the process to end.
    pub async fn ended(&self) {
        // The one failure is a runtime that shuts down, with the pager in it.
        let _ = self.0.readable().await;
    }
}

/// Refuses the process `pid` where it did not start at `start_time`. Read once the process is held:
/// one that took the number of a process that ended, before or meanwhile, started later.
fn check_started(pid: i32, start_time: u64, what: &'static str) -> Result<()> {
    let started = read_start_time(pid)?;
    if started != start_time {
        return Err(PagerError::refused(
            what,
            format!("process {pid} started at {started}, not at {start_time}"),
        ));
    }
    Ok(())
}

/// A replacement takes the descriptor of the VMM that is `pid` and started at `start_time`: the one
/// `userfaultfd` among its descriptors, by `pidfd_getfd`, made non-blocking.
pub fn take_over(pid: i32, start_time: u64) -> Result<Userfaultfd> {
    let number = agentrun_uffd_sys::find_userfaultfd(pid).context(IoSnafu {
        op: format!("find the userfaultfd of {pid}"),
    })?;
    let fd = agentrun_uffd_sys::take_descriptor(pid, number).context(IoSnafu {
        op: format!("take descriptor {number} of {pid}"),
    })?;
    check_started(pid, start_time, "a takeover")?;
    let uffd = Userfaultfd::from_fd(fd);
    uffd.set_nonblocking().context(IoSnafu {
        op: "make the userfaultfd non-blocking",
    })?;
    Ok(uffd)
}

#[cfg(test)]
#[path = "handshake.test.rs"]
mod tests;
