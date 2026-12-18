//! further.17-port-stream-ends: a port stream through the node's ingress and the guest's forward
//! passes each side's end on. A guest service that answers an HTTP/1.0 request and closes ends
//! the client's stream at once, and a client that half-closes after its request still reads the
//! answer.
//!
//! On a real backend the service is the guest program's `answer`, run in the guest. On the
//! simulated one a guest's ports are the host's: the service is a listener of this process on the
//! host's loopback, which the guest double's forward dials.

use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_sdk::Client;
use agentrun_sdk::data_plane::{DataPlaneTarget, ExecRequest, PortStream};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::ensure;
use crate::node::Node;
use crate::runner::Outcome;
use crate::steps::{Ctx, boot_request, code_of, id_of};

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
