//! `agentrun-bench-hop`: what the two hops of the public path cost, in one process over loopback:
//! the public ingress and a node's owner ingress, each its production code on a runtime of its own,
//! so that the processor time of each is counted alone. The client and the guest are on a third.
//!
//! - `request`: a 2 KiB request with a browser's headers and a 1 KiB answer on kept client connections, by concurrency:
//!   microseconds to the whole answer, and the processor time of each hop for a request.
//! - `up`, `down`: a WebSocket that moves bulk data one way, by the number of tunnels: MiB/s
//!   together, and the processor time of each hop for a GiB.
//! - `dial`: a connection to the owner and one small answer, in clear, over TLS with a session
//!   ticket and with a full handshake.
//!
//! Every case but `dial` runs over a cleartext owner and over a TLS one. It prints one JSON record.

#![forbid(unsafe_code)]

use std::process::ExitCode;
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use agentrun_allocator as _;
use agentrun_bench::stats::Summary;
use agentrun_dp_ingress::{BodySlot, LentBody, OwnerClients, Sent};
use bytes::Bytes;
use cell::{Failure, Pki, PublicPath, placed, sandbox, target};
use clap::Parser;
use futures_util::FutureExt;
use http_body_util::{BodyExt, Empty, Full};
use hyper::Request;
use hyper_util::rt::TokioIo;
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::net::TcpStream;
use tokio::runtime::Runtime;

mod cell;
mod record;

const MIB: usize = 1 << 20;
const REQUEST_BYTES: usize = 2 * 1024;
const ANSWER_BYTES: usize = 1024;
/// What a browser sends beside its request.
const BROWSER_HEADERS: [(&str, &str); 18] = [
    ("connection", "keep-alive"),
    (
        "sec-ch-ua",
        "\"Chromium\";v=\"140\", \"Not=A?Brand\";v=\"24\"",
    ),
    ("sec-ch-ua-mobile", "?0"),
    ("sec-ch-ua-platform", "\"macOS\""),
    (
        "user-agent",
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36",
    ),
    ("content-type", "application/json"),
    ("accept", "application/json, text/plain, */*"),
    ("origin", "https://app.example.com"),
    ("referer", "https://app.example.com/projects/1/files"),
    ("sec-fetch-site", "same-origin"),
    ("sec-fetch-mode", "cors"),
    ("sec-fetch-dest", "empty"),
    ("accept-encoding", "gzip, deflate, br, zstd"),
    ("accept-language", "en-US,en;q=0.9"),
    ("cache-control", "no-cache"),
    ("pragma", "no-cache"),
    ("priority", "u=1, i"),
    (
        "cookie",
        "theme=dark; session=0123456789abcdef0123456789abcdef",
    ),
];
/// What a client writes to a tunnel at once.
const CHUNK_BYTES: usize = 8 * 1024;

/// The flags.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-hop", version)]
struct Flags {
    /// The cases: `request`, `up`, `down`, `dial`.
    #[arg(long, value_delimiter = ',', default_values_t = ["request", "up", "down", "dial"].map(str::to_owned))]
    cases: Vec<String>,
    /// The rounds; the cells of one round run one after the other.
    #[arg(long, default_value_t = 3)]
    rounds: usize,
    /// The requests at once, and the tunnels at once.
    #[arg(long, value_delimiter = ',', default_values_t = [1usize, 64])]
    at_once: Vec<usize>,
    /// The requests of a cell.
    #[arg(long, default_value_t = 20_000)]
    requests: usize,
    /// The MiB all tunnels of a cell move together.
    #[arg(long, default_value_t = 1_024)]
    mib: usize,
    /// The connections of a `dial` cell.
    #[arg(long, default_value_t = 500)]
    dials: usize,
    /// The worker threads of each runtime.
    #[arg(long, default_value_t = 2)]
    workers: usize,
}

