//! `agentrun-bench-guest`: the probes and loads a bench runs inside its guests. Each probe window
//! is one JSON line on standard output as it closes, and the run ends with the guest's report.
//!
//! - `probe`: a latency probe by window (the class-isolation bench's probe beside neighbours, and
//!   the network benches' connect and round-trip timings).
//! - `load`: CPU load on some threads, the neighbours a probe runs beside.
//! - `echo`: a TCP or UDP echo server, the far end of a round trip or a hop.
//! - `answer`: an HTTP/1.0 service that answers each request and closes, the far end of a port
//!   stream whose end is checked; a WebSocket's bytes come back.
//! - `bytes-serve`, `bytes-ask`: either end of a bulk transfer over TCP; the side that dials says how
//!   many bytes go which way, and answers one JSON line.
//! - `first-packet`: the time until a first TCP connect succeeds, after a restore.
//! - `vsock-connect`, `dns-query`, `sweep`, `udp-ask`: what the guest reaches (isolation checks);
//!   each answers one JSON line, the last one written.
//! - `listen`: a TCP and UDP listener on a port of every IPv4 address, a banner to each peer and a
//!   line for each, until killed.
//! - `selfcheck`: the self-check's writer: acknowledged values on a direct-I/O disk file and in
//!   anonymous memory, scanned on request; one line per write and no report.
//! - `vsock-serve`: the guest's end of the vsock device's loads; it can be the guest's first and only
//!   process.
//! - `freeze`: a filesystem that stands still for a time; one JSON line once it does.
//! - `disk-fill`, `disk`: a file of random bytes, and a load of synced writes or of mixed direct
//!   I/O over it, whose longest request is named; one JSON line.

#![deny(unsafe_code)]

use std::io::Write as _;
use std::net::{IpAddr, SocketAddr, TcpListener, UdpSocket};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use agentrun_allocator as _;
use clap::{Parser, Subcommand};
use snafu::ResultExt;

