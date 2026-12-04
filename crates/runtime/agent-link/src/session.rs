//! The agent session: one handshaken connection to a guest agent.
//!
//! One writer task owns the connection's write side and sends `Keepalive` after 15 s of
//! silence; one reader task owns the read side, judges the agent by silence (a session the agent
//! leaves silent past its bound ends), and routes every frame: an answer to the request that
//! waits for it, a stream's bytes to the handle that reads it. A request's answer is correlated
//! by `request_id`, not by order; its deadline bounds the wait, never the agent's work, so a
//! request that met its deadline or a lost connection is retried with the same idempotency key,
//! on this session or another.
//!
//! The answer that starts or attaches a process (or opens a transfer or a watch) registers the
//! stream before it is delivered, so no byte the agent sends behind it is missed. A process or
//! watch handle that falls behind its bound is detached (its `lagged` mark is set) rather than
//! stall the connection: the caller attaches again from the offset it holds.

use std::io::IoSlice;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use agentrun_guest_wire::agent::v1::{
    ExecutionInput, FileCredit, FileInput, SessionInput, guest_envelope, host_envelope,
};
use agentrun_guest_wire::handshake::KEEPALIVE_AFTER;
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, ExecAccepted, ExecRequest, ExecResult, FileWatchEvent, GuestFrame,
    HostFrame, KillExecutionFrame, OutputStream, ProcessKind, RequestFrame, SessionExitFrame,
    TransferDirection, TransferResult,
};
use agentrun_guest_wire::{
    AgentError, FRAME_HEADER_BYTES, GuestWireVersion, Hello, HelloAck, IdempotencyKey, Keepalive,
    Ready, StreamFrame, decode_control_json, decode_guest, encode_control, payload_length,
};
use ahash::AHashMap;
use base64::Engine;
use bytes::{Bytes, BytesMut};
use parking_lot::Mutex;
use snafu::{OptionExt, ResultExt};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::error::{
    AnswerTooLargeSnafu, ClosedSnafu, DeadlineSnafu, Error, IoSnafu, RefusedSnafu,
    SeedNotTakenSnafu, TimedOutSnafu, UnexpectedSnafu, WireMismatchSnafu, WireSnafu,
    WireTooOldSnafu,
};

/// The bounds of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionConfig {
    /// The node sends `Keepalive` after this much silence.
    pub keepalive_after: Duration,
    /// The session ends when the agent is silent this long; at least twice the keepalive.
    pub silence: Duration,
    /// Frames queued to the writer before a sender waits.
    pub write_queue: usize,
    /// Events queued to one process or watch handle before it is detached.
    pub stream_events: usize,
    /// The largest streamed answer collected for one request.
    pub max_answer_bytes: usize,
    /// The largest piece of an upload sent in one frame.
    pub upload_chunk: usize,
}

impl Default for SessionConfig {
    fn default() -> Self {
        SessionConfig {
            keepalive_after: KEEPALIVE_AFTER,
            silence: Duration::from_secs(45),
            write_queue: 256,
            stream_events: 1024,
            max_answer_bytes: 16 << 20,
            upload_chunk: 256 << 10,
        }
    }
}

/// An answer: the agent's response, the bytes it streamed before it, and the stream it opened.
#[derive(Debug)]
pub struct Answer {
    pub response: AgentResponse,
    /// The request's streamed answer (`ResponseData`), in order.
    pub data: Bytes,
    /// The process, transfer or watch the answer opened.
    pub stream: Option<OpenedStream>,
}

/// What an answer opened.
#[derive(Debug)]
pub enum OpenedStream {
    Process(ProcessStream),
    Upload(Upload),
    Download(Download),
    Watch(WatchStream),
}

/// One event of a process's streams.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProcessEvent {
    /// Output at `offset` of its stream.
    Output {
        stream: OutputStream,
        offset: u64,
        data: Bytes,
    },
    /// An execution's end, after all its output.
    Exit(ExecResult),
    /// A session's end, after all its output.
    SessionExit(SessionExitFrame),
    /// An execution's input past its bounds: refused from `accepted` on.
    InputRefused { accepted: u64 },
}

/// One event of a download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadEvent {
    Data { offset: u64, data: Bytes },
    Ended(TransferResult),
    Failed(AgentError),
}

enum Outgoing {
    Frame(Vec<u8>),
    Stream(StreamFrame),
}

struct Subscriber<T> {
    tx: mpsc::Sender<T>,
    lagged: Arc<AtomicBool>,
}

impl<T> Subscriber<T> {
    /// Delivers `event`; answers whether the subscriber stays.
    fn deliver(&self, event: T) -> bool {
        match self.tx.try_send(event) {
            Ok(()) => true,
            Err(mpsc::error::TrySendError::Full(_)) => {
                self.lagged.store(true, Ordering::Release);
                false
            }
            Err(mpsc::error::TrySendError::Closed(_)) => false,
        }
    }
}

