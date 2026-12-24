//! `agentrun-bench-desktop`: what a desktop session costs its gateway, over loopback: the production
//! gateway on a runtime of its own, whose processor time is counted alone. The browsers, the owner
//! and the guests are stubs on another.
//!
//! - `down`: guests write records of 16 KiB as fast as they are read, and browsers discard them:
//!   MiB/s together, and the gateway's processor time for a GiB.
//! - `input`: one browser sends 20 bytes and waits for the guest to give them back: microseconds
//!   there and back, and the gateway's processor time for one.
//! - `loaded`: the same beside sessions that run `down`.
//! - `memory`: the resident memory of the whole process, stubs included, before a session and with
//!   the sessions open and used.
//!
//! It prints one JSON report.

#![forbid(unsafe_code)]

use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_allocator as _;
use agentrun_bench::head::{Figures, Head, Metrics};
use agentrun_bench::stats::{Summary, median};
use agentrun_desktop_protocol::{
    CertificatePin, CleanPathAnswer, CleanPathRequest, DesktopProxyAccess, Secret,
};
use agentrun_dp_desktop_gateway::{
    Assets, FileSettings, Gateway, OwnerEndpoints, Owners, Peer, SdkPortConnector,
};
use agentrun_http_server::{ServeBounds, Stop};
use bytes::Bytes;
use clap::Parser;
use futures_util::{SinkExt, StreamExt};
use metered::{Failure, Metered};
use rustls::ServerConfig;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

mod metered;

const MIB: usize = 1 << 20;
const ORIGIN: &str = "https://desktop.example.com";
const SANDBOX: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";
/// A TLS record of screen data.
const RECORD_BYTES: usize = 16 << 10;
/// One event of a mouse.
const EVENT: [u8; 20] = [7; 20];
/// An X.224 connection request for CredSSP, and a guest's confirm.
const X224_REQUEST: [u8; 19] = [
    0x03, 0x00, 0x00, 0x13, 0x0e, 0xe0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x08, 0x00, 0x0b,
    0x00, 0x00, 0x00,
];
const X224_CONFIRM: [u8; 19] = [
    0x03, 0x00, 0x00, 0x13, 0x0e, 0xd0, 0x00, 0x00, 0x12, 0x34, 0x00, 0x02, 0x00, 0x08, 0x00, 0x02,
    0x00, 0x00, 0x00,
];

/// The flags.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-desktop", version)]
struct Flags {
    /// The cases: `down`, `input`, `loaded`, `memory`.
    #[arg(long, value_delimiter = ',', default_values_t = ["down", "input", "loaded", "memory"].map(str::to_owned))]
    cases: Vec<String>,
    /// The rounds; the cells of one round run one after the other.
    #[arg(long, default_value_t = 3)]
    rounds: usize,
    /// The sessions at once of `down`.
    #[arg(long, value_delimiter = ',', default_values_t = [1usize, 16])]
    at_once: Vec<usize>,
    /// The MiB all sessions of a `down` cell move together.
    #[arg(long, default_value_t = 1_024)]
    mib: usize,
    /// The events of an `input` or a `loaded` cell.
    #[arg(long, default_value_t = 20_000)]
    events: usize,
    /// The sessions of a `memory` cell.
    #[arg(long, default_value_t = 128)]
    sessions: usize,
    /// The worker threads of each runtime.
    #[arg(long, default_value_t = 2)]
    workers: usize,
}

