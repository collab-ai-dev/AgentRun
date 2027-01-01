//! A process of the guest as its client follows it: its input, its output in order and its end.
//!
//! Each stream of a process has a window: the agent sends no further than its reader took and the
//! window, and then the process waits as one that writes into a full pipe does. So a process that
//! nobody reads holds itself up and no other call of its connection. Input goes the same way as far
//! as the process read it.

use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use agentrun_guest_client::{GuestSession, ProcessEvent, ProcessInput, ProcessStream, StreamEnd};
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, CloseSessionPayload, OutputStreamName, ResizePtyPayload,
    ResizePtyRequest, StreamOffset,
};
use bytes::Bytes;
use snafu::OptionExt;
use tokio::time::Instant;

use super::agent::{fresh_agent_key, unexpected};
use super::wire::{ExecResult, OutputStream, SessionExit, SessionKind};
use crate::error::{
    ConnectionClosedSnafu, DetachedSnafu, Error, InvalidArgumentSnafu, OutputLostSnafu,
    ProtocolSnafu, Result,
};

/// An event of a running process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExecEvent {
    /// Bytes of one of its output streams, at `offset` in that stream.
    Output {
        stream: OutputStream,
        data: Bytes,
        offset: u64,
    },
    /// The bytes of a stream from `from` up to `to` are gone: the agent keeps the end of what a
    /// process wrote while no client read it.
    Lost {
        stream: OutputStream,
        from: u64,
        to: u64,
    },
    /// The agent did not take input that the process still waits for.
    InputRefused { reason: String },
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
    /// The bytes of a stream from `from` up to `to` are gone, as [`ExecEvent::Lost`] says.
    Lost {
        stream: OutputStream,
        from: u64,
        to: u64,
    },
    /// The agent did not take a chunk of input.
    InputRefused { reason: String },
    /// The session ended; nothing follows.
    Exit(SessionExit),
}

/// How far a client has the output of one process: for each stream, the offset of the next byte.
/// Whoever attaches again with it gets what it lacks and nothing twice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamCursor {
    stdout: u64,
    stderr: u64,
    pty: u64,
}

impl StreamCursor {
    /// The offset of the next byte of `stream`.
    pub fn offset(&self, stream: OutputStream) -> u64 {
        match stream {
            OutputStream::Stdout => self.stdout,
            OutputStream::Stderr => self.stderr,
            OutputStream::Pty => self.pty,
        }
    }

    /// Takes output that starts at `offset` of `stream`: answers the bytes that are new, and how
    /// many were lost before them.
    pub fn accept(&mut self, stream: OutputStream, offset: u64, mut data: Bytes) -> (Bytes, u64) {
        let next = match stream {
            OutputStream::Stdout => &mut self.stdout,
            OutputStream::Stderr => &mut self.stderr,
            OutputStream::Pty => &mut self.pty,
        };
        let known = usize::try_from(next.saturating_sub(offset)).unwrap_or(usize::MAX);
        let fresh = data.split_off(known.min(data.len()));
        if fresh.is_empty() {
            return (fresh, 0);
        }
        let lost = offset.saturating_sub(*next);
        *next = (*next).max(offset) + fresh.len() as u64;
        (fresh, lost)
    }

    /// The offsets of the streams that were read, as an attach names them.
    pub(crate) fn offsets(&self) -> Vec<StreamOffset> {
        [
            (OutputStreamName::Stdout, self.stdout),
            (OutputStreamName::Stderr, self.stderr),
            (OutputStreamName::Pty, self.pty),
        ]
        .into_iter()
        .filter(|(_, offset)| *offset > 0)
        .map(|(stream, offset)| StreamOffset { stream, offset })
        .collect()
    }
}

/// One step of a process, of either kind.
enum Step {
    Output {
        stream: OutputStream,
        offset: u64,
        data: Bytes,
    },
    Lost {
        stream: OutputStream,
        from: u64,
        to: u64,
    },
    InputRefused(String),
    Exit(ExecResult),
    SessionExit(SessionExit),
}

/// A process's stream and how far it was read.
#[derive(Debug)]
struct Followed {
    /// None of a command that ran already: another client has it.
    stream: Option<ProcessStream>,
    cursor: StreamCursor,
    /// Output that follows the loss told before it.
    after_loss: Option<(OutputStream, u64, Bytes)>,
    exited: bool,
}

impl Followed {
    fn new(stream: Option<ProcessStream>, cursor: StreamCursor) -> Followed {
        Followed {
            stream,
            cursor,
            after_loss: None,
            exited: false,
        }
    }

