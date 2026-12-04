//! One connection to a guest agent: the handshake, then requests and their answers, process
//! output, sessions and file transfers multiplexed over the one stream.
//!
//! A reader task routes every frame the agent sends: an answer to the request that waits for
//! it, output to its execution, session or download, credit to its upload. It registers a
//! process's or a transfer's channel before it hands the answer over, so no output that follows
//! the answer is lost. Each channel is bounded: a consumer that stops reading stops the reader,
//! and the stream's own flow control then holds the agent.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_guest_wire::agent::v1::{
    ExecutionInput, FileCredit, SessionInput, guest_envelope, host_envelope,
};
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, CloseSessionPayload, FileStatRequest, GuestFrame, HostFrame,
    KillExecutionFrame, RequestFrame, ResizePtyPayload, ResizePtyRequest,
};
use agentrun_guest_wire::{
    AgentError, FRAME_HEADER_BYTES, GuestWireVersion, Hello, IdempotencyKey, Keepalive,
    encode_control, payload_length,
};
use bytes::Bytes;
use snafu::ResultExt;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::wire::{
    DownloadOptions, ExecAccepted, ExecRequest, ExecResult, FileStat, Incoming, OutputStream,
    SessionCreated, SessionExit, SessionKind, SessionRequest, TransferResult, UploadOptions,
    decode, encode_binary, output_stream,
};
use crate::error::{
    AgentSnafu, ConnectionClosedSnafu, Error, InvalidArgumentSnafu, IoSnafu, ProtocolSnafu, Result,
    TimeoutSnafu, WireSnafu,
};

/// After this much silence from the client, it sends a keepalive.
const KEEPALIVE: Duration = Duration::from_secs(15);
/// After this much silence from the agent, the connection is judged lost.
const SILENCE: Duration = Duration::from_secs(45);
/// The bound of the handshake.
const HANDSHAKE: Duration = Duration::from_secs(30);
/// The largest chunk of bytes one frame carries: well under the 1 MiB payload bound.
pub(crate) const CHUNK_BYTES: usize = 256 << 10;
/// The frames a process's or a transfer's channel holds before the reader waits.
const CHANNEL_FRAMES: usize = 64;

/// An event of a running process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExecEvent {
    /// Bytes of one of its output streams, at `offset` in that stream.
    Output {
        stream: OutputStream,
        data: Bytes,
        offset: u64,
    },
    /// The agent refused input past `accepted` bytes: resend from there.
    InputRefused { accepted: u64 },
    /// The process ended; nothing follows.
    Exit(ExecResult),
}

/// An event of a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionEvent {
    /// Bytes of its terminal or of one of its pipes.
    Output {
        stream: OutputStream,
        data: Bytes,
        offset: u64,
    },
    /// The agent refused a chunk of input.
    InputRefused(AgentError),
    /// The session ended; nothing follows.
    Exit(SessionExit),
}

/// A finished process with its whole output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecOutput {
    pub execution_id: u64,
    pub exit_code: i64,
    pub setup_error: Option<String>,
    pub oom_killed: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

enum DownloadEvent {
    Data { offset: u64, data: Bytes },
    Ended(std::result::Result<TransferResult, AgentError>),
}

struct Upload {
    credit: watch::Sender<u64>,
    end: Option<oneshot::Sender<std::result::Result<TransferResult, AgentError>>>,
}

enum UploadStart {
    Opened {
        transfer_id: u64,
        offset: u64,
        credit: watch::Receiver<u64>,
        end: oneshot::Receiver<std::result::Result<TransferResult, AgentError>>,
    },
    Completed(TransferResult),
}

type Reply<T> = oneshot::Sender<Result<T>>;

/// A request that waits for its answer.
enum Pending {
    Exec(Reply<(ExecAccepted, mpsc::Receiver<ExecEvent>)>),
    Session(Reply<(SessionCreated, mpsc::Receiver<SessionEvent>)>),
    Upload(Reply<UploadStart>),
    Download(Reply<(u64, u64, mpsc::Receiver<DownloadEvent>)>),
    Answer(Reply<AgentResponse>),
    /// A session's input: a refusal goes to the session's events.
    SessionInput(u64),
}

#[derive(Default)]
struct State {
    closed: Option<String>,
    pending: HashMap<u64, Pending>,
    executions: HashMap<u64, mpsc::Sender<ExecEvent>>,
    sessions: HashMap<u64, mpsc::Sender<SessionEvent>>,
    uploads: HashMap<u64, Upload>,
    downloads: HashMap<u64, mpsc::Sender<DownloadEvent>>,
}

type Writer = WriteHalf<Box<dyn Io>>;

/// A stream the agent wire runs over.
pub(crate) trait Io: AsyncRead + AsyncWrite + Send + Unpin + 'static {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin + 'static> Io for T {}

struct Shared {
    writer: tokio::sync::Mutex<Writer>,
    state: parking_lot::Mutex<State>,
    next_request_id: AtomicU64,
    /// Milliseconds since `start` of the last write.
    last_write_ms: AtomicU64,
    start: Instant,
}

impl Shared {
    fn closed_reason(&self) -> String {
        self.state
            .lock()
            .closed
            .clone()
            .unwrap_or_else(|| "the connection closed".to_string())
    }

    fn closed_error(&self) -> Error {
        ConnectionClosedSnafu {
            reason: self.closed_reason(),
        }
        .build()
    }