/// One round of a cell.
#[derive(Clone, Debug, Default, Serialize)]
struct Round {
    /// The gateway's processor time: milliseconds a GiB, or microseconds an event.
    #[serde(skip_serializing_if = "Option::is_none")]
    gateway_cpu: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    p50_us: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    p99_us: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mib_per_second: Option<f64>,
    /// KiB of resident memory a session.
    #[serde(skip_serializing_if = "Option::is_none")]
    session_kib: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
struct Cell {
    case: String,
    at_once: usize,
    rounds: Vec<Round>,
}

impl Figures for Cell {
    fn figures(&self, metrics: &mut Metrics) {
        let name = |figure: &str| format!("{}/{}/{figure}", self.case, self.at_once);
        let middle =
            |figure: fn(&Round) -> Option<f64>| median(self.rounds.iter().filter_map(figure));
        let cpu = if self.case == "input" { "us" } else { "ms/GiB" };
        metrics.lower(name("gateway cpu"), middle(|round| round.gateway_cpu), cpu);
        metrics.lower(name("p50"), middle(|round| round.p50_us), "us");
        metrics.lower(name("p99"), middle(|round| round.p99_us), "us");
        metrics.lower(name("memory"), middle(|round| round.session_kib), "KiB");
        metrics.higher(name("rate"), middle(|round| round.mib_per_second), "MiB/s");
    }
}

/// The owner and the guests behind it: an upgrade, the RDP listener's greeting and TLS, and then
/// what the first record asks for. `D` and eight bytes are answered with that many bytes, anything
/// else comes back as it is.
async fn guest(mut stream: TcpStream, tls: TlsAcceptor) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await?);
    }
    stream
        .write_all(b"HTTP/1.1 101 Switching Protocols\r\nconnection: upgrade\r\nupgrade: agentrun-vsock\r\n\r\n")
        .await?;
    stream.read_exact(&mut [0u8; X224_REQUEST.len()]).await?;
    stream.write_all(&X224_CONFIRM).await?;
    let mut tls = tls.accept(stream).await?;
    let record = vec![0x5a; RECORD_BYTES];
    let mut buffer = vec![0u8; RECORD_BYTES];
    loop {
        let read = tls.read(&mut buffer).await?;
        match &buffer[..read] {
            [] => return Ok(()),
            [b'D', count @ ..] => {
                let count: [u8; 8] = count.try_into().map_err(std::io::Error::other)?;
                let mut left = usize::try_from(u64::from_be_bytes(count)).unwrap_or(0);
                while left > 0 {
                    let now = left.min(RECORD_BYTES);
                    tls.write_all(&record[..now]).await?;
                    left -= now;
                }
            }
            other => tls.write_all(other).await?,
        }
        tls.flush().await?;
    }
}

struct Path {
    gateway: SocketAddr,
    access: DesktopProxyAccess,
}

type Browser = WebSocketStream<TcpStream>;

impl Path {
    /// A browser whose session is ready.
    async fn browser(&self) -> Result<Browser, Failure> {
        let stream = TcpStream::connect(self.gateway).await?;
        stream.set_nodelay(true)?;
        let mut request = format!("ws://{}/connect", self.gateway).into_client_request()?;
        request.headers_mut().insert("origin", ORIGIN.parse()?);
        let (mut browser, _) = tokio_tungstenite::client_async(request, stream).await?;
        let first = CleanPathRequest::new(&self.access, X224_REQUEST.to_vec())?;
        browser.send(Message::Binary(first.encode().into())).await?;
        match CleanPathAnswer::decode(&binary(&mut browser).await?)? {
            CleanPathAnswer::Response(_) => Ok(browser),
            other => Err(format!("refused: {other:?}").into()),
        }
    }
}

async fn binary(browser: &mut Browser) -> Result<Bytes, Failure> {
    loop {
        match browser.next().await.ok_or("the socket ended")?? {
            Message::Binary(bytes) => return Ok(bytes),
            Message::Ping(_) | Message::Pong(_) => {}
            other => return Err(format!("not a binary message: {other:?}").into()),
        }
    }
}

/// Lets the guest send `bytes` and discards them.
async fn down(browser: &mut Browser, bytes: usize) -> Result<(), Failure> {
    let mut ask = vec![b'D'];
    ask.extend(u64::try_from(bytes)?.to_be_bytes());
    browser.send(Message::Binary(ask.into())).await?;
    let mut left = bytes;
    while left > 0 {
        left = left.saturating_sub(binary(browser).await?.len());
    }
    Ok(())
}