    /// The next step; `None` after the exit. A caller that stops waiting for it loses none.
    async fn next(&mut self) -> Result<Option<Step>> {
        if let Some((stream, offset, data)) = self.after_loss.take() {
            return Ok(Some(Step::Output {
                stream,
                offset,
                data,
            }));
        }
        if self.exited {
            return Ok(None);
        }
        let followed = self.stream.as_mut().context(DetachedSnafu {
            reason: "the command ran already, and its client keeps it",
        })?;
        loop {
            let step = match followed.next().await {
                Some(ProcessEvent::Output {
                    stream,
                    offset,
                    data,
                }) => {
                    let (data, lost) = self.cursor.accept(stream, offset, data);
                    if data.is_empty() {
                        continue;
                    }
                    let offset = self.cursor.offset(stream) - data.len() as u64;
                    if lost > 0 {
                        self.after_loss = Some((stream, offset, data));
                        Step::Lost {
                            stream,
                            from: offset - lost,
                            to: offset,
                        }
                    } else {
                        Step::Output {
                            stream,
                            offset,
                            data,
                        }
                    }
                }
                Some(ProcessEvent::InputRefused { reason }) => Step::InputRefused(reason),
                Some(ProcessEvent::Exit(result)) => {
                    self.exited = true;
                    Step::Exit(result)
                }
                Some(ProcessEvent::SessionExit(exit)) => {
                    self.exited = true;
                    Step::SessionExit(exit)
                }
                None => return Err(ended(followed.end())),
            };
            return Ok(Some(step));
        }
    }
}

/// Why a process that did not end has no more events here.
fn ended(end: Option<StreamEnd>) -> Error {
    match end {
        Some(StreamEnd::Closed(reason)) => ConnectionClosedSnafu { reason }.build(),
        Some(StreamEnd::Detached) => DetachedSnafu {
            reason: "another client attached to the process",
        }
        .build(),
        Some(StreamEnd::Behind) => DetachedSnafu {
            reason: "its output came faster than it was read, from an agent that knows no window",
        }
        .build(),
        Some(StreamEnd::Exited) | None => ProtocolSnafu {
            reason: "the process's events ended without its exit",
        }
        .build(),
    }
}

/// A process started in the guest. It outlives this handle and its connection: a client that lost
/// either attaches again with the [`StreamCursor`] it had
/// ([`AgentConnection::attach_execution`](super::AgentConnection::attach_execution)).
/// [`Execution::kill_on_drop`] has it end with the handle.
///
/// [`Execution::into_parts`] splits it into its input and its events, so one task can feed the
/// process while another reads it.
#[derive(Debug)]
pub struct Execution {
    pub execution_id: u64,
    /// `false` when the request named a command already running. Its client keeps it: this handle
    /// can end it and hears nothing of it, and an attach takes it over.
    pub started: bool,
    pub(super) input: ExecInput,
    pub(super) events: ExecEvents,
}

impl Execution {
    pub(super) fn new(
        execution_id: u64,
        started: bool,
        session: Arc<GuestSession>,
        mut stream: Option<ProcessStream>,
        cursor: StreamCursor,
    ) -> Execution {
        let input = stream.as_mut().and_then(ProcessStream::take_input);
        Execution {
            execution_id,
            started,
            input: ExecInput {
                execution_id,
                session,
                input,
            },
            events: ExecEvents {
                execution_id,
                followed: Followed::new(stream, cursor),
            },
        }
    }

    /// The next event; `None` after the exit. A caller that stops waiting for it loses none.
    pub async fn next(&mut self) -> Result<Option<ExecEvent>> {
        self.events.next().await
    }

    /// Sends `data` to the process's input. It waits until the process read enough of what was
    /// sent before, so a process that also writes output needs its events read meanwhile: with
    /// [`Execution::into_parts`] and two tasks, or [`AgentConnection::run_with_input`]
    /// (super::AgentConnection::run_with_input). A process that reads its input no more is
    /// [`Error::InputEnded`].
    pub async fn write_stdin(&mut self, data: &[u8]) -> Result<()> {
        self.input.write(data).await
    }

    /// Ends the process's input. It waits for nothing.
    pub async fn close_stdin(&mut self) -> Result<()> {
        self.input.close().await
    }

    /// Asks the agent to end the process, after `grace` of `SIGTERM` where given. It waits for
    /// nothing, and of a process that ended it changes nothing.
    pub fn kill(&self, grace: Option<Duration>) {
        self.input.kill(grace);
    }

