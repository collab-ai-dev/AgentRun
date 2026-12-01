//! The guest's other parts of a bench: a CPU load for neighbours, an echo server for round
//! trips and hop timings, and the time to the first outbound packet after a restore.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use snafu::ResultExt;

use crate::error::{BudgetSnafu, IoSnafu, Result};
use crate::probe::work;

/// The unit of work a load counts as one operation.
pub(crate) const LOAD_UNIT: u64 = 100_000;

/// Burns `threads` CPUs until `stop` or `duration`; answers the operations done.
pub(crate) fn load(threads: usize, duration: Duration, stop: &Arc<AtomicBool>) -> u64 {
    let done = Arc::new(AtomicU64::new(0));
    let end = Instant::now() + duration;
    std::thread::scope(|scope| {
        for _ in 0..threads.max(1) {
            let done = Arc::clone(&done);
            let stop = Arc::clone(stop);
            scope.spawn(move || {
                while Instant::now() < end && !stop.load(Ordering::Relaxed) {
                    work(LOAD_UNIT);
                    done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    done.load(Ordering::Relaxed)
}

/// Echoes TCP bytes back on every connection until `stop`; each connection without Nagle.
pub(crate) fn echo_tcp(listener: TcpListener, stop: &Arc<AtomicBool>) -> Result<()> {
    listener.set_nonblocking(true).context(IoSnafu {
        what: "setting the listener non-blocking",
    })?;
    std::thread::scope(|scope| {
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let stop = Arc::clone(stop);
                    scope.spawn(move || echo_stream(stream, &stop));
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => {
                    return Err(error).context(IoSnafu {
                        what: "accepting a connection",
                    });
                }
            }
        }
        Ok(())
    })
}

fn echo_stream(mut stream: TcpStream, stop: &AtomicBool) {
    if stream.set_nonblocking(false).is_err()
        || stream.set_nodelay(true).is_err()
        || stream
            .set_read_timeout(Some(Duration::from_millis(100)))
            .is_err()
    {
        return;
    }
    let mut buffer = [0u8; 16 * 1024];
    while !stop.load(Ordering::Relaxed) {
        match stream.read(&mut buffer) {
            Ok(0) => return,
            Ok(read) => {
                if stream.write_all(&buffer[..read]).is_err() {
                    return;
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => return,
        }
    }
}

/// Echoes datagrams back to their senders until `stop`.
pub(crate) fn echo_udp(socket: UdpSocket, stop: &Arc<AtomicBool>) -> Result<()> {
    socket
        .set_read_timeout(Some(Duration::from_millis(100)))
        .context(IoSnafu {
            what: "bounding the socket's reads",
        })?;
    let mut buffer = [0u8; 64 * 1024];
    while !stop.load(Ordering::Relaxed) {
        match socket.recv_from(&mut buffer) {
            Ok((read, from)) => {
                let _ = socket.send_to(&buffer[..read], from);
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(error) => {
                return Err(error).context(IoSnafu {
                    what: "receiving a datagram",
                });
            }
        }
    }
    Ok(())
}

/// The time until a TCP connect to `target` first succeeds, trying every `interval`, within
/// `budget`: the first outbound packet's path after a restore into another slot.
pub(crate) fn first_packet(
    target: SocketAddr,
    budget: Duration,
    interval: Duration,
) -> Result<Duration> {
    let start = Instant::now();
    loop {
        let left = budget.saturating_sub(start.elapsed());
        if left.is_zero() {
            return BudgetSnafu {
                budget_ms: budget.as_millis() as u64,
            }
            .fail();
        }
        let attempt = left.min(Duration::from_millis(200));
        if TcpStream::connect_timeout(&target, attempt).is_ok() {
            return Ok(start.elapsed());
        }
        std::thread::sleep(interval.min(budget.saturating_sub(start.elapsed())));
    }
}

#[cfg(test)]
#[path = "serve.test.rs"]
mod tests;
