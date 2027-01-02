//! further.17-port-stream-ends: a port stream through the node's ingress and the guest's forward
//! passes each side's end on. A guest service that answers an HTTP/1.0 request and closes ends
//! the client's stream at once, and a client that half-closes after its request still reads the
//! answer.
//!
//! On a real backend the service is the guest program's `answer`, run in the guest. On the
//! simulated one a guest's ports are the host's: the service is a listener of this process on the
//! host's loopback, which the guest double's forward dials.
//!
//! further.18-silent-port-stream: a stream whose caller vouches for it outlives the node's bound of
//! a silent one, and a stream without such a word ends at it.
//!
//! further.19-port-stream-over-a-pause: a pause ends an open stream at the client, and the next one
//! wakes the sandbox and reaches the program that served the first.
//!
//! further.24-streams-over-checkpoints: a guest's open streams live through its checkpoints, each
//! byte once and in order, and a fork's child starts with none of them.
//!
//! further.28-held-stream-and-idle-time: a stream without a byte keeps its sandbox running past the
//! sandbox's idle time, which runs from the stream's close.

use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_sdk::data_plane::{DataPlaneTarget, ExecRequest, Execution, PortOptions, PortStream};
use agentrun_sdk::{Client, SandboxId};
use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::ensure;
use crate::node::{Node, NodeSetup, TEMPLATE};
use crate::runner::Outcome;
use crate::steps::{Ctx, boot_request, code_of, id_of, model, state, until_state};

/// How long a stream may take to end once its request was sent: far below the ingress's cut of
/// an idle stream, so a close that does not reach the client fails here.
const ENDS_WITHIN: Duration = Duration::from_secs(5);

/// How long the guest's service may take to listen.
const SERVICE_START: Duration = Duration::from_secs(30);

/// The guest port the guest program's service listens on, on a real backend.
const GUEST_SERVICE_PORT: u16 = 18_080;

/// The request: HTTP/1.0, so the service answers and closes.
const REQUEST: &[u8] = b"GET /health HTTP/1.0\r\nHost: localhost\r\n\r\n";

/// What the service answers: HTTP/1.0 with no length, so its close ends the body. The guest
/// program's `answer` writes the same bytes.
const ANSWER: &[u8] =
    b"HTTP/1.0 200 OK\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nagentrun-answer\n";

pub fn a_port_stream_ends_when_the_guest_service_closes() -> Outcome {
    let real = crate::real::is_real();
    if real {
        crate::isolation::program()?;
    }
    // Bound before the node starts: the simulated guest's service runs from the first forward.
    let host = if real {
        None
    } else {
        Some(HostService::start()?)
    };
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    node.block_on(async {
        let created = client
            .create_sandbox(&boot_request()?)
            .await
            .ctx("create by boot")?;
        let id = id_of(&created)?;
        let outcome = async {
            let mut target = match DataPlaneTarget::from_record(&created) {
                Ok(Some(target)) => target,
                Ok(None) | Err(_) => client.data_plane(&id).await.ctx("the data plane")?,
            };
            let (port, _running) = match &host {
                Some(host) => (host.port, None),
                None => {
                    crate::isolation::install(&client, &id).await?;
                    let agent = client.agent(&id).await.ctx("connect to the guest agent")?;
                    let listen = format!("127.0.0.1:{GUEST_SERVICE_PORT}");
                    let running = agent
                        .exec(&ExecRequest::new([
                            crate::isolation::GUEST_PROGRAM,
                            "answer",
                            "--listen",
                            listen.as_str(),
                        ]))
                        .await
                        .ctx("start the guest's service")?;
                    (GUEST_SERVICE_PORT, Some(running))
                }
            };
            for (half_close, what) in [
                (false, "the service answers and closes"),
                (true, "the client half-closes after its request"),
            ] {
                let answer = exchange(&client, &mut target, port, half_close)
                    .await
                    .map_err(|why| format!("{what}: {why}"))?;
                ensure!(
                    answer == ANSWER,
                    "{what}: the stream read {:?}",
                    String::from_utf8_lossy(&answer)
                );
            }
            Ok(())
        }
        .await;
        let _ = client.delete_sandbox(&id).await;
        outcome
    })
}