/// One round of a cell.
#[derive(Clone, Debug, Default, Serialize)]
struct Round {
    /// The processor time of the public ingress: microseconds a request, or milliseconds a GiB.
    ingress_cpu: f64,
    /// The same of owner ingress.
    owner_cpu: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    p50_us: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    p99_us: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mib_per_second: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
struct Cell {
    case: String,
    hop: &'static str,
    at_once: usize,
    rounds: Vec<Round>,
}

/// A runtime whose processor time can be read.
struct Metered {
    runtime: Runtime,
    workers: usize,
}

impl Metered {
    fn new(name: &str, workers: usize) -> std::io::Result<Self> {
        let workers = workers.max(1);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(workers)
            .thread_name(name)
            .enable_all()
            .build()?;
        Ok(Metered { runtime, workers })
    }

    /// The processor time its workers took so far. One task holds each worker until every worker
    /// has one, so each reads its own thread's clock.
    async fn cpu(&self) -> Result<Duration, Failure> {
        let all = Arc::new(Barrier::new(self.workers));
        let mut sum = Duration::ZERO;
        let reads: Vec<_> = (0..self.workers)
            .map(|_| {
                let all = Arc::clone(&all);
                self.runtime.spawn(async move {
                    all.wait();
                    rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime)
                })
            })
            .collect();
        for read in reads {
            let read = read.await?;
            sum += Duration::new(u64::try_from(read.tv_sec)?, u32::try_from(read.tv_nsec)?);
        }
        Ok(sum)
    }
}

/// A guest port: requests get [`ANSWER_BYTES`]; an upgrade to `/up/<bytes>` reads that many and
/// answers one byte, one to `/down/<bytes>` writes them.
fn guest(stream: DuplexStream) -> futures_util::future::BoxFuture<'static, ()> {
    async move {
        let _ = serve_guest(stream).await;
    }
    .boxed()
}

async fn serve_guest(mut stream: DuplexStream) -> std::io::Result<()> {
    let mut buffer = vec![0u8; 64 * 1024];
    let mut held = 0;
    loop {
        // One request at a time: its head, then the body its length names.
        let end = loop {
            if let Some(end) = head_end(&buffer[..held]) {
                break end;
            }
            let read = stream.read(&mut buffer[held..]).await?;
            if read == 0 {
                return Ok(());
            }
            held += read;
        };
        let head = String::from_utf8_lossy(&buffer[..end]).into_owned();
        let mut path = head.split_whitespace().nth(1).unwrap_or("/").split('/');
        let (way, bytes) = (path.nth(1), path.next().and_then(|n| n.parse().ok()));
        if let (Some(way @ ("up" | "down")), Some(bytes)) = (way, bytes) {
            stream
                .write_all(b"HTTP/1.1 101 Switching Protocols\r\nConnection: upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: bench\r\n\r\n")
                .await?;
            return if way == "up" {
                take(&mut stream, bytes, held - end).await?;
                stream.write_all(b"k").await?;
                stream.shutdown().await
            } else {
                give(&mut stream, bytes, 32 * 1024).await?;
                stream.shutdown().await
            };
        }
        let length: usize = head
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse().ok())?
            })
            .unwrap_or(0);
        while held < end + length {
            let read = stream.read(&mut buffer[held..]).await?;
            if read == 0 {
                return Ok(());
            }
            held += read;
        }
        held = 0;
        let mut answer =
            format!("HTTP/1.1 200 OK\r\nContent-Length: {ANSWER_BYTES}\r\n\r\n").into_bytes();
        answer.resize(answer.len() + ANSWER_BYTES, b'a');
        stream.write_all(&answer).await?;
    }
}

fn head_end(bytes: &[u8]) -> Option<usize> {
    bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|at| at + 4)
}

async fn give<S: AsyncWriteExt + Unpin>(
    stream: &mut S,
    mut bytes: usize,
    chunk: usize,
) -> std::io::Result<()> {
    let data = vec![b'x'; chunk];
    while bytes > 0 {
        let now = bytes.min(chunk);
        stream.write_all(&data[..now]).await?;
        bytes -= now;
    }
    Ok(())
}

async fn take<S: AsyncReadExt + Unpin>(
    stream: &mut S,
    bytes: usize,
    mut held: usize,
) -> std::io::Result<()> {
    let mut buffer = vec![0u8; 64 * 1024];
    while held < bytes {
        let read = stream.read(&mut buffer).await?;
        if read == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        held += read;
    }
    Ok(())
}

