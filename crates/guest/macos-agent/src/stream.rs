//! A descriptor as an async byte stream: a vsock connection or a process's pipe end, made
//! non-blocking and driven by the runtime's reactor (kqueue on macOS).

use std::os::fd::OwnedFd;
use std::pin::Pin;
use std::task::{Context, Poll, ready};

use agentrun_agent_core::WriteTries;
use tokio::io::unix::AsyncFd;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// Registers an owned descriptor with the runtime's reactor. Must run on the runtime.
#[allow(unsafe_code)]
pub fn register(fd: OwnedFd, interest: tokio::io::Interest) -> std::io::Result<AsyncFd<OwnedFd>> {
    // SAFETY: an `OwnedFd` is a valid open descriptor that stays open, naming the same file
    // description, until it is dropped, and the `AsyncFd` owns it for its whole life.
    unsafe { AsyncFd::register_with_interest(fd, interest) }.map_err(std::io::Error::from)
}

/// A non-blocking descriptor as an async byte stream.
#[derive(Debug)]
pub struct FdStream {
    fd: AsyncFd<OwnedFd>,
    socket: bool,
    tries: WriteTries,
}

impl FdStream {
    /// Wraps `fd`, made non-blocking; `socket` makes a shutdown end the write side. Must run on
    /// the runtime.
    pub fn new(fd: OwnedFd, socket: bool) -> std::io::Result<FdStream> {
        let flags = rustix::fs::fcntl_getfl(&fd)?;
        rustix::fs::fcntl_setfl(&fd, flags | rustix::fs::OFlags::NONBLOCK)?;
        Ok(FdStream {
            fd: register(
                fd,
                tokio::io::Interest::READABLE | tokio::io::Interest::WRITABLE,
            )?,
            socket,
            tries: WriteTries::default(),
        })
    }
}

impl AsyncRead for FdStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        loop {
            let mut guard = ready!(self.fd.poll_read_ready(cx))?;
            let unfilled = buf.initialize_unfilled();
            match guard
                .try_io(|fd| rustix::io::read(fd.get_ref(), &mut *unfilled).map_err(Into::into))
            {
                Ok(Ok(read)) => {
                    buf.advance(read);
                    return Poll::Ready(Ok(()));
                }
                Ok(Err(error)) => return Poll::Ready(Err(error)),
                Err(_would_block) => {}
            }
        }
    }
}

impl FdStream {
    /// Writes what `write` writes, once there is room. A socket's write that waits is also tried
    /// from time to time: one whose peer left may never be told that it can write.
    fn poll_write_with(
        &mut self,
        cx: &mut Context<'_>,
        write: impl Fn(&OwnedFd) -> rustix::io::Result<usize>,
    ) -> Poll<std::io::Result<usize>> {
        let write = |fd: &OwnedFd| rustix::io::retry_on_intr(|| write(fd));
        loop {
            let result = match self.fd.poll_write_ready(cx) {
                Poll::Ready(guard) => {
                    match guard?.try_io(|fd| write(fd.get_ref()).map_err(Into::into)) {
                        Ok(result) => result,
                        Err(_would_block) => continue,
                    }
                }
                Poll::Pending if !self.socket => return Poll::Pending,
                Poll::Pending => {
                    ready!(self.tries.poll_due(cx));
                    match write(self.fd.get_ref()) {
                        Err(rustix::io::Errno::AGAIN) => continue,
                        result => result.map_err(Into::into),
                    }
                }
            };
            self.tries.went();
            return Poll::Ready(result);
        }
    }
}

impl AsyncWrite for FdStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        self.get_mut()
            .poll_write_with(cx, |fd| rustix::io::write(fd, data))
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        slices: &[std::io::IoSlice<'_>],
    ) -> Poll<std::io::Result<usize>> {
        self.get_mut()
            .poll_write_with(cx, |fd| rustix::io::writev(fd, slices))
    }

    fn is_write_vectored(&self) -> bool {
        true
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        if self.socket {
            let _ = rustix::net::shutdown(self.fd.get_ref(), rustix::net::Shutdown::Write);
        }
        Poll::Ready(Ok(()))
    }
}

#[cfg(test)]
#[path = "stream.test.rs"]
mod tests;
