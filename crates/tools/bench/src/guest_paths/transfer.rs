//! Bulk bytes each way, by path: the agent's files, a stream to a guest's port, and the guest's
//! network card.
//!
//! The far end of the last two is `agentrun-bench-guest` in the guest, which the bench uploads. Every
//! path moves the same number of bytes, and the side that takes them counts them.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_bench::head::{Figures, Metrics};
use agentrun_bench::levels::error::{NodeSnafu, ReadFileSnafu, Result};
use agentrun_bench::stats::median;
use agentrun_sdk::SandboxId;
use agentrun_sdk::data_plane::{AgentConnection, DownloadOptions, ExecRequest, UploadOptions};
use serde::Serialize;
use snafu::ResultExt as _;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::net::TcpListener;

use crate::Refused;
use crate::node::{Guests, failed, usage};

/// The bytes of one read and one write.
const CHUNK: usize = 256 << 10;
/// What every byte is.
const FILL: u8 = 0x5a;
/// The port of the guest's end.
const PORT: u16 = 7411;
/// Where the guest's end goes: a directory in memory may run no program.
const PROGRAM: &str = "/var/tmp/agentrun-bench-guest";
/// How long the guest's end may take until it listens.
const LISTENS: Duration = Duration::from_secs(10);

/// What is moved, how often, and over what.
#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Args {
    /// The bytes of one transfer.
    #[arg(long, default_value_t = 256 << 20)]
    bytes: u64,
    /// The measured rounds; each moves the bytes once each way over every path.
    #[arg(long, default_value_t = 5)]
    samples: u32,
    /// The rounds before them that are not measured.
    #[arg(long, default_value_t = 1)]
    warmup: u32,
    /// `agentrun-bench-guest`, built for the guest: without it the agent's files alone are measured.
    #[arg(long, value_name = "FILE")]
    guest_program: Option<PathBuf>,
    /// The guest's directory for the file. One in memory leaves the disk out of it.
    #[arg(long, default_value = "/dev/shm")]
    guest_dir: String,
    /// An address of this host that the guest's network lets it dial. The bench listens there, and
    /// the guest's network card is measured. Port 0 takes any.
    #[arg(long, requires = "guest_program")]
    nic_listen: Option<SocketAddr>,
    /// The bound of one transfer, in seconds.
    #[arg(long, default_value_t = 300)]
    bound_secs: u64,
}

impl Args {
    pub(crate) fn check(&self) -> Result<()> {
        if self.samples == 0 || self.bytes == 0 {
            return Err(usage("--samples and --bytes are at least 1".to_owned()));
        }
        Ok(())
    }
}

/// Which way the bytes go, as the guest sees it: `Up` to it, `Down` from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Up,
    Down,
}

/// One transfer over one path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    File(Way),
    Port(Way),
    Nic(Way),
}

impl Kind {
    const ALL: [Kind; 6] = [
        Kind::File(Way::Up),
        Kind::File(Way::Down),
        Kind::Port(Way::Up),
        Kind::Port(Way::Down),
        Kind::Nic(Way::Up),
        Kind::Nic(Way::Down),
    ];

    const fn name(self) -> &'static str {
        match self {
            Kind::File(Way::Up) => "file/up",
            Kind::File(Way::Down) => "file/down",
            Kind::Port(Way::Up) => "port/up",
            Kind::Port(Way::Down) => "port/down",
            Kind::Nic(Way::Up) => "nic/up",
            Kind::Nic(Way::Down) => "nic/down",
        }
    }

    fn runs(self, args: &Args) -> bool {
        match self {
            Kind::File(_) => true,
            Kind::Port(_) => args.guest_program.is_some(),
            Kind::Nic(_) => args.nic_listen.is_some(),
        }
    }
}

/// The processor time that the programs of a node used, in seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
struct Cpu {
    /// The node's own processes.
    node: f64,
    /// The VMMs with their guests.
    vmm: f64,
}

