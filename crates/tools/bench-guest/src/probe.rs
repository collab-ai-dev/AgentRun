//! The probes: each takes samples of one operation's latency for a number of windows.
//!
//! `wakeup` sleeps for the interval and measures the overshoot (the scheduler's answer to a
//! class's neighbours); `cpu` times a fixed unit of work; `tcp-connect` times a connect;
//! `tcp-rtt` and `udp-rtt` time one byte's round trip to an echo server.

use std::hint::black_box;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

use snafu::ResultExt;

use crate::error::{ArgumentsSnafu, IoSnafu, Result};
use crate::report::ProbeWindow;

/// What a probe measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum ProbeKind {
    /// The overshoot of a sleep.
    Wakeup,
    /// A fixed unit of work.
    Cpu,
    /// A TCP connect.
    TcpConnect,
    /// One byte's TCP round trip.
    TcpRtt,
    /// One datagram's round trip.
    UdpRtt,
}

impl ProbeKind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            ProbeKind::Wakeup => "wakeup",
            ProbeKind::Cpu => "cpu",
            ProbeKind::TcpConnect => "tcp-connect",
            ProbeKind::TcpRtt => "tcp-rtt",
            ProbeKind::UdpRtt => "udp-rtt",
        }
    }

    fn needs_target(self) -> bool {
        matches!(
            self,
            ProbeKind::TcpConnect | ProbeKind::TcpRtt | ProbeKind::UdpRtt
        )
    }
}

/// A probe's parameters.
#[derive(Clone, Debug)]
pub(crate) struct ProbeSpec {
    pub kind: ProbeKind,
    pub target: Option<SocketAddr>,
    pub window: Duration,
    pub windows: u32,
    pub interval: Duration,
    pub unit: u64,
    pub timeout: Duration,
}

/// Work of `unit` rounds of a xorshift, which the optimizer cannot remove.
pub(crate) fn work(unit: u64) -> u64 {
    let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
    for _ in 0..unit {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
    }
    black_box(x)
}

enum Connection {
    None,
    Tcp(TcpStream),
    Udp(UdpSocket),
}

fn connect(spec: &ProbeSpec, target: SocketAddr) -> std::io::Result<Connection> {
    match spec.kind {
        ProbeKind::TcpRtt => {
            let stream = TcpStream::connect_timeout(&target, spec.timeout)?;
            stream.set_nodelay(true)?;
            stream.set_read_timeout(Some(spec.timeout))?;
            Ok(Connection::Tcp(stream))
        }
        ProbeKind::UdpRtt => {
            let local: SocketAddr = if target.is_ipv4() {
                SocketAddr::from(([0, 0, 0, 0], 0))
            } else {
                SocketAddr::from(([0u16; 8], 0))
            };
            let socket = UdpSocket::bind(local)?;
            socket.connect(target)?;
            socket.set_read_timeout(Some(spec.timeout))?;
            Ok(Connection::Udp(socket))
        }
        _ => Ok(Connection::None),
    }
}

fn sample(spec: &ProbeSpec, connection: &mut Connection) -> std::io::Result<Duration> {
    let start = Instant::now();
    match spec.kind {
        ProbeKind::Wakeup => {
            std::thread::sleep(spec.interval);
            return Ok(start.elapsed().saturating_sub(spec.interval));
        }
        ProbeKind::Cpu => {
            work(spec.unit);
        }
        ProbeKind::TcpConnect => {
            if let Some(target) = spec.target {
                let stream = TcpStream::connect_timeout(&target, spec.timeout)?;
                drop(stream);
            }
        }
        ProbeKind::TcpRtt => {
            if let Connection::Tcp(stream) = connection {
                stream.write_all(&[1])?;
                let mut byte = [0u8; 1];
                stream.read_exact(&mut byte)?;
            }
        }
        ProbeKind::UdpRtt => {
            if let Connection::Udp(socket) = connection {
                socket.send(&[1])?;
                let mut byte = [0u8; 64];
                socket.recv(&mut byte)?;
            }
        }
    }
    Ok(start.elapsed())
}

/// Runs a probe; `emit` sees each window as it closes.
pub(crate) fn run(
    spec: &ProbeSpec,
    mut emit: impl FnMut(&ProbeWindow) -> Result<()>,
) -> Result<Vec<ProbeWindow>> {
    snafu::ensure!(
        spec.windows > 0 && !spec.window.is_zero(),
        ArgumentsSnafu {
            reason: "a probe takes at least one window of some length"
        }
    );
    let target = match (spec.kind.needs_target(), spec.target) {
        (true, None) => {
            return ArgumentsSnafu {
                reason: format!("the {} probe needs --target", spec.kind.name()),
            }
            .fail();
        }
        (_, target) => target,
    };
    let mut connection = match target {
        Some(target) => connect(spec, target).context(IoSnafu {
            what: "connecting the probe",
        })?,
        None => Connection::None,
    };
    let mut windows = Vec::with_capacity(spec.windows as usize);
    for window in 0..spec.windows {
        let end = Instant::now() + spec.window;
        let mut latencies = Vec::new();
        let mut errors = 0;
        while Instant::now() < end {
            match sample(spec, &mut connection) {
                Ok(latency) => latencies.push(latency),
                Err(_) => {
                    errors += 1;
                    // A broken connection is made again for the next sample.
                    if let Some(target) = target {
                        connection = connect(spec, target).unwrap_or(Connection::None);
                    }
                }
            }
            if spec.kind != ProbeKind::Wakeup && !spec.interval.is_zero() {
                std::thread::sleep(spec.interval);
            }
        }
        let closed = ProbeWindow::of(spec.kind.name(), window, latencies, errors);
        emit(&closed)?;
        windows.push(closed);
    }
    Ok(windows)
}

#[cfg(test)]
#[path = "probe.test.rs"]
mod tests;
