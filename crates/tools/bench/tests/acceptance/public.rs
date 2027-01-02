//! The public ingress before a cell, and `r2.key-change`: the ticket key and the key of the
//! forwarded metadata change in the runbook's order while requests and open sockets pass through
//! both ingresses, and none of them notices.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use agentrun_dp_ingress::{Drain, IngressConfig, NodeTableFile, Reloader, serve};
use agentrun_sdk::data_plane::ExecRequest;
use agentrun_sdk::{Client, SandboxId};
use agentrun_ticket::{KeyId, KeySet, OfflineVerifier, TicketIssuer, now_secs};
use parking_lot::Mutex;
use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::node::{FORWARDING_KEY, free_port, secret, until};
use crate::runner::{Outcome, Scenario};
use crate::steps::{Ctx, boot_request, id_of, model};

/// The second ticket key's seed and the second forwarding key: 32 bytes each.
const NEXT_SEED: &str = "HxwdGhsYGRYXFBUSExAREg8MDQoLCAkGBwQFAgMAASA";
const NEXT_FORWARDING_KEY: &str = "IB8eHRwbGhkYFxYVFBMSERAPDg0MCwoJCAcGBQQDAgE";
/// The guest's port, its HTTP service on it.
const PORT: u16 = 18_080;
/// The workers and what each asks for in a second: 500 requests a second. A guest forwards 256
/// connections at once, so the workers and the sockets together stay below that.
const WORKERS: u32 = 20;
const EACH_PER_SEC: u32 = 25;
/// The sockets held open over the whole change.
const SOCKETS: usize = 200;
/// How long the load runs under each state of the keys.
const UNDER_LOAD: Duration = Duration::from_secs(3);

pub fn catalog() -> Vec<Scenario> {
    vec![
        Scenario::run(
            "r2.key-change",
            "R2",
            "Both keys of the ingress path change under requests and open sockets: none is refused or cut",
            key_change,
        )
        .within(Duration::from_secs(300)),
        Scenario::run(
            "r2.ways-to-a-port",
            "R2",
            "One list of exchanges with a guest's port is answered alike by the node's ingress alone and by the public ingress before it, in cleartext and over TLS",
            crate::ways::ways_to_a_port,
        ),
    ]
}

/// The public ingress before the cell's first replica, on the cell's runtime.
pub struct Ingress {
    pub address: SocketAddr,
    path: PathBuf,
    text: String,
    key: PathBuf,
    stop: watch::Sender<bool>,
}

impl Ingress {
    /// Starts it with the sandboxes' hosts below `domain`.
    pub fn start(cell: &Cell, domain: &str) -> Result<Ingress, String> {
        let address = SocketAddr::from(([127, 0, 0, 1], free_port()?));
        let key = cell.root.join("s").join("forwarding");
        secret(&key, FORWARDING_KEY)?;
        let path = cell.root.join("ingress.toml");
        let text = format!(
            r#"listen = "{address}"
sdk_domain = "{domain}"
metadata_key_file = "{key}"

[control_plane]
endpoints = ["http://{replica}"]
service_token_file = "{token}"
node_table_file = "{table}"
"#,
            key = key.display(),
            replica = cell.replicas[0].address,
            token = cell.root.join("s").join("dp").display(),
            table = cell.root.join("ingress-nodes.json").display(),
        );
        let text = if cell.owner_tls {
            let files = cell.identity_for("ingress", &["localhost"])?;
            format!(
                "{text}\n[tls]\ncertificate = \"{}\"\nkey = \"{}\"\nca = \"{}\"\n",
                files.certificate.display(),
                files.key.display(),
                files.ca.display()
            )
        } else {
            text
        };
        let (stop, stopped) = watch::channel(false);
        let ingress = Ingress {
            address,
            path,
            text,
            key,
            stop,
        };
        let public = std::fs::read_to_string(cell.root.join("tickets/k1.pub")).ctx("ticket key")?;
        ingress.name_keys(&[("k1", public.trim())])?;
        cell.block_on(async {
            let config = IngressConfig::load(&ingress.path).ctx("the ingress's file")?;
            let table = NodeTableFile::new(config.control_plane.node_table_file.clone());
            let reloader =
                Reloader::start(ingress.path.clone(), config, table.load(), Drain::new())
                    .ctx("start the ingress")?;
            let public = Arc::clone(reloader.ingress());
            tokio::spawn(Arc::clone(public.owners()).run_refresh(stopped.clone()));
            let hangup = signal(SignalKind::hangup()).ctx("catch a hang-up")?;
            tokio::spawn(reloader.run(hangup, stopped.clone()));
            let listener = tokio::net::TcpListener::bind(address)
                .await
                .ctx("the ingress's listener")?;
            tokio::spawn(serve(listener, public));
            Ok::<_, String>(())
        })?;
        Ok(ingress)
    }