impl Cpu {
    /// What the node's programs on this host used so far; none where the host does not say.
    #[cfg(target_os = "linux")]
    fn now() -> Option<Cpu> {
        let ticks = rustix::param::clock_ticks_per_second() as f64;
        let mut all = Cpu::default();
        for entry in std::fs::read_dir("/proc").ok()?.flatten() {
            let of = |file: &str| std::fs::read(entry.path().join(file)).ok();
            let Some(words) = of("cmdline") else {
                continue;
            };
            let program = words.split(|byte| *byte == 0).next().unwrap_or_default();
            let program = String::from_utf8_lossy(program);
            let Some(role) = role(&program) else {
                continue;
            };
            let used = of("stat")
                .and_then(|stat| {
                    agentrun_bench::density::sample::stat_ticks(&String::from_utf8_lossy(&stat))
                })
                .unwrap_or(0) as f64
                / ticks;
            match role {
                Role::Node => all.node += used,
                Role::Vmm => all.vmm += used,
            }
        }
        Some(all)
    }

    #[cfg(not(target_os = "linux"))]
    fn now() -> Option<Cpu> {
        None
    }

    /// What was used since `before`. A process that ended meanwhile took its time with it.
    fn since(self, before: Cpu) -> Cpu {
        Cpu {
            node: (self.node - before.node).max(0.0),
            vmm: (self.vmm - before.vmm).max(0.0),
        }
    }
}

/// What a program is to a node.
#[cfg(any(target_os = "linux", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Node,
    Vmm,
}

/// The role of the program that a process was started as; a VMM's name may go on with its version.
#[cfg(any(target_os = "linux", test))]
fn role(program: &str) -> Option<Role> {
    let name = program.rsplit('/').next().unwrap_or(program);
    match name {
        "agentrund" => Some(Role::Node),
        name if name.starts_with("firecracker") || name.starts_with("cloud-hypervisor") => {
            Some(Role::Vmm)
        }
        _ => None,
    }
}

/// One transfer.
#[derive(Clone, Copy, Debug, Serialize)]
struct Sample {
    elapsed_ms: f64,
    cpu: Option<Cpu>,
}

/// The transfers of a run, by kind.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Report {
    bytes: u64,
    samples: BTreeMap<&'static str, Vec<Sample>>,
    pub(crate) refused: Vec<Refused>,
}

/// The medians of one kind.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Medians {
    mib_per_s: Option<f64>,
    node_s_per_gib: Option<f64>,
    vmm_s_per_gib: Option<f64>,
}

impl Report {
    fn medians(&self, samples: &[Sample]) -> Medians {
        let mib = self.bytes as f64 / f64::from(1 << 20);
        let per_gib = |used: fn(&Cpu) -> f64| {
            let all = samples.iter().filter_map(|sample| sample.cpu.as_ref());
            median(all.map(used)).map(|seconds| seconds * 1024.0 / mib)
        };
        Medians {
            mib_per_s: median(samples.iter().map(|sample| sample.elapsed_ms))
                .filter(|ms| *ms > 0.0)
                .map(|ms| mib * 1e3 / ms),
            node_s_per_gib: per_gib(|cpu| cpu.node),
            vmm_s_per_gib: per_gib(|cpu| cpu.vmm),
        }
    }

    pub(crate) fn text(&self) -> String {
        let mut text = format!(
            "{:<12} {:>9} {:>12} {:>12}",
            "path", "MiB/s", "node s/GiB", "VMM s/GiB"
        );
        let cell = |value: Option<f64>, digits: usize| {
            value.map_or_else(|| "-".to_owned(), |value| format!("{value:.digits$}"))
        };
        for (name, samples) in &self.samples {
            let medians = self.medians(samples);
            text.push_str(&format!(
                "\n{name:<12} {:>9} {:>12} {:>12}",
                cell(medians.mib_per_s, 0),
                cell(medians.node_s_per_gib, 2),
                cell(medians.vmm_s_per_gib, 2)
            ));
        }
        text
    }
}

impl Figures for &Report {
    fn figures(&self, metrics: &mut Metrics) {
        for (name, samples) in &self.samples {
            let medians = self.medians(samples);
            metrics.higher(format!("{name}/rate"), medians.mib_per_s, "MiB/s");
            metrics.lower(format!("{name}/node_cpu"), medians.node_s_per_gib, "s/GiB");
            metrics.lower(format!("{name}/vmm_cpu"), medians.vmm_s_per_gib, "s/GiB");
        }
    }
}

