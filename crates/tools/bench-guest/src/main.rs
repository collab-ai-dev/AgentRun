//! `agentrun-bench-guest`: the probes and loads a bench runs inside its guests. Each probe window
//! is one JSON line on standard output as it closes, and the run ends with the guest's report.
//!
//! - `probe`: a latency probe by window (the class-isolation bench's probe beside neighbours, and
//!   the network benches' connect and round-trip timings).
//! - `load`: CPU load on some threads, the neighbours a probe runs beside.
//! - `echo`: a TCP or UDP echo server, the far end of a round trip or a hop.
//! - `first-packet`: the time until a first TCP connect succeeds, after a restore.

#![forbid(unsafe_code)]

use std::io::Write as _;
use std::net::{SocketAddr, TcpListener, UdpSocket};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use agentrun_allocator as _;
use clap::{Parser, Subcommand};
use snafu::ResultExt;

mod error;
mod probe;
mod report;
mod serve;

use error::{IoSnafu, ReportSnafu, Result};
use report::GuestReport;

/// The guest side of AgentRun's benches.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-guest", version)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Probe a latency by window.
    Probe {
        /// What to measure.
        #[arg(long, value_enum)]
        kind: probe::ProbeKind,
        /// The echo server or listener of a network probe.
        #[arg(long)]
        target: Option<SocketAddr>,
        /// Each window's length, in milliseconds.
        #[arg(long, default_value_t = 1_000)]
        window_ms: u64,
        /// Windows.
        #[arg(long, default_value_t = 10)]
        windows: u32,
        /// The pause between samples (the sleep of `wakeup`), in microseconds.
        #[arg(long, default_value_t = 1_000)]
        interval_us: u64,
        /// The rounds of work of a `cpu` sample.
        #[arg(long, default_value_t = 10_000)]
        unit: u64,
        /// A network sample's timeout, in milliseconds.
        #[arg(long, default_value_t = 1_000)]
        timeout_ms: u64,
    },
    /// Load CPUs.
    Load {
        /// Threads; every CPU the guest sees where 0.
        #[arg(long, default_value_t = 0)]
        threads: usize,
        /// Seconds.
        #[arg(long, default_value_t = 10)]
        seconds: u64,
    },
    /// Echo TCP or UDP.
    Echo {
        /// Where to listen.
        #[arg(long)]
        listen: SocketAddr,
        /// Echo UDP rather than TCP.
        #[arg(long)]
        udp: bool,
    },
    /// Time the first successful TCP connect.
    FirstPacket {
        /// The listener to reach.
        #[arg(long)]
        target: SocketAddr,
        /// The budget, in milliseconds.
        #[arg(long, default_value_t = 90_000)]
        budget_ms: u64,
        /// The pause between attempts, in milliseconds.
        #[arg(long, default_value_t = 10)]
        interval_ms: u64,
    },
}

fn cpus() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}

fn line(value: &impl serde::Serialize) -> Result<()> {
    let text = serde_json::to_string(value).context(ReportSnafu)?;
    let mut out = std::io::stdout().lock();
    writeln!(out, "{text}")
        .and_then(|()| out.flush())
        .context(IoSnafu {
            what: "writing a report line",
        })
}

fn run(args: Args) -> Result<()> {
    let start = Instant::now();
    let stop = Arc::new(AtomicBool::new(false));
    let report = match args.command {
        Command::Probe {
            kind,
            target,
            window_ms,
            windows,
            interval_us,
            unit,
            timeout_ms,
        } => {
            let spec = probe::ProbeSpec {
                kind,
                target,
                window: Duration::from_millis(window_ms),
                windows,
                interval: Duration::from_micros(interval_us),
                unit,
                timeout: Duration::from_millis(timeout_ms),
            };
            let windows = probe::run(&spec, line)?;
            GuestReport {
                command: "probe",
                cpus: cpus(),
                windows,
                operations: 0,
                elapsed_ms: 0.0,
            }
        }
        Command::Load { threads, seconds } => {
            let threads = if threads == 0 { cpus() } else { threads };
            let operations = serve::load(threads, Duration::from_secs(seconds), &stop);
            GuestReport {
                command: "load",
                cpus: cpus(),
                windows: Vec::new(),
                operations,
                elapsed_ms: 0.0,
            }
        }
        Command::Echo { listen, udp } => {
            if udp {
                let socket = UdpSocket::bind(listen).context(IoSnafu {
                    what: "binding the echo socket",
                })?;
                serve::echo_udp(socket, &stop)?;
            } else {
                let listener = TcpListener::bind(listen).context(IoSnafu {
                    what: "binding the echo listener",
                })?;
                serve::echo_tcp(listener, &stop)?;
            }
            GuestReport {
                command: "echo",
                cpus: cpus(),
                windows: Vec::new(),
                operations: 0,
                elapsed_ms: 0.0,
            }
        }
        Command::FirstPacket {
            target,
            budget_ms,
            interval_ms,
        } => {
            serve::first_packet(
                target,
                Duration::from_millis(budget_ms),
                Duration::from_millis(interval_ms),
            )?;
            GuestReport {
                command: "first-packet",
                cpus: cpus(),
                windows: Vec::new(),
                operations: 1,
                elapsed_ms: 0.0,
            }
        }
    };
    line(&GuestReport {
        elapsed_ms: start.elapsed().as_secs_f64() * 1e3,
        ..report
    })
}

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("agentrun-bench-guest: {error}\n{error:?}");
            ExitCode::FAILURE
        }
    }
}