struct Pending {
    reply: oneshot::Sender<Result<Answer, Error>>,
    data: BytesMut,
    download_window: Option<u64>,
}

struct UploadState {
    granted: watch::Sender<u64>,
    outcome: watch::Sender<Option<Result<TransferResult, AgentError>>>,
}

#[derive(Default)]
struct State {
    pending: AHashMap<u64, Pending>,
    executions: AHashMap<u64, Subscriber<ProcessEvent>>,
    sessions: AHashMap<u64, Subscriber<ProcessEvent>>,
    uploads: AHashMap<u64, Arc<UploadState>>,
    downloads: AHashMap<u64, mpsc::UnboundedSender<DownloadEvent>>,
    watches: AHashMap<u64, Subscriber<FileWatchEvent>>,
    closed: Option<String>,
}

struct Inner {
    config: SessionConfig,
    writer: mpsc::Sender<Outgoing>,
    next_request: AtomicU64,
    state: Mutex<State>,
    closed: watch::Sender<Option<String>>,
}

/// A handshaken session with a guest agent.
#[derive(Debug)]
pub struct GuestSession {
    inner: Arc<Inner>,
    tasks: [JoinHandle<()>; 2],
    wire: GuestWireVersion,
    ack: HelloAck,
    ready: Ready,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inner")
            .field("config", &self.config)
            .field("closed", &self.state.lock().closed)
            .finish_non_exhaustive()
    }
}

