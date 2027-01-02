//! Bytes one way over a TCP stream, counted by the side that takes them: the guest's end of a bulk
//! transfer.
//!
//! The side that dialed asks with nine bytes: `u` where it gives the bytes and `d` where it takes
//! them, and their number, little-endian. The bytes follow, and the side that took them says how
//! many they were, in the same form.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use serde::Serialize;
use snafu::ResultExt as _;

use crate::error::{IoSnafu, Result};

/// The bytes of one read and one write.
const CHUNK: usize = 256 << 10;
/// What every byte is.
const FILL: u8 = 0x5a;
/// How long either side waits for the other.
const STALLED: Duration = Duration::from_secs(60);

/// Which way the bytes go, as the side that dialed sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Way {
    Up,
    Down,
}

/// What moved.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub(crate) struct Moved {
    /// What the side that took the bytes counted.
    pub bytes: u64,
    pub elapsed_ms: f64,
}

fn give(stream: &mut TcpStream, length: u64) -> io::Result<u64> {
    let chunk = vec![FILL; CHUNK];
    let mut left = length;
    while left > 0 {
        let now = left.min(CHUNK as u64);
        stream.write_all(&chunk[..now as usize])?;
        left -= now;
    }
    let mut taken = [0; 8];
    stream.read_exact(&mut taken)?;
    Ok(u64::from_le_bytes(taken))
}

/// Takes `length` bytes, or as many as come before the stream ends.
fn take(stream: &mut TcpStream, length: u64) -> io::Result<u64> {
    let mut buffer = vec![0; CHUNK];
    let mut taken = 0;
    while taken < length {
        let room = (length - taken).min(CHUNK as u64) as usize;
        match stream.read(&mut buffer[..room])? {
            0 => break,
            read => taken += read as u64,
        }
    }
    stream.write_all(&taken.to_le_bytes())?;
    Ok(taken)
}

fn bound(stream: &TcpStream) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(STALLED))?;
    stream.set_write_timeout(Some(STALLED))
}

fn answer(mut stream: TcpStream, _stop: &AtomicBool) {
    let _ = bound(&stream).and_then(|()| {
        let mut asked = [0; 9];
        stream.read_exact(&mut asked)?;
        let [way, length @ ..] = asked;
        let length = u64::from_le_bytes(length);
        match way {
            b'u' => take(&mut stream, length),
            b'd' => give(&mut stream, length),
            _ => Ok(0),
        }
    });
}

/// Answers every connection of `listener` until `stop`.
pub(crate) fn serve(listener: TcpListener, stop: &Arc<AtomicBool>) -> Result<()> {
    crate::serve::serve_tcp(listener, stop, answer)
}

/// Dials `target` and moves `length` bytes that way.
pub(crate) fn ask(target: SocketAddr, way: Way, length: u64) -> Result<Moved> {
    let asked = || {
        let mut stream = TcpStream::connect_timeout(&target, STALLED)?;
        bound(&stream)?;
        let start = Instant::now();
        let first = if way == Way::Up { b'u' } else { b'd' };
        let mut head = vec![first];
        head.extend_from_slice(&length.to_le_bytes());
        stream.write_all(&head)?;
        let bytes = match way {
            Way::Up => give(&mut stream, length),
            Way::Down => take(&mut stream, length),
        }?;
        Ok(Moved {
            bytes,
            elapsed_ms: start.elapsed().as_secs_f64() * 1e3,
        })
    };
    asked().context(IoSnafu {
        what: "moving bytes over TCP",
    })
}

#[cfg(test)]
#[path = "bytes.test.rs"]
mod tests;