    async fn write(&self, frame: &[u8]) -> Result<()> {
        if self.state.lock().closed.is_some() {
            return Err(self.closed_error());
        }
        let mut writer = self.writer.lock().await;
        let written = async {
            writer.write_all(frame).await?;
            writer.flush().await
        }
        .await;
        match written {
            Ok(()) => {
                let ms = u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX);
                self.last_write_ms.store(ms, Ordering::Relaxed);
                Ok(())
            }
            Err(error) => {
                drop(writer);
                self.close(format!("a write failed: {error}"));
                Err(error).context(IoSnafu {
                    what: "writing to the agent",
                })
            }
        }
    }

    async fn write_control(&self, frame: &HostFrame) -> Result<()> {
        let bytes = encode_control(frame).context(WireSnafu)?;
        self.write(&bytes).await
    }

    fn next_request_id(&self) -> u64 {
        self.next_request_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Sends `request` under `key`, its answer awaited through `pending`.
    async fn request(
        &self,
        key: IdempotencyKey,
        request: AgentRequest,
        pending: Pending,
    ) -> Result<u64> {
        let request_id = self.next_request_id();
        {
            let mut state = self.state.lock();
            if state.closed.is_some() {
                drop(state);
                return Err(self.closed_error());
            }
            state.pending.insert(request_id, pending);
        }
        let frame = HostFrame::Request(RequestFrame {
            request_id,
            idempotency_key: key,
            request,
        });
        if let Err(error) = self.write_control(&frame).await {
            self.state.lock().pending.remove(&request_id);
            return Err(error);
        }
        Ok(request_id)
    }

    /// Ends the connection: every waiting request and every stream learns it.
    fn close(&self, reason: String) {
        let mut state = self.state.lock();
        if state.closed.is_some() {
            return;
        }
        state.closed = Some(reason.clone());
        for (_, pending) in state.pending.drain() {
            let error = || {
                ConnectionClosedSnafu {
                    reason: reason.clone(),
                }
                .build()
            };
            match pending {
                Pending::Exec(reply) => drop(reply.send(Err(error()))),
                Pending::Session(reply) => drop(reply.send(Err(error()))),
                Pending::Upload(reply) => drop(reply.send(Err(error()))),
                Pending::Download(reply) => drop(reply.send(Err(error()))),
                Pending::Answer(reply) => drop(reply.send(Err(error()))),
                Pending::SessionInput(_) => {}
            }
        }
        state.executions.clear();
        state.sessions.clear();
        state.uploads.clear();
        state.downloads.clear();
    }
}

/// A connection to a guest agent, past its handshake.
pub struct AgentConnection {
    shared: Arc<Shared>,
    wire: GuestWireVersion,
    agent: String,
    tasks: Vec<JoinHandle<()>>,
}

impl fmt::Debug for AgentConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentConnection")
            .field("wire", &self.wire)
            .field("agent", &self.agent)
            .finish()
    }
}

impl Drop for AgentConnection {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
        self.shared
            .close("the client closed the connection".to_string());
    }
}

/// Reads one frame's payload; `None` at a clean end before a frame.
async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> Result<Option<Vec<u8>>> {
    let mut header = [0u8; FRAME_HEADER_BYTES];
    match reader.read_exact(&mut header).await {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => {
            return Err(error).context(IoSnafu {
                what: "reading from the agent",
            });
        }
    }
    let length = payload_length(header).context(WireSnafu)?;
    let mut payload = vec![0u8; length];
    reader.read_exact(&mut payload).await.context(IoSnafu {
        what: "reading from the agent",
    })?;
    Ok(Some(payload))
}

fn protocol(reason: impl Into<String>) -> Error {
    ProtocolSnafu {
        reason: reason.into(),
    }
    .build()
}

/// The refusal of an answer that is not the one `due`.
fn unexpected(answer: &AgentResponse, due: &str) -> Error {
    protocol(format!(
        "the agent answered {} where {due} was due",
        answer.operation()
    ))
}

/// A fresh key for one agent request: `sdk-` and a UUIDv7.
pub(crate) fn fresh_agent_key() -> Result<IdempotencyKey> {
    IdempotencyKey::try_from(format!("sdk-{}", agentrun_identity::Uuid::now_v7())).map_err(
        |reason| {
            InvalidArgumentSnafu {
                what: "idempotency key",
                reason,
            }
            .build()
        },
    )
}

/// The key of one agent request from caller text: 1 to 128 bytes.
pub fn agent_key(text: &str) -> Result<IdempotencyKey> {
    IdempotencyKey::try_from(text.to_string()).map_err(|reason| {
        InvalidArgumentSnafu {
            what: "idempotency key",
            reason,
        }
        .build()
    })
}

