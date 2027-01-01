//! A process that this connection is attached to: its output and its end, and its input.

use std::sync::Arc;

use agentrun_guest_wire::agent::v1::{ExecutionInput, SessionInput, host_envelope};
use agentrun_guest_wire::operations::{
    ExecResult, HostFrame, KillExecutionFrame, OutputStream, ProcessKind, SessionExitFrame,
};
use agentrun_guest_wire::{AgentError, AgentErrorCode, StreamFrame};
use bytes::Bytes;
use parking_lot::Mutex;
use snafu::ResultExt;
use tokio::sync::Notify;

use crate::error::{ClosedSnafu, Error, InputEndedSnafu, InputRefusedSnafu, WireSnafu};
use crate::lanes::{Bulk, CreditOf, Outbox};
use crate::output::{OutputQueue, Refused};
use crate::routes::{Inner, Pending};

/// An execution or a session by its ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ProcessKey {
    pub(crate) kind: ProcessKind,
    pub(crate) id: u64,
}

impl ProcessKey {
    pub(crate) fn execution(id: u64) -> ProcessKey {
        ProcessKey {
            kind: ProcessKind::Execution,
            id,
        }
    }

    pub(crate) fn session(id: u64) -> ProcessKey {
        ProcessKey {
            kind: ProcessKind::Session,
            id,
        }
    }

    /// The streams a process of this kind may have.
    pub(crate) fn streams(self) -> &'static [OutputStream] {
        match self.kind {
            ProcessKind::Execution => &[OutputStream::Stdout, OutputStream::Stderr],
            ProcessKind::Session => &[
                OutputStream::Pty,
                OutputStream::Stdout,
                OutputStream::Stderr,
            ],
        }
    }
}

/// One event of a process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProcessEvent {
    /// Output at `offset` of its stream. A stream goes on where the event before it ended, unless
    /// the agent no longer had what lay between.
    Output {
        stream: OutputStream,
        offset: u64,
        data: Bytes,
    },
    /// The agent did not take input that the process still waits for.
    InputRefused { reason: String },
    /// An execution's end, after all its output.
    Exit(ExecResult),
    /// A session's end, after all its output.
    SessionExit(SessionExitFrame),
}

/// Why a process's stream has no more events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamEnd {
    /// The process ended.
    Exited,
    /// Another connection attached to it, or another stream of this one.
    Detached,
    /// The agent knows no credit and its output came faster than it was taken. Attach again from
    /// the offsets held.
    Behind,
    /// The connection ended.
    Closed(String),
}

/// What the task that reads keeps for the caller of one process.
#[derive(Debug)]
pub(crate) struct Attached {
    key: ProcessKey,
    state: Mutex<State>,
    events: Notify,
    input: Notify,
}

#[derive(Debug)]
struct State {
    output: OutputQueue,
    refused: Option<String>,
    exit: Option<ProcessEvent>,
    end: Option<StreamEnd>,
    /// The offset that input may be sent up to.
    credit: u64,
    /// Nothing reads the input any more.
    input_ended: bool,
    /// Why input that was sent did not reach the process.
    input_lost: Option<String>,
    /// The process ends with its client, after this grace.
    held: Option<u64>,
}

impl Attached {
    pub(crate) fn new(key: ProcessKey, output: OutputQueue, credit: Option<u64>) -> Arc<Attached> {
        Arc::new(Attached {
            key,
            state: Mutex::new(State {
                output,
                refused: None,
                exit: None,
                end: None,
                credit: credit.unwrap_or(u64::MAX),
                input_ended: false,
                input_lost: None,
                held: None,
            }),
            events: Notify::new(),
            input: Notify::new(),
        })
    }