impl Drop for GuestSession {
    fn drop(&mut self) {
        self.inner.close("the session was dropped");
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl GuestSession {
    /// Runs the handshake on `stream` within `timeout`: sends `hello`, reads `HelloAck` and
    /// `Ready`, admits the agent's wire and checks that `Ready` took the hello's seed. Answers the
    /// session, its reader and writer started.
    pub async fn handshake<S>(
        stream: S,
        hello: &Hello,
        config: SessionConfig,
        timeout: Duration,
    ) -> Result<GuestSession, Error>
    where
        S: AsyncRead + AsyncWrite + Send + 'static,
    {
        let (mut reader, mut writer) = tokio::io::split(stream);
        let mut buffer = BytesMut::new();
        let exchange = async {
            let frame = encode_control(&HostFrame::Hello(hello.clone())).context(WireSnafu)?;
            writer.write_all(&frame).await.context(IoSnafu)?;
            let ack = loop {
                match read_control(&mut reader, &mut buffer).await? {
                    GuestFrame::HelloAck(ack) => break ack,
                    GuestFrame::Keepalive(_) => {}
                    GuestFrame::Error(refusal) => {
                        return RefusedSnafu {
                            refusal: refusal.error,
                        }
                        .fail();
                    }
                    other => return unexpected(&other),
                }
            };
            let wire = GuestWireVersion::CURRENT
                .admit(ack.wire)
                .context(WireMismatchSnafu)?;
            let ready = loop {
                match read_control(&mut reader, &mut buffer).await? {
                    GuestFrame::Ready(ready) => break ready,
                    GuestFrame::Keepalive(_) => {}
                    GuestFrame::Error(refusal) => {
                        return RefusedSnafu {
                            refusal: refusal.error,
                        }
                        .fail();
                    }
                    other => return unexpected(&other),
                }
            };
            if !ready.took_seed_of(hello) {
                let machine_id = hello
                    .restore
                    .as_ref()
                    .map(|seed| seed.machine_id.clone())
                    .unwrap_or_default();
                return SeedNotTakenSnafu { machine_id }.fail();
            }
            Ok::<(HelloAck, Ready, GuestWireVersion), Error>((ack, ready, wire))
        };
        let (ack, ready, wire) = tokio::time::timeout(timeout, exchange)
            .await
            .ok()
            .context(TimedOutSnafu {
                what: "the handshake",
            })??;

        let (tx, rx) = mpsc::channel(config.write_queue.max(1));
        let inner = Arc::new(Inner {
            config,
            writer: tx,
            next_request: AtomicU64::new(1),
            state: Mutex::new(State::default()),
            closed: watch::Sender::new(None),
        });
        let writer_task = tokio::spawn(write_loop(writer, rx, Arc::clone(&inner)));
        let reader_task = tokio::spawn(read_loop(reader, buffer, Arc::clone(&inner)));
        Ok(GuestSession {
            inner,
            tasks: [writer_task, reader_task],
            wire,
            ack,
            ready,
        })
    }

    /// The wire both ends speak: the agent's major at the lower minor of the two.
    pub fn wire(&self) -> GuestWireVersion {
        self.wire
    }

    /// The agent's `HelloAck`: its wire and its build.
    pub fn hello_ack(&self) -> &HelloAck {
        &self.ack
    }

    /// The agent's `Ready`: its boot marks, the root it observes, its clock over the exchange,
    /// the seed it took, its VM generation device and its hook points.
    pub fn ready(&self) -> &Ready {
        &self.ready
    }

    /// Why the session ended, or `None` while it runs.
    pub fn closed_reason(&self) -> Option<String> {
        self.inner.state.lock().closed.clone()
    }

    /// Waits until the session ends; answers why.
    pub async fn closed(&self) -> String {
        let mut rx = self.inner.closed.subscribe();
        match rx.wait_for(Option::is_some).await {
            Ok(reason) => reason.clone().unwrap_or_default(),
            Err(_) => "the session ended".to_string(),
        }
    }

    /// Ends the session: every request waiting fails, every stream ends.
    pub fn close(&self) {
        self.inner.close("the node closed the session");
    }

    /// Sends one request and waits for its answer until `deadline`. A request that needs a wire
    /// the agent lacks is refused before it is sent.
    pub async fn request(
        &self,
        key: IdempotencyKey,
        request: AgentRequest,
        deadline: Instant,
    ) -> Result<Answer, Error> {
        self.wire
            .require(request.required_wire(), request.operation())
            .context(WireTooOldSnafu)?;
        let download_window = match &request {
            AgentRequest::OpenTransfer(open) => match &open.direction {
                TransferDirection::Download(download) => Some(download.window),
                TransferDirection::Upload(_) => None,
            },
            _ => None,
        };
        let request_id = self.inner.next_request.fetch_add(1, Ordering::Relaxed);
        let frame = encode_control(&HostFrame::Request(RequestFrame {
            request_id,
            idempotency_key: key,
            request,
        }))
        .context(WireSnafu)?;
        self.exchange(
            request_id,
            Outgoing::Frame(frame),
            download_window,
            deadline,
        )
        .await
    }

    /// Whether the agent answers: a probe, answered `alive`.
    pub async fn probe(&self, key: IdempotencyKey, deadline: Instant) -> Result<(), Error> {
        match self
            .request(key, AgentRequest::Probe, deadline)
            .await?
            .response
        {
            AgentResponse::Alive => Ok(()),
            other => unexpected_response(&other),
        }
    }

    /// Starts an execution; answers its acceptance and its streams. An execute that names a
    /// running command answers that command with `started: false`.
    pub async fn execute(
        &self,
        key: IdempotencyKey,
        exec: ExecRequest,
        deadline: Instant,
    ) -> Result<(ExecAccepted, ProcessStream), Error> {
        let answer = self
            .request(key, AgentRequest::Execute(exec), deadline)
            .await?;
        match (answer.response, answer.stream) {
            (AgentResponse::ExecAccepted(accepted), Some(OpenedStream::Process(stream))) => {
                Ok((accepted, stream))
            }
            (other, _) => unexpected_response(&other),
        }
    }

    /// Sends an execution's input at `offset`, its bytes never copied into a frame buffer; the
    /// agent skips bytes it already took and refuses a gap. Input past its bounds is answered
    /// on the execution's stream with [`ProcessEvent::InputRefused`].
    pub async fn send_execution_input(
        &self,
        execution_id: u64,
        offset: u64,
        data: Bytes,
        eof: bool,
    ) -> Result<(), Error> {
        let frame = StreamFrame::host(host_envelope::Payload::ExecutionInput(ExecutionInput {
            execution_id,
            data,
            eof,
            offset,
        }))
        .context(WireSnafu)?;
        self.inner.send(Outgoing::Stream(frame)).await
    }

    /// Ends an execution's process group, after `grace_ms` of SIGTERM where it names one.
    pub async fn kill_execution(
        &self,
        execution_id: u64,
        grace_ms: Option<u64>,
    ) -> Result<(), Error> {
        let frame = encode_control(&HostFrame::KillExecution(KillExecutionFrame {
            execution_id,
            grace_ms,
        }))
        .context(WireSnafu)?;
        self.inner.send(Outgoing::Frame(frame)).await
    }

    /// Sends a session's input at `offset`, a request answered `session_input_accepted`.
    pub async fn session_input(
        &self,
        key: IdempotencyKey,
        session_id: u64,
        offset: u64,
        data: Bytes,
        eof: bool,
        deadline: Instant,
    ) -> Result<(), Error> {
        let request_id = self.inner.next_request.fetch_add(1, Ordering::Relaxed);
        let frame = StreamFrame::host(host_envelope::Payload::SessionInput(SessionInput {
            request_id,
            idempotency_key: key.into(),
            session_id,
            data,
            eof,
            offset,
        }))
        .context(WireSnafu)?;
        let answer = self
            .exchange(request_id, Outgoing::Stream(frame), None, deadline)
            .await?;
        match answer.response {
            AgentResponse::SessionInputAccepted => Ok(()),
            other => unexpected_response(&other),
        }
    }

    async fn exchange(
        &self,
        request_id: u64,
        frame: Outgoing,
        download_window: Option<u64>,
        deadline: Instant,
    ) -> Result<Answer, Error> {
        let (reply, answer) = oneshot::channel();
        {
            let mut state = self.inner.state.lock();
            if let Some(reason) = &state.closed {
                return ClosedSnafu {
                    reason: reason.clone(),
                }
                .fail();
            }
            state.pending.insert(
                request_id,
                Pending {
                    reply,
                    data: BytesMut::new(),
                    download_window,
                },
            );
        }
        let result = tokio::time::timeout_at(deadline, async {
            self.inner.send(frame).await?;
            answer.await.map_err(|_| {
                ClosedSnafu {
                    reason: "the session ended",
                }
                .build()
            })?
        })
        .await;
        match result {
            Ok(answer) => answer,
            Err(_) => {
                self.inner.state.lock().pending.remove(&request_id);
                DeadlineSnafu.fail()
            }
        }
    }
}

impl Inner {
    async fn send(&self, frame: Outgoing) -> Result<(), Error> {
        if let Some(reason) = self.state.lock().closed.clone() {
            return ClosedSnafu { reason }.fail();
        }
        self.writer.send(frame).await.map_err(|_| {
            ClosedSnafu {
                reason: "the writer ended",
            }
            .build()
        })
    }

    /// Ends the session once: every waiting request fails and every stream ends.
    fn close(&self, reason: &str) {
        let taken = {
            let mut state = self.state.lock();
            if state.closed.is_some() {
                return;
            }
            state.closed = Some(reason.to_string());
            state.executions.clear();
            state.sessions.clear();
            state.downloads.clear();
            state.watches.clear();
            for upload in state.uploads.values() {
                upload.outcome.send_if_modified(|outcome| {
                    outcome.get_or_insert_with(|| Err(lost(reason)));
                    true
                });
            }
            state.uploads.clear();
            std::mem::take(&mut state.pending)
        };
        for (_, pending) in taken {
            let _ = pending.reply.send(
                ClosedSnafu {
                    reason: reason.to_string(),
                }
                .fail(),
            );
        }
        self.closed.send_replace(Some(reason.to_string()));
    }

    /// Routes one frame the agent sent.
    fn dispatch(self: &Arc<Self>, payload: Bytes) -> Result<(), Error> {
        let envelope = decode_guest(payload).context(WireSnafu)?;
        let Some(payload) = envelope.payload else {
            return UnexpectedSnafu {
                what: "an empty envelope",
            }
            .fail();
        };
        match payload {
            guest_envelope::Payload::ControlJson(json) => {
                let frame = decode_control_json::<GuestFrame>(&json).context(WireSnafu)?;
                self.control(frame)
            }
            guest_envelope::Payload::ExecutionOutput(m) => {
                let stream = wire_stream(m.stream)?;
                self.process(
                    ProcessKind::Execution,
                    m.execution_id,
                    ProcessEvent::Output {
                        stream,
                        offset: m.offset,
                        data: m.data,
                    },
                    false,
                );
                Ok(())
            }
            guest_envelope::Payload::SessionOutput(m) => {
                let stream = wire_stream(m.stream)?;
                self.process(
                    ProcessKind::Session,
                    m.session_id,
                    ProcessEvent::Output {
                        stream,
                        offset: m.offset,
                        data: m.data,
                    },
                    false,
                );
                Ok(())
            }
            guest_envelope::Payload::ResponseData(m) => {
                self.response_data(m.request_id, m.offset, &m.data);
                Ok(())
            }
            guest_envelope::Payload::FileOutput(m) => {
                let state = self.state.lock();
                if let Some(download) = state.downloads.get(&m.transfer_id) {
                    let _ = download.send(DownloadEvent::Data {
                        offset: m.offset,
                        data: m.data,
                    });
                }
                Ok(())
            }
            guest_envelope::Payload::FileCredit(m) => {
                let state = self.state.lock();
                if let Some(upload) = state.uploads.get(&m.transfer_id) {
                    upload.granted.send_if_modified(|granted| {
                        let raised = m.up_to > *granted;
                        *granted = (*granted).max(m.up_to);
                        raised
                    });
                }
                Ok(())
            }
        }
    }

    fn control(self: &Arc<Self>, frame: GuestFrame) -> Result<(), Error> {
        match frame {
            GuestFrame::Keepalive(_) => {}
            GuestFrame::Response(response) => self.answer(response.request_id, response.response),
            GuestFrame::Error(refusal) => match refusal.request_id {
                Some(request_id) => {
                    let pending = self.state.lock().pending.remove(&request_id);
                    if let Some(pending) = pending {
                        let _ = pending.reply.send(
                            RefusedSnafu {
                                refusal: refusal.error,
                            }
                            .fail(),
                        );
                    }
                }
                None => {
                    return RefusedSnafu {
                        refusal: refusal.error,
                    }
                    .fail();
                }
            },
            GuestFrame::ResponseData(frame) => {
                let data = base64_bytes(frame.data.as_deref())?;
                self.response_data(frame.request_id, frame.offset.unwrap_or(0), &data);
            }
            GuestFrame::Stdout(frame) => {
                let data = base64_bytes(frame.data.as_deref())?;
                self.process(
                    ProcessKind::Execution,
                    frame.execution_id,
                    ProcessEvent::Output {
                        stream: OutputStream::Stdout,
                        offset: frame.offset.unwrap_or(0),
                        data,
                    },
                    false,
                );
            }
            GuestFrame::Stderr(frame) => {
                let data = base64_bytes(frame.data.as_deref())?;
                self.process(
                    ProcessKind::Execution,
                    frame.execution_id,
                    ProcessEvent::Output {
                        stream: OutputStream::Stderr,
                        offset: frame.offset.unwrap_or(0),
                        data,
                    },
                    false,
                );
            }
            GuestFrame::SessionOutput(frame) => {
                let data = base64_bytes(frame.data.as_deref())?;
                self.process(
                    ProcessKind::Session,
                    frame.session_id,
                    ProcessEvent::Output {
                        stream: frame.stream,
                        offset: frame.offset.unwrap_or(0),
                        data,
                    },
                    false,
                );
            }
            GuestFrame::Exit(frame) => {
                let id = frame.result.execution_id;
                self.process(
                    ProcessKind::Execution,
                    id,
                    ProcessEvent::Exit(frame.result),
                    true,
                );
            }
            GuestFrame::SessionExit(frame) => {
                let id = frame.session_id;
                self.process(
                    ProcessKind::Session,
                    id,
                    ProcessEvent::SessionExit(frame),
                    true,
                );
            }
            GuestFrame::InputRefused(frame) => self.process(
                ProcessKind::Execution,
                frame.execution_id,
                ProcessEvent::InputRefused {
                    accepted: frame.accepted,
                },
                false,
            ),
            GuestFrame::FileWatchEvent(frame) => {
                let mut state = self.state.lock();
                let watch_id = frame.event.watch_id;
                let keep = state
                    .watches
                    .get(&watch_id)
                    .is_some_and(|watch| watch.deliver(frame.event));
                if !keep {
                    state.watches.remove(&watch_id);
                }
            }
            GuestFrame::TransferEnded(frame) => {
                self.transfer_end(frame.transfer_id, Ok(frame.result))
            }
            GuestFrame::TransferFailed(frame) => {
                self.transfer_end(frame.transfer_id, Err(frame.error));
            }
            other @ (GuestFrame::HelloAck(_) | GuestFrame::Ready(_)) => return unexpected(&other),
        }
        Ok(())
    }

    /// Delivers an answer, first registering what it opened.
    fn answer(self: &Arc<Self>, request_id: u64, response: AgentResponse) {
        let mut state = self.state.lock();
        let Some(pending) = state.pending.remove(&request_id) else {
            // A request whose deadline passed: its answer is the agent's to remember.
            return;
        };
        let events = self.config.stream_events.max(1);
        let stream = match &response {
            AgentResponse::ExecAccepted(accepted) => Some(OpenedStream::Process(subscribe(
                &mut state.executions,
                ProcessKind::Execution,
                accepted.execution_id,
                events,
            ))),
            AgentResponse::SessionCreated(created) => Some(OpenedStream::Process(subscribe(
                &mut state.sessions,
                ProcessKind::Session,
                created.session_id,
                events,
            ))),
            AgentResponse::Attached(attached) => {
                let map = match attached.kind {
                    ProcessKind::Execution => &mut state.executions,
                    ProcessKind::Session => &mut state.sessions,
                };
                Some(OpenedStream::Process(subscribe(
                    map,
                    attached.kind,
                    attached.id,
                    events,
                )))
            }
            AgentResponse::UploadOpened(opened) => {
                let upload = Arc::new(UploadState {
                    granted: watch::Sender::new(opened.credit),
                    outcome: watch::Sender::new(None),
                });
                state
                    .uploads
                    .insert(opened.transfer_id, Arc::clone(&upload));
                Some(OpenedStream::Upload(Upload {
                    inner: Arc::clone(self),
                    transfer_id: opened.transfer_id,
                    next: opened.offset,
                    state: upload,
                }))
            }
            AgentResponse::DownloadOpened(opened) => {
                let (tx, rx) = mpsc::unbounded_channel();
                state.downloads.insert(opened.transfer_id, tx);
                Some(OpenedStream::Download(Download {
                    inner: Arc::clone(self),
                    transfer_id: opened.transfer_id,
                    next: opened.offset,
                    size: opened.size,
                    window: pending.download_window.unwrap_or(0),
                    rx,
                }))
            }
            AgentResponse::FileWatchStarted(started) => {
                let (tx, rx) = mpsc::channel(events);
                let lagged = Arc::new(AtomicBool::new(false));
                state.watches.insert(
                    started.watch_id,
                    Subscriber {
                        tx,
                        lagged: Arc::clone(&lagged),
                    },
                );
                Some(OpenedStream::Watch(WatchStream {
                    watch_id: started.watch_id,
                    rx,
                    lagged,
                }))
            }
            _ => None,
        };
        drop(state);
        let _ = pending.reply.send(Ok(Answer {
            response,
            data: pending.data.freeze(),
            stream,
        }));
    }

    fn response_data(&self, request_id: u64, offset: u64, data: &[u8]) {
        let mut state = self.state.lock();
        let Some(pending) = state.pending.get_mut(&request_id) else {
            return;
        };
        let held = pending.data.len() as u64;
        let end = offset.saturating_add(data.len() as u64);
        let failure = if offset > held {
            Some(
                UnexpectedSnafu {
                    what: "a streamed answer with a gap",
                }
                .build(),
            )
        } else if end > held {
            let fresh = &data[(held - offset) as usize..];
            if pending.data.len() + fresh.len() > self.config.max_answer_bytes {
                Some(
                    AnswerTooLargeSnafu {
                        limit: self.config.max_answer_bytes,
                    }
                    .build(),
                )
            } else {
                pending.data.extend_from_slice(fresh);
                None
            }
        } else {
            None
        };
        if let Some(error) = failure
            && let Some(pending) = state.pending.remove(&request_id)
        {
            let _ = pending.reply.send(Err(error));
        }
    }

    fn process(&self, kind: ProcessKind, id: u64, event: ProcessEvent, last: bool) {
        let mut state = self.state.lock();
        let map = match kind {
            ProcessKind::Execution => &mut state.executions,
            ProcessKind::Session => &mut state.sessions,
        };
        let keep = map.get(&id).is_some_and(|sub| sub.deliver(event));
        if !keep || last {
            map.remove(&id);
        }
    }

    fn transfer_end(&self, transfer_id: u64, outcome: Result<TransferResult, AgentError>) {
        let mut state = self.state.lock();
        if let Some(upload) = state.uploads.remove(&transfer_id) {
            upload.outcome.send_replace(Some(outcome));
        } else if let Some(download) = state.downloads.remove(&transfer_id) {
            let _ = download.send(match outcome {
                Ok(result) => DownloadEvent::Ended(result),
                Err(error) => DownloadEvent::Failed(error),
            });
        }
    }
}

fn subscribe(
    map: &mut AHashMap<u64, Subscriber<ProcessEvent>>,
    kind: ProcessKind,
    id: u64,
    events: usize,
) -> ProcessStream {
    let (tx, rx) = mpsc::channel(events);
    let lagged = Arc::new(AtomicBool::new(false));
    map.insert(
        id,
        Subscriber {
            tx,
            lagged: Arc::clone(&lagged),
        },
    );
    ProcessStream {
        kind,
        id,
        rx,
        lagged,
    }
}

/// A process's streams: its output in order, then its end.
#[derive(Debug)]
pub struct ProcessStream {
    kind: ProcessKind,
    id: u64,
    rx: mpsc::Receiver<ProcessEvent>,
    lagged: Arc<AtomicBool>,
}

impl ProcessStream {
    /// The next event; `None` after the process's end, or once the stream was detached (see
    /// [`ProcessStream::lagged`]) or the session ended.
    pub async fn next(&mut self) -> Option<ProcessEvent> {
        self.rx.recv().await
    }

    /// Whether the stream was detached because its reader fell behind; attach again from the
    /// offsets held.
    pub fn lagged(&self) -> bool {
        self.lagged.load(Ordering::Acquire)
    }

    /// Whether it is an execution or a session.
    pub fn kind(&self) -> ProcessKind {
        self.kind
    }

    /// The execution's or session's ID.
    pub fn id(&self) -> u64 {
        self.id
    }
}

/// A watch's events.
#[derive(Debug)]
pub struct WatchStream {
    watch_id: u64,
    rx: mpsc::Receiver<FileWatchEvent>,
    lagged: Arc<AtomicBool>,
}

impl WatchStream {
    /// The next event; `None` once the watch or the session ended, or the stream was detached.
    pub async fn next(&mut self) -> Option<FileWatchEvent> {
        self.rx.recv().await
    }

    /// Whether the stream was detached because its reader fell behind.
    pub fn lagged(&self) -> bool {
        self.lagged.load(Ordering::Acquire)
    }

    /// The watch's ID.
    pub fn watch_id(&self) -> u64 {
        self.watch_id
    }
}

/// An upload: bytes sent never past the agent's credit, which it raises as it writes.
pub struct Upload {
    inner: Arc<Inner>,
    transfer_id: u64,
    next: u64,
    state: Arc<UploadState>,
}

impl std::fmt::Debug for Upload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Upload")
            .field("transfer_id", &self.transfer_id)
            .field("next", &self.next)
            .finish_non_exhaustive()
    }
}

