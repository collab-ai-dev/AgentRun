//! The vsock listeners: port 1024 (the wire), 1025 (forwards) and 1026 (the service's binding).
//! The agent serves only peer CID 2, the host: a connection from any other CID is closed. A
//! failed accept is retried after a pause from 10 ms to 1 s. What it turns away is counted in the
//! log.

use std::time::Duration;

pub use agentrun_guest_wire::transport::{AGENT_PORT, FORWARD_PORT, HOST_CID, MANAGEMENT_PORT};

/// The pause after the `failures`-th failed accept in a row: 10 ms, doubled, at most 1 s.
pub fn accept_pause(failures: u32) -> Duration {
    let millis = 10u64 << failures.saturating_sub(1).min(7);
    Duration::from_millis(millis.min(1000))
}

#[cfg(target_os = "macos")]
pub use macos::{VsockListener, accept_loop};

#[cfg(target_os = "macos")]
mod macos {
    use std::io;
    use std::mem::size_of;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    use tokio::io::unix::AsyncFd;

    use agentrun_agent_core::Tally;

    use super::{HOST_CID, accept_pause};
    use crate::spawn::SpawnGate;
    use crate::stream::FdStream;

    /// A bound, listening vsock socket.
    #[derive(Debug)]
    pub struct VsockListener {
        fd: AsyncFd<OwnedFd>,
        port: u32,
        gate: SpawnGate,
    }

    /// The vsock address of `cid` and `port`.
    #[allow(unsafe_code)]
    pub(crate) fn address(cid: u32, port: u32) -> libc::sockaddr_vm {
        // SAFETY: `sockaddr_vm` is plain data; all zeros is a valid value of it.
        let mut address: libc::sockaddr_vm = unsafe { std::mem::zeroed() };
        address.svm_len = size_of::<libc::sockaddr_vm>() as u8;
        address.svm_family = libc::AF_VSOCK as libc::sa_family_t;
        address.svm_cid = cid;
        address.svm_port = port;
        address
    }

    /// Owns a descriptor a call answered, marked close-on-exec and non-blocking.
    #[allow(unsafe_code)]
    fn own(raw: i32) -> io::Result<OwnedFd> {
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `raw` is a descriptor the caller's call opened and nothing else owns.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        rustix::io::fcntl_setfd(&fd, rustix::io::FdFlags::CLOEXEC)?;
        let flags = rustix::fs::fcntl_getfl(&fd)?;
        rustix::fs::fcntl_setfl(&fd, flags | rustix::fs::OFlags::NONBLOCK)?;
        Ok(fd)
    }

    impl VsockListener {
        /// Binds and listens on `port` of any CID. Must run on the runtime.
        #[allow(unsafe_code)]
        pub fn bind(port: u32, gate: SpawnGate) -> io::Result<VsockListener> {
            let fd = {
                let _held = gate.hold();
                // SAFETY: a plain system call; its descriptor is owned at once.
                own(unsafe { libc::socket(libc::AF_VSOCK, libc::SOCK_STREAM, 0) })?
            };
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
                fd: crate::stream::register(fd, tokio::io::Interest::READABLE)?,
                port,
                gate,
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
                let accepted = {
                    let _held = self.gate.hold();
                    // SAFETY: `peer` and `length` are valid for writes and sized for a
                    // `sockaddr_vm`; the descriptor answered is owned at once.
                    own(unsafe {
                        libc::accept(
                            self.fd.get_ref().as_raw_fd(),
                            (&raw mut peer).cast::<libc::sockaddr>(),
                            &raw mut length,
                        )
                    })
                };
                match accepted {
                    Ok(fd) => return Ok((FdStream::new(fd, true)?, peer.svm_cid)),
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        guard.clear_ready();
                    }
                    Err(error) => return Err(error),
                }
            }
        }
    }

    /// Accepts connections forever: one from the host goes to `serve`, any other is closed; a
    /// failed accept is retried after a pause, and at once where it says nothing of the listener.
    pub async fn accept_loop<F, Fut>(listener: VsockListener, serve: F)
    where
        F: Fn(FdStream) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        let port = listener.port();
        let mut failures = 0u32;
        let (strangers, failed) = (Tally::default(), Tally::default());
        loop {
            match listener.accept().await {
                Ok((stream, cid)) => {
                    failures = 0;
                    if cid == HOST_CID {
                        tokio::spawn(serve(stream));
                        continue;
                    }
                    if let Some(count) = strangers.count() {
                        crate::log::line(&format!(
                            "vsock port {port}: closed a connection of CID {cid}, which is not \
                             the host ({count} so far)"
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
                            "vsock port {port}: cannot accept a connection: {error} \
                             ({count} so far)"
                        ));
                    }
                    failures = failures.saturating_add(1);
                    tokio::time::sleep(accept_pause(failures)).await;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "vsock.test.rs"]
mod tests;
