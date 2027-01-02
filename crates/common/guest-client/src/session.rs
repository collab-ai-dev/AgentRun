//! The agent session: one handshaken connection to a guest agent.
//!
//! A request's answer is correlated by its ID, not by order. Its deadline bounds the wait, never
//! the agent's work, so a request that met its deadline or a lost connection is sent again under
//! the same idempotency key, on this connection or another. A connection that the agent leaves
//! silent past its bound ends; the client sends `Keepalive` after its own silence.

use std::sync::Arc;
use std::time::Duration;

use agentrun_guest_wire::handshake::KEEPALIVE_AFTER;
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, ExecAccepted, ExecRequest, GuestFrame, HostFrame,
    KillExecutionFrame, RequestFrame, TransferDirection,
};
use agentrun_guest_wire::{
    FrameBuffer, GuestWireVersion, Hello, HelloAck, IdempotencyKey, Ready, encode_control,
};
use bytes::{Bytes, BytesMut};
use snafu::{OptionExt, ResultExt};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::oneshot;
use tokio::time::Instant;

use crate::error::{
    ClosedSnafu, DeadlineSnafu, Error, IoSnafu, RefusedSnafu, SeedNotTakenSnafu, TimedOutSnafu,
    UnexpectedSnafu, WireMismatchSnafu, WireSnafu, WireTooOldSnafu,
};
use crate::lanes::{self, BLOCK, Bulk, read_control};
use crate::process::ProcessStream;
use crate::routes::{Inner, Pending, unexpected};
use crate::transfer::{Download, Upload};
use crate::watch::WatchStream;

/// The bounds of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionConfig {
    /// `Keepalive` is sent after this much silence.
    pub keepalive_after: Duration,
    /// The session ends when the agent is silent this long; at least twice the keepalive.
    pub silence: Duration,
    /// Short frames queued before a sender waits.
    pub control_frames: usize,
    /// Frames of input and upload bytes queued before a sender waits.
    pub bulk_frames: usize,
    /// How far each output stream of a process may go past what its caller took.
    pub output_window: u64,
    /// The most output held for one process whose agent knows no credit.
    pub output_bytes: usize,
    /// Events held for the caller of a watch.
    pub watch_events: usize,
    /// The largest streamed answer collected for one request.
    pub max_answer_bytes: usize,
    /// The most bytes of input or of an upload in one frame.
    pub chunk_bytes: usize,
}