/// One tunnel of `bytes`, `way` being `up` or `down`.
async fn tunnel(
    address: std::net::SocketAddr,
    way: &'static str,
    bytes: usize,
) -> Result<(), Failure> {
    let mut stream = TcpStream::connect(address).await?;
    stream.set_nodelay(true)?;
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: app\r\nConnection: upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
        target(&format!("/{way}/{bytes}"))?
    );
    stream.write_all(request.as_bytes()).await?;
    let mut head = Vec::new();
    let end = loop {
        if let Some(end) = head_end(&head) {
            break end;
        }
        if stream.read_buf(&mut head).await? == 0 {
            return Err("the path closed before it answered".into());
        }
    };
    if !head.starts_with(b"HTTP/1.1 101") {
        return Err(format!("no tunnel: {}", String::from_utf8_lossy(&head)).into());
    }
    if way == "up" {
        give(&mut stream, bytes, CHUNK_BYTES).await?;
        take(&mut stream, 1, head.len() - end).await?;
    } else {
        take(&mut stream, bytes, head.len() - end).await?;
    }
    Ok(())
}

/// `requests` requests one after the other on one kept connection; the microseconds of each.
async fn requests(address: std::net::SocketAddr, requests: usize) -> Result<Vec<f64>, Failure> {
    let stream = TcpStream::connect(address).await?;
    stream.set_nodelay(true)?;
    let (mut sender, connection) =
        hyper::client::conn::http1::handshake::<_, Full<Bytes>>(TokioIo::new(stream)).await?;
    tokio::spawn(connection);
    let path = target("/")?;
    let body = Bytes::from(vec![b'b'; REQUEST_BYTES]);
    let mut took = Vec::with_capacity(requests);
    for _ in 0..requests {
        let mut request = Request::builder()
            .method("POST")
            .uri(&path)
            .header("host", "app");
        for (name, value) in BROWSER_HEADERS {
            request = request.header(name, value);
        }
        let request = request.body(Full::new(body.clone()))?;
        let started = Instant::now();
        sender.ready().await?;
        let answer = sender.send_request(request).await?;
        if !answer.status().is_success() {
            return Err(format!("answered {}", answer.status()).into());
        }
        answer.into_body().collect().await?;
        took.push(started.elapsed().as_secs_f64() * 1e6);
    }
    Ok(took)
}

/// The microseconds of one connection to `origin` and its answer to a path it does not serve.
async fn dial(clients: &OwnerClients, origin: &str) -> Result<f64, Failure> {
    let body = Empty::<Bytes>::new()
        .map_err(|never| match never {})
        .boxed_unsync();
    let mut request: Request<LentBody> = Request::new(BodySlot::new(body).lend());
    *request.uri_mut() = format!("{origin}/nothing").parse()?;
    let started = Instant::now();
    match clients.send(origin, &sandbox()?, request).await {
        Sent::Answered(_) => Ok(started.elapsed().as_secs_f64() * 1e6),
        failed => Err(format!("{failed:?}").into()),
    }
}

struct Bench {
    flags: Flags,
    ingress: Metered,
    owner: Metered,
}

impl Bench {
    /// Runs `work` and answers its result and the processor time each hop took, divided by `by`.
    async fn metered<T>(
        &self,
        by: f64,
        work: impl Future<Output = Result<T, Failure>>,
    ) -> Result<(T, Round), Failure> {
        let before = (self.ingress.cpu().await?, self.owner.cpu().await?);
        let done = work.await?;
        let after = (self.ingress.cpu().await?, self.owner.cpu().await?);
        let round = Round {
            ingress_cpu: (after.0 - before.0).as_secs_f64() / by,
            owner_cpu: (after.1 - before.1).as_secs_f64() / by,
            ..Round::default()
        };
        Ok((done, round))
    }