    /// Writes its file with these ticket keys.
    fn name_keys(&self, keys: &[(&str, &str)]) -> Outcome {
        let keys: Vec<String> = keys
            .iter()
            .map(|(kid, public)| format!("{{ kid = \"{kid}\", public_key = \"{public}\" }}"))
            .collect();
        let text = format!("ticket_keys = [{}]\n{}", keys.join(", "), self.text);
        std::fs::write(&self.path, text).ctx("write the ingress's file")
    }
}

impl Drop for Ingress {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
    }
}

/// Asks this process's ingress to read its files again, as a service manager does.
fn hang_up_own() -> Outcome {
    rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::HUP)
        .ctx("signal the ingress")
}

/// The load of the change and what went wrong under it.
struct Load {
    ingress: SocketAddr,
    id: SandboxId,
    /// The ticket that requests carry, renewed as a client renews its own.
    ticket: Mutex<String>,
    stop: AtomicBool,
    served: AtomicU64,
    echoed: AtomicU64,
    faults: Mutex<Vec<String>>,
}

impl Load {
    fn target(&self, ticket: &str) -> String {
        format!("/sandbox/{}/{PORT}/?cap={ticket}", self.id)
    }

    fn fault(&self, what: String) {
        self.faults.lock().push(what);
    }

    /// The first lines of what a request with `ticket` is answered.
    async fn ask(&self, ticket: &str) -> Result<String, String> {
        let exchange = async {
            let mut stream = TcpStream::connect(self.ingress).await?;
            let request = format!(
                "GET {} HTTP/1.1\r\nHost: ingress.localhost\r\nConnection: close\r\n\r\n",
                self.target(ticket)
            );
            stream.write_all(request.as_bytes()).await?;
            let mut answer = Vec::new();
            stream.read_to_end(&mut answer).await?;
            Ok::<_, std::io::Error>(String::from_utf8_lossy(&answer).into_owned())
        };
        tokio::time::timeout(Duration::from_secs(20), exchange)
            .await
            .map_err(|_| "no answer within 20 s".to_owned())?
            .map_err(|error| error.to_string())
    }

    /// Whether a request with `ticket` reaches the guest.
    async fn serves(&self, ticket: &str) -> bool {
        self.ask(ticket)
            .await
            .is_ok_and(|answer| answer.starts_with("HTTP/1.1 200 "))
    }

    /// One worker: a request at each tick, with the ticket of the moment.
    async fn requests(self: Arc<Load>) {
        let mut tick = tokio::time::interval(Duration::from_secs(1) / EACH_PER_SEC);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        while !self.stop.load(Ordering::Relaxed) {
            tick.tick().await;
            let ticket = self.ticket.lock().clone();
            match self.ask(&ticket).await {
                Ok(answer)
                    if answer.starts_with("HTTP/1.1 200 ")
                        && answer.contains("agentrun-answer") =>
                {
                    self.served.fetch_add(1, Ordering::Relaxed);
                }
                Ok(answer) => {
                    self.fault(
                        answer
                            .lines()
                            .take(1)
                            .chain(answer.lines().last())
                            .collect(),
                    );
                }
                Err(error) => self.fault(format!("a request: {error}")),
            }
        }
    }