impl Upload {
    /// The transfer's ID.
    pub fn transfer_id(&self) -> u64 {
        self.transfer_id
    }

    /// The offset of the next byte to send: where the agent's upload stood when it opened, plus
    /// what this handle sent.
    pub fn offset(&self) -> u64 {
        self.next
    }

    /// Sends `data` at the current offset, waiting for credit as it goes; with `eof`, the upload
    /// ends after these bytes.
    pub async fn send(&mut self, mut data: Bytes, eof: bool) -> Result<(), Error> {
        let mut granted = self.state.granted.subscribe();
        let mut outcome = self.state.outcome.subscribe();
        let chunk = self.inner.config.upload_chunk.max(1);
        if data.is_empty() && !eof {
            return Ok(());
        }
        loop {
            if let Some(result) = outcome.borrow().clone() {
                return match result {
                    Err(refusal) => RefusedSnafu { refusal }.fail(),
                    Ok(_) => UnexpectedSnafu {
                        what: "bytes after the upload's end",
                    }
                    .fail(),
                };
            }
            let room = granted.borrow().saturating_sub(self.next);
            if room == 0 && !data.is_empty() {
                tokio::select! {
                    changed = granted.changed() => if changed.is_err() {
                        return ClosedSnafu { reason: "the upload's credit ended" }.fail();
                    },
                    _ = outcome.changed() => {}
                }
                continue;
            }
            let take = data
                .len()
                .min(chunk)
                .min(usize::try_from(room).unwrap_or(usize::MAX));
            let piece = data.split_to(take);
            let last = data.is_empty();
            let frame = StreamFrame::host(host_envelope::Payload::FileInput(FileInput {
                transfer_id: self.transfer_id,
                data: piece,
                eof: eof && last,
                offset: self.next,
            }))
            .context(WireSnafu)?;
            self.inner.send(Outgoing::Stream(frame)).await?;
            self.next += take as u64;
            if last {
                return Ok(());
            }
        }
    }

