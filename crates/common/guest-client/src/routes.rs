//! Where each frame of the agent goes: an answer to the request that waits for it, a stream's
//! bytes and credit to the handle that has it. Nothing here waits.
//!
//! The answer that opens a stream registers it before it is handed over, so no byte that the agent
//! sends behind it is missed. A request that nobody waits for any more is remembered until its
//! answer comes: what that opened is given back at once.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_guest_wire::agent::v1::guest_envelope;
use agentrun_guest_wire::operations::{
    AgentResponse, ErrorFrame, FileWatchEvent, GuestFrame, HostFrame, KillExecutionFrame,
    OutputStream, TransferResult,
};
use agentrun_guest_wire::{AgentError, AgentErrorCode, decode_control_json, decode_guest};
use ahash::AHashMap;
use bytes::{Bytes, BytesMut};
use parking_lot::Mutex;
use snafu::{OptionExt, ResultExt};
use tokio::sync::{oneshot, watch};

use crate::error::{
    AnswerTooLargeSnafu, ClosedSnafu, Error, RefusedSnafu, UnexpectedSnafu, WireSnafu,
};
use crate::lanes::{CreditOf, Outbox};
use crate::output::OutputQueue;
use crate::process::{Attached, ProcessEvent, ProcessKey, ProcessStream, StreamEnd};
use crate::session::{Answer, OpenedStream, SessionConfig};
use crate::transfer::{Download, DownloadState, TransferEnd, Upload, UploadState, give_up};
use crate::watch::{Watch, WatchStream};

/// How a connection ended.
#[derive(Clone, Debug)]
pub(crate) struct Ended {
    pub(crate) reason: String,
    /// What waits to be written still goes out: the client ended it, and the agent hears it.
    pub(crate) drains: bool,
}

/// A request without its answer.
#[derive(Debug)]
pub(crate) enum Pending {
    /// One that a caller waits for.
    Request {
        reply: oneshot::Sender<Result<Answer, Error>>,
        /// The answer's streamed bytes so far.
        data: BytesMut,
        /// The window of the stream that it opens: a process's output or a download.
        window: Option<u64>,
        /// The execution that it starts ends with whoever holds it, after this grace.
        held: Option<u64>,
    },
    /// A session's input, whose refusal its handle hears.
    Input(Arc<Attached>),
}

#[derive(Debug, Default)]
struct State {
    pending: AHashMap<u64, Pending>,
    /// The requests that were sent and that nobody waits for, each with the grace of the execution
    /// that it starts, where that one ends with whoever asked.
    abandoned: AHashMap<u64, Option<u64>>,
    processes: AHashMap<ProcessKey, Arc<Attached>>,
    uploads: AHashMap<u64, Arc<UploadState>>,
    downloads: AHashMap<u64, Arc<DownloadState>>,
    watches: AHashMap<u64, Watch>,
    closed: Option<String>,
}

/// What a connection's tasks, its callers and its streams share.
#[derive(Debug)]
pub(crate) struct Inner {
    pub(crate) config: SessionConfig,
    pub(crate) outbox: Outbox,
    pub(crate) closed: watch::Sender<Option<Ended>>,
    next_request: AtomicU64,
    state: Mutex<State>,
}

/// The place of a request that waits. Dropped before its answer came, it leaves the request for
/// whoever routes the answer.
pub(crate) struct Waiting<'a> {
    inner: &'a Inner,
    pub(crate) request_id: u64,
    /// Whether the request was queued.
    pub(crate) sent: bool,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let mut state = self.inner.state.lock();
        let Some(pending) = state.pending.remove(&self.request_id) else {
            return;
        };
        if self.sent {
            let held = match pending {
                Pending::Request { held, .. } => held,
                Pending::Input(_) => None,
            };
            state.abandoned.insert(self.request_id, held);
        }
    }
}

impl Inner {
    pub(crate) fn new(config: SessionConfig, outbox: Outbox) -> Inner {
        Inner {
            config,
            outbox,
            closed: watch::Sender::new(None),
            next_request: AtomicU64::new(1),
            state: Mutex::default(),
        }
    }

    /// Why the connection ended; `None` while it runs.
    pub(crate) fn closed_reason(&self) -> Option<String> {
        self.state.lock().closed.clone()
    }

    /// Registers a request whose answer `pending` hears; answers its ID.
    pub(crate) fn expect(&self, pending: Pending) -> Result<u64, Error> {
        let request_id = self.next_request.fetch_add(1, Ordering::Relaxed);
        let mut state = self.state.lock();
        if let Some(reason) = &state.closed {
            return ClosedSnafu { reason }.fail();
        }
        state.pending.insert(request_id, pending);
        Ok(request_id)
    }