/// One request through a port stream of its own to guest `port`, the stream half-closed after it
/// where `half_close` says: the whole answer, read to the stream's end within [`ENDS_WITHIN`].
async fn exchange(
    client: &Client,
    target: &mut DataPlaneTarget,
    port: u16,
    half_close: bool,
) -> Result<Vec<u8>, String> {
    let mut stream = open(client, target, port).await?;
    stream.write_all(REQUEST).await.ctx("send the request")?;
    if half_close {
        stream.shutdown().await.ctx("half-close the stream")?;
    } else {
        stream.flush().await.ctx("send the request")?;
    }
    let mut answer = Vec::new();
    let read = tokio::time::timeout(ENDS_WITHIN, stream.read_to_end(&mut answer)).await;
    let text = String::from_utf8_lossy(&answer).into_owned();
    match read {
        Ok(Ok(_)) => Ok(answer),
        Ok(Err(error)) => Err(format!("the stream failed after {text:?}: {error}")),
        Err(_) => Err(format!(
            "the stream did not end within {} s; it read {text:?}",
            ENDS_WITHIN.as_secs()
        )),
    }
}

/// A port stream to guest `port`, opened again while the guest's service is not yet listening,
/// within [`SERVICE_START`].
async fn open(
    client: &Client,
    target: &mut DataPlaneTarget,
    port: u16,
) -> Result<PortStream, String> {
    let deadline = Instant::now() + SERVICE_START;
    loop {
        match client.connect_port(target, port).await {
            Ok(stream) => return Ok(stream),
            Err(error) if Instant::now() >= deadline => {
                return Err(format!(
                    "port {port} did not open within {} s: {}",
                    SERVICE_START.as_secs(),
                    code_of(&error)
                ));
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
        }
    }
}

/// The longest silence the full run holds, and the node's own bound that it passes.
const FULL_SILENCE: Duration = Duration::from_secs(15 * 60);
const FULL_BOUND: Duration = Duration::from_secs(610);
/// The same two of the short run.
const SHORT_SILENCE: Duration = Duration::from_secs(30);
const SHORT_BOUND: Duration = Duration::from_secs(10);

/// What a caller asks for that knows by other means whether its peer is there.
const VOUCHED: Duration = Duration::from_secs(86_400);

/// How long the bytes of an open stream may take to come back.
const ECHO_WITHIN: Duration = Duration::from_secs(20);

/// The guest program's echo service in `id`: it runs until the answer is dropped.
async fn echo_service(client: &Client, id: &SandboxId) -> Result<Execution, String> {
    crate::isolation::install(client, id).await?;
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    let listen = format!("127.0.0.1:{GUEST_SERVICE_PORT}");
    let program = crate::isolation::GUEST_PROGRAM;
    agent
        .exec(&ExecRequest::new([program, "echo", "--listen", &listen]))
        .await
        .ctx("start the guest's service")
}

/// Sends `text` and reads it back.
async fn echoes(stream: &mut PortStream, text: &str) -> Outcome {
    let turn = async {
        stream.write_all(text.as_bytes()).await?;
        stream.flush().await?;
        let mut back = vec![0u8; text.len()];
        stream.read_exact(&mut back).await?;
        Ok::<_, std::io::Error>(back)
    };
    let back = tokio::time::timeout(ECHO_WITHIN, turn)
        .await
        .map_err(|_| format!("{text:?} did not come back in time"))?
        .ctx("an echo")?;
    ensure!(back == text.as_bytes(), "{text:?} came back as {back:?}");
    Ok(())
}

/// A service that says back what it is told, for streams to the port of a guest: the guest
/// program in a real guest, and a service of this process for a simulated one, whose ports are the
/// host's.
pub struct Echoes {
    /// The host's, where the guests are simulated.
    host: Option<u16>,
}

/// An open stream of an [`Echoes`], and the service in the guest that holds its other end.
pub struct EchoStream {
    stream: PortStream,
    _service: Option<Execution>,
}

impl Echoes {
    pub fn start() -> Result<Echoes, String> {
        if crate::real::is_real() {
            crate::isolation::program()?;
            return Ok(Echoes { host: None });
        }
        let listener = TcpListener::bind(("127.0.0.1", 0)).ctx("the host's service")?;
        let port = listener.local_addr().ctx("the host's service")?.port();
        // It ends with the scenario's process.
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut back = stream.try_clone()?;
                    std::io::copy(&mut &stream, &mut back)
                });
            }
        });
        Ok(Echoes { host: Some(port) })
    }

    /// A stream to the service, which answered on it.
    pub async fn stream(&self, client: &Client, id: &SandboxId) -> Result<EchoStream, String> {
        let (port, service) = match self.host {
            Some(port) => (port, None),
            None => (GUEST_SERVICE_PORT, echo_service(client, id).await.ok()),
        };
        let mut target = client.data_plane(id).await.ctx("the data plane")?;
        let mut stream = open(client, &mut target, port).await?;
        echoes(&mut stream, "opened").await?;
        Ok(EchoStream {
            stream,
            _service: service,
        })
    }
}