impl AgentConnection {
    /// Runs the handshake over `io` (an agent stream: through owner ingress, or any stream to
    /// the agent's port) and starts the connection's reader.
    pub(crate) async fn handshake<T: Io>(io: T) -> Result<AgentConnection> {
        let boxed: Box<dyn Io> = Box::new(io);
        let (mut reader, mut writer) = tokio::io::split(boxed);
        let hello = encode_control(&HostFrame::Hello(Hello::fresh())).context(WireSnafu)?;
        let exchange = async {
            writer.write_all(&hello).await.context(IoSnafu {
                what: "writing the hello",
            })?;
            writer.flush().await.context(IoSnafu {
                what: "writing the hello",
            })?;
            let mut wire = None;
            let mut agent = String::new();
            loop {
                let Some(payload) = read_frame(&mut reader).await? else {
                    return Err(protocol("the agent closed the stream during the handshake"));
                };
                let frame = match decode(&payload) {
                    Ok(Incoming::Control(frame)) => *frame,
                    Ok(Incoming::Output(_)) => {
                        return Err(protocol("the agent sent stream bytes during the handshake"));
                    }
                    Err(error) => return Err(protocol(error.to_string())),
                };
                match frame {
                    GuestFrame::HelloAck(ack) => {
                        wire = Some(
                            GuestWireVersion::CURRENT
                                .admit(ack.wire)
                                .context(WireSnafu)?,
                        );
                        agent = ack.agent;
                    }
                    GuestFrame::Ready(_) => match wire {
                        Some(wire) => return Ok((wire, agent)),
                        None => return Err(protocol("the agent was ready before its hello")),
                    },
                    GuestFrame::Error(refusal) => {
                        return AgentSnafu {
                            refusal: refusal.error,
                        }
                        .fail();
                    }
                    GuestFrame::Keepalive(_) => {}
                    _ => return Err(protocol("the agent sent a frame before it was ready")),
                }
            }
        };
        let (wire, agent) = match tokio::time::timeout(HANDSHAKE, exchange).await {
            Ok(outcome) => outcome?,
            Err(_) => return TimeoutSnafu { timeout: HANDSHAKE }.fail(),
        };
        let shared = Arc::new(Shared {
            writer: tokio::sync::Mutex::new(writer),
            state: parking_lot::Mutex::new(State::default()),
            next_request_id: AtomicU64::new(1),
            last_write_ms: AtomicU64::new(0),
            start: Instant::now(),
        });
        let reader_task = tokio::spawn(run_reader(Arc::clone(&shared), reader));
        let keepalive_task = tokio::spawn(run_keepalive(Arc::downgrade(&shared)));
        Ok(AgentConnection {
            shared,
            wire,
            agent,
            tasks: vec![reader_task, keepalive_task],
        })
    }

    /// The wire version both ends speak.
    pub fn wire(&self) -> GuestWireVersion {
        self.wire
    }

    /// The agent's build.
    pub fn agent_build(&self) -> &str {
        &self.agent
    }

    /// Whether the connection has ended.
    pub fn is_closed(&self) -> bool {
        self.shared.state.lock().closed.is_some()
    }

    async fn answer(&self, key: IdempotencyKey, request: AgentRequest) -> Result<AgentResponse> {
        let (reply, answer) = oneshot::channel();
        self.shared
            .request(key, request, Pending::Answer(reply))
            .await?;
        answer.await.map_err(|_| self.shared.closed_error())?
    }

    /// Asks whether the agent answers.
    pub async fn probe(&self) -> Result<()> {
        match self.answer(fresh_agent_key()?, AgentRequest::Probe).await? {
            AgentResponse::Alive => Ok(()),
            other => Err(unexpected(&other, "alive")),
        }
    }

    /// Starts a process.
    pub async fn exec(&self, request: &ExecRequest) -> Result<Execution> {
        self.exec_with_key(request, fresh_agent_key()?).await
    }

    /// Starts a process under `key`: a repeat with the same key, on any connection to the
    /// sandbox, answers the first start instead of starting another.
    pub async fn exec_with_key(
        &self,
        request: &ExecRequest,
        key: IdempotencyKey,
    ) -> Result<Execution> {
        if request.argv.is_empty() {
            return InvalidArgumentSnafu {
                what: "argv",
                reason: "a command names at least its program".to_string(),
            }
            .fail();
        }
        let exec = request.to_wire()?;
        let (reply, answer) = oneshot::channel();
        self.shared
            .request(key, AgentRequest::Execute(exec), Pending::Exec(reply))
            .await?;
        let (accepted, events) = answer.await.map_err(|_| self.shared.closed_error())??;
        Ok(Execution {
            execution_id: accepted.execution_id,
            started: accepted.started,
            input: ExecInput {
                execution_id: accepted.execution_id,
                shared: Arc::clone(&self.shared),
                offset: 0,
            },
            events: ExecEvents {
                execution_id: accepted.execution_id,
                events,
                shared: Arc::clone(&self.shared),
                exited: false,
            },
        })
    }

    /// Runs a process with no input and answers its whole output once it ends.
    pub async fn run(&self, request: &ExecRequest) -> Result<ExecOutput> {
        let mut execution = self.exec(request).await?;
        execution.close_stdin().await?;
        execution.wait().await
    }

    /// Opens a session: a pseudo-terminal or a shell with pipes.
    pub async fn open_session(&self, request: &SessionRequest) -> Result<Session> {
        if request.argv.is_empty() {
            return InvalidArgumentSnafu {
                what: "argv",
                reason: "a session names at least its program".to_string(),
            }
            .fail();
        }
        let key = fresh_agent_key()?;
        let (reply, answer) = oneshot::channel();
        self.shared
            .request(
                key.clone(),
                AgentRequest::CreateSession(request.to_wire()),
                Pending::Session(reply),
            )
            .await?;
        let (created, events) = answer.await.map_err(|_| self.shared.closed_error())??;
        Ok(Session {
            session_id: created.session_id,
            kind: created.kind,
            input: SessionInputHandle {
                session_id: created.session_id,
                shared: Arc::clone(&self.shared),
                offset: 0,
                key_base: key.as_str().to_string(),
            },
            events: SessionEvents {
                session_id: created.session_id,
                events,
                shared: Arc::clone(&self.shared),
                exited: false,
            },
        })
    }

