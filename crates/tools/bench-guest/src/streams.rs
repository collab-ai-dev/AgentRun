//! The guest's end of the vsock device's loads: one port, on which each connection asks for one
//! thing. It can be the first process of a guest that has no other program.
//!
//! The side that dials writes nine bytes: what it asks for and a number, little-endian.
//!
//! | Asked | The guest |
//! |---|---|
//! | `e` | gives back each byte until the host's end of stream, then closes |
//! | `u` | takes that many bytes and answers how many they were |
//! | `d` | gives that many bytes, ends its side, and takes what comes until the host's end |
//! | `p` | reads nothing for that many milliseconds, then takes all bytes until the host's end and answers how many they were |
//! | `c` | closes after that many milliseconds, whatever came |
//! | `q` | answers each byte with the four numbers of [`Counts`] |

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// The bytes of one read and one write.
const CHUNK: usize = 64 << 10;
/// What every byte of the guest is.
const FILL: u8 = 0x5a;
/// The stack of a connection's thread: a thousand of them stand in a small guest, which has only
/// the pages of it that they touch. 64 KiB overflowed in a debug build on glibc.
const STACK: usize = 256 << 10;

/// What the guest counted since it began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    /// The interrupts of the device's receive queue.
    pub received: u64,
    /// The interrupts of its transmit queue.
    pub sent: u64,
    /// The connections that are open, the one that asks among them.
    pub open: u64,
    /// The bytes that came after the guest had ended its side.
    pub late: u64,
}

impl Counts {
    fn bytes(self) -> [u8; 32] {
        let mut bytes = [0; 32];
        let numbers = [self.received, self.sent, self.open, self.late];
        for (at, number) in bytes.chunks_exact_mut(8).zip(numbers) {
            at.copy_from_slice(&number.to_le_bytes());
        }
        bytes
    }
}

/// The interrupts of a vsock device's receive and transmit queues in the text of
/// `/proc/interrupts`. No other virtio device names its queues so.
fn interrupts(text: &str) -> (u64, u64) {
    let of = |queue: &str| {
        text.lines()
            .filter(|line| {
                line.split_whitespace()
                    .last()
                    .is_some_and(|name| name.starts_with("virtio") && name.ends_with(queue))
            })
            .flat_map(|line| {
                line.split_whitespace()
                    .skip(1)
                    .map_while(|word| word.parse::<u64>().ok())
            })
            .sum()
    };
    (of("-rx"), of("-tx"))
}

/// What all connections share.
#[derive(Debug, Default)]
struct Shared {
    open: AtomicU64,
    late: AtomicU64,
}

impl Shared {
    fn counts(&self) -> Counts {
        let text = std::fs::read_to_string("/proc/interrupts").unwrap_or_default();
        let (received, sent) = interrupts(&text);
        Counts {
            received,
            sent,
            open: self.open.load(Ordering::Relaxed),
            late: self.late.load(Ordering::Relaxed),
        }
    }
}

/// Takes bytes until the stream ends, or until there were `most`.
fn take(stream: &mut TcpStream, most: u64) -> io::Result<u64> {
    let mut buffer = vec![0; CHUNK];
    let mut taken = 0;
    while taken < most {
        let room = (most - taken).min(CHUNK as u64) as usize;
        match stream.read(&mut buffer[..room])? {
            0 => break,
            read => taken += read as u64,
        }
    }
    Ok(taken)
}

fn give(stream: &mut TcpStream, length: u64) -> io::Result<()> {
    let chunk = vec![FILL; CHUNK];
    let mut left = length;
    while left > 0 {
        let now = left.min(CHUNK as u64);
        stream.write_all(&chunk[..now as usize])?;
        left -= now;
    }
    Ok(())
}

fn echo(stream: &mut TcpStream) -> io::Result<()> {
    let mut buffer = vec![0; CHUNK];
    loop {
        match stream.read(&mut buffer)? {
            0 => return Ok(()),
            read => stream.write_all(&buffer[..read])?,
        }
    }
}