impl EchoStream {
    pub fn stream(&mut self) -> &mut PortStream {
        &mut self.stream
    }

    /// Sends `text` and reads it back.
    pub async fn turn(&mut self, text: &str) -> Outcome {
        echoes(&mut self.stream, text).await
    }

    /// The stream ends, within [`ECHO_WITHIN`].
    pub async fn ends(&mut self) -> Outcome {
        match ends_after(&mut self.stream, ECHO_WITHIN).await? {
            Some(_) => Ok(()),
            None => Err("the stream to the guest's port did not end".to_owned()),
        }
    }
}

/// The idle time of the sandbox that holds a stream, how much longer the stream is held, and how
/// long after the idle time the pause may come.
const IDLE: Duration = Duration::from_secs(10);
const HELD_PAST: Duration = Duration::from_secs(8);
const IDLE_PAUSE: Duration = Duration::from_secs(60);

pub fn a_held_stream_holds_the_idle_time() -> Outcome {
    let service = Echoes::start()?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    node.block_on(async {
        let request = model(json!({
            "source": {"kind": "boot", "template": TEMPLATE},
            "lifecycle": {"idle_timeout_secs": IDLE.as_secs()}
        }))?;
        let id = id_of(&client.create_sandbox(&request).await.ctx("create")?)?;
        let mut held = service.stream(&client, &id).await?;
        tokio::time::sleep(IDLE + HELD_PAST).await;
        let read = client.get_sandbox(&id).await.ctx("get")?;
        ensure!(
            state(&read) == "running",
            "under an open stream the sandbox reads `{}`",
            state(&read)
        );
        echoes(&mut held.stream, "still here").await?;
        drop(held);
        let closed = Instant::now();
        until_state(&client, &id, &["paused"], IDLE + IDLE_PAUSE).await?;
        let paused = closed.elapsed();
        println!("  paused {:.1} s after the close", paused.as_secs_f64());
        // A second for the clocks' rounding.
        ensure!(
            paused + Duration::from_secs(1) >= IDLE,
            "the sandbox paused {paused:?} after the close, before its idle time"
        );
        client.delete_sandbox(&id).await.ctx("delete")?;
        Ok(())
    })
}

/// How long `stream` stays open without a byte, at most `most`: `None` where it outlives that.
async fn ends_after(stream: &mut PortStream, most: Duration) -> Result<Option<Duration>, String> {
    let since = Instant::now();
    let mut byte = [0u8; 1];
    match tokio::time::timeout(most, stream.read(&mut byte)).await {
        Err(_) => Ok(None),
        Ok(Ok(0) | Err(_)) => Ok(Some(since.elapsed())),
        Ok(Ok(_)) => Err("a silent stream carried a byte".to_owned()),
    }
}