    /// A file's metadata.
    pub async fn stat(&self, path: &str, follow_symlinks: bool) -> Result<FileStat> {
        let answer = self
            .answer(
                fresh_agent_key()?,
                AgentRequest::StatFile(FileStatRequest {
                    path: path.to_string(),
                    follow_symlinks: Some(follow_symlinks),
                }),
            )
            .await?;
        match answer {
            AgentResponse::FileStat(stat) => Ok(stat),
            other => Err(unexpected(&other, "file_stat")),
        }
    }

    /// Writes everything `source` yields into the guest file `path`, within the credit the
    /// agent grants.
    pub async fn upload<R: AsyncRead + Unpin>(
        &self,
        path: &str,
        source: R,
        options: &UploadOptions,
    ) -> Result<TransferResult> {
        self.upload_with_key(path, source, options, fresh_agent_key()?)
            .await
    }

    /// An upload under `key`: an open with the key of an upload that has not ended takes it
    /// over from the offset the agent holds, and one with the key of an upload that ended
    /// answers its result.
    pub async fn upload_with_key<R: AsyncRead + Unpin>(
        &self,
        path: &str,
        mut source: R,
        options: &UploadOptions,
        key: IdempotencyKey,
    ) -> Result<TransferResult> {
        let open = options.open(path);
        let (reply, answer) = oneshot::channel();
        self.shared
            .request(
                key,
                AgentRequest::OpenTransfer(open),
                Pending::Upload(reply),
            )
            .await?;
        let (transfer_id, offset, mut credit, mut end) =
            match answer.await.map_err(|_| self.shared.closed_error())?? {
                UploadStart::Completed(result) => return Ok(result),
                UploadStart::Opened {
                    transfer_id,
                    offset,
                    credit,
                    end,
                } => (transfer_id, offset, credit, end),
            };
        // An upload taken over resumes from the agent's offset: skip what it holds.
        let skipped = tokio::io::copy(&mut (&mut source).take(offset), &mut tokio::io::sink())
            .await
            .context(IoSnafu {
                what: "reading the upload's source",
            })?;
        if skipped != offset {
            return Err(protocol(format!(
                "the agent holds {offset} bytes of the upload; the source has {skipped}"
            )));
        }
        let mut sent = offset;
        let mut buffer = vec![0u8; CHUNK_BYTES];
        loop {
            let allowed = loop {
                let granted = *credit.borrow_and_update();
                if granted > sent {
                    break granted - sent;
                }
                tokio::select! {
                    biased;
                    ended = &mut end => {
                        return finish_upload(ended, &self.shared);
                    }
                    changed = credit.changed() => {
                        if changed.is_err() {
                            // The transfer or the connection ended: its end says which.
                            return finish_upload((&mut end).await, &self.shared);
                        }
                    }
                }
            };
            let room = usize::try_from(allowed)
                .unwrap_or(usize::MAX)
                .min(CHUNK_BYTES);
            let read = source.read(&mut buffer[..room]).await.context(IoSnafu {
                what: "reading the upload's source",
            })?;
            let eof = read == 0;
            let frame = encode_binary(host_envelope::Payload::FileInput(
                agentrun_guest_wire::agent::v1::FileInput {
                    transfer_id,
                    data: Bytes::copy_from_slice(&buffer[..read]),
                    eof,
                    offset: sent,
                },
            ))?;
            self.shared.write(&frame).await?;
            sent += read as u64;
            if eof {
                break;
            }
        }
        finish_upload(end.await, &self.shared)
    }

    /// Writes `bytes` into the guest file `path`.
    pub async fn upload_bytes(
        &self,
        path: &str,
        bytes: &[u8],
        options: &UploadOptions,
    ) -> Result<TransferResult> {
        self.upload(path, bytes, options).await
    }

    /// Reads the guest file `path` into `sink`, granting the agent credit as the bytes are
    /// written.
    pub async fn download<W: AsyncWrite + Unpin>(
        &self,
        path: &str,
        mut sink: W,
        options: &DownloadOptions,
    ) -> Result<TransferResult> {
        if options.window == 0 {
            return InvalidArgumentSnafu {
                what: "download window",
                reason: "a window is at least 1 byte".to_string(),
            }
            .fail();
        }
        let open = options.open(path);
        let (reply, answer) = oneshot::channel();
        self.shared
            .request(
                fresh_agent_key()?,
                AgentRequest::OpenTransfer(open),
                Pending::Download(reply),
            )
            .await?;
        let (transfer_id, start, mut events) =
            answer.await.map_err(|_| self.shared.closed_error())??;
        let mut received = start;
        let mut granted = start.saturating_add(options.window);
        loop {
            match events.recv().await {
                Some(DownloadEvent::Data { offset, data }) => {
                    if offset != received {
                        return Err(protocol(format!(
                            "download bytes at offset {offset} where {received} was due"
                        )));
                    }
                    let end = received + data.len() as u64;
                    if end > granted {
                        return Err(protocol("the agent sent past the download's credit"));
                    }
                    sink.write_all(&data).await.context(IoSnafu {
                        what: "writing the download",
                    })?;
                    received = end;
                    if granted - received <= options.window / 2 {
                        granted = received.saturating_add(options.window);
                        let frame =
                            encode_binary(host_envelope::Payload::FileCredit(FileCredit {
                                transfer_id,
                                up_to: granted,
                            }))?;
                        self.shared.write(&frame).await?;
                    }
                }
                Some(DownloadEvent::Ended(Ok(result))) => {
                    sink.flush().await.context(IoSnafu {
                        what: "writing the download",
                    })?;
                    if result.bytes != received - start {
                        return Err(protocol(format!(
                            "the download ended at {} bytes; {} arrived",
                            result.bytes,
                            received - start
                        )));
                    }
                    return Ok(result);
                }
                Some(DownloadEvent::Ended(Err(refusal))) => {
                    return AgentSnafu { refusal }.fail();
                }
                None => return Err(self.shared.closed_error()),
            }
        }
    }