    /// Takes output from the agent. Answers whether the stream goes on.
    pub(crate) fn output(
        &self,
        stream: OutputStream,
        offset: u64,
        data: Bytes,
    ) -> Result<bool, &'static str> {
        let pushed = self.state.lock().output.push(stream, offset, data);
        match pushed {
            Ok(()) => self.events.notify_one(),
            Err(Refused::Behind) => {
                self.end(StreamEnd::Behind);
                return Ok(false);
            }
            Err(Refused::Broken(what)) => return Err(what),
        }
        Ok(true)
    }

    /// The process ended.
    pub(crate) fn exited(&self, event: ProcessEvent) {
        self.state.lock().exit = Some(event);
        self.end(StreamEnd::Exited);
    }

    /// The stream has no more events, for the first reason that it is given.
    pub(crate) fn end(&self, end: StreamEnd) {
        let mut state = self.state.lock();
        state.end.get_or_insert(end);
        drop(state);
        self.events.notify_one();
        self.input.notify_one();
    }

    /// Has the agent end an execution whose client goes, where it ends with its client and this one
    /// has it still. It is asked once.
    pub(crate) fn let_go(&self, outbox: &Outbox) {
        let mut state = self.state.lock();
        let attached = matches!(state.end, None | Some(StreamEnd::Behind));
        if attached && let Some(grace_ms) = state.held.take() {
            outbox.note(HostFrame::KillExecution(KillExecutionFrame {
                execution_id: self.key.id,
                grace_ms: Some(grace_ms),
            }));
        }
    }

    pub(crate) fn grant_input(&self, up_to: u64) {
        let mut state = self.state.lock();
        state.credit = state.credit.max(up_to);
        drop(state);
        self.input.notify_one();
    }

    /// Nothing reads the input any more.
    pub(crate) fn input_ended(&self) {
        self.state.lock().input_ended = true;
        self.input.notify_one();
    }

    /// The agent did not take input, of a process that still reads it.
    pub(crate) fn input_refused(&self, reason: String) {
        let mut state = self.state.lock();
        state.input_lost = Some(reason.clone());
        state.refused = Some(reason);
        drop(state);
        self.events.notify_one();
        self.input.notify_one();
    }

    /// The agent refused a session's input.
    pub(crate) fn session_input_refused(&self, refusal: AgentError) {
        match refusal.code {
            AgentErrorCode::Conflict | AgentErrorCode::NotFound => self.input_ended(),
            _ => self.input_refused(refusal.message),
        }
    }
}

/// A process's output in order, then its end. A stream that is not read holds its process once its
/// window is full, and nothing else of the connection; one that is dropped lets the process run on
/// and its output go.
pub struct ProcessStream {
    inner: Arc<Inner>,
    attached: Arc<Attached>,
    input: Option<ProcessInput>,
}

impl std::fmt::Debug for ProcessStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProcessStream")
            .field("key", &self.attached.key)
            .field("end", &self.end())
            .finish_non_exhaustive()
    }
}

impl ProcessStream {
    pub(crate) fn new(inner: Arc<Inner>, attached: Arc<Attached>, input: u64) -> ProcessStream {
        let input = ProcessInput {
            inner: Arc::clone(&inner),
            attached: Arc::clone(&attached),
            offset: input,
        };
        ProcessStream {
            inner,
            attached,
            input: Some(input),
        }
    }

    /// Ends an execution with this handle: one that is dropped while the execution runs, or whose
    /// connection the client ends, has the agent end it after `grace_ms` of `SIGTERM`. An execution
    /// that another client took runs on, as one does whose connection is lost.
    pub fn kill_on_drop(&mut self, grace_ms: u64) {
        if self.attached.key.kind == ProcessKind::Execution {
            self.attached.state.lock().held = Some(grace_ms);
        }
    }

    /// The next event; `None` where no more come, for the reason that [`ProcessStream::end`]
    /// gives. A caller that stops waiting for it loses none.
    pub async fn next(&mut self) -> Option<ProcessEvent> {
        loop {
            let taken = {
                let mut state = self.attached.state.lock();
                if let Some(taken) = state.output.take() {
                    Some(taken)
                } else if let Some(reason) = state.refused.take() {
                    return Some(ProcessEvent::InputRefused { reason });
                } else if let Some(exit) = state.exit.take() {
                    return Some(exit);
                } else if state.end.is_some() {
                    return None;
                } else {
                    None
                }
            };
            if let Some((chunk, credit)) = taken {
                if let Some(up_to) = credit {
                    let of = CreditOf::Output(self.attached.key, chunk.stream);
                    self.inner.outbox.credit(of, up_to);
                }
                return Some(ProcessEvent::Output {
                    stream: chunk.stream,
                    offset: chunk.offset,
                    data: chunk.data,
                });
            }
            self.attached.events.notified().await;
        }
    }

    /// Why no more events come from the agent; `None` while some may.
    pub fn end(&self) -> Option<StreamEnd> {
        self.attached.state.lock().end.clone()
    }

    /// The process's input, the first time that it is asked for.
    pub fn take_input(&mut self) -> Option<ProcessInput> {
        self.input.take()
    }

    /// Whether it is an execution or a session.
    pub fn kind(&self) -> ProcessKind {
        self.attached.key.kind
    }

    /// The execution's or session's ID.
    pub fn id(&self) -> u64 {
        self.attached.key.id
    }

    /// Asks the agent to end an execution's process group, after `grace_ms` of `SIGTERM` where it
    /// names one. It waits for nothing, and of a process that ended it changes nothing.
    pub fn kill(&self, grace_ms: Option<u64>) {
        kill(&self.inner, &self.attached, grace_ms);
    }
}