/// Gives `length` bytes and answers how many the other side says it took.
async fn give(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    length: u64,
) -> std::io::Result<u64> {
    let chunk = vec![FILL; CHUNK];
    let mut left = length;
    while left > 0 {
        let now = left.min(CHUNK as u64);
        stream.write_all(&chunk[..now as usize]).await?;
        left -= now;
    }
    stream.flush().await?;
    stream.read_u64_le().await
}

/// Takes `length` bytes, or as many as come before the stream ends, and says how many they were.
async fn take(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    length: u64,
) -> std::io::Result<u64> {
    let mut buffer = vec![0; CHUNK];
    let mut taken = 0;
    while taken < length {
        let room = (length - taken).min(CHUNK as u64) as usize;
        match stream.read(&mut buffer[..room]).await? {
            0 => break,
            read => taken += read as u64,
        }
    }
    stream.write_all(&taken.to_le_bytes()).await?;
    stream.flush().await?;
    Ok(taken)
}

/// Asks the guest's end for a transfer over `stream`.
async fn ask(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    way: Way,
    length: u64,
) -> std::io::Result<u64> {
    let mut head = vec![if way == Way::Up { b'u' } else { b'd' }];
    head.extend_from_slice(&length.to_le_bytes());
    stream.write_all(&head).await?;
    stream.flush().await?;
    match way {
        Way::Up => give(stream, length).await,
        Way::Down => take(stream, length).await,
    }
}

/// The bench's hold of its guest.
struct Paths<'a> {
    guests: &'a Guests,
    id: &'a SandboxId,
    agent: AgentConnection,
    args: &'a Args,
    /// Where the guest's network card is measured.
    nic: Option<TcpListener>,
}