    /// Ends the process with this handle: once its events are dropped while it runs, or the client
    /// ends their connection, the agent ends it after `grace` of `SIGTERM`. A connection that is
    /// lost ends nothing.
    pub fn kill_on_drop(mut self, grace: Duration) -> Self {
        if let Some(stream) = &mut self.events.followed.stream {
            stream.kill_on_drop(millis(grace));
        }
        self
    }

    /// How far its output was read.
    pub fn cursor(&self) -> StreamCursor {
        self.events.cursor()
    }

    /// Reads every event to the exit and answers the output, as [`RunOptions::default`] bounds it.
    pub async fn wait(self) -> Result<ExecOutput> {
        self.events.wait().await
    }

    /// The process's input and its events, apart.
    pub fn into_parts(self) -> (ExecInput, ExecEvents) {
        (self.input, self.events)
    }
}

/// A duration as the wire has it.
pub(super) fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

/// A process's input: its bytes by offset, its end, and its kill.
pub struct ExecInput {
    pub execution_id: u64,
    session: Arc<GuestSession>,
    input: Option<ProcessInput>,
}

impl fmt::Debug for ExecInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExecInput")
            .field("execution_id", &self.execution_id)
            .field("offset", &self.offset())
            .finish()
    }
}

impl ExecInput {
    fn sender(&mut self) -> Result<&mut ProcessInput> {
        self.input.as_mut().context(DetachedSnafu {
            reason: "the command ran already, and its client keeps it",
        })
    }

    /// Sends `data` to the process's input, as the process reads it. One that is given up in the
    /// middle sent what lies before [`ExecInput::offset`]. A process that reads its input no more
    /// is [`Error::InputEnded`], and its events go on.
    pub async fn write(&mut self, data: &[u8]) -> Result<()> {
        self.write_bytes(Bytes::copy_from_slice(data)).await
    }

    /// [`ExecInput::write`] of bytes that are shared and not copied.
    pub async fn write_bytes(&mut self, data: Bytes) -> Result<()> {
        Ok(self.sender()?.send(data, false).await?)
    }

    /// Ends the process's input. It waits for nothing.
    pub async fn close(&mut self) -> Result<()> {
        Ok(self.sender()?.send(Bytes::new(), true).await?)
    }

    /// The offset of the next byte of input: of an attached process, after what it was sent before.
    pub fn offset(&self) -> u64 {
        self.input.as_ref().map_or(0, ProcessInput::offset)
    }

    /// Asks the agent to end the process, after `grace` of `SIGTERM` where given. It waits for
    /// nothing, and of a process that ended it changes nothing.
    pub fn kill(&self, grace: Option<Duration>) {
        let grace_ms = grace.map(millis);
        match &self.input {
            Some(input) => input.kill(grace_ms),
            None => self.session.kill_execution(self.execution_id, grace_ms),
        }
    }
}

/// A process's output and its exit.
#[derive(Debug)]
pub struct ExecEvents {
    pub execution_id: u64,
    followed: Followed,
}

impl ExecEvents {
    /// The next event; `None` after the exit. A caller that stops waiting for it loses none.
    pub async fn next(&mut self) -> Result<Option<ExecEvent>> {
        Ok(match self.followed.next().await? {
            Some(Step::Output {
                stream,
                offset,
                data,
            }) => Some(ExecEvent::Output {
                stream,
                data,
                offset,
            }),
            Some(Step::Lost { stream, from, to }) => Some(ExecEvent::Lost { stream, from, to }),
            Some(Step::InputRefused(reason)) => Some(ExecEvent::InputRefused { reason }),
            Some(Step::Exit(result)) => Some(ExecEvent::Exit(result)),
            Some(Step::SessionExit(_)) => return Err(ended(None)),
            None => None,
        })
    }

    /// How far the output was read.
    pub fn cursor(&self) -> StreamCursor {
        self.followed.cursor
    }

    /// Reads every event to the exit and answers the output, as [`RunOptions::default`] bounds it.
    pub async fn wait(self) -> Result<ExecOutput> {
        self.wait_with(&RunOptions::default()).await
    }

    /// Reads every event to the exit and answers the output, as `options` bound it.
    pub async fn wait_with(mut self, options: &RunOptions) -> Result<ExecOutput> {
        let mut collected = Collected::new(options);
        let result = collected.follow(&mut self).await?;
        collected.finish(result, options)
    }
}

/// How a process is run to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunOptions {
    /// The most bytes kept of each output stream: of a longer one its first and its last half.
    pub max_output: usize,
    /// Output that the agent no longer had is counted in the answer, and is no error.
    pub allow_gaps: bool,
    /// How long the process may take, its start included; one that takes longer is ended. `None`
    /// waits as long as it runs.
    pub timeout: Option<Duration>,
}