    /// Waits for the upload's end: its result, or the agent's refusal.
    pub async fn finish(&self) -> Result<TransferResult, Error> {
        let mut outcome = self.state.outcome.subscribe();
        let result = outcome
            .wait_for(Option::is_some)
            .await
            .map_err(|_| {
                ClosedSnafu {
                    reason: "the upload ended",
                }
                .build()
            })?
            .clone();
        match result {
            Some(Ok(result)) => Ok(result),
            Some(Err(refusal)) => RefusedSnafu { refusal }.fail(),
            None => ClosedSnafu {
                reason: "the upload ended",
            }
            .fail(),
        }
    }
}

/// A download: the agent's bytes never past the node's credit, which this handle raises as it
/// takes them.
pub struct Download {
    inner: Arc<Inner>,
    transfer_id: u64,
    next: u64,
    size: u64,
    window: u64,
    rx: mpsc::UnboundedReceiver<DownloadEvent>,
}

impl std::fmt::Debug for Download {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Download")
            .field("transfer_id", &self.transfer_id)
            .field("next", &self.next)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl Download {
    /// The transfer's ID.
    pub fn transfer_id(&self) -> u64 {
        self.transfer_id
    }

    /// The file's size when it opened.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The offset of the next byte expected.
    pub fn offset(&self) -> u64 {
        self.next
    }

    /// The next event; taking bytes raises the agent's credit by as much. `None` once the
    /// session ended.
    pub async fn next(&mut self) -> Result<Option<DownloadEvent>, Error> {
        let Some(event) = self.rx.recv().await else {
            return Ok(None);
        };
        if let DownloadEvent::Data { offset, data } = &event {
            self.next = self.next.max(offset.saturating_add(data.len() as u64));
            if self.window > 0 {
                let frame = StreamFrame::host(host_envelope::Payload::FileCredit(FileCredit {
                    transfer_id: self.transfer_id,
                    up_to: self.next.saturating_add(self.window),
                }))
                .context(WireSnafu)?;
                self.inner.send(Outgoing::Stream(frame)).await?;
            }
        }
        Ok(Some(event))
    }
}

async fn write_loop<W: AsyncWrite + Unpin>(
    mut writer: W,
    mut rx: mpsc::Receiver<Outgoing>,
    inner: Arc<Inner>,
) {
    let keepalive = match encode_control(&HostFrame::Keepalive(Keepalive {})) {
        Ok(frame) => frame,
        Err(error) => {
            inner.close(&format!("cannot encode a keepalive: {error}"));
            return;
        }
    };
    let mut closed = inner.closed.subscribe();
    loop {
        let next = tokio::select! {
            next = tokio::time::timeout(inner.config.keepalive_after, rx.recv()) => next,
            _ = closed.wait_for(Option::is_some) => break,
        };
        let written = match next {
            Ok(Some(Outgoing::Frame(frame))) => writer.write_all(&frame).await,
            Ok(Some(Outgoing::Stream(frame))) => write_parts(&mut writer, frame.parts()).await,
            Ok(None) => break,
            Err(_silent) => writer.write_all(&keepalive).await,
        };
        if let Err(error) = written.and(writer.flush().await) {
            inner.close(&format!("a write to the agent failed: {error}"));
            break;
        }
    }
    let _ = writer.shutdown().await;
}

/// Writes the parts of a frame in vectored writes until every byte is written.
async fn write_parts<W: AsyncWrite + Unpin>(
    writer: &mut W,
    parts: [&[u8]; 3],
) -> std::io::Result<()> {
    let mut slices = parts.map(IoSlice::new);
    let mut bufs = &mut slices[..];
    IoSlice::advance_slices(&mut bufs, 0);
    while !bufs.is_empty() {
        let n = writer.write_vectored(bufs).await?;
        if n == 0 {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        IoSlice::advance_slices(&mut bufs, n);
    }
    Ok(())
}

async fn read_loop<R: AsyncRead + Unpin>(mut reader: R, mut buffer: BytesMut, inner: Arc<Inner>) {
    let silence = inner.config.silence;
    let mut closed = inner.closed.subscribe();
    loop {
        let read = tokio::select! {
            read = tokio::time::timeout(silence, read_payload(&mut reader, &mut buffer)) => read,
            _ = closed.wait_for(Option::is_some) => return,
        };
        let reason = match read {
            Err(_) => format!("the agent was silent for {silence:?}"),
            Ok(Ok(Some(payload))) => match inner.dispatch(payload) {
                Ok(()) => continue,
                Err(error) => format!("the agent broke the wire: {error}"),
            },
            Ok(Ok(None)) => "the agent closed the connection".to_string(),
            Ok(Err(error)) => format!("a read from the agent failed: {error}"),
        };
        tracing::debug!(%reason, "agent session ended");
        inner.close(&reason);
        return;
    }
}

/// Reads one frame's payload into `buffer`'s storage, which the next read reuses; `None` at a
/// clean end between frames.
async fn read_payload<R: AsyncRead + Unpin>(
    reader: &mut R,
    buffer: &mut BytesMut,
) -> std::io::Result<Option<Bytes>> {
    let mut header = [0u8; FRAME_HEADER_BYTES];
    let mut got = 0;
    while got < FRAME_HEADER_BYTES {
        let n = reader.read(&mut header[got..]).await?;
        if n == 0 {
            return if got == 0 {
                Ok(None)
            } else {
                Err(std::io::ErrorKind::UnexpectedEof.into())
            };
        }
        got += n;
    }
    let length = payload_length(header)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string()))?;
    buffer.clear();
    buffer.resize(length, 0);
    reader.read_exact(&mut buffer[..]).await?;
    Ok(Some(buffer.split().freeze()))
}

