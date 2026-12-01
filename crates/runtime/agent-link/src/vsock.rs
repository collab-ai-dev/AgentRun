//! The host kernel's vsock: a stream to a guest CID's port. Linux only; elsewhere a dial is
//! refused as unsupported, so the crate builds and its logic tests run everywhere.

use tokio::net::UnixStream;

use crate::error::Error;

/// Connects to `port` of the guest `cid` without blocking a runtime thread.
#[cfg(target_os = "linux")]
pub(crate) async fn connect(cid: u32, port: u32) -> Result<UnixStream, Error> {
    use snafu::ResultExt;

    use crate::error::ConnectVsockSnafu;

    let context = ConnectVsockSnafu { cid, port };
    let fd = linux::socket().context(context)?;
    let in_progress = linux::start_connect(&fd, cid, port).context(context)?;
    // A connected vsock socket is a stream socket: the runtime drives it with the same reads,
    // writes and readiness as a Unix stream.
    let stream = UnixStream::from_std(std::os::unix::net::UnixStream::from(fd)).context(context)?;
    if in_progress {
        stream.writable().await.context(context)?;
        if let Some(error) = stream.take_error().context(context)? {
            return Err(error).context(context);
        }
    }
    Ok(stream)
}

/// Vsock sockets are Linux only.
#[cfg(not(target_os = "linux"))]
pub(crate) async fn connect(_cid: u32, _port: u32) -> Result<UnixStream, Error> {
    crate::error::UnsupportedSnafu.fail()
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    /// A non-blocking, close-on-exec vsock stream socket.
    #[allow(unsafe_code)]
    pub(super) fn socket() -> io::Result<OwnedFd> {
        // SAFETY: socket(2) takes no pointers.
        let fd = unsafe {
            libc::socket(
                libc::AF_VSOCK,
                libc::SOCK_STREAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
                0,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` is a descriptor socket(2) just returned; nothing else owns it.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    /// Starts the connect; answers whether it is still in progress.
    #[allow(unsafe_code)]
    pub(super) fn start_connect(fd: &OwnedFd, cid: u32, port: u32) -> io::Result<bool> {
        // SAFETY: `sockaddr_vm` is plain old data, for which all zeros is a valid value.
        let mut addr: libc::sockaddr_vm = unsafe { std::mem::zeroed() };
        addr.svm_family = libc::AF_VSOCK as libc::sa_family_t;
        addr.svm_cid = cid;
        addr.svm_port = port;
        let len = std::mem::size_of::<libc::sockaddr_vm>() as libc::socklen_t;
        // SAFETY: `addr` is a valid `sockaddr_vm` that outlives the call, `len` is its size, and
        // `fd` is an open socket.
        let rc = unsafe {
            libc::connect(
                fd.as_raw_fd(),
                (&raw const addr).cast::<libc::sockaddr>(),
                len,
            )
        };
        if rc == 0 {
            return Ok(false);
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::EINPROGRESS) {
            Ok(true)
        } else {
            Err(error)
        }
    }
}