    /// A socket opened with the first ticket.
    async fn open(&self) -> Result<TcpStream, String> {
        let ticket = self.ticket.lock().clone();
        let mut stream = TcpStream::connect(self.ingress).await.ctx("dial")?;
        let request = format!(
            "GET {} HTTP/1.1\r\nHost: ingress.localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
            self.target(&ticket)
        );
        stream
            .write_all(request.as_bytes())
            .await
            .ctx("a handshake")?;
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(stream.read_u8().await.ctx("a handshake's answer")?);
        }
        ensure!(
            head.starts_with(b"HTTP/1.1 101 "),
            "a handshake is answered {}",
            String::from_utf8_lossy(&head)
        );
        Ok(stream)
    }

    /// One socket: its bytes come back, once a second, until the load stops.
    async fn socket(self: Arc<Load>, mut stream: TcpStream, number: usize) {
        for turn in 0u64.. {
            let message = format!("{number:04}-{turn:08}");
            let echo = async {
                stream.write_all(message.as_bytes()).await?;
                let mut echoed = vec![0u8; message.len()];
                stream.read_exact(&mut echoed).await?;
                Ok::<_, std::io::Error>(echoed == message.as_bytes())
            };
            match tokio::time::timeout(Duration::from_secs(20), echo).await {
                Ok(Ok(true)) => {
                    self.echoed.fetch_add(1, Ordering::Relaxed);
                }
                other => return self.fault(format!("socket {number} at turn {turn}: {other:?}")),
            }
            if self.stop.load(Ordering::Relaxed) {
                return;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    /// Fails with the first fault so far.
    fn check(&self, when: &str) -> Outcome {
        let faults = self.faults.lock();
        ensure!(
            faults.is_empty(),
            "{when}: {} faults after {} requests, the first: {}",
            faults.len(),
            self.served.load(Ordering::Relaxed),
            faults[0]
        );
        Ok(())
    }
}

/// A ticket for the guest's port from the cell.
async fn renew(client: &Client, id: &SandboxId) -> Result<String, String> {
    let request = model(json!({"port": PORT, "ttl_secs": 600}))?;
    let ticket = client.issue_ingress_ticket(id, &request).await;
    Ok(ticket.ctx("an ingress ticket")?.ticket)
}

/// The requests that the node opened with its first and its second forwarding key.
fn opened(metrics: SocketAddr) -> Result<(u64, u64), String> {
    let answer = crate::raw::call(metrics, "GET", "/metrics", "", &[], None)?;
    let text = answer.body.as_str().unwrap_or_default().to_owned();
    let of = |key: &str| {
        let name = format!("agentrun_net_forwarded_total{{key=\"{key}\"}} ");
        text.lines()
            .find_map(|line| line.strip_prefix(name.as_str()))
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(0)
    };
    Ok((of("first"), of("second")))
}

fn key_change() -> Outcome {
    crate::real::needs_real("a network process of its own reads its keys again at a signal")?;
    crate::isolation::program()?;
    let metrics = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let mut cell = Cell::new(&CellSetup {
        node: format!("[network]\nmetrics_listen = \"{metrics}\"\n"),
        ..CellSetup::default()
    })?;
    let ingress = Ingress::start(&cell, "sdk.localhost")?;
    let client = cell.client(0)?;
    let next = TicketIssuer::from_seed_text(KeyId::parse("k2").ctx("kid")?, NEXT_SEED)
        .ctx("the second ticket seed")?;
    let next_public = next.issuer_key().public_key_text();
    let first_public =
        std::fs::read_to_string(cell.root.join("tickets/k1.pub")).ctx("ticket key")?;
    let both = [("k1", first_public.trim()), ("k2", next_public.as_str())];

    let (id, _service, first) = cell.block_on(async {
        let created = client
            .create_sandbox(&boot_request()?)
            .await
            .ctx("a boot")?;
        let id = id_of(&created)?;
        crate::isolation::install(&client, &id).await?;
        let agent = client.agent(&id).await.ctx("connect to the guest agent")?;
        let listen = format!("127.0.0.1:{PORT}");
        let program = crate::isolation::GUEST_PROGRAM;
        let service = agent
            .exec(&ExecRequest::new([program, "answer", "--listen", &listen]))
            .await
            .ctx("start the guest's service")?;
        let first = renew(&client, &id).await?;
        Ok::<_, String>((id, service, first))
    })?;
    let load = Arc::new(Load {
        ingress: ingress.address,
        id,
        ticket: Mutex::new(first.clone()),
        stop: AtomicBool::new(false),
        served: AtomicU64::new(0),
        echoed: AtomicU64::new(0),
        faults: Mutex::new(Vec::new()),
    });
    let mut answered = String::new();
    until(
        "the guest's service answers",
        Duration::from_secs(60),
        || {
            answered = cell
                .block_on(load.ask(&first))
                .unwrap_or_else(|error| error);
            answered.starts_with("HTTP/1.1 200 ")
        },
    )
    .map_err(|why| format!("{why}; the last answer: {answered}"))?;
    let tasks = cell.block_on(async {
        let mut tasks = tokio::task::JoinSet::new();
        for number in 0..SOCKETS {
            let stream = load.open().await?;
            tasks.spawn(Arc::clone(&load).socket(stream, number));
        }
        for _ in 0..WORKERS {
            tasks.spawn(Arc::clone(&load).requests());
        }
        let (renewed, client) = (Arc::clone(&load), client.clone());
        tasks.spawn(async move {
            while !renewed.stop.load(Ordering::Relaxed) {
                match renew(&client, &id).await {
                    Ok(ticket) => *renewed.ticket.lock() = ticket,
                    Err(error) => renewed.fault(error),
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        });
        Ok::<_, String>(tasks)
    })?;
    let since = std::time::Instant::now();
    let changed = change(&mut cell, &ingress, &load, &next, &both, metrics);
    load.stop.store(true, Ordering::Relaxed);
    let under_load = since.elapsed();
    let ended = cell
        .block_on(async { tokio::time::timeout(Duration::from_secs(60), tasks.join_all()).await });
    changed?;
    ended.map_err(|_| "the load did not stop within 60 s".to_owned())?;
    load.check("at the end")?;
    // What only the first ticket key signed opens nothing any more.
    let refused = cell.block_on(load.ask(&first))?;
    ensure!(
        refused.starts_with("HTTP/1.1 401 "),
        "a ticket of the removed key is answered {}",
        refused.lines().next().unwrap_or_default()
    );
    let served = load.served.load(Ordering::Relaxed);
    println!(
        "  {served} requests, {:.0} a second, and {} echoes over {SOCKETS} sockets, none refused or cut",
        served as f64 / under_load.as_secs_f64(),
        load.echoed.load(Ordering::Relaxed)
    );
    Ok(())
}

/// The runbook's order: each holder that opens takes the new key beside the old one, then those
/// that seal use it, then the old one goes.
fn change(
    cell: &mut Cell,
    ingress: &Ingress,
    load: &Load,
    next: &TicketIssuer,
    both: &[(&str, &str); 2],
    metrics: SocketAddr,
) -> Outcome {
    let probe = || {
        let ticket = next.issue_ingress(load.id, PORT, Some(600), now_secs());
        ticket
            .map(|ticket| ticket.into_token())
            .ctx("a ticket of the second key")
    };
    let settle = |when: &str| {
        std::thread::sleep(UNDER_LOAD);
        load.check(when)
    };
    settle("before the change")?;
    let ticket = probe()?;
    ensure!(
        !cell.block_on(load.serves(&ticket)),
        "a ticket of a key that nobody holds yet is served"
    );

    // The nodes hold both keys of both kinds, then the public ingress both ticket keys.
    cell.nodes[0].take_keys(both, &[NEXT_FORWARDING_KEY, FORWARDING_KEY])?;
    ingress.name_keys(both)?;
    hang_up_own()?;
    until(
        "both ingresses take the second ticket key",
        Duration::from_secs(20),
        || cell.block_on(load.serves(&ticket)),
    )?;
    settle("while the holders take the second keys")?;
    let (_, second) = opened(metrics)?;
    ensure!(
        second > 0,
        "no request was opened with the node's second key, the ingress's"
    );

    // Those that seal: the public ingress its metadata, the API server its tickets.
    secret(&ingress.key, NEXT_FORWARDING_KEY)?;
    hang_up_own()?;
    cell.sign_with(0, "k2", NEXT_SEED, both)?;
    let second_only = KeySet::new([next.issuer_key()]).ctx("the second key's verifier")?;
    let verifier = OfflineVerifier::new(second_only, 30);
    until(
        "the cell's tickets are signed with the second key",
        Duration::from_secs(20),
        || {
            let ticket = load.ticket.lock().clone();
            verifier.verify(ticket, now_secs()).is_ok()
        },
    )?;
    let mut last = opened(metrics)?;
    until(
        "the old forwarding key falls out of use",
        Duration::from_secs(20),
        || {
            std::thread::sleep(Duration::from_secs(1));
            let now = opened(metrics).unwrap_or(last);
            let quiet = now.1 == last.1 && now.0 > last.0;
            last = now;
            quiet
        },
    )?;
    settle("while both keys are held and the second is used")?;

    // The old ones go.
    cell.nodes[0].take_keys(&both[1..], &[NEXT_FORWARDING_KEY])?;
    ingress.name_keys(&both[1..])?;
    hang_up_own()?;
    settle("once the old keys are gone")
}