impl Default for SessionConfig {
    fn default() -> Self {
        SessionConfig {
            keepalive_after: KEEPALIVE_AFTER,
            silence: Duration::from_secs(45),
            control_frames: 64,
            bulk_frames: 16,
            output_window: 256 << 10,
            output_bytes: 4 << 20,
            watch_events: 1024,
            max_answer_bytes: agentrun_guest_wire::MAX_STREAMED_ANSWER_BYTES,
            chunk_bytes: 256 << 10,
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

/// A handshaken session with a guest agent. Dropped, it ends, and every stream of it.
#[derive(Debug)]
pub struct GuestSession {
    inner: Arc<Inner>,
    wire: GuestWireVersion,
    ack: HelloAck,
    ready: Ready,
}

impl Drop for GuestSession {
    fn drop(&mut self) {
        self.inner.close("the client let go of it", true);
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
        let mut buffer = FrameBuffer::new(BLOCK);
        let exchange = async {
            let frame = encode_control(&HostFrame::Hello(hello.clone())).context(WireSnafu)?;
            writer.write_all(&frame).await.context(IoSnafu)?;
            writer.flush().await.context(IoSnafu)?;
            let ack = loop {
                match read_control(&mut reader, &mut buffer).await? {
                    GuestFrame::HelloAck(ack) => break ack,
                    other => not_yet(other)?,
                }
            };
            let wire = GuestWireVersion::CURRENT
                .admit(ack.wire)
                .context(WireMismatchSnafu)?;
            let ready = loop {
                match read_control(&mut reader, &mut buffer).await? {
                    GuestFrame::Ready(ready) => break ready,
                    other => not_yet(other)?,
                }
            };
            if !ready.took_seed_of(hello) {
                let machine_id = (hello.restore.as_ref())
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

        let (outbox, waiting) = lanes::lanes(config.control_frames, config.bulk_frames);
        let inner = Arc::new(Inner::new(config, outbox));
        // Both end with the session.
        tokio::spawn(lanes::write_loop(writer, waiting, Arc::clone(&inner)));
        tokio::spawn(lanes::read_loop(reader, buffer, Arc::clone(&inner)));
        Ok(GuestSession {
            inner,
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
        self.inner.closed_reason()
    }

    /// Waits until the session ends; answers why.
    pub async fn closed(&self) -> String {
        let mut closed = self.inner.closed.subscribe();
        match closed.wait_for(Option::is_some).await {
            Ok(ended) => ended.as_ref().map(|ended| ended.reason.clone()),
            Err(_) => None,
        }
        .unwrap_or_else(|| "the session ended".to_string())
    }

    /// Ends the session: every request waiting fails, every stream ends, and what was sent before
    /// still goes out.
    pub fn close(&self) {
        self.inner.close("the client closed it", true);
    }

    /// Whether the agent keeps a process's streams within credit.
    fn gives_credit(&self) -> bool {
        self.wire >= GuestWireVersion::PROCESS_CREDIT
    }

    /// The window of the stream that `request` opens. A process's output comes within this
    /// session's window where the request names none.
    fn window(&self, request: &mut AgentRequest) -> Option<u64> {
        let window = match request {
            AgentRequest::Execute(exec) => &mut exec.output_window,
            AgentRequest::CreateSession(create) => &mut create.output_window,
            AgentRequest::Attach(attach) if attach.exit_only == Some(true) => return None,
            AgentRequest::Attach(attach) => &mut attach.output_window,
            AgentRequest::OpenTransfer(open) => {
                return match &open.direction {
                    TransferDirection::Download(download) => Some(download.window),
                    TransferDirection::Upload(_) => None,
                };
            }
            _ => return None,
        };
        if window.is_none() && self.gives_credit() {
            *window = Some(self.inner.config.output_window.max(1));
        }
        *window
    }

    /// Sends one request and waits for its answer until `deadline`. A request that needs a wire
    /// the agent lacks is refused before it is sent. Whoever stops waiting leaves nothing behind
    /// but the agent's work.
    pub async fn request(
        &self,
        key: IdempotencyKey,
        request: AgentRequest,
        deadline: Instant,
    ) -> Result<Answer, Error> {
        self.ask(key, request, deadline, None).await
    }

    /// [`GuestSession::request`]; an execution that it starts ends with whoever holds it, where
    /// `held` names its grace.
    async fn ask(
        &self,
        key: IdempotencyKey,
        mut request: AgentRequest,
        deadline: Instant,
        held: Option<u64>,
    ) -> Result<Answer, Error> {
        self.wire
            .require(request.required_wire(), request.operation())
            .context(WireTooOldSnafu)?;
        let window = self.window(&mut request);
        // A session is resized and closed behind the input that was sent to it.
        let in_order = matches!(
            request,
            AgentRequest::ResizePty(_) | AgentRequest::CloseSession(_)
        );
        let (reply, answer) = oneshot::channel();
        let mut waiting = self.inner.wait(Pending::Request {
            reply,
            data: BytesMut::new(),
            window,
            held,
        })?;
        let named = key.to_string();
        let frame = encode_control(&HostFrame::Request(RequestFrame {
            request_id: waiting.request_id,
            idempotency_key: key,
            request,
        }))
        .context(WireSnafu)?;
        let exchange = async {
            match in_order {
                true => self.inner.outbox.bulk().await?.send(Bulk::Frame(frame)),
                false => self.inner.outbox.control(frame).await?,
            }
            waiting.sent = true;
            answer.await.map_err(|_| {
                let reason = self.inner.closed_reason();
                ClosedSnafu {
                    reason: reason.unwrap_or_else(|| "it ended".to_string()),
                }
                .build()
            })?
        };
        match tokio::time::timeout_at(deadline, exchange).await {
            Ok(answer) => answer,
            Err(_) => DeadlineSnafu { key: named }.fail(),
        }
    }

    /// Whether the agent answers: a probe, answered `alive`.
    pub async fn probe(&self, key: IdempotencyKey, deadline: Instant) -> Result<(), Error> {
        let answer = self.request(key, AgentRequest::Probe, deadline).await?;
        match answer.response {
            AgentResponse::Alive => Ok(()),
            other => unexpected_response(&other),
        }
    }

    /// Starts an execution; answers its acceptance and its stream. An execute that names a
    /// running command answers that command with `started: false` and no stream: its client keeps
    /// it, and an attach takes it over.
    pub async fn execute(
        &self,
        key: IdempotencyKey,
        exec: ExecRequest,
        deadline: Instant,
    ) -> Result<(ExecAccepted, Option<ProcessStream>), Error> {
        let request = AgentRequest::Execute(exec);
        executed(self.ask(key, request, deadline, None).await?)
    }

    /// Starts an execution that ends with its caller: whoever stops waiting for the start, or drops
    /// its stream while it runs, has the agent end it after `grace_ms` of SIGTERM.
    pub async fn execute_held(
        &self,
        key: IdempotencyKey,
        exec: ExecRequest,
        deadline: Instant,
        grace_ms: u64,
    ) -> Result<(ExecAccepted, Option<ProcessStream>), Error> {
        let request = AgentRequest::Execute(exec);
        executed(self.ask(key, request, deadline, Some(grace_ms)).await?)
    }

    /// Ends an execution's process group by its ID, after `grace_ms` of SIGTERM where it names
    /// one; it waits for nothing.
    pub fn kill_execution(&self, execution_id: u64, grace_ms: Option<u64>) {
        (self.inner.outbox).note(HostFrame::KillExecution(KillExecutionFrame {
            execution_id,
            grace_ms,
        }));
    }
}

/// A frame of the handshake that is not the one waited for: a keepalive says nothing, a refusal is
/// the end.
fn not_yet(frame: GuestFrame) -> Result<(), Error> {
    match frame {
        GuestFrame::Keepalive(_) => Ok(()),
        GuestFrame::Error(refusal) => RefusedSnafu {
            refusal: refusal.error,
        }
        .fail(),
        other => unexpected(&other),
    }
}

/// What an execute was answered with.
fn executed(answer: Answer) -> Result<(ExecAccepted, Option<ProcessStream>), Error> {
    match (answer.response, answer.stream) {
        (AgentResponse::ExecAccepted(accepted), Some(OpenedStream::Process(stream))) => {
            Ok((accepted, Some(stream)))
        }
        (AgentResponse::ExecAccepted(accepted), None) if !accepted.started => Ok((accepted, None)),
        (other, _) => unexpected_response(&other),
    }
}

fn unexpected_response<T>(response: &AgentResponse) -> Result<T, Error> {
    UnexpectedSnafu {
        what: format!("the answer {}", response.operation()),
    }
    .fail()
}