pub fn a_silent_port_stream_lives_while_its_caller_vouches() -> Outcome {
    crate::real::needs_real("the silence passes through a guest's forward and its kernel")?;
    crate::isolation::program()?;
    let (silence, bound) = if std::env::var_os("AGENTRUN_ACCEPTANCE_LONG").is_some() {
        (FULL_SILENCE, FULL_BOUND)
    } else {
        (SHORT_SILENCE, SHORT_BOUND)
    };
    let mut node = Node::new(NodeSetup {
        extra: format!(
            "[network.ingress]\nstream_idle_timeout_secs = {}\n",
            bound.as_secs()
        ),
        ..NodeSetup::standalone("node-a")
    })?;
    node.start()?;
    let client = node.client()?;
    node.block_on(async {
        let created = client
            .create_sandbox(&boot_request()?)
            .await
            .ctx("create by boot")?;
        let id = id_of(&created)?;
        let _service = echo_service(&client, &id).await?;
        let mut target = client.data_plane(&id).await.ctx("the data plane")?;
        let mut plain = open(&client, &mut target, GUEST_SERVICE_PORT).await?;
        echoes(&mut plain, "plain").await?;
        let options = PortOptions {
            idle: Some(VOUCHED),
            ..PortOptions::default()
        };
        let mut vouched = client
            .connect_port_with(&mut target, GUEST_SERVICE_PORT, &options)
            .await
            .ctx("a stream with a bound of its own")?;
        echoes(&mut vouched, "vouched").await?;
        let (plain, vouched_end) = tokio::join!(
            ends_after(&mut plain, silence),
            ends_after(&mut vouched, silence)
        );
        let (plain, vouched_end) = (plain?, vouched_end?);
        ensure!(
            vouched_end.is_none(),
            "a stream whose caller asked for {} s ended after {vouched_end:?} of silence",
            VOUCHED.as_secs()
        );
        let ended = plain.ok_or_else(|| {
            format!(
                "a stream without a word lives after {} s",
                silence.as_secs()
            )
        })?;
        ensure!(
            ended + Duration::from_secs(1) >= bound,
            "a stream without a word ended after {ended:?}, before the node's bound of {bound:?}"
        );
        echoes(&mut vouched, "after the silence").await?;
        println!(
            "  {} s of silence: the vouched stream still echoes, the plain one ended after {:.1} s",
            silence.as_secs(),
            ended.as_secs_f64()
        );
        client.delete_sandbox(&id).await.ctx("delete")?;
        Ok(())
    })
}

pub fn a_port_stream_after_a_pause_finds_the_same_program() -> Outcome {
    crate::real::needs_real("the program that serves both streams is a guest's process")?;
    crate::isolation::program()?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    node.block_on(async {
        let created = client
            .create_sandbox(&boot_request()?)
            .await
            .ctx("create by boot")?;
        let id = id_of(&created)?;
        let _service = echo_service(&client, &id).await?;
        let mut target = client.data_plane(&id).await.ctx("the data plane")?;
        let mut stream = open(&client, &mut target, GUEST_SERVICE_PORT).await?;
        echoes(&mut stream, "before the pause").await?;
        let paused =
            crate::further::pause(&client, &id, json!({"retention": "node_local"})).await?;
        ensure!(paused == "paused", "a pause answered `{paused}`");
        let ended = ends_after(&mut stream, ECHO_WITHIN)
            .await?
            .ok_or("the pause left the client's stream open")?;
        let read = client.get_sandbox(&id).await.ctx("a read")?;
        ensure!(
            state(&read) == "paused",
            "the end of its stream left the sandbox `{}`",
            state(&read)
        );
        // Nobody starts the service again: only the process of before the pause can answer.
        let since = Instant::now();
        let mut again = client
            .connect_port(&mut target, GUEST_SERVICE_PORT)
            .await
            .ctx("a stream to the paused sandbox")?;
        echoes(&mut again, "after the pause").await?;
        println!(
            "  the stream had ended {:.1} ms after the pause's answer; the next one woke the sandbox and echoed after {:.0} ms",
            ended.as_secs_f64() * 1e3,
            since.elapsed().as_secs_f64() * 1e3
        );
        client.delete_sandbox(&id).await.ctx("delete")?;
        Ok(())
    })
}

/// How long an echo may take that a checkpoint falls into: the guest stands still for it.
const STANDS_STILL: Duration = Duration::from_secs(10);