fn kill(inner: &Inner, attached: &Attached, grace_ms: Option<u64>) {
    let running = attached.state.lock().end != Some(StreamEnd::Exited);
    if running && attached.key.kind == ProcessKind::Execution {
        inner
            .outbox
            .note(HostFrame::KillExecution(KillExecutionFrame {
                execution_id: attached.key.id,
                grace_ms,
            }));
    }
}

impl Drop for ProcessStream {
    fn drop(&mut self) {
        self.attached.let_go(&self.inner.outbox);
        let waits = {
            let mut state = self.attached.state.lock();
            state.output.release() && state.end.is_none()
        };
        if waits {
            for stream in self.attached.key.streams() {
                let of = CreditOf::Output(self.attached.key, *stream);
                self.inner.outbox.credit(of, u64::MAX);
            }
        }
    }
}

/// A process's input. It is sent as far as the agent has room for it, so a send waits for a process
/// that reads slowly; a process that writes output meanwhile needs somebody who takes it.
pub struct ProcessInput {
    inner: Arc<Inner>,
    attached: Arc<Attached>,
    offset: u64,
}

impl std::fmt::Debug for ProcessInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProcessInput")
            .field("key", &self.attached.key)
            .field("offset", &self.offset)
            .finish_non_exhaustive()
    }
}

impl ProcessInput {
    /// The offset of the next byte to send.
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// Sends `data` and, with `eof`, the input's end after it. One that is given up in the middle
    /// sent what lies before [`ProcessInput::offset`]. A process that reads its input no more is
    /// [`Error::InputEnded`]; only an end for one is no error.
    pub async fn send(&mut self, mut data: Bytes, eof: bool) -> Result<(), Error> {
        if data.is_empty() && !eof {
            return Ok(());
        }
        loop {
            let room = match self.room(data.is_empty()).await {
                Err(Error::InputEnded { .. }) if data.is_empty() => return Ok(()),
                room => room?,
            };
            let place = self.inner.outbox.bulk().await?;
            let most = self.inner.config.chunk_bytes.max(1);
            let take = data.len().min(most).min(room);
            let piece = data.split_to(take);
            let last = data.is_empty();
            let frame = input_frame(&self.inner, &self.attached, self.offset, piece, eof && last)?;
            place.send(Bulk::Stream(frame));
            self.offset += take as u64;
            if last {
                return Ok(());
            }
        }
    }

    /// How many bytes the agent has room for: some, or for an `end` none.
    async fn room(&self, end: bool) -> Result<usize, Error> {
        loop {
            {
                let state = self.attached.state.lock();
                if let Some(reason) = &state.input_lost {
                    return InputRefusedSnafu { reason }.fail();
                }
                match &state.end {
                    Some(StreamEnd::Closed(reason)) => return ClosedSnafu { reason }.fail(),
                    Some(StreamEnd::Exited) => return InputEndedSnafu { sent: self.offset }.fail(),
                    Some(StreamEnd::Detached | StreamEnd::Behind) | None => {}
                }
                if state.input_ended {
                    return InputEndedSnafu { sent: self.offset }.fail();
                }
                let room = state.credit.saturating_sub(self.offset);
                if room > 0 || end {
                    return Ok(usize::try_from(room).unwrap_or(usize::MAX));
                }
                if state.end.is_some() {
                    return ClosedSnafu {
                        reason: "another client attached to the process and hears how far it reads",
                    }
                    .fail();
                }
            }
            self.attached.input.notified().await;
        }
    }

    /// Asks the agent to end an execution's process group, as [`ProcessStream::kill`] does.
    pub fn kill(&self, grace_ms: Option<u64>) {
        kill(&self.inner, &self.attached, grace_ms);
    }
}

fn input_frame(
    inner: &Inner,
    attached: &Arc<Attached>,
    offset: u64,
    data: Bytes,
    eof: bool,
) -> Result<StreamFrame, Error> {
    let ProcessKey { kind, id } = attached.key;
    let payload = match kind {
        ProcessKind::Execution => host_envelope::Payload::ExecutionInput(ExecutionInput {
            execution_id: id,
            data,
            eof,
            offset,
        }),
        // It is answered, which only a refusal is heard of.
        ProcessKind::Session => host_envelope::Payload::SessionInput(SessionInput {
            request_id: inner.expect(Pending::Input(Arc::clone(attached)))?,
            idempotency_key: format!("input-{id}-{offset}"),
            session_id: id,
            data,
            eof,
            offset,
        }),
    };
    StreamFrame::host(payload).context(WireSnafu)
}