/// Sends `events` one after the other; microseconds until each came back.
async fn input(browser: &mut Browser, events: usize) -> Result<Vec<f64>, Failure> {
    let mut took = Vec::with_capacity(events);
    for _ in 0..events {
        let sent = Instant::now();
        browser
            .send(Message::Binary(Bytes::from_static(&EVENT)))
            .await?;
        let mut back = 0;
        while back < EVENT.len() {
            back += binary(browser).await?.len();
        }
        took.push(sent.elapsed().as_secs_f64() * 1e6);
    }
    Ok(took)
}

/// The resident memory of this process, in KiB.
fn resident_kib() -> Result<f64, Failure> {
    let pid = std::process::id().to_string();
    let shown = agentrun_bench::host::command_output("ps", &["-o", "rss=", "-p", &pid]);
    Ok(shown.ok_or("ps says nothing")?.trim().parse()?)
}

async fn path(gateway_runtime: &Metered, page: &std::path::Path) -> Result<Path, Failure> {
    let key = rcgen::KeyPair::generate()?;
    let params = rcgen::CertificateParams::new(vec!["desktop".to_owned()])?;
    let certificate = params.self_signed(&key)?;
    let pin = CertificatePin::of_certificate(certificate.der());
    let private = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
    let mut config = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![certificate.der().clone()], private)?;
    config.send_tls13_tickets = 0;
    let tls = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let endpoint = format!("http://{}", listener.local_addr()?);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(guest(stream, tls.clone()));
        }
    });

    let settings = format!(
        "browser_origin = {ORIGIN:?}\nowner_endpoints = [{endpoint:?}]\nassets_dir = {page:?}\n\
         max_connections = 4096\nmax_negotiating = 1024\nmax_sessions_per_sandbox = 64\n"
    );
    let mut settings = FileSettings::parse(&settings)?.settle()?;
    settings.limits.max_sessions_per_sandbox = 4_096;
    let owners = Owners::new(OwnerEndpoints::parse(std::slice::from_ref(&endpoint))?);
    let ca = {
        let mut params = rcgen::CertificateParams::new(Vec::<String>::new())?;
        params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        params.self_signed(&key)?.pem()
    };
    let connector = SdkPortConnector::new(Some(ca.as_bytes()), settings.limits.owner)?;
    let assets = Assets::load(page, settings.browser_origin.socket_origin())?;
    let gateway = Gateway::new(settings, owners, connector, assets);
    let bounds = ServeBounds {
        connections: 8_192,
        head: Duration::from_secs(10),
        head_bytes: 16 << 10,
        idle: Duration::from_secs(75),
        stuck: Duration::from_secs(60),
    };
    let address = gateway_runtime.runtime.spawn(async move {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        tokio::spawn(agentrun_http_server::serve(
            listener,
            gateway.router(),
            bounds,
            Stop::default(),
            |peer: &SocketAddr, extensions: &mut http::Extensions| {
                extensions.insert(Peer(peer.ip()));
            },
        ));
        std::io::Result::Ok(address)
    });
    Ok(Path {
        gateway: address.await??,
        access: DesktopProxyAccess {
            sandbox_id: SANDBOX.to_owned(),
            data_plane_endpoint: endpoint,
            connect_ticket: Secret::new("atk1.payload.signature"),
            certificate_sha256: pin,
        },
    })
}

struct Bench {
    flags: Flags,
    gateway: Metered,
    path: Path,
}

impl Bench {
    /// Runs `work` and answers its result and the gateway's processor time, divided by `by`.
    async fn metered<T>(
        &self,
        by: f64,
        work: impl Future<Output = Result<T, Failure>>,
    ) -> Result<(T, Round), Failure> {
        let before = self.gateway.cpu().await?;
        let done = work.await?;
        let took = self.gateway.cpu().await? - before;
        let round = Round {
            gateway_cpu: Some(took.as_secs_f64() / by),
            ..Round::default()
        };
        Ok((done, round))
    }