    /// The guest file `path`'s bytes.
    pub async fn download_bytes(&self, path: &str) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.download(path, &mut bytes, &DownloadOptions::default())
            .await?;
        Ok(bytes)
    }
}

fn finish_upload(
    ended: std::result::Result<
        std::result::Result<TransferResult, AgentError>,
        oneshot::error::RecvError,
    >,
    shared: &Shared,
) -> Result<TransferResult> {
    match ended {
        Ok(Ok(result)) => Ok(result),
        Ok(Err(refusal)) => AgentSnafu { refusal }.fail(),
        Err(_) => Err(shared.closed_error()),
    }
}

/// A process started in the guest. Its output must be read: an unread process holds the
/// connection's reader once its channel is full.
///
/// [`Execution::into_parts`] splits it into its input and its events, so one task can feed the
/// process while another reads it.
#[derive(Debug)]
pub struct Execution {
    pub execution_id: u64,
    /// `false` when the request named a command already running.
    pub started: bool,
    input: ExecInput,
    events: ExecEvents,
}

impl Execution {
    /// The next event; `None` after the exit.
    pub async fn next(&mut self) -> Result<Option<ExecEvent>> {
        self.events.next().await
    }

    /// Sends `data` to the process's input.
    pub async fn write_stdin(&mut self, data: &[u8]) -> Result<()> {
        self.input.write(data).await
    }

    /// Ends the process's input.
    pub async fn close_stdin(&mut self) -> Result<()> {
        self.input.close().await
    }

    /// Asks the agent to end the process, after `grace` where given.
    pub async fn kill(&self, grace: Option<Duration>) -> Result<()> {
        self.input.kill(grace).await
    }

    /// Reads every event to the exit and answers the whole output.
    pub async fn wait(self) -> Result<ExecOutput> {
        self.events.wait().await
    }

    /// The process's input and its events, apart.
    pub fn into_parts(self) -> (ExecInput, ExecEvents) {
        (self.input, self.events)
    }
}

/// A process's input: its bytes by offset, its end, and its kill.
pub struct ExecInput {
    pub execution_id: u64,
    shared: Arc<Shared>,
    offset: u64,
}

impl fmt::Debug for ExecInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExecInput")
            .field("execution_id", &self.execution_id)
            .field("offset", &self.offset)
            .finish()
    }
}

impl ExecInput {
    /// Sends `data` to the process's input.
    pub async fn write(&mut self, data: &[u8]) -> Result<()> {
        for chunk in data.chunks(CHUNK_BYTES) {
            self.send(Bytes::copy_from_slice(chunk), false).await?;
        }
        Ok(())
    }

    /// Ends the process's input.
    pub async fn close(&mut self) -> Result<()> {
        self.send(Bytes::new(), true).await
    }

    /// The bytes of input sent so far.
    pub fn offset(&self) -> u64 {
        self.offset
    }

    async fn send(&mut self, data: Bytes, eof: bool) -> Result<()> {
        let length = data.len() as u64;
        let frame = encode_binary(host_envelope::Payload::ExecutionInput(ExecutionInput {
            execution_id: self.execution_id,
            data,
            eof,
            offset: self.offset,
        }))?;
        self.shared.write(&frame).await?;
        self.offset += length;
        Ok(())
    }

    /// Asks the agent to end the process, after `grace` where given.
    pub async fn kill(&self, grace: Option<Duration>) -> Result<()> {
        let grace_ms = grace.map(|grace| u64::try_from(grace.as_millis()).unwrap_or(u64::MAX));
        self.shared
            .write_control(&HostFrame::KillExecution(KillExecutionFrame {
                execution_id: self.execution_id,
                grace_ms,
            }))
            .await
    }
}

/// A process's output and its exit.
pub struct ExecEvents {
    pub execution_id: u64,
    events: mpsc::Receiver<ExecEvent>,
    shared: Arc<Shared>,
    exited: bool,
}

impl fmt::Debug for ExecEvents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExecEvents")
            .field("execution_id", &self.execution_id)
            .field("exited", &self.exited)
            .finish()
    }
}

impl ExecEvents {
    /// The next event; `None` after the exit.
    pub async fn next(&mut self) -> Result<Option<ExecEvent>> {
        if self.exited {
            return Ok(None);
        }
        match self.events.recv().await {
            Some(event) => {
                self.exited = matches!(event, ExecEvent::Exit(_));
                Ok(Some(event))
            }
            None => Err(self.shared.closed_error()),
        }
    }

    /// Reads every event to the exit and answers the whole output.
    pub async fn wait(mut self) -> Result<ExecOutput> {
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        while let Some(event) = self.next().await? {
            match event {
                ExecEvent::Output {
                    stream: OutputStream::Stderr,
                    data,
                    ..
                } => stderr.extend_from_slice(&data),
                ExecEvent::Output { data, .. } => stdout.extend_from_slice(&data),
                ExecEvent::InputRefused { .. } => {}
                ExecEvent::Exit(result) => {
                    return Ok(ExecOutput {
                        execution_id: result.execution_id,
                        exit_code: result.exit_code,
                        setup_error: result.setup_error,
                        oom_killed: result.oom_killed.unwrap_or(false),
                        stdout,
                        stderr,
                    });
                }
            }
        }
        Err(protocol("the process's events ended without its exit"))
    }
}