impl Default for RunOptions {
    fn default() -> Self {
        RunOptions {
            max_output: 16 << 20,
            allow_gaps: false,
            timeout: None,
        }
    }
}

/// A finished process with its output.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecOutput {
    pub execution_id: u64,
    pub exit_code: i64,
    pub setup_error: Option<String>,
    pub oom_killed: bool,
    /// What the command and everything it started used, where the guest counts it
    /// ([`ExecRequest::whole_tree`](super::ExecRequest::whole_tree)).
    pub cpu_time: Option<Duration>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// The bytes of the middle of `stdout` that were past [`RunOptions::max_output`] and left out.
    pub omitted_stdout: u64,
    /// The bytes of the middle of `stderr` that were left out.
    pub omitted_stderr: u64,
    /// The bytes of `stdout` that the agent no longer had. They are an error where
    /// [`RunOptions::allow_gaps`] does not say otherwise.
    pub lost_stdout: u64,
    /// The bytes of `stderr` that the agent no longer had.
    pub lost_stderr: u64,
}

/// The first and the last bytes of a stream.
#[derive(Debug)]
struct Ends {
    first: Vec<u8>,
    last: VecDeque<u8>,
    first_most: usize,
    last_most: usize,
    omitted: u64,
    lost: u64,
}

impl Ends {
    fn new(most: usize) -> Ends {
        Ends {
            first: Vec::new(),
            last: VecDeque::new(),
            first_most: most - most / 2,
            last_most: most / 2,
            omitted: 0,
            lost: 0,
        }
    }

    fn push(&mut self, data: &[u8]) {
        let room = (self.first_most - self.first.len()).min(data.len());
        let (first, rest) = data.split_at(room);
        self.first.extend_from_slice(first);
        // Of more than the last half holds only its end is kept.
        let past = rest.len().saturating_sub(self.last_most);
        self.last.extend(&rest[past..]);
        let over = self.last.len().saturating_sub(self.last_most);
        self.last.drain(..over);
        self.omitted += (past + over) as u64;
    }

    fn whole(mut self) -> Vec<u8> {
        let (front, back) = self.last.as_slices();
        self.first.extend_from_slice(front);
        self.first.extend_from_slice(back);
        self.first
    }
}

/// The output of a process as it comes, over one connection or several.
#[derive(Debug)]
pub(super) struct Collected {
    stdout: Ends,
    stderr: Ends,
}

impl Collected {
    pub(super) fn new(options: &RunOptions) -> Collected {
        Collected {
            stdout: Ends::new(options.max_output),
            stderr: Ends::new(options.max_output),
        }
    }

    /// Takes the output that comes until the exit.
    pub(super) async fn follow(&mut self, events: &mut ExecEvents) -> Result<ExecResult> {
        while let Some(event) = events.next().await? {
            match event {
                ExecEvent::Output { stream, data, .. } => self.of(stream).push(&data),
                ExecEvent::Lost { stream, from, to } => self.of(stream).lost += to - from,
                ExecEvent::InputRefused { reason } => {
                    return crate::error::InputRefusedSnafu { reason }.fail();
                }
                ExecEvent::Exit(result) => return Ok(result),
            }
        }
        Err(ended(None))
    }

    fn of(&mut self, stream: OutputStream) -> &mut Ends {
        match stream {
            OutputStream::Stderr => &mut self.stderr,
            OutputStream::Stdout | OutputStream::Pty => &mut self.stdout,
        }
    }