/// Reads one control frame during the handshake.
async fn read_control<R: AsyncRead + Unpin>(
    reader: &mut R,
    buffer: &mut BytesMut,
) -> Result<GuestFrame, Error> {
    let payload = read_payload(reader, buffer)
        .await
        .context(IoSnafu)?
        .context(ClosedSnafu {
            reason: "the agent closed the connection in the handshake",
        })?;
    let envelope = decode_guest(payload).context(WireSnafu)?;
    match envelope.payload {
        Some(guest_envelope::Payload::ControlJson(json)) => {
            decode_control_json::<GuestFrame>(&json).context(WireSnafu)
        }
        _ => UnexpectedSnafu {
            what: "a stream's bytes in the handshake",
        }
        .fail(),
    }
}

fn wire_stream(stream: i32) -> Result<OutputStream, Error> {
    use agentrun_guest_wire::agent::v1::OutputStream as Wire;
    match Wire::try_from(stream) {
        Ok(Wire::Stdout) => Ok(OutputStream::Stdout),
        Ok(Wire::Stderr) => Ok(OutputStream::Stderr),
        Ok(Wire::Pty) => Ok(OutputStream::Pty),
        _ => UnexpectedSnafu {
            what: format!("output of stream {stream}"),
        }
        .fail(),
    }
}

fn base64_bytes(data: Option<&str>) -> Result<Bytes, Error> {
    match data {
        None | Some("") => Ok(Bytes::new()),
        Some(text) => base64::engine::general_purpose::STANDARD
            .decode(text)
            .map(Bytes::from)
            .map_err(|_| {
                UnexpectedSnafu {
                    what: "bytes that are not standard base64",
                }
                .build()
            }),
    }
}

fn lost(reason: &str) -> AgentError {
    AgentError {
        code: agentrun_guest_wire::AgentErrorCode::Indeterminate,
        message: format!("the session ended before the transfer did: {reason}"),
        retryable: true,
    }
}

fn unexpected<T>(frame: &GuestFrame) -> Result<T, Error> {
    UnexpectedSnafu {
        what: format!("a {} frame", frame.op()),
    }
    .fail()
}

fn unexpected_response<T>(response: &AgentResponse) -> Result<T, Error> {
    UnexpectedSnafu {
        what: format!("the answer {}", response.operation()),
    }
    .fail()
}

#[cfg(test)]
#[path = "session.test.rs"]
mod tests;