/// A session in the guest: a pseudo-terminal or a shell with pipes.
///
/// [`Session::into_parts`] splits it into its input and its events.
#[derive(Debug)]
pub struct Session {
    pub session_id: u64,
    pub kind: SessionKind,
    input: SessionInputHandle,
    events: SessionEvents,
}

impl Session {
    /// The next event; `None` after the exit.
    pub async fn next(&mut self) -> Result<Option<SessionEvent>> {
        self.events.next().await
    }

    /// Sends `data` to the session's input. It does not wait for the agent's acceptance: a
    /// refusal arrives as [`SessionEvent::InputRefused`].
    pub async fn write(&mut self, data: &[u8]) -> Result<()> {
        self.input.write(data).await
    }

    /// Ends the session's input.
    pub async fn close_input(&mut self) -> Result<()> {
        self.input.close_input().await
    }

    /// Resizes the session's terminal.
    pub async fn resize(&self, rows: u32, columns: u32) -> Result<()> {
        self.input.resize(rows, columns).await
    }

    /// Closes the session; answers whether it was open.
    pub async fn close(&self) -> Result<bool> {
        self.input.close().await
    }

    /// The session's input and its events, apart.
    pub fn into_parts(self) -> (SessionInputHandle, SessionEvents) {
        (self.input, self.events)
    }
}

/// A session's input side: its bytes, its terminal's size, and its close.
pub struct SessionInputHandle {
    pub session_id: u64,
    shared: Arc<Shared>,
    offset: u64,
    key_base: String,
}

impl fmt::Debug for SessionInputHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionInputHandle")
            .field("session_id", &self.session_id)
            .field("offset", &self.offset)
            .finish()
    }
}

impl SessionInputHandle {
    /// Sends `data` to the session's input. It does not wait for the agent's acceptance: a
    /// refusal arrives as [`SessionEvent::InputRefused`].
    pub async fn write(&mut self, data: &[u8]) -> Result<()> {
        for chunk in data.chunks(CHUNK_BYTES) {
            self.send(Bytes::copy_from_slice(chunk), false).await?;
        }
        Ok(())
    }

    /// Ends the session's input.
    pub async fn close_input(&mut self) -> Result<()> {
        self.send(Bytes::new(), true).await
    }

    async fn send(&mut self, data: Bytes, eof: bool) -> Result<()> {
        let request_id = self.shared.next_request_id();
        // Each chunk is keyed by the session's key and its offset, so a resend is taken once.
        let key = if eof {
            format!("{}-eof", self.key_base)
        } else {
            format!("{}-{}", self.key_base, self.offset)
        };
        let length = data.len() as u64;
        let frame = encode_binary(host_envelope::Payload::SessionInput(SessionInput {
            request_id,
            idempotency_key: key,
            session_id: self.session_id,
            data,
            eof,
            offset: self.offset,
        }))?;
        self.shared
            .state
            .lock()
            .pending
            .insert(request_id, Pending::SessionInput(self.session_id));
        if let Err(error) = self.shared.write(&frame).await {
            self.shared.state.lock().pending.remove(&request_id);
            return Err(error);
        }
        self.offset += length;
        Ok(())
    }

    /// Resizes the session's terminal.
    pub async fn resize(&self, rows: u32, columns: u32) -> Result<()> {
        if rows == 0 || columns == 0 {
            return InvalidArgumentSnafu {
                what: "terminal size",
                reason: "rows and columns are each at least 1".to_string(),
            }
            .fail();
        }
        let (reply, answer) = oneshot::channel();
        self.shared
            .request(
                fresh_agent_key()?,
                AgentRequest::ResizePty(ResizePtyPayload {
                    session_id: self.session_id,
                    request: ResizePtyRequest { columns, rows },
                }),
                Pending::Answer(reply),
            )
            .await?;
        match answer.await.map_err(|_| self.shared.closed_error())?? {
            AgentResponse::PtyResized => Ok(()),
            other => Err(unexpected(&other, "pty_resized")),
        }
    }

    /// Closes the session; answers whether it was open.
    pub async fn close(&self) -> Result<bool> {
        let (reply, answer) = oneshot::channel();
        self.shared
            .request(
                fresh_agent_key()?,
                AgentRequest::CloseSession(CloseSessionPayload {
                    session_id: self.session_id,
                }),
                Pending::Answer(reply),
            )
            .await?;
        match answer.await.map_err(|_| self.shared.closed_error())?? {
            AgentResponse::SessionClosed(closed) => Ok(closed.closed),
            other => Err(unexpected(&other, "session_closed")),
        }
    }
}

/// A session's output, refusals of its input, and its exit.
pub struct SessionEvents {
    pub session_id: u64,
    events: mpsc::Receiver<SessionEvent>,
    shared: Arc<Shared>,
    exited: bool,
}

impl fmt::Debug for SessionEvents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionEvents")
            .field("session_id", &self.session_id)
            .field("exited", &self.exited)
            .finish()
    }
}

impl SessionEvents {
    /// The next event; `None` after the exit.
    pub async fn next(&mut self) -> Result<Option<SessionEvent>> {
        if self.exited {
            return Ok(None);
        }
        match self.events.recv().await {
            Some(event) => {
                self.exited = matches!(event, SessionEvent::Exit(_));
                Ok(Some(event))
            }
            None => Err(self.shared.closed_error()),
        }
    }
}