impl Paths<'_> {
    fn file(&self) -> String {
        format!("{}/agentrun-bench-bytes", self.args.guest_dir)
    }

    /// Puts the guest's program in place and has it listen.
    async fn equip(&self, program: &Path) -> Result<()> {
        let bytes = std::fs::read(program).context(ReadFileSnafu { path: program })?;
        let options = UploadOptions {
            mode: Some(0o755),
            ..UploadOptions::default()
        };
        (self.agent.upload_bytes(PROGRAM, &bytes, &options).await)
            .map_err(|error| failed("the upload of the guest's program", &error))?;
        let listen = format!("127.0.0.1:{PORT}");
        // It runs on when its handle is dropped, and ends with the guest or with `end`.
        let argv = [PROGRAM, "bytes-serve", "--listen", &listen];
        (self.agent.exec(&ExecRequest::new(argv)).await)
            .map_err(|error| failed("the guest's end", &error))?;
        let until = Instant::now() + LISTENS;
        loop {
            match self.port(Way::Up, 1).await {
                Ok(_) => return Ok(()),
                Err(_) if Instant::now() < until => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(reason) => {
                    return NodeSnafu {
                        what: "the guest's end",
                        reason,
                    }
                    .fail();
                }
            }
        }
    }

    /// Ends the guest's end and removes what the run brought.
    async fn end(&self) {
        let script = format!(
            "for p in /proc/[0-9]*; do [ \"$(readlink $p/exe)\" = {at} ] && kill ${{p#/proc/}}; done; \
             rm -f {at} {file}",
            at = PROGRAM,
            file = self.file()
        );
        let _ = self
            .agent
            .run(&ExecRequest::new(["/bin/sh", "-c", &script]))
            .await;
    }

    async fn port(&self, way: Way, length: u64) -> Result<(u64, Duration), String> {
        let client = self.guests.client();
        let said = |error: agentrun_sdk::Error| error.to_string();
        let mut target = (client.data_plane_port(self.id, PORT, None).await).map_err(said)?;
        let mut stream = (client.connect_port(&mut target, PORT).await).map_err(said)?;
        let start = Instant::now();
        let moved = ask(&mut stream, way, length).await;
        Ok((moved.map_err(|error| error.to_string())?, start.elapsed()))
    }

    /// The guest dials the bench: what goes up into the guest is what it takes.
    async fn nic(&self, listener: &TcpListener, way: Way) -> Result<(u64, Duration), String> {
        let address = listener.local_addr().map_err(|error| error.to_string())?;
        let (target, bytes) = (address.to_string(), self.args.bytes.to_string());
        let asked = if way == Way::Up { "down" } else { "up" };
        let argv = [
            PROGRAM,
            "bytes-ask",
            "--target",
            &target,
            "--way",
            asked,
            "--bytes",
            &bytes,
        ];
        let request = ExecRequest::new(argv);
        let served = async {
            let moved = async {
                let (mut stream, _) = listener.accept().await?;
                stream.set_nodelay(true)?;
                let mut head = [0; 9];
                stream.read_exact(&mut head).await?;
                let start = Instant::now();
                let moved = match way {
                    Way::Up => give(&mut stream, self.args.bytes).await,
                    Way::Down => take(&mut stream, self.args.bytes).await,
                }?;
                Ok::<_, std::io::Error>((moved, start.elapsed()))
            };
            moved.await.map_err(|error| error.to_string())
        };
        let dialed = async {
            let output = self.agent.run(&request).await;
            let output = output.map_err(|error| error.to_string())?;
            match output.exit_code {
                0 => Ok(()),
                code => Err(format!(
                    "the guest's end ended with {code}: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                )),
            }
        };
        // A guest that reaches nothing ends its command, and nobody is accepted.
        let (moved, ()) = tokio::try_join!(served, dialed)?;
        Ok(moved)
    }

    /// Moves the bytes once; how many arrived, and how long it took.
    async fn moved(&self, kind: Kind) -> Result<(u64, Duration), String> {
        let said = |error: agentrun_sdk::Error| error.to_string();
        match kind {
            Kind::File(Way::Up) => {
                let source = tokio::io::repeat(FILL).take(self.args.bytes);
                let start = Instant::now();
                let options = UploadOptions::default();
                let done = self.agent.upload(&self.file(), source, &options).await;
                Ok((done.map_err(said)?.bytes, start.elapsed()))
            }
            Kind::File(Way::Down) => {
                let start = Instant::now();
                let sink = tokio::io::sink();
                let options = DownloadOptions::default();
                let done = self.agent.download(&self.file(), sink, &options).await;
                Ok((done.map_err(said)?.bytes, start.elapsed()))
            }
            Kind::Port(way) => self.port(way, self.args.bytes).await,
            Kind::Nic(way) => match &self.nic {
                Some(listener) => self.nic(listener, way).await,
                None => Err("no address to listen on".to_owned()),
            },
        }
    }

    async fn sample(&self, kind: Kind) -> Result<Sample, String> {
        let bound = Duration::from_secs(self.args.bound_secs);
        let before = Cpu::now();
        let (moved, took) = (tokio::time::timeout(bound, self.moved(kind)).await)
            .map_err(|_| format!("it did not end within {} s", bound.as_secs()))??;
        let after = Cpu::now();
        if moved != self.args.bytes {
            return Err(format!("{moved} of {} bytes arrived", self.args.bytes));
        }
        Ok(Sample {
            elapsed_ms: took.as_secs_f64() * 1e3,
            cpu: after.zip(before).map(|(after, before)| after.since(before)),
        })
    }
}

/// Measures every path to `id`.
pub(crate) async fn run(guests: &Guests, id: &SandboxId, args: &Args) -> Result<Report> {
    let agent = (guests.client().agent(id).await)
        .map_err(|error| failed("the connection to the guest's agent", &error))?;
    let nic = match args.nic_listen {
        Some(address) => Some(
            (TcpListener::bind(address).await)
                .map_err(|error| usage(format!("--nic-listen {address}: {error}")))?,
        ),
        None => None,
    };
    let paths = Paths {
        guests,
        id,
        agent,
        args,
        nic,
    };
    let done = async {
        if let Some(program) = &args.guest_program {
            paths.equip(program).await?;
        }
        let mut report = Report {
            bytes: args.bytes,
            samples: BTreeMap::new(),
            refused: Vec::new(),
        };
        for round in 0..args.warmup + args.samples {
            for kind in Kind::ALL.into_iter().filter(|kind| kind.runs(args)) {
                let name = kind.name();
                if report.refused.iter().any(|refused| refused.kind == name) {
                    continue;
                }
                match paths.sample(kind).await {
                    Ok(sample) if round >= args.warmup => {
                        report.samples.entry(name).or_default().push(sample);
                    }
                    Ok(_) => {}
                    Err(reason) => report.refused.push(Refused { kind: name, reason }),
                }
            }
        }
        Ok(report)
    }
    .await;
    paths.end().await;
    done
}

#[cfg(test)]
#[path = "transfer.test.rs"]
mod tests;