    pub(super) fn finish(self, result: ExecResult, options: &RunOptions) -> Result<ExecOutput> {
        let (stdout, stderr) = (self.stdout.lost, self.stderr.lost);
        if stdout + stderr > 0 && !options.allow_gaps {
            return OutputLostSnafu {
                execution_id: result.execution_id,
                stdout,
                stderr,
            }
            .fail();
        }
        Ok(ExecOutput {
            execution_id: result.execution_id,
            exit_code: result.exit_code,
            setup_error: result.setup_error,
            oom_killed: result.oom_killed.unwrap_or(false),
            cpu_time: result.cpu_time_us.map(Duration::from_micros),
            omitted_stdout: self.stdout.omitted,
            omitted_stderr: self.stderr.omitted,
            lost_stdout: stdout,
            lost_stderr: stderr,
            stdout: self.stdout.whole(),
            stderr: self.stderr.whole(),
        })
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
    pub(super) fn new(
        session_id: u64,
        kind: SessionKind,
        session: Arc<GuestSession>,
        mut stream: ProcessStream,
        cursor: StreamCursor,
        request_timeout: Duration,
    ) -> Session {
        Session {
            session_id,
            kind,
            input: SessionInputHandle {
                session_id,
                session,
                input: stream.take_input(),
                request_timeout,
            },
            events: SessionEvents {
                session_id,
                followed: Followed::new(Some(stream), cursor),
            },
        }
    }

    /// The next event; `None` after the exit. A caller that stops waiting for it loses none.
    pub async fn next(&mut self) -> Result<Option<SessionEvent>> {
        self.events.next().await
    }

    /// Sends `data` to the session's input, as the session reads it. It does not wait for the
    /// agent's acceptance: a refusal arrives as [`SessionEvent::InputRefused`].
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

    /// How far its output was read.
    pub fn cursor(&self) -> StreamCursor {
        self.events.cursor()
    }

    /// The session's input and its events, apart.
    pub fn into_parts(self) -> (SessionInputHandle, SessionEvents) {
        (self.input, self.events)
    }
}

/// A session's input side: its bytes, its terminal's size, and its close.
pub struct SessionInputHandle {
    pub session_id: u64,
    session: Arc<GuestSession>,
    input: Option<ProcessInput>,
    request_timeout: Duration,
}

impl fmt::Debug for SessionInputHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionInputHandle")
            .field("session_id", &self.session_id)
            .field("input", &self.input)
            .finish_non_exhaustive()
    }
}

impl SessionInputHandle {
    /// Sends `data` to the session's input, as the session reads it. It does not wait for the
    /// agent's acceptance: a refusal arrives as [`SessionEvent::InputRefused`].
    pub async fn write(&mut self, data: &[u8]) -> Result<()> {
        self.send(Bytes::copy_from_slice(data), false).await
    }

    /// Ends the session's input.
    pub async fn close_input(&mut self) -> Result<()> {
        self.send(Bytes::new(), true).await
    }

    async fn send(&mut self, data: Bytes, eof: bool) -> Result<()> {
        let input = self.input.as_mut().context(DetachedSnafu {
            reason: "the session has no input here",
        })?;
        Ok(input.send(data, eof).await?)
    }

    /// Resizes the session's terminal, behind the input that was sent before.
    pub async fn resize(&self, rows: u32, columns: u32) -> Result<()> {
        if rows == 0 || columns == 0 {
            return InvalidArgumentSnafu {
                what: "terminal size",
                reason: "rows and columns are each at least 1".to_string(),
            }
            .fail();
        }
        let resize = AgentRequest::ResizePty(ResizePtyPayload {
            session_id: self.session_id,
            request: ResizePtyRequest { columns, rows },
        });
        match self.ask(resize).await? {
            AgentResponse::PtyResized => Ok(()),
            other => Err(unexpected(&other, "pty_resized")),
        }
    }

    /// Closes the session; answers whether it was open.
    pub async fn close(&self) -> Result<bool> {
        let close = AgentRequest::CloseSession(CloseSessionPayload {
            session_id: self.session_id,
        });
        match self.ask(close).await? {
            AgentResponse::SessionClosed(closed) => Ok(closed.closed),
            other => Err(unexpected(&other, "session_closed")),
        }
    }

    async fn ask(&self, request: AgentRequest) -> Result<AgentResponse> {
        let deadline = Instant::now() + self.request_timeout;
        let key = fresh_agent_key()?;
        Ok(self.session.request(key, request, deadline).await?.response)
    }
}

/// A session's output, refusals of its input, and its exit.
#[derive(Debug)]
pub struct SessionEvents {
    pub session_id: u64,
    followed: Followed,
}

impl SessionEvents {
    /// The next event; `None` after the exit. A caller that stops waiting for it loses none.
    pub async fn next(&mut self) -> Result<Option<SessionEvent>> {
        Ok(match self.followed.next().await? {
            Some(Step::Output {
                stream,
                offset,
                data,
            }) => Some(SessionEvent::Output {
                stream,
                data,
                offset,
            }),
            Some(Step::Lost { stream, from, to }) => Some(SessionEvent::Lost { stream, from, to }),
            Some(Step::InputRefused(reason)) => Some(SessionEvent::InputRefused { reason }),
            Some(Step::SessionExit(exit)) => Some(SessionEvent::Exit(exit)),
            Some(Step::Exit(_)) => return Err(ended(None)),
            None => None,
        })
    }

    /// How far the output was read.
    pub fn cursor(&self) -> StreamCursor {
        self.followed.cursor
    }
}

#[cfg(test)]
#[path = "process.test.rs"]
mod tests;