/// Sends a keepalive whenever the client has written nothing for 15 s.
async fn run_keepalive(shared: std::sync::Weak<Shared>) {
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    loop {
        tick.tick().await;
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let now = u64::try_from(shared.start.elapsed().as_millis()).unwrap_or(u64::MAX);
        let last = shared.last_write_ms.load(Ordering::Relaxed);
        let quiet = u64::try_from(KEEPALIVE.as_millis()).unwrap_or(u64::MAX);
        if now.saturating_sub(last) >= quiet
            && shared
                .write_control(&HostFrame::Keepalive(Keepalive {}))
                .await
                .is_err()
        {
            return;
        }
    }
}

/// Reads and routes every frame until the stream ends.
async fn run_reader(shared: Arc<Shared>, mut reader: ReadHalf<Box<dyn Io>>) {
    let reason = loop {
        let payload = match tokio::time::timeout(SILENCE, read_frame(&mut reader)).await {
            Err(_) => break format!("the agent was silent for {} s", SILENCE.as_secs()),
            Ok(Ok(None)) => break "the agent closed the stream".to_string(),
            Ok(Err(error)) => break error.to_string(),
            Ok(Ok(Some(payload))) => payload,
        };
        let routed = match decode(&payload) {
            Ok(incoming) => route(&shared, incoming).await,
            Err(error) => Err(error.to_string()),
        };
        if let Err(reason) = routed {
            break reason;
        }
    };
    shared.close(reason);
}

fn refused(refusal: AgentError) -> Error {
    AgentSnafu { refusal }.build()
}

/// Routes one frame. An error ends the connection.
async fn route(shared: &Shared, incoming: Incoming) -> std::result::Result<(), String> {
    match incoming {
        Incoming::Output(output) => route_output(shared, output).await,
        Incoming::Control(frame) => route_control(shared, *frame).await,
    }
}

async fn route_output(
    shared: &Shared,
    output: guest_envelope::Payload,
) -> std::result::Result<(), String> {
    match output {
        guest_envelope::Payload::ExecutionOutput(output) => {
            let Some(stream) = output_stream(output.stream) else {
                return Err("process output names no stream".to_string());
            };
            let sender = shared
                .state
                .lock()
                .executions
                .get(&output.execution_id)
                .cloned();
            if let Some(sender) = sender
                && sender
                    .send(ExecEvent::Output {
                        stream,
                        data: output.data,
                        offset: output.offset,
                    })
                    .await
                    .is_err()
            {
                shared.state.lock().executions.remove(&output.execution_id);
            }
        }
        guest_envelope::Payload::SessionOutput(output) => {
            let Some(stream) = output_stream(output.stream) else {
                return Err("session output names no stream".to_string());
            };
            let sender = shared
                .state
                .lock()
                .sessions
                .get(&output.session_id)
                .cloned();
            if let Some(sender) = sender
                && sender
                    .send(SessionEvent::Output {
                        stream,
                        data: output.data,
                        offset: output.offset,
                    })
                    .await
                    .is_err()
            {
                shared.state.lock().sessions.remove(&output.session_id);
            }
        }
        guest_envelope::Payload::FileOutput(output) => {
            let sender = shared
                .state
                .lock()
                .downloads
                .get(&output.transfer_id)
                .cloned();
            if let Some(sender) = sender
                && sender
                    .send(DownloadEvent::Data {
                        offset: output.offset,
                        data: output.data,
                    })
                    .await
                    .is_err()
            {
                shared.state.lock().downloads.remove(&output.transfer_id);
            }
        }
        guest_envelope::Payload::FileCredit(credit) => {
            if let Some(upload) = shared.state.lock().uploads.get(&credit.transfer_id) {
                upload.credit.send_modify(|granted| {
                    *granted = (*granted).max(credit.up_to);
                });
            }
        }
        // The client asks for no streamed answer; a stray part is dropped.
        guest_envelope::Payload::ResponseData(_) => {}
        guest_envelope::Payload::ControlJson(_) => {
            return Err("a control frame in a stream variant".to_string());
        }
    }
    Ok(())
}

async fn route_control(shared: &Shared, frame: GuestFrame) -> std::result::Result<(), String> {
    match frame {
        GuestFrame::Response(response) => {
            let pending = shared.state.lock().pending.remove(&response.request_id);
            if let Some(pending) = pending {
                answer_pending(shared, pending, response.response);
            }
        }
        GuestFrame::Error(error) => match error.request_id {
            Some(request_id) => {
                let pending = shared.state.lock().pending.remove(&request_id);
                if let Some(pending) = pending {
                    refuse_pending(shared, pending, error.error).await;
                }
            }
            None => {
                return Err(format!(
                    "the agent refused the connection: {}: {}",
                    crate::error::agent_code(error.error.code),
                    error.error.message
                ));
            }
        },
        GuestFrame::Exit(exit) => {
            let sender = shared
                .state
                .lock()
                .executions
                .remove(&exit.result.execution_id);
            if let Some(sender) = sender {
                // A dropped receiver wants nothing more.
                let _ = sender.send(ExecEvent::Exit(exit.result)).await;
            }
        }
        GuestFrame::SessionExit(exit) => {
            let sender = shared.state.lock().sessions.remove(&exit.session_id);
            if let Some(sender) = sender {
                let _ = sender.send(SessionEvent::Exit(exit)).await;
            }
        }
        GuestFrame::InputRefused(refusal) => {
            let sender = shared
                .state
                .lock()
                .executions
                .get(&refusal.execution_id)
                .cloned();
            if let Some(sender) = sender {
                let _ = sender
                    .send(ExecEvent::InputRefused {
                        accepted: refusal.accepted,
                    })
                    .await;
            }
        }
        GuestFrame::TransferEnded(ended) => {
            end_transfer(shared, ended.transfer_id, Ok(ended.result)).await
        }
        GuestFrame::TransferFailed(failed) => {
            end_transfer(shared, failed.transfer_id, Err(failed.error)).await;
        }
        GuestFrame::HelloAck(_) | GuestFrame::Ready(_) => {
            return Err("the agent repeated its handshake".to_string());
        }
        GuestFrame::ResponseData(_)
        | GuestFrame::Stdout(_)
        | GuestFrame::Stderr(_)
        | GuestFrame::SessionOutput(_) => {
            return Err("the agent sent a stream's bytes in a JSON frame".to_string());
        }
        GuestFrame::FileWatchEvent(_) | GuestFrame::Keepalive(_) => {}
    }
    Ok(())
}

