//! The vsock listeners: port 1024 (the wire) and 1025 (forwards). The agent serves only peer CID
//! 2, the host: a connection from any other CID (a guest process through the loopback transport)
//! is closed. It accepts only once a poll shows a connection waiting, and retries a failed
//! accept after a pause from 10 ms to 1 s.

use std::time::Duration;

/// The wire's port.
pub const AGENT_PORT: u32 = 1024;
/// The forwards' port.
pub const FORWARD_PORT: u32 = 1025;
/// The only peer the agent serves: the host.
pub const HOST_CID: u32 = 2;

/// The pause after the `failures`-th failed accept in a row: 10 ms, doubled, at most 1 s.
pub fn accept_pause(failures: u32) -> Duration {
    let millis = 10u64 << failures.saturating_sub(1).min(7);
    Duration::from_millis(millis.min(1000))
}

#[cfg(target_os = "linux")]
pub use linux::VsockListener;

/// What the accept loop takes connections from: a vsock listener on Linux.
pub trait Accept: Send + Sync + 'static {
    /// Accepts one connection once one waits: the stream and its peer's CID.
    fn accept(
        &self,
    ) -> impl std::future::Future<Output = std::io::Result<(crate::spawn::FdStream, u32)>> + Send;
}

/// Accepts connections forever: one from the host goes to `serve`, any other is closed; a
/// failed accept is retried after a pause.
pub async fn accept_loop<L, F, Fut>(listener: L, serve: F)
where
    L: Accept,
    F: Fn(crate::spawn::FdStream) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let mut failures = 0u32;
    loop {
        match listener.accept().await {
            Ok((stream, cid)) => {
                failures = 0;
                if cid == HOST_CID {
                    tokio::spawn(serve(stream));
                }
            }
            Err(_) => {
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
        #[allow(unsafe_code)]
        pub async fn accept(&self) -> io::Result<(FdStream, u32)> {
            loop {
                let mut guard = self.fd.readable().await?;
                let mut peer = address(0, 0);
                let mut length = size_of::<libc::sockaddr_vm>() as libc::socklen_t;
                // SAFETY: `peer` and `length` are valid for writes and sized for a
                // `sockaddr_vm`; the descriptor answered is owned at once below.
                let raw = unsafe {
                    libc::accept4(
                        self.fd.get_ref().as_raw_fd(),
                        (&raw mut peer).cast::<libc::sockaddr>(),
                        &raw mut length,
                        libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
                    )
                };
                if raw < 0 {
                    let error = io::Error::last_os_error();
                    if error.kind() == io::ErrorKind::WouldBlock {
                        guard.clear_ready();
                        continue;
                    }
                    return Err(error);
                }
                // SAFETY: `raw` is a descriptor accept4 opened and nothing else owns.
                let fd = unsafe { OwnedFd::from_raw_fd(raw) };
                return Ok((FdStream::new(fd, true)?, peer.svm_cid));
            }
        }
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