    async fn round(&self, cell: &Cell, path: &PublicPath) -> Result<Round, Failure> {
        let at_once = cell.at_once.max(1);
        if cell.case == "request" {
            let each = self.flags.requests.div_ceil(at_once);
            let all = async {
                let tasks: Vec<_> = (0..at_once)
                    .map(|_| tokio::spawn(requests(path.address, each)))
                    .collect();
                let mut took = Vec::with_capacity(each * at_once);
                for task in tasks {
                    took.extend(task.await??);
                }
                Ok(took)
            };
            let (took, mut round) = self.metered((each * at_once) as f64 / 1e6, all).await?;
            let summary = Summary::of(&took);
            round.p50_us = summary.as_ref().map(|summary| summary.p50);
            round.p99_us = summary.as_ref().map(|summary| summary.p99);
            return Ok(round);
        }
        let way = if cell.case == "up" { "up" } else { "down" };
        let each = (self.flags.mib * MIB).div_ceil(at_once);
        let all = async {
            let started = Instant::now();
            let tasks: Vec<_> = (0..at_once)
                .map(|_| tokio::spawn(tunnel(path.address, way, each)))
                .collect();
            for task in tasks {
                task.await??;
            }
            Ok(started.elapsed())
        };
        let mib = (each * at_once) as f64 / MIB as f64;
        let (took, mut round) = self.metered(mib / 1024.0 / 1e3, all).await?;
        round.mib_per_second = Some(mib / took.as_secs_f64());
        Ok(round)
    }

    async fn dials(&self, hop: &str, path: &PublicPath, pki: &Pki) -> Result<Round, Failure> {
        let connect = Duration::from_secs(5);
        let kept = pki.identity("ingress")?;
        // The first connection of an identity has no session ticket.
        dial(&OwnerClients::new(Some(kept.clone()), connect), &path.owner).await?;
        let all = async {
            let mut took = Vec::with_capacity(self.flags.dials);
            for _ in 0..self.flags.dials {
                let identity = match hop {
                    "tls full" => pki.identity("ingress")?,
                    _ => kept.clone(),
                };
                let clients = OwnerClients::new(Some(identity), connect);
                took.push(dial(&clients, &path.owner).await?);
            }
            Ok(took)
        };
        let (took, mut round) = self.metered(self.flags.dials as f64 / 1e6, all).await?;
        let summary = Summary::of(&took);
        // The caller is this bench, not the ingress.
        round.ingress_cpu = 0.0;
        round.p50_us = summary.as_ref().map(|summary| summary.p50);
        round.p99_us = summary.as_ref().map(|summary| summary.p99);
        Ok(round)
    }

    async fn run(&self) -> Result<Vec<Cell>, Failure> {
        let mut cells = Vec::new();
        for case in &self.flags.cases {
            let hops: &[&'static str] = match case.as_str() {
                "request" | "up" | "down" => &["cleartext", "tls"],
                "dial" => &["cleartext", "tls resumed", "tls full"],
                other => return Err(format!("no case {other}").into()),
            };
            for hop in hops {
                let at_once = if case == "dial" {
                    &[1][..]
                } else {
                    &self.flags.at_once
                };
                cells.extend(at_once.iter().map(|at_once| Cell {
                    case: case.clone(),
                    hop,
                    at_once: *at_once,
                    rounds: Vec::new(),
                }));
            }
        }
        let (owner, ingress) = (self.owner.runtime.handle(), self.ingress.runtime.handle());
        let pki = Pki::new()?;
        let clear = placed(guest, None, owner, ingress).await?;
        let tls = placed(guest, Some(&pki), owner, ingress).await?;
        for path in [&clear, &tls] {
            // The connections are open and the code is warm before the first round.
            requests(path.address, 200).await?;
        }
        for _ in 0..self.flags.rounds.max(1) {
            for cell in &mut cells {
                let path = if cell.hop == "cleartext" {
                    &clear
                } else {
                    &tls
                };
                let round = if cell.case == "dial" {
                    self.dials(cell.hop, path, &pki).await?
                } else {
                    self.round(cell, path).await?
                };
                cell.rounds.push(round);
            }
        }
        Ok(cells)
    }
}

fn bench() -> Result<(), Failure> {
    let flags = Flags::parse();
    let load = Metered::new("load", flags.workers)?;
    let bench = Bench {
        ingress: Metered::new("ingress", flags.workers)?,
        owner: Metered::new("owner", flags.workers)?,
        flags,
    };
    let cells = load.runtime.block_on(bench.run())?;
    record::print("hop", &cells)?;
    Ok(())
}

fn main() -> ExitCode {
    match bench() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("agentrun-bench-hop: {error}");
            ExitCode::FAILURE
        }
    }
}
