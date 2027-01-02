//! The host's end of the guest's streams: a dial of its port, and what a stream asks for.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use agentrun_bench::levels::error::Result;

use crate::vmm::{PORT, Vmm, failed};

/// The longest that a stream may stand still before its load has failed.
pub(crate) const STALLED: Duration = Duration::from_secs(30);

/// What a stream asks the guest's program for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    /// Each byte comes back, until the host's end.
    Echo,
    /// The guest takes so many bytes and says how many came.
    Up(u64),
    /// The guest gives so many bytes and ends its side, and takes what comes until the host's end.
    Down(u64),
    /// The guest reads nothing for so many milliseconds, and then all.
    Pause(u64),
    /// The guest closes after so many milliseconds.
    Close(u64),
    /// Each byte is answered with what the guest counted.
    Counts,
}

impl Ask {
    fn bytes(self) -> [u8; 9] {
        let (what, number) = match self {
            Ask::Echo => (b'e', 0),
            Ask::Up(bytes) => (b'u', bytes),
            Ask::Down(bytes) => (b'd', bytes),
            Ask::Pause(millis) => (b'p', millis),
            Ask::Close(millis) => (b'c', millis),
            Ask::Counts => (b'q', 0),
        };
        let mut head = [0; 9];
        head[0] = what;
        head[1..].copy_from_slice(&number.to_le_bytes());
        head
    }
}

/// What the guest counted since it began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    /// The interrupts of the device's receive queue.
    pub(crate) received: u64,
    /// The interrupts of its transmit queue.
    pub(crate) sent: u64,
    /// The connections that the guest has open, the one that asks among them.
    pub(crate) open: u64,
    /// The bytes that came after the guest had ended its side.
    pub(crate) late: u64,
}

/// The guest behind a VMM's socket.
#[derive(Clone, Debug)]
pub(crate) struct Guest {
    socket: PathBuf,
}

impl Guest {
    pub(crate) fn behind(socket: PathBuf) -> Self {
        Guest { socket }
    }

    /// A stream to `port` of the guest, or none where the device or the guest refuses it.
    pub(crate) fn dial(&self, port: u32) -> io::Result<Option<UnixStream>> {
        let mut stream = UnixStream::connect(&self.socket)?;
        stream.set_read_timeout(Some(STALLED))?;
        stream.set_write_timeout(Some(STALLED))?;
        let mut answer = Vec::new();
        let asked = stream
            .write_all(format!("CONNECT {port}\n").as_bytes())
            .and_then(|()| {
                // A byte at a time: what follows the line is the guest's.
                let mut byte = [0];
                while answer.len() < 32 && stream.read(&mut byte)? > 0 {
                    answer.push(byte[0]);
                    if byte == *b"\n" {
                        break;
                    }
                }
                Ok(())
            });
        match asked {
            Ok(()) if answer.starts_with(b"OK ") => Ok(Some(stream)),
            Ok(()) if answer.is_empty() => Ok(None),
            Ok(()) => Err(io::Error::other(format!(
                "the device answered `{}`",
                answer.escape_ascii()
            ))),
            Err(error) if broken(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// A stream that asks for `what`.
    pub(crate) fn ask(&self, what: Ask) -> io::Result<UnixStream> {
        let mut stream = self
            .dial(PORT)?
            .ok_or_else(|| io::Error::other("the dial of the guest's port was refused"))?;
        stream.write_all(&what.bytes())?;
        Ok(stream)
    }

    /// The stream that reads the guest's counts, once the guest serves.
    pub(crate) fn once_up(&self, vmm: &mut Vmm) -> Result<Counting> {
        let deadline = Instant::now() + STALLED;
        loop {
            let why = match self.ask(Ask::Counts) {
                Ok(stream) => return Ok(Counting(stream)),
                Err(error) => error,
            };
            if !vmm.runs() || Instant::now() >= deadline {
                return Err(failed("the guest's start", format!("{why}\n{}", vmm.log())));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Whether the other side ended a stream without taking all of it.
pub(crate) fn broken(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::ConnectionReset | io::ErrorKind::BrokenPipe
    )
}

/// The stream that reads the guest's counts.
#[derive(Debug)]
pub(crate) struct Counting(UnixStream);

impl Counting {
    pub(crate) fn read(&mut self) -> io::Result<Counts> {
        self.0.write_all(b"?")?;
        let mut number = || {
            let mut bytes = [0; 8];
            self.0.read_exact(&mut bytes)?;
            io::Result::Ok(u64::from_le_bytes(bytes))
        };
        Ok(Counts {
            received: number()?,
            sent: number()?,
            open: number()?,
            late: number()?,
        })
    }
}

#[cfg(test)]
#[path = "guest.test.rs"]
mod tests;