mod bytes;
mod disk;
mod error;
mod freeze;
mod outage;
mod probe;
mod reach;
mod report;
mod selfcheck;
mod serve;
// Only Linux has vsock; the logic is tested on every host.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod streams;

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
    /// Answer each HTTP request with HTTP/1.0 and close.
    Answer {
        /// Where to listen.
        #[arg(long)]
        listen: SocketAddr,
    },
    /// Give or take the bytes that each TCP peer asks for, until killed.
    BytesServe {
        /// Where to listen.
        #[arg(long)]
        listen: SocketAddr,
    },
    /// Dial a `bytes-serve` and move bytes.
    BytesAsk {
        #[arg(long)]
        target: SocketAddr,
        #[arg(long, value_enum)]
        way: bytes::Way,
        #[arg(long)]
        bytes: u64,
    },
    /// Dial a vsock port.
    VsockConnect {
        /// The context ID: 2 is the host.
        #[arg(long)]
        cid: u32,
        #[arg(long)]
        port: u32,
        /// The bound, in milliseconds.
        #[arg(long, default_value_t = 3_000)]
        bound_ms: u64,
    },
    /// Serve the streams of the vsock device's loads until killed.
    VsockServe {
        #[arg(long)]
        port: u32,
    },
    /// Ask a resolver one question over UDP.
    DnsQuery {
        #[arg(long)]
        resolver: SocketAddr,
        #[arg(long)]
        name: String,
        /// 1 for `A`, 65 for `HTTPS`.
        #[arg(long, default_value_t = 1)]
        qtype: u16,
        #[arg(long, default_value_t = 3_000)]
        bound_ms: u64,
    },
    /// Try addresses over TCP and UDP at one port, and with ICMP echoes, all at once.
    Sweep {
        /// Addresses, each an address or an IPv4 prefix of /16 or longer.
        #[arg(long, num_args = 1.., required = true)]
        targets: Vec<String>,
        #[arg(long)]
        port: u16,
        /// Each probe's bound, in milliseconds.
        #[arg(long, default_value_t = 1_000)]
        bound_ms: u64,
        /// Addresses tried at once.
        #[arg(long, default_value_t = 256)]
        parallel: usize,
        /// Name every address's outcome, not only those that answered.
        #[arg(long)]
        all: bool,
    },
    /// Send one datagram and wait for its answer.
    UdpAsk {
        #[arg(long)]
        target: SocketAddr,
        #[arg(long, default_value_t = 3_000)]
        timeout_ms: u64,
    },
    /// Listen on a port of every IPv4 address over TCP and UDP until killed.
    Listen {
        #[arg(long)]
        port: u16,
        /// What each peer is written.
        #[arg(long, default_value = "agentrun-listen")]
        banner: String,
    },
    /// The self-check's writer, until `<dir>/stop` exists.
    Selfcheck {
        /// Where its stop, dump and scan files are.
        #[arg(long)]
        dir: std::path::PathBuf,
        /// Its disk file, written with direct I/O.
        #[arg(long)]
        disk: std::path::PathBuf,
        #[arg(long, default_value_t = 4096)]
        disk_units: usize,
        /// The anonymous memory it writes, in MiB.
        #[arg(long, default_value_t = 256)]
        memory_mib: u64,
        /// The sleep after each pair of random writes, in microseconds.
        #[arg(long, default_value_t = 4000)]
        pace_us: u64,
    },
    /// Freeze a filesystem for a time.
    Freeze {
        /// Directories: the filesystem of the first that takes a freeze is held.
        #[arg(required = true)]
        places: Vec<std::path::PathBuf>,
        #[arg(long, default_value_t = 5)]
        seconds: u64,
    },
    /// Fill a file with random bytes and sync it.
    DiskFill {
        #[arg(long)]
        file: std::path::PathBuf,
        #[arg(long, default_value_t = 512)]
        mib: u64,
    },
    /// Load the disk of a filled file.
    Disk {
        #[arg(long)]
        file: std::path::PathBuf,
        #[arg(long, value_enum)]
        load: disk::DiskLoad,
        #[arg(long, default_value_t = 20)]
        seconds: u64,
    },
    /// Write a file and read the image with direct I/O until `<dir>/stop` exists, then say what
    /// failed, what waited and what was wrong.
    Outage {
        #[command(flatten)]
        plan: OutageArgs,
    },
    /// Read the slots of an ended `outage` back: each must hold its last round.
    OutageCheck {
        #[command(flatten)]
        plan: OutageArgs,
        #[arg(long)]
        round: u64,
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

/// Where a guest writes and reads through an outage.
#[derive(Clone, Debug, clap::Args)]
struct OutageArgs {
    /// Where its stop file is.
    #[arg(long)]
    dir: std::path::PathBuf,
    /// The file it writes.
    #[arg(long)]
    file: std::path::PathBuf,
    /// The slots of the file, 64 KiB each.
    #[arg(long, default_value_t = 128)]
    slots: usize,
    /// Tells this guest's slots from another's.
    #[arg(long)]
    guest: u8,
    /// The part of the image that it reads.
    #[arg(long, default_value = "/usr")]
    image: std::path::PathBuf,
    /// The disk that it reads through.
    #[arg(long, default_value = "/dev/vda")]
    disk: std::path::PathBuf,
}

impl From<&OutageArgs> for outage::Plan {
    fn from(args: &OutageArgs) -> outage::Plan {
        outage::Plan {
            dir: args.dir.clone(),
            file: args.file.clone(),
            slots: args.slots,
            guest: args.guest,
            image: args.image.clone(),
            disk: args.disk.clone(),
        }
    }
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

/// Runs a command that answers one line at the most and no report of the guest; none for another.
fn one_line(command: &Command, stop: &Arc<AtomicBool>) -> Option<Result<()>> {
    Some(match command {
        Command::VsockConnect {
            cid,
            port,
            bound_ms,
        } => line(&reach::vsock_connect(
            *cid,
            *port,
            Duration::from_millis(*bound_ms),
        )),
        Command::VsockServe { port } => streams::serve(*port),
        Command::DnsQuery {
            resolver,
            name,
            qtype,
            bound_ms,
        } => line(&reach::dns_query(
            *resolver,
            name,
            *qtype,
            Duration::from_millis(*bound_ms),
        )),
        Command::Sweep {
            targets,
            port,
            bound_ms,
            parallel,
            all,
        } => {
            let mut addresses: Vec<IpAddr> = Vec::new();
            for target in targets {
                if target.contains('/') {
                    match reach::addresses_of(target) {
                        Ok(more) => addresses.extend(more),
                        Err(error) => return Some(Err(error)),
                    }
                } else {
                    match target.parse() {
                        Ok(address) => addresses.push(address),
                        Err(_) => {
                            return Some(
                                error::ArgumentsSnafu {
                                    reason: format!("`{target}` is not an address"),
                                }
                                .fail(),
                            );
                        }
                    }
                }
            }
            line(&reach::sweep(
                &addresses,
                *port,
                Duration::from_millis(*bound_ms),
                *parallel,
                *all,
            ))
        }
        Command::BytesServe { listen } => TcpListener::bind(listen)
            .context(IoSnafu {
                what: "binding the listener",
            })
            .and_then(|listener| bytes::serve(listener, stop)),
        Command::BytesAsk { target, way, bytes } => {
            bytes::ask(*target, *way, *bytes).and_then(|moved| line(&moved))
        }
        Command::UdpAsk { target, timeout_ms } => {
            line(&reach::ask_udp(*target, Duration::from_millis(*timeout_ms)))
        }
        Command::Listen { port, banner } => reach::listen(*port, banner, stop, |heard| {
            let _ = line(heard);
        }),
        Command::Selfcheck {
            dir,
            disk,
            disk_units,
            memory_mib,
            pace_us,
        } => selfcheck::run(
            &selfcheck::Plan {
                dir: dir.clone(),
                disk: disk.clone(),
                disk_units: *disk_units,
                memory_units: (*memory_mib as usize) * (1 << 20) / selfcheck::UNIT,
                pace: Duration::from_micros(*pace_us),
            },
            |text| {
                let mut out = std::io::stdout().lock();
                writeln!(out, "{text}")
                    .and_then(|()| out.flush())
                    .context(IoSnafu {
                        what: "writing an acknowledgement",
                    })
            },
        ),
        Command::Freeze { places, seconds } => {
            freeze::run(places, Duration::from_secs(*seconds), |frozen| line(frozen))
        }
        Command::DiskFill { file, mib } => disk::fill(file, mib << 20),
        Command::Disk {
            file,
            load,
            seconds,
        } => disk::run(file, *load, Duration::from_secs(*seconds)).and_then(|report| line(&report)),
        Command::Outage { plan } => outage::run(&plan.into()).and_then(|report| line(&report)),
        Command::OutageCheck { plan, round } => {
            outage::check(&plan.into(), *round).and_then(|report| line(&report))
        }
        _ => return None,
    })
}

fn run(args: Args) -> Result<()> {
    let start = Instant::now();
    let stop = Arc::new(AtomicBool::new(false));
    if let Some(answered) = one_line(&args.command, &stop) {
        return answered;
    }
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
        Command::Answer { listen } => {
            let listener = TcpListener::bind(listen).context(IoSnafu {
                what: "binding the HTTP listener",
            })?;
            serve::answer_http(listener, &stop)?;
            GuestReport {
                command: "answer",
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
        Command::VsockConnect { .. }
        | Command::VsockServe { .. }
        | Command::DnsQuery { .. }
        | Command::Sweep { .. }
        | Command::UdpAsk { .. }
        | Command::Listen { .. }
        | Command::Selfcheck { .. }
        | Command::Freeze { .. }
        | Command::BytesServe { .. }
        | Command::BytesAsk { .. }
        | Command::DiskFill { .. }
        | Command::Disk { .. }
        | Command::Outage { .. }
        | Command::OutageCheck { .. } => {
            return error::ArgumentsSnafu {
                reason: "the command answers on its own",
            }
            .fail();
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