    /// Registers a request for as long as somebody waits.
    pub(crate) fn wait(&self, pending: Pending) -> Result<Waiting<'_>, Error> {
        Ok(Waiting {
            inner: self,
            request_id: self.expect(pending)?,
            sent: false,
        })
    }

    /// Ends the connection once: every request that waits fails and every stream ends.
    pub(crate) fn close(&self, reason: &str, drains: bool) {
        let taken = {
            let mut state = self.state.lock();
            if state.closed.is_some() {
                return;
            }
            state.closed = Some(reason.to_string());
            std::mem::replace(
                &mut *state,
                State {
                    closed: Some(reason.to_string()),
                    ..State::default()
                },
            )
        };
        for (_, pending) in taken.pending {
            if let Pending::Request { reply, .. } = pending {
                let _ = reply.send(ClosedSnafu { reason }.fail());
            }
        }
        for process in taken.processes.values() {
            if drains {
                process.let_go(&self.outbox);
            }
            process.end(StreamEnd::Closed(reason.to_string()));
        }
        for upload in taken.uploads.values() {
            upload.end(TransferEnd::Closed(reason.to_string()));
        }
        for download in taken.downloads.values() {
            download.end(TransferEnd::Closed(reason.to_string()));
        }
        self.closed.send_replace(Some(Ended {
            reason: reason.to_string(),
            drains,
        }));
    }

    /// Routes one frame of the agent. An error ends the connection.
    pub(crate) fn dispatch(self: &Arc<Self>, payload: Bytes) -> Result<(), Error> {
        use guest_envelope::Payload;
        let envelope = decode_guest(payload).context(WireSnafu)?;
        let payload = envelope.payload.context(UnexpectedSnafu {
            what: "an empty envelope",
        })?;
        match payload {
            Payload::ControlJson(json) => {
                let frame = decode_control_json::<GuestFrame>(&json).context(WireSnafu)?;
                self.control(frame)
            }
            Payload::ExecutionOutput(m) => {
                let process = ProcessKey::execution(m.execution_id);
                self.output(process, output_stream(m.stream)?, m.offset, m.data)
            }
            Payload::SessionOutput(m) => {
                let process = ProcessKey::session(m.session_id);
                self.output(process, output_stream(m.stream)?, m.offset, m.data)
            }
            Payload::ExecutionCredit(m) => {
                self.grant_input(ProcessKey::execution(m.execution_id), m.up_to);
                Ok(())
            }
            Payload::SessionCredit(m) => {
                self.grant_input(ProcessKey::session(m.session_id), m.up_to);
                Ok(())
            }
            Payload::ResponseData(m) => {
                self.response_data(m.request_id, m.offset, &m.data);
                Ok(())
            }
            Payload::FileOutput(m) => {
                let download = self.state.lock().downloads.get(&m.transfer_id).cloned();
                match download.map(|download| download.receive(m.offset, m.data)) {
                    Some(Err(what)) => UnexpectedSnafu { what }.fail(),
                    Some(Ok(())) | None => Ok(()),
                }
            }
            Payload::FileCredit(m) => {
                let upload = self.state.lock().uploads.get(&m.transfer_id).cloned();
                if let Some(upload) = upload {
                    upload.grant(m.up_to);
                }
                Ok(())
            }
        }
    }

    fn control(self: &Arc<Self>, frame: GuestFrame) -> Result<(), Error> {
        match frame {
            GuestFrame::Keepalive(_) => {}
            GuestFrame::Response(response) => self.answer(response.request_id, response.response),
            GuestFrame::Error(refusal) => return self.refused(refusal),
            GuestFrame::Exit(frame) => {
                let process = ProcessKey::execution(frame.result.execution_id);
                if let Some(attached) = self.leave(process) {
                    attached.exited(ProcessEvent::Exit(frame.result));
                }
            }
            GuestFrame::SessionExit(frame) => {
                if let Some(attached) = self.leave(ProcessKey::session(frame.session_id)) {
                    attached.exited(ProcessEvent::SessionExit(frame));
                }
            }
            GuestFrame::Detached(frame) => {
                let process = ProcessKey {
                    kind: frame.kind,
                    id: frame.id,
                };
                if let Some(attached) = self.leave(process) {
                    attached.end(StreamEnd::Detached);
                }
            }
            GuestFrame::InputRefused(frame) => {
                let process = ProcessKey::execution(frame.execution_id);
                let attached = self.state.lock().processes.get(&process).cloned();
                match attached {
                    Some(attached) if frame.ended == Some(true) => attached.input_ended(),
                    Some(attached) => attached.input_refused(format!(
                        "the process took {} bytes of it and has no room for more",
                        frame.accepted
                    )),
                    None => {}
                }
            }
            GuestFrame::FileWatchEvent(frame) => self.watched(frame.event),
            GuestFrame::TransferEnded(frame) => {
                self.transfer_ended(frame.transfer_id, Ok(frame.result))
            }
            GuestFrame::TransferFailed(frame) => {
                self.transfer_ended(frame.transfer_id, Err(frame.error));
            }
            other @ (GuestFrame::HelloAck(_) | GuestFrame::Ready(_)) => return unexpected(&other),
        }
        Ok(())
    }

    /// A refusal. One that names no request is of a frame that has none: input or credit for
    /// something that is gone needs no end of the connection, a frame that the agent could not
    /// read does.
    fn refused(&self, frame: ErrorFrame) -> Result<(), Error> {
        let refusal = frame.error;
        let Some(request_id) = frame.request_id else {
            return match refusal.code {
                AgentErrorCode::InvalidRequest
                | AgentErrorCode::Unsupported
                | AgentErrorCode::Internal => RefusedSnafu { refusal }.fail(),
                _ => {
                    tracing::debug!(code = %refusal.code, message = %refusal.message, "the agent refused a frame");
                    Ok(())
                }
            };
        };
        let pending = {
            let mut state = self.state.lock();
            state.abandoned.remove(&request_id);
            state.pending.remove(&request_id)
        };
        match pending {
            Some(Pending::Request { reply, .. }) => {
                let _ = reply.send(RefusedSnafu { refusal }.fail());
            }
            Some(Pending::Input(attached)) => attached.session_input_refused(refusal),
            None => {}
        }
        Ok(())
    }

    /// Takes a process out of the connection.
    fn leave(&self, process: ProcessKey) -> Option<Arc<Attached>> {
        self.state.lock().processes.remove(&process)
    }

    fn output(
        &self,
        process: ProcessKey,
        stream: OutputStream,
        offset: u64,
        data: Bytes,
    ) -> Result<(), Error> {
        let Some(attached) = self.state.lock().processes.get(&process).cloned() else {
            return Ok(());
        };
        match attached.output(stream, offset, data) {
            Ok(true) => {}
            Ok(false) => drop(self.leave(process)),
            Err(what) => return UnexpectedSnafu { what }.fail(),
        }
        Ok(())
    }

    fn grant_input(&self, process: ProcessKey, up_to: u64) {
        let attached = self.state.lock().processes.get(&process).cloned();
        if let Some(attached) = attached {
            attached.grant_input(up_to);
        }
    }

    fn watched(&self, event: FileWatchEvent) {
        let mut state = self.state.lock();
        let watch_id = event.watch_id;
        let goes_on = (state.watches.get(&watch_id)).is_some_and(|watch| watch.deliver(event));
        if !goes_on {
            state.watches.remove(&watch_id);
        }
    }

    fn transfer_ended(&self, transfer_id: u64, outcome: Result<TransferResult, AgentError>) {
        let end = match outcome {
            Ok(result) => TransferEnd::Done(result),
            Err(refusal) => TransferEnd::Failed(refusal),
        };
        let (upload, download) = self.forget_transfer(transfer_id);
        if let Some(upload) = upload {
            upload.end(end);
        } else if let Some(download) = download {
            download.end(end);
        }
    }

    /// Takes a transfer out of the connection.
    pub(crate) fn forget_transfer(
        &self,
        transfer_id: u64,
    ) -> (Option<Arc<UploadState>>, Option<Arc<DownloadState>>) {
        let mut state = self.state.lock();
        (
            state.uploads.remove(&transfer_id),
            state.downloads.remove(&transfer_id),
        )
    }

    fn response_data(&self, request_id: u64, offset: u64, data: &[u8]) {
        let mut state = self.state.lock();
        let Some(Pending::Request { data: held, .. }) = state.pending.get_mut(&request_id) else {
            return;
        };
        let limit = self.config.max_answer_bytes;
        let known = (held.len() as u64).checked_sub(offset);
        let failure = match known.and_then(|known| usize::try_from(known).ok()) {
            None => UnexpectedSnafu {
                what: "a streamed answer with a gap",
            }
            .build(),
            Some(known) => {
                let fresh = data.get(known..).unwrap_or_default();
                if held.len() + fresh.len() <= limit {
                    held.extend_from_slice(fresh);
                    return;
                }
                AnswerTooLargeSnafu { limit }.build()
            }
        };
        if let Some(Pending::Request { reply, .. }) = state.pending.remove(&request_id) {
            let _ = reply.send(Err(failure));
        }
    }

    /// Hands an answer to its caller, what it opened registered before.
    fn answer(self: &Arc<Self>, request_id: u64, response: AgentResponse) {
        let mut state = self.state.lock();
        let (reply, data, window, held) = match state.pending.remove(&request_id) {
            Some(Pending::Request {
                reply,
                data,
                window,
                held,
            }) => (reply, data, window, held),
            Some(Pending::Input(_)) => return,
            None => {
                let abandoned = state.abandoned.remove(&request_id);
                drop(state);
                if let Some(held) = abandoned {
                    self.give_back(&response, held);
                }
                return;
            }
        };
        let mut stream = self.open(&mut state, &response, window);
        drop(state);
        if let (Some(OpenedStream::Process(process)), Some(grace_ms)) = (&mut stream, held) {
            process.kill_on_drop(grace_ms);
        }
        // A caller that is gone drops what it was handed, and that gives it back.
        let _ = reply.send(Ok(Answer {
            response,
            data: data.freeze(),
            stream,
        }));
    }

    /// Registers what `response` opened.
    fn open(
        self: &Arc<Self>,
        state: &mut State,
        response: &AgentResponse,
        window: Option<u64>,
    ) -> Option<OpenedStream> {
        let (process, input, credit) = match response {
            // One that ran before keeps the client that it has.
            AgentResponse::ExecAccepted(accepted) => {
                if !accepted.started {
                    return None;
                }
                let process = ProcessKey::execution(accepted.execution_id);
                (process, 0, accepted.input_credit)
            }
            AgentResponse::SessionCreated(created) => (
                ProcessKey::session(created.session_id),
                0,
                created.input_credit,
            ),
            AgentResponse::Attached(attached) => {
                let process = ProcessKey {
                    kind: attached.kind,
                    id: attached.id,
                };
                (process, attached.input_offset, attached.input_credit)
            }
            AgentResponse::UploadOpened(opened) => {
                let upload = UploadState::new(opened.credit);
                let id = opened.transfer_id;
                state.uploads.insert(id, Arc::clone(&upload));
                let upload = Upload::new(Arc::clone(self), id, opened.offset, upload);
                return Some(OpenedStream::Upload(upload));
            }
            AgentResponse::DownloadOpened(opened) => {
                let window = window.unwrap_or(0);
                let download = DownloadState::new(opened.offset, window);
                (state.downloads).insert(opened.transfer_id, Arc::clone(&download));
                let download = Download::new(Arc::clone(self), opened, window, download);
                return Some(OpenedStream::Download(download));
            }
            AgentResponse::FileWatchStarted(started) => {
                let (watch, stream): (Watch, WatchStream) =
                    Watch::new(started.watch_id, self.config.watch_events);
                state.watches.insert(started.watch_id, watch);
                return Some(OpenedStream::Watch(stream));
            }
            _ => return None,
        };
        let output = OutputQueue::new(window, self.config.output_bytes);
        let attached = Attached::new(process, output, credit);
        if let Some(before) = state.processes.insert(process, Arc::clone(&attached)) {
            before.end(StreamEnd::Detached);
        }
        let stream = ProcessStream::new(Arc::clone(self), attached, input);
        Some(OpenedStream::Process(stream))
    }

    /// Gives back what an answer opened that nobody waits for: a process runs on with nobody who
    /// reads it, or ends after the grace that `held` names, and a transfer ends.
    fn give_back(&self, response: &AgentResponse, held: Option<u64>) {
        let process = match response {
            AgentResponse::ExecAccepted(accepted) if accepted.started => {
                if held.is_some() {
                    self.outbox
                        .note(HostFrame::KillExecution(KillExecutionFrame {
                            execution_id: accepted.execution_id,
                            grace_ms: held,
                        }));
                }
                ProcessKey::execution(accepted.execution_id)
            }
            AgentResponse::SessionCreated(created) => ProcessKey::session(created.session_id),
            AgentResponse::UploadOpened(opened) => return give_up(self, opened.transfer_id),
            AgentResponse::DownloadOpened(opened) => return give_up(self, opened.transfer_id),
            _ => return,
        };
        for stream in process.streams() {
            self.outbox
                .credit(CreditOf::Output(process, *stream), u64::MAX);
        }
    }
}

fn output_stream(stream: i32) -> Result<OutputStream, Error> {
    use agentrun_guest_wire::agent::v1::OutputStream as Wire;
    match Wire::try_from(stream) {
        Ok(Wire::Stdout) => Ok(OutputStream::Stdout),
        Ok(Wire::Stderr) => Ok(OutputStream::Stderr),
        Ok(Wire::Pty) => Ok(OutputStream::Pty),
        Ok(Wire::Unspecified) | Err(_) => UnexpectedSnafu {
            what: format!("output of stream {stream}"),
        }
        .fail(),
    }
}

pub(crate) fn unexpected<T>(frame: &GuestFrame) -> Result<T, Error> {
    UnexpectedSnafu {
        what: format!("a {} frame", frame.op()),
    }
    .fail()
}
