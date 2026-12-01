//! A connection's byte stream, shared by its reader and writer threads: blocking calls with a
//! read deadline, a half close, and a close that wakes a blocked read.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::time::Duration;

/// A blocking byte stream.
pub trait Transport: Send + Sync + 'static {
    /// Reads into `buf`; 0 when the peer ended its side.
    fn receive(&self, buf: &mut [u8]) -> io::Result<usize>;

    /// Writes all of `bytes`.
    fn send_all(&self, bytes: &[u8]) -> io::Result<()>;

    /// Sets the deadline of each read; `None` reads with no deadline.
    fn set_read_deadline(&self, deadline: Option<Duration>) -> io::Result<()>;

    /// Ends this side's writes: the peer reads its end.
    fn shutdown_write(&self);

    /// Ends both directions, waking a blocked read.
    fn close(&self);
}

impl Transport for TcpStream {
    fn receive(&self, buf: &mut [u8]) -> io::Result<usize> {
        let mut stream: &TcpStream = self;
        Read::read(&mut stream, buf)
    }

    fn send_all(&self, bytes: &[u8]) -> io::Result<()> {
        let mut stream: &TcpStream = self;
        Write::write_all(&mut stream, bytes)
    }

    fn set_read_deadline(&self, deadline: Option<Duration>) -> io::Result<()> {
        TcpStream::set_read_timeout(self, deadline)
    }

    fn shutdown_write(&self) {
        let _ = TcpStream::shutdown(self, Shutdown::Write);
    }

    fn close(&self) {
        let _ = TcpStream::shutdown(self, Shutdown::Both);
    }
}

/// Reads exactly `buf.len()` bytes: `Ok(false)` when the peer ended its side before the first.
pub fn receive_exact(transport: &dyn Transport, buf: &mut [u8]) -> io::Result<bool> {
    let mut filled = 0;
    while filled < buf.len() {
        match transport.receive(&mut buf[filled..]) {
            Ok(0) if filled == 0 => return Ok(false),
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(true)
}

/// Copies one direction until its reader ends, then half-closes the writer: the bytes of a
/// forward. Answers the bytes copied.
pub fn copy(from: &dyn Transport, to: &dyn Transport, buf: &mut [u8]) -> u64 {
    let mut copied = 0u64;
    loop {
        match from.receive(buf) {
            Ok(0) => break,
            Ok(read) => {
                if to.send_all(&buf[..read]).is_err() {
                    from.close();
                    break;
                }
                copied += read as u64;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    to.shutdown_write();
    copied
}