async fn end_transfer(
    shared: &Shared,
    transfer_id: u64,
    outcome: std::result::Result<TransferResult, AgentError>,
) {
    let (upload, download) = {
        let mut state = shared.state.lock();
        (
            state.uploads.remove(&transfer_id),
            state.downloads.remove(&transfer_id),
        )
    };
    if let Some(mut upload) = upload {
        if let Some(end) = upload.end.take() {
            let _ = end.send(outcome);
        }
    } else if let Some(download) = download {
        let _ = download.send(DownloadEvent::Ended(outcome)).await;
    }
}

fn answer_pending(shared: &Shared, pending: Pending, answer: AgentResponse) {
    match pending {
        Pending::Exec(reply) => {
            let outcome = match answer {
                AgentResponse::ExecAccepted(accepted) => Ok(accepted),
                other => Err(unexpected(&other, "exec_accepted")),
            }
            .map(|accepted: ExecAccepted| {
                let (sender, receiver) = mpsc::channel(CHANNEL_FRAMES);
                shared
                    .state
                    .lock()
                    .executions
                    .insert(accepted.execution_id, sender);
                (accepted, receiver)
            });
            if let Err(Ok((accepted, _))) = reply.send(outcome) {
                shared
                    .state
                    .lock()
                    .executions
                    .remove(&accepted.execution_id);
            }
        }
        Pending::Session(reply) => {
            let outcome = match answer {
                AgentResponse::SessionCreated(created) => Ok(created),
                other => Err(unexpected(&other, "session_created")),
            }
            .map(|created: SessionCreated| {
                let (sender, receiver) = mpsc::channel(CHANNEL_FRAMES);
                shared
                    .state
                    .lock()
                    .sessions
                    .insert(created.session_id, sender);
                (created, receiver)
            });
            if let Err(Ok((created, _))) = reply.send(outcome) {
                shared.state.lock().sessions.remove(&created.session_id);
            }
        }
        Pending::Upload(reply) => {
            let outcome = match answer {
                AgentResponse::UploadCompleted(result) => Ok(UploadStart::Completed(result)),
                AgentResponse::UploadOpened(opened) => {
                    let (credit, credit_receiver) = watch::channel(opened.credit);
                    let (end, end_receiver) = oneshot::channel();
                    shared.state.lock().uploads.insert(
                        opened.transfer_id,
                        Upload {
                            credit,
                            end: Some(end),
                        },
                    );
                    Ok(UploadStart::Opened {
                        transfer_id: opened.transfer_id,
                        offset: opened.offset,
                        credit: credit_receiver,
                        end: end_receiver,
                    })
                }
                other => Err(unexpected(&other, "upload_opened")),
            };
            if let Err(Ok(UploadStart::Opened { transfer_id, .. })) = reply.send(outcome) {
                shared.state.lock().uploads.remove(&transfer_id);
            }
        }
        Pending::Download(reply) => {
            let outcome = match answer {
                AgentResponse::DownloadOpened(opened) => Ok(opened),
                other => Err(unexpected(&other, "download_opened")),
            }
            .map(|opened| {
                let (sender, receiver) = mpsc::channel(CHANNEL_FRAMES);
                shared
                    .state
                    .lock()
                    .downloads
                    .insert(opened.transfer_id, sender);
                (opened.transfer_id, opened.offset, receiver)
            });
            if let Err(Ok((transfer_id, _, _))) = reply.send(outcome) {
                shared.state.lock().downloads.remove(&transfer_id);
            }
        }
        Pending::Answer(reply) => {
            let _ = reply.send(Ok(answer));
        }
        Pending::SessionInput(_) => {}
    }
}

async fn refuse_pending(shared: &Shared, pending: Pending, refusal: AgentError) {
    match pending {
        Pending::Exec(reply) => drop(reply.send(Err(refused(refusal)))),
        Pending::Session(reply) => drop(reply.send(Err(refused(refusal)))),
        Pending::Upload(reply) => drop(reply.send(Err(refused(refusal)))),
        Pending::Download(reply) => drop(reply.send(Err(refused(refusal)))),
        Pending::Answer(reply) => drop(reply.send(Err(refused(refusal)))),
        Pending::SessionInput(session_id) => {
            let sender = shared.state.lock().sessions.get(&session_id).cloned();
            if let Some(sender) = sender {
                let _ = sender.send(SessionEvent::InputRefused(refusal)).await;
            }
        }
    }
}

#[cfg(test)]
#[path = "agent.test.rs"]
mod tests;
