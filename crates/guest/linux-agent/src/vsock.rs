//! The vsock listeners: port 1024 (the wire), 1025 (forwards) and 1026 (the wire for the node
//! itself). The agent serves only peer CID 2, the host: a connection from any other CID (a guest
//! process through the loopback transport) is closed. It accepts only once a poll shows a
//! connection waiting, and retries a failed accept after a pause from 10 ms to 1 s. What it turns
//! away is counted on the console.

use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::time::Duration;

use tokio::io::unix::AsyncFd;

use agentrun_agent_core::Tally;
pub use agentrun_guest_wire::transport::{AGENT_PORT, FORWARD_PORT, HOST_CID, MANAGEMENT_PORT};

/// The pause after the `failures`-th failed accept in a row: 10 ms, doubled, at most 1 s.
pub fn accept_pause(failures: u32) -> Duration {
    let millis = 10u64 << failures.saturating_sub(1).min(7);
    Duration::from_millis(millis.min(1000))
}

#[cfg(target_os = "linux")]
pub use linux::VsockListener;

/// Whether a connection waits on `listener`: a poll that does not wait. An error or a hang-up
/// counts as waiting, so the accept reports it.
pub fn connection_waiting<Fd: AsFd>(listener: &Fd) -> io::Result<bool> {
    let mut fds = [rustix::event::PollFd::new(
        listener,
        rustix::event::PollFlags::IN,
    )];
    let zero = rustix::event::Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    rustix::event::poll(&mut fds, Some(&zero))?;
    Ok(!fds[0].revents().is_empty())
}

/// Accepts one connection from `listener` with `accept`, calling it only once a poll shows a
/// connection waiting. The runtime's readiness stays set after an accept takes the last
/// connection, and a vsock accept with nothing waiting sleeps until the guest's next timer tick
/// instead of failing at once: an empty listener is never asked.
pub async fn accept_waiting<T, A>(listener: &AsyncFd<OwnedFd>, mut accept: A) -> io::Result<T>
where
    A: FnMut(&OwnedFd) -> io::Result<T>,
{
    loop {
        let mut guard = listener.readable().await?;
        match connection_waiting(listener.get_ref()) {
            Ok(true) => {}
            Ok(false) => {
                guard.clear_ready();
                continue;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
        match accept(listener.get_ref()) {
            // Another accept took it.
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => guard.clear_ready(),
            answer => return answer,
        }
    }
}

/// What the accept loop takes connections from: a vsock listener on Linux.
pub trait Accept: Send + Sync + 'static {
    /// Accepts one connection once one waits: the stream and its peer's CID.
    fn accept(
        &self,
    ) -> impl std::future::Future<Output = std::io::Result<(crate::spawn::FdStream, u32)>> + Send;
}

/// Accepts connections of `port` forever: one from the host goes to `serve`, any other is closed;
/// a failed accept is retried after a pause, and at once where it says nothing of the listener.
pub async fn accept_loop<L, F, Fut>(port: u32, listener: L, serve: F)
where
    L: Accept,
    F: Fn(crate::spawn::FdStream) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let mut failures = 0u32;
    let (strangers, failed) = (Tally::default(), Tally::default());
    loop {
        match listener.accept().await {
            Ok((stream, cid)) => {
                failures = 0;
                if cid == HOST_CID {
                    tokio::spawn(serve(stream));
                } else if let Some(count) = strangers.count() {
                    crate::log::line(&format!(
                        "vsock port {port}: closed a connection of CID {cid}, which is not the \
                         host ({count} so far)"
                    ));
                }
            }
            // The peer is gone, or a signal came.
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted
                ) => {}
            Err(error) => {
                if let Some(count) = failed.count() {
                    crate::log::line(&format!(
                        "vsock port {port}: cannot accept a connection: {error} ({count} so far)"
                    ));
                }
                failures = failures.saturating_add(1);
                tokio::time::sleep(accept_pause(failures)).await;
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io;
    use std::mem::size_of;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    use tokio::io::unix::AsyncFd;

    use crate::spawn::FdStream;

    /// A bound, listening vsock socket.
    #[derive(Debug)]
    pub struct VsockListener {
        fd: AsyncFd<OwnedFd>,
        port: u32,
    }

    #[allow(unsafe_code)]
    fn address(cid: u32, port: u32) -> libc::sockaddr_vm {
        // SAFETY: `sockaddr_vm` is plain data; all zeros is a valid value of it.
        let mut address: libc::sockaddr_vm = unsafe { std::mem::zeroed() };
        address.svm_family = libc::AF_VSOCK as libc::sa_family_t;
        address.svm_cid = cid;
        address.svm_port = port;
        address
    }

    impl VsockListener {
        /// Binds and listens on `port` of any CID.
        #[allow(unsafe_code)]
        pub fn bind(port: u32) -> io::Result<VsockListener> {
            // SAFETY: a plain system call; the descriptor it answers is owned at once below.
            let raw = unsafe {
                libc::socket(
                    libc::AF_VSOCK,
                    libc::SOCK_STREAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
                    0,
                )
            };
            if raw < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: `raw` is a descriptor this call opened and nothing else owns.
            let fd = unsafe { OwnedFd::from_raw_fd(raw) };
            let any = address(libc::VMADDR_CID_ANY, port);
            // SAFETY: the address is a valid `sockaddr_vm` that outlives the call, and its size
            // is passed with it.
            let bound = unsafe {
                libc::bind(
                    fd.as_raw_fd(),
                    (&raw const any).cast::<libc::sockaddr>(),
                    size_of::<libc::sockaddr_vm>() as libc::socklen_t,
                )
            };
            if bound < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: a plain system call on a descriptor this listener owns.
            if unsafe { libc::listen(fd.as_raw_fd(), 128) } < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(VsockListener {
                fd: crate::spawn::register(fd, tokio::io::Interest::READABLE)?,
                port,
            })
        }

        /// The port.
        pub fn port(&self) -> u32 {
            self.port
        }

        /// Accepts one connection once a poll shows one waiting: the stream and its peer's CID.
        pub async fn accept(&self) -> io::Result<(FdStream, u32)> {
            let (fd, cid) = super::accept_waiting(&self.fd, accept_one).await?;
            Ok((FdStream::new(fd, true)?, cid))
        }
    }

    /// One non-blocking accept: the connection and its peer's CID.
    #[allow(unsafe_code)]
    fn accept_one(listener: &OwnedFd) -> io::Result<(OwnedFd, u32)> {
        let mut peer = address(0, 0);
        let mut length = size_of::<libc::sockaddr_vm>() as libc::socklen_t;
        // SAFETY: `peer` and `length` are valid for writes and sized for a `sockaddr_vm`; the
        // descriptor answered is owned at once below.
        let raw = unsafe {
            libc::accept4(
                listener.as_raw_fd(),
                (&raw mut peer).cast::<libc::sockaddr>(),
                &raw mut length,
                libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
            )
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `raw` is a descriptor accept4 opened and nothing else owns.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        Ok((fd, peer.svm_cid))
    }

    impl super::Accept for VsockListener {
        fn accept(&self) -> impl std::future::Future<Output = io::Result<(FdStream, u32)>> + Send {
            VsockListener::accept(self)
        }
    }
}

#[cfg(test)]
#[path = "vsock.test.rs"]
mod tests;