/// Sends a numbered line every 20 ms and reads each back, until `stop`: the lines, and the longest
/// that one took.
async fn count_over(stream: &mut PortStream, stop: &AtomicBool) -> Result<(u64, Duration), String> {
    let (mut lines, mut longest) = (0u64, Duration::ZERO);
    while !stop.load(Ordering::Relaxed) {
        let began = Instant::now();
        echoes(stream, &format!("line {lines}\n")).await?;
        longest = longest.max(began.elapsed());
        lines += 1;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok((lines, longest))
}

pub fn open_streams_live_through_checkpoints() -> Outcome {
    crate::real::needs_real("a checkpoint stops a guest's kernel, which holds the connections")?;
    crate::isolation::program()?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    node.block_on(async {
        let created = client
            .create_sandbox(&boot_request()?)
            .await
            .ctx("create by boot")?;
        let id = id_of(&created)?;
        let _service = echo_service(&client, &id).await?;
        let mut target = client.data_plane(&id).await.ctx("the data plane")?;
        let mut stream = open(&client, &mut target, GUEST_SERVICE_PORT).await?;
        let agent = client.agent(&id).await.ctx("connect to the guest agent")?;
        let script = "i=0; while [ ! -e /tmp/stop ]; do echo $i; i=$((i + 1)); sleep 0.1; done";
        let printing = agent
            .exec(&ExecRequest::new(["/bin/sh", "-c", script]))
            .await
            .ctx("start a command that prints")?;

        let stop = AtomicBool::new(false);
        let checkpoints = async {
            let taken = async {
                for _ in 0..2 {
                    let request = crate::steps::model(json!({}))?;
                    client.snapshot_sandbox(&id, &request).await.ctx("a snapshot")?;
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                let request = crate::steps::model(json!({"count": 1}))?;
                let forked = client.fork_sandbox(&id, &request).await.ctx("a fork")?;
                crate::steps::fork_children(&client, forked, Duration::from_secs(60)).await
            }
            .await;
            stop.store(true, Ordering::Relaxed);
            taken
        };
        let (children, counted) = tokio::join!(checkpoints, count_over(&mut stream, &stop));
        let children = children?;
        let (lines, longest) = counted.map_err(|why| format!("the stream: {why}"))?;
        ensure!(longest < STANDS_STILL, "a line took {longest:?}");

        let (code, _) = crate::further::sh(&client, &id, "touch /tmp/stop").await?;
        ensure!(code == 0, "the source's command answered {code}");
        let printed = tokio::time::timeout(ECHO_WITHIN, printing.wait())
            .await
            .map_err(|_| "the command that prints never ended".to_owned())?
            .ctx("the command that prints")?;
        let printed = String::from_utf8_lossy(&printed.stdout).into_owned();
        let numbers: Vec<_> = printed.lines().collect();
        let in_order = (numbers.iter().enumerate()).all(|(at, line)| *line == at.to_string());
        ensure!(in_order && !numbers.is_empty(), "the command's lines read {numbers:?}");

        let child = *children.first().ok_or("the fork has no child")?;
        let mut target = client.data_plane(&child).await.ctx("the child's data plane")?;
        let mut own = open(&client, &mut target, GUEST_SERVICE_PORT).await?;
        echoes(&mut own, "of the child").await?;
        // The service of the child held the source's connection too, and has heard its end.
        let held = "n=0; for f in /proc/net/tcp; do n=$(grep -c ' 01 ' $f); done; echo $n";
        let (_, open) = crate::further::sh(&client, &child, held).await?;
        println!(
            "  {lines} lines and {} printed ones over 3 checkpoints, the longest took {:.0} ms; the child has {} open TCP ends",
            numbers.len(),
            longest.as_secs_f64() * 1e3,
            open.trim()
        );
        for id in [child, id] {
            client.delete_sandbox(&id).await.ctx("delete")?;
        }
        Ok(())
    })
}

/// The service on the host's loopback: each request answered with [`ANSWER`] and closed, until
/// it is dropped.
struct HostService {
    port: u16,
    stop: Arc<AtomicBool>,
    serving: Option<std::thread::JoinHandle<()>>,
}

impl HostService {
    fn start() -> Result<HostService, String> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).ctx("the host's service")?;
        let port = listener.local_addr().ctx("the host's service")?.port();
        listener.set_nonblocking(true).ctx("the host's service")?;
        let stop = Arc::new(AtomicBool::new(false));
        let serving = {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            std::thread::spawn(move || answer(stream));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(5)),
                    }
                }
            })
        };
        Ok(HostService {
            port,
            stop,
            serving: Some(serving),
        })
    }
}

impl Drop for HostService {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(serving) = self.serving.take() {
            let _ = serving.join();
        }
    }
}

/// Reads a request to its head's blank line, or to the client's half-close, then answers it and
/// closes.
fn answer(mut stream: std::net::TcpStream) {
    use std::io::{Read as _, Write as _};
    if stream.set_nonblocking(false).is_err()
        || stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .is_err()
    {
        return;
    }
    let mut head = Vec::new();
    let mut chunk = [0u8; 4096];
    while !head.windows(4).any(|end| end == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => head.extend_from_slice(&chunk[..read]),
            Err(_) => return,
        }
    }
    let _ = stream.write_all(ANSWER);
}