    async fn down(&self, at_once: usize) -> Result<Round, Failure> {
        let each = (self.flags.mib * MIB).div_ceil(at_once);
        let mut browsers = Vec::new();
        for _ in 0..at_once {
            browsers.push(self.path.browser().await?);
        }
        let all = async {
            let began = Instant::now();
            let tasks: Vec<_> = browsers
                .into_iter()
                .map(|mut browser| tokio::spawn(async move { down(&mut browser, each).await }))
                .collect();
            for task in tasks {
                task.await??;
            }
            Ok(began.elapsed())
        };
        let mib = (each * at_once) as f64 / MIB as f64;
        let (took, mut round) = self.metered(mib / 1024.0 / 1e3, all).await?;
        round.mib_per_second = Some(mib / took.as_secs_f64());
        Ok(round)
    }

    async fn input(&self, beside: usize) -> Result<Round, Failure> {
        let mut busy = Vec::new();
        for _ in 0..beside {
            let mut browser = self.path.browser().await?;
            busy.push(tokio::spawn(async move {
                // Ended when the events are through.
                down(&mut browser, usize::MAX >> 1).await
            }));
        }
        let mut browser = self.path.browser().await?;
        let events = self.flags.events;
        let (took, mut round) = self
            .metered(events as f64 / 1e6, input(&mut browser, events))
            .await?;
        for task in busy {
            task.abort();
        }
        let summary = Summary::of(&took);
        round.p50_us = summary.as_ref().map(|summary| summary.p50);
        round.p99_us = summary.as_ref().map(|summary| summary.p99);
        if beside > 0 {
            // It is that of the other sessions.
            round.gateway_cpu = None;
        }
        Ok(round)
    }

    async fn memory(&self, sessions: usize) -> Result<Round, Failure> {
        let before = resident_kib()?;
        let mut browsers = Vec::new();
        for _ in 0..sessions {
            let mut browser = self.path.browser().await?;
            input(&mut browser, 4).await?;
            down(&mut browser, MIB / 4).await?;
            browsers.push(browser);
        }
        let more = resident_kib()? - before;
        Ok(Round {
            session_kib: Some(more / sessions as f64),
            ..Round::default()
        })
    }

    async fn run(&self) -> Result<Vec<Cell>, Failure> {
        let mut cells = Vec::new();
        for case in &self.flags.cases {
            let at_once = match case.as_str() {
                "down" => self.flags.at_once.clone(),
                "input" => vec![1],
                "loaded" => vec![4],
                "memory" => vec![self.flags.sessions],
                other => return Err(format!("no case {other}").into()),
            };
            cells.extend(at_once.into_iter().map(|at_once| Cell {
                case: case.clone(),
                at_once: at_once.max(1),
                rounds: Vec::new(),
            }));
        }
        for _ in 0..self.flags.rounds.max(1) {
            for cell in &mut cells {
                cell.rounds.push(match cell.case.as_str() {
                    "down" => self.down(cell.at_once).await?,
                    "input" => self.input(0).await?,
                    "loaded" => self.input(cell.at_once).await?,
                    _ => self.memory(cell.at_once).await?,
                });
            }
        }
        Ok(cells)
    }
}

fn bench() -> Result<(), Failure> {
    let flags = Flags::parse();
    let head = Head::open("desktop", false);
    let page = std::env::temp_dir().join(format!("agentrun-bench-desktop-{}", std::process::id()));
    std::fs::create_dir(&page)?;
    std::fs::write(page.join("index.html"), "<!doctype html>")?;
    let load = Metered::new("load", flags.workers)?;
    let gateway = Metered::new("gateway", flags.workers)?;
    let cells = load.runtime.block_on(async {
        let path = path(&gateway, &page).await?;
        let bench = Bench {
            flags,
            gateway,
            path,
        };
        let cells = bench.run().await;
        // A runtime ends outside of another.
        bench.gateway.runtime.shutdown_background();
        cells
    });
    std::fs::remove_dir_all(&page)?;
    head.print(&cells?)?;
    Ok(())
}

fn main() -> ExitCode {
    match bench() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("agentrun-bench-desktop: {error}");
            ExitCode::FAILURE
        }
    }
}