fn answer(stream: &mut TcpStream, shared: &Shared) -> io::Result<()> {
    let mut asked = [0; 9];
    stream.read_exact(&mut asked)?;
    let [what, number @ ..] = asked;
    let number = u64::from_le_bytes(number);
    match what {
        b'e' => echo(stream),
        b'u' => {
            let taken = take(stream, number)?;
            stream.write_all(&taken.to_le_bytes())
        }
        b'd' => {
            give(stream, number)?;
            stream.shutdown(Shutdown::Write)?;
            let late = take(stream, u64::MAX)?;
            shared.late.fetch_add(late, Ordering::Relaxed);
            Ok(())
        }
        b'p' => {
            std::thread::sleep(Duration::from_millis(number));
            let taken = take(stream, u64::MAX)?;
            stream.write_all(&taken.to_le_bytes())
        }
        b'c' => {
            std::thread::sleep(Duration::from_millis(number));
            Ok(())
        }
        b'q' => {
            let mut one = [0];
            while stream.read(&mut one)? > 0 {
                stream.write_all(&shared.counts().bytes())?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Serves each stream that `next` gives on a thread of its own, until `next` has none.
fn serve_each(mut next: impl FnMut() -> io::Result<Option<TcpStream>>) -> io::Result<()> {
    let shared = Arc::new(Shared::default());
    while let Some(mut stream) = next()? {
        shared.open.fetch_add(1, Ordering::Relaxed);
        let of = Arc::clone(&shared);
        let served = std::thread::Builder::new()
            .stack_size(STACK)
            .spawn(move || {
                // A stream that breaks is one of the loads.
                let _ = answer(&mut stream, &of);
                drop(stream);
                of.open.fetch_sub(1, Ordering::Relaxed);
            });
        if served.is_err() {
            // The stream went with the thread that did not start.
            shared.open.fetch_sub(1, Ordering::Relaxed);
        }
    }
    Ok(())
}

/// Serves `port` of every vsock address for as long as the process runs.
#[cfg(target_os = "linux")]
pub(crate) fn serve(port: u32) -> crate::error::Result<()> {
    use snafu::ResultExt as _;
    use socket2::{Domain, SockAddr, Socket, Type};

    use crate::error::IoSnafu;

    /// Any context ID.
    const ANY: u32 = u32::MAX;
    /// The connections that wait to be accepted.
    const WAITING: i32 = 1_024;

    // A kernel gives its first process 1,024 descriptors, one less than the streams of a full device
    // and what the process has open beside them.
    let allowed = rustix::process::getrlimit(rustix::process::Resource::Nofile);
    let raised = rustix::process::Rlimit {
        current: allowed.maximum,
        maximum: allowed.maximum,
    };
    rustix::process::setrlimit(rustix::process::Resource::Nofile, raised)
        .map_err(io::Error::from)
        .context(IoSnafu {
            what: "raising the limit of descriptors",
        })?;
    if std::process::id() == 1 {
        // The guest's only program: nobody else gives it the kernel's counters.
        rustix::mount::mount(
            "proc",
            "/proc",
            "proc",
            rustix::mount::MountFlags::empty(),
            None,
        )
        .map_err(io::Error::from)
        .context(IoSnafu {
            what: "mounting /proc",
        })?;
    }
    let listener = Socket::new(Domain::VSOCK, Type::STREAM, None)
        .and_then(|socket| {
            socket.bind(&SockAddr::vsock(ANY, port))?;
            socket.listen(WAITING)?;
            Ok(socket)
        })
        .context(IoSnafu {
            what: "listening on vsock",
        })?;
    serve_each(|| listener.accept().map(|(stream, _)| Some(stream.into()))).context(IoSnafu {
        what: "accepting a vsock connection",
    })
}

/// Off Linux there is no vsock.
#[cfg(not(target_os = "linux"))]
pub(crate) fn serve(_port: u32) -> crate::error::Result<()> {
    crate::error::ArgumentsSnafu {
        reason: "vsock is Linux only",
    }
    .fail()
}

#[cfg(test)]
#[path = "streams.test.rs"]
mod tests;
