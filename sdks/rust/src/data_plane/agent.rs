//! One connection to a guest agent: requests and their answers, processes, sessions and file
//! transfers over one stream.
//!
//! The connection itself is the wire's client: a task that reads and one that writes, neither of
//! which waits for a caller. What a caller takes slowly fills its own window and holds up nothing
//! else.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use agentrun_guest_client::{DownloadEvent, GuestSession, OpenedStream, SessionConfig};
use agentrun_guest_client::{Error as SessionError, ProcessStream};
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, AttachRequest, FileStatRequest, OpenTransferRequest, ProcessKind,
    WorkspaceCreateRequest, WorkspaceRequest,
};
use agentrun_guest_wire::{GuestWireVersion, Hello, IdempotencyKey};
use bytes::{BufMut, Bytes, BytesMut};
use snafu::{IntoError, OptionExt, ResultExt};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::Instant;

use super::process::{ExecOutput, Execution, RunOptions, Session, StreamCursor, millis};
use super::wire::{
    DownloadOptions, ExecRequest, FileStat, SessionKind, SessionRequest, TransferResult,
    UploadOptions, WorkspaceCommit,
};
use crate::error::{
    AgentSnafu, ConnectionClosedSnafu, Error, InputEndedSnafu, InputRefusedSnafu,
    InvalidArgumentSnafu, IoSnafu, ProtocolSnafu, RequestTimedOutSnafu, Result, TimeoutSnafu,
    WireSnafu,
};

/// How far each output stream of a process may go past what its reader took.
const OUTPUT_WINDOW: u64 = 1 << 20;

/// The most bytes of an upload read from its source at once.
const CHUNK_BYTES: usize = 256 << 10;

/// How long an agent may take to answer a request, where the connection's builder names no other
/// bound.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// The time a process that nobody waits for any more gets to end by itself.
const RUN_GRACE: Duration = Duration::from_secs(2);

impl From<SessionError> for Error {
    #[track_caller]
    fn from(error: SessionError) -> Self {
        match error {
            SessionError::Refused { refusal, .. } => AgentSnafu { refusal }.build(),
            SessionError::Closed { reason, .. } => ConnectionClosedSnafu { reason }.build(),
            SessionError::Io { error, .. } => IoSnafu {
                what: "the agent's stream",
            }
            .into_error(error),
            SessionError::Wire { source, .. }
            | SessionError::WireMismatch { source, .. }
            | SessionError::WireTooOld { source, .. } => WireSnafu.into_error(source),
            SessionError::Deadline { key, .. } => RequestTimedOutSnafu { key }.build(),
            SessionError::InputEnded { sent, .. } => InputEndedSnafu { sent }.build(),
            SessionError::InputRefused { reason, .. } => InputRefusedSnafu { reason }.build(),
            other @ (SessionError::TimedOut { .. }
            | SessionError::Unexpected { .. }
            | SessionError::SeedNotTaken { .. }
            | SessionError::AnswerTooLarge { .. }) => ProtocolSnafu {
                reason: other.to_string(),
            }
            .build(),
        }
    }
}

fn protocol(reason: impl Into<String>) -> Error {
    ProtocolSnafu {
        reason: reason.into(),
    }
    .build()
}

/// The refusal of an answer that is not the one `due`.
pub(super) fn unexpected(answer: &AgentResponse, due: &str) -> Error {
    protocol(format!(
        "the agent answered {} where {due} was due",
        answer.operation()
    ))
}

/// A fresh key for one agent request: `sdk-` and a UUIDv7.
pub(crate) fn fresh_agent_key() -> Result<IdempotencyKey> {
    agent_key(&format!("sdk-{}", agentrun_identity::Uuid::now_v7()))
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

/// Refuses a command without a program before it is sent.
fn named(argv: &[String], reason: &str) -> Result<()> {
    if argv.is_empty() {
        return InvalidArgumentSnafu {
            what: "argv",
            reason: reason.to_string(),
        }
        .fail();
    }
    Ok(())
}

/// A connection to a guest agent, past its handshake. It ends when it is dropped, and with it the
/// streams of the processes that it carries; the processes run on.
pub struct AgentConnection {
    session: Arc<GuestSession>,
    request_timeout: Duration,
}

impl fmt::Debug for AgentConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentConnection")
            .field("wire", &self.wire())
            .field("agent", &self.agent_build())
            .finish()
    }
}

impl Drop for AgentConnection {
    fn drop(&mut self) {
        self.session.close();
    }
}

impl AgentConnection {
    /// Runs the handshake over `io` (an agent stream: through owner ingress, or any stream to
    /// the agent's port) within `answer`; each request of the connection has `request_timeout`.
    pub(crate) async fn handshake<T>(
        io: T,
        answer: Duration,
        request_timeout: Duration,
    ) -> Result<AgentConnection>
    where
        T: AsyncRead + AsyncWrite + Send + 'static,
    {
        let config = SessionConfig {
            output_window: OUTPUT_WINDOW,
            ..SessionConfig::default()
        };
        let session = match GuestSession::handshake(io, &Hello::fresh(), config, answer).await {
            Err(SessionError::TimedOut { .. }) => return TimeoutSnafu { timeout: answer }.fail(),
            session => session?,
        };
        Ok(AgentConnection {
            session: Arc::new(session),
            request_timeout,
        })
    }

    /// The wire version both ends speak.
    pub fn wire(&self) -> GuestWireVersion {
        self.session.wire()
    }

    /// The agent's build.
    pub fn agent_build(&self) -> &str {
        &self.session.hello_ack().agent
    }

    /// Whether the connection has ended.
    pub fn is_closed(&self) -> bool {
        self.session.closed_reason().is_some()
    }

    /// The bound of each request from now on. One that passes it is
    /// [`Error::RequestTimedOut`]: it may have taken effect, and names the key under which a repeat
    /// does nothing twice. The other calls of the connection go on.
    pub fn set_request_timeout(&mut self, timeout: Duration) {
        self.request_timeout = timeout;
    }

    fn deadline(&self) -> Instant {
        Instant::now() + self.request_timeout
    }

    async fn ask(
        &self,
        key: IdempotencyKey,
        request: AgentRequest,
    ) -> Result<(AgentResponse, Option<OpenedStream>)> {
        let answer = self.session.request(key, request, self.deadline()).await?;
        Ok((answer.response, answer.stream))
    }

    /// Asks whether the agent answers.
    pub async fn probe(&self) -> Result<()> {
        Ok((self.session)
            .probe(fresh_agent_key()?, self.deadline())
            .await?)
    }

    /// Starts a process. It runs on when its handle is dropped, and its output is dropped then.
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
        named(&request.argv, "a command names at least its program")?;
        let started = (self.session).execute(key, request.to_wire()?, self.deadline());
        let (accepted, stream) = started.await?;
        Ok(self.execution(
            accepted.execution_id,
            accepted.started,
            stream,
            StreamCursor::default(),
        ))
    }

    /// [`AgentConnection::exec_with_key`] of a process that ends once nobody waits for it.
    pub(super) async fn exec_held(
        &self,
        request: &ExecRequest,
        key: IdempotencyKey,
    ) -> Result<Execution> {
        named(&request.argv, "a command names at least its program")?;
        let wire = request.to_wire()?;
        let grace = millis(RUN_GRACE);
        let started = (self.session).execute_held(key, wire, self.deadline(), grace);
        let (accepted, stream) = started.await?;
        if stream.is_none() {
            return crate::error::DetachedSnafu {
                reason: "the command ran already, and its client keeps it",
            }
            .fail();
        }
        let cursor = StreamCursor::default();
        Ok(self.execution(accepted.execution_id, true, stream, cursor))
    }

    fn execution(
        &self,
        execution_id: u64,
        started: bool,
        stream: Option<ProcessStream>,
        cursor: StreamCursor,
    ) -> Execution {
        let session = Arc::clone(&self.session);
        Execution::new(execution_id, started, session, stream, cursor)
    }

    /// Runs a process with no input and answers its output once it ends, as
    /// [`RunOptions::default`] bounds it. A caller that stops waiting leaves no process behind: the
    /// agent ends it.
    pub async fn run(&self, request: &ExecRequest) -> Result<ExecOutput> {
        self.run_with(request, Bytes::new(), &RunOptions::default())
            .await
    }

    /// [`AgentConnection::run`] with `input` on the process's standard input. It is sent while the
    /// output is read, so neither waits for the other; a process that does not read all of it ends
    /// as it would have.
    pub async fn run_with_input(
        &self,
        request: &ExecRequest,
        input: impl Into<Bytes>,
    ) -> Result<ExecOutput> {
        self.run_with(request, input.into(), &RunOptions::default())
            .await
    }

    /// [`AgentConnection::run_with_input`] as `options` say.
    pub async fn run_with(
        &self,
        request: &ExecRequest,
        input: Bytes,
        options: &RunOptions,
    ) -> Result<ExecOutput> {
        let run = async {
            let execution = self.exec_held(request, fresh_agent_key()?).await?;
            let (mut stdin, events) = execution.into_parts();
            let feed = async {
                match stdin.write_bytes(input).await {
                    // It ends by itself: what it left unread is no failure.
                    Err(Error::InputEnded { .. }) => Ok(()),
                    Ok(()) => stdin.close().await,
                    refused => refused,
                }
            };
            let ((), output) = tokio::try_join!(feed, events.wait_with(options))?;
            Ok(output)
        };
        within(options.timeout, run).await
    }

    /// Attaches to a process that runs or that the agent still remembers, and follows it from where
    /// `cursor` stands: what the client lacks of its output, and its end. The client before hears
    /// that it lost it.
    pub async fn attach_execution(
        &self,
        execution_id: u64,
        cursor: StreamCursor,
    ) -> Result<Execution> {
        let stream = self
            .attach(ProcessKind::Execution, execution_id, cursor)
            .await?;
        Ok(self.execution(execution_id, true, Some(stream), cursor))
    }

    /// [`AgentConnection::attach_execution`] of a process that ends once nobody waits for it.
    pub(super) async fn attach_held(
        &self,
        execution_id: u64,
        cursor: StreamCursor,
    ) -> Result<Execution> {
        let execution = self.attach_execution(execution_id, cursor).await?;
        Ok(execution.kill_on_drop(RUN_GRACE))
    }

    /// Attaches to a session as [`AgentConnection::attach_execution`] does to a process; `kind` is
    /// the session's own. Its input goes on where the session took the last.
    pub async fn attach_session(
        &self,
        session_id: u64,
        kind: SessionKind,
        cursor: StreamCursor,
    ) -> Result<Session> {
        let stream = self
            .attach(ProcessKind::Session, session_id, cursor)
            .await?;
        Ok(self.session_of(session_id, kind, stream, cursor))
    }

    async fn attach(
        &self,
        kind: ProcessKind,
        id: u64,
        cursor: StreamCursor,
    ) -> Result<ProcessStream> {
        let held = cursor.offsets();
        let request = AgentRequest::Attach(AttachRequest {
            kind,
            id,
            output: (!held.is_empty()).then_some(held),
            output_window: None,
            exit_only: None,
        });
        match self.ask(fresh_agent_key()?, request).await? {
            (AgentResponse::Attached(_), Some(OpenedStream::Process(stream))) => Ok(stream),
            (other, _) => Err(unexpected(&other, "attached")),
        }
    }

    /// Ends a process by its ID, after `grace` of `SIGTERM` where given. It waits for nothing.
    pub fn kill_execution(&self, execution_id: u64, grace: Option<Duration>) {
        self.session.kill_execution(execution_id, grace.map(millis));
    }

    /// Opens a session: a pseudo-terminal or a shell with pipes.
    pub async fn open_session(&self, request: &SessionRequest) -> Result<Session> {
        named(&request.argv, "a session names at least its program")?;
        let create = AgentRequest::CreateSession(request.to_wire()?);
        match self.ask(fresh_agent_key()?, create).await? {
            (AgentResponse::SessionCreated(created), Some(OpenedStream::Process(stream))) => {
                let cursor = StreamCursor::default();
                Ok(self.session_of(created.session_id, created.kind, stream, cursor))
            }
            (other, _) => Err(unexpected(&other, "session_created")),
        }
    }

    fn session_of(
        &self,
        session_id: u64,
        kind: SessionKind,
        stream: ProcessStream,
        cursor: StreamCursor,
    ) -> Session {
        let session = Arc::clone(&self.session);
        Session::new(
            session_id,
            kind,
            session,
            stream,
            cursor,
            self.request_timeout,
        )
    }

    /// A file's metadata.
    pub async fn stat(&self, path: &str, follow_symlinks: bool) -> Result<FileStat> {
        let stat = AgentRequest::StatFile(FileStatRequest {
            path: path.to_string(),
            follow_symlinks: Some(follow_symlinks),
        });
        match self.ask(fresh_agent_key()?, stat).await?.0 {
            AgentResponse::FileStat(stat) => Ok(stat),
            other => Err(unexpected(&other, "file_stat")),
        }
    }

    /// Makes a workspace over the guest's directory `base`, which no link may lead to: what
    /// sandboxed commands write into it reaches `base` only with
    /// [`AgentConnection::commit_workspace`]. Answers its ID: `id`, or a fresh one.
    pub async fn create_workspace(&self, base: &str, id: Option<&str>) -> Result<String> {
        let create = AgentRequest::CreateWorkspace(WorkspaceCreateRequest {
            base_path: base.to_string(),
            workspace_id: id.map(str::to_string),
        });
        match self.ask(fresh_agent_key()?, create).await?.0 {
            AgentResponse::WorkspaceCreated(made) => Ok(made.workspace_id),
            other => Err(unexpected(&other, "workspace_created")),
        }
    }

    /// What the workspace `id` changed, as an image layer: an uncompressed tar with a whiteout for
    /// each name that is gone. One of more than 16 MiB is refused.
    pub async fn diff_workspace(&self, id: &str) -> Result<Bytes> {
        let diff = AgentRequest::DiffWorkspace(workspace(id));
        let answer = (self.session)
            .request(fresh_agent_key()?, diff, self.deadline())
            .await?;
        match answer.response {
            AgentResponse::WorkspaceDiff(diff) if diff.bytes == answer.data.len() as u64 => {
                Ok(answer.data)
            }
            other => Err(unexpected(&other, "workspace_diff with all of its bytes")),
        }
    }

    /// Writes what the workspace `id` changed into its base, and ends the workspace.
    pub async fn commit_workspace(&self, id: &str) -> Result<WorkspaceCommit> {
        let commit = AgentRequest::CommitWorkspace(workspace(id));
        match self.ask(fresh_agent_key()?, commit).await?.0 {
            AgentResponse::WorkspaceCommitted(done) => Ok(done),
            other => Err(unexpected(&other, "workspace_committed")),
        }
    }

    /// Drops the workspace `id` and what it changed; answers whether there was one.
    pub async fn delete_workspace(&self, id: &str) -> Result<bool> {
        let delete = AgentRequest::DeleteWorkspace(workspace(id));
        match self.ask(fresh_agent_key()?, delete).await?.0 {
            AgentResponse::WorkspaceDeleted(done) => Ok(done.deleted),
            other => Err(unexpected(&other, "workspace_deleted")),
        }
    }

    /// Writes everything `source` yields into the guest file `path`, within the credit the
    /// agent grants. An upload that its caller stops waiting for is given up, and the agent lets go
    /// of the file.
    pub async fn upload<R: AsyncRead + Unpin>(
        &self,
        path: &str,
        source: R,
        options: &UploadOptions,
    ) -> Result<TransferResult> {
        self.upload_with_key(path, source, options, fresh_agent_key()?)
            .await
    }

    /// An upload under `key`: an open with the key of an upload whose connection was lost takes it
    /// over from the offset the agent holds, and one with the key of an upload that ended
    /// answers its result.
    pub async fn upload_with_key<R: AsyncRead + Unpin>(
        &self,
        path: &str,
        mut source: R,
        options: &UploadOptions,
        key: IdempotencyKey,
    ) -> Result<TransferResult> {
        let mut upload = match self.open(key, options.open(path)).await? {
            (AgentResponse::UploadCompleted(result), _) => return Ok(result),
            (AgentResponse::UploadOpened(_), Some(OpenedStream::Upload(upload))) => upload,
            (other, _) => return Err(unexpected(&other, "upload_opened")),
        };
        // An upload taken over resumes from the agent's offset: skip what it holds.
        let held = upload.offset();
        let skipped = tokio::io::copy(&mut (&mut source).take(held), &mut tokio::io::sink())
            .await
            .context(IoSnafu {
                what: "reading the upload's source",
            })?;
        if skipped != held {
            return Err(protocol(format!(
                "the agent holds {held} bytes of the upload; the source has {skipped}"
            )));
        }
        let mut buffer = BytesMut::new();
        loop {
            let room = upload.room().await?.min(CHUNK_BYTES);
            // Read where it is sent from: each chunk is copied once, by the source.
            buffer.reserve(CHUNK_BYTES);
            let read = source
                .read_buf(&mut (&mut buffer).limit(room))
                .await
                .context(IoSnafu {
                    what: "reading the upload's source",
                })?;
            upload.send(buffer.split().freeze(), read == 0).await?;
            if read == 0 {
                return Ok(upload.finish().await?);
            }
        }
    }

    async fn open(
        &self,
        key: IdempotencyKey,
        open: OpenTransferRequest,
    ) -> Result<(AgentResponse, Option<OpenedStream>)> {
        self.ask(key, AgentRequest::OpenTransfer(open)).await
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
        let mut download = match self.open(fresh_agent_key()?, options.open(path)).await? {
            (AgentResponse::DownloadOpened(_), Some(OpenedStream::Download(download))) => download,
            (other, _) => return Err(unexpected(&other, "download_opened")),
        };
        let start = download.offset();
        loop {
            match download.next().await? {
                DownloadEvent::Data { data, .. } => {
                    sink.write_all(&data).await.context(IoSnafu {
                        what: "writing the download",
                    })?;
                }
                DownloadEvent::Ended(result) => {
                    sink.flush().await.context(IoSnafu {
                        what: "writing the download",
                    })?;
                    let arrived = download.offset() - start;
                    if result.bytes != arrived {
                        return Err(protocol(format!(
                            "the download ended at {} bytes; {arrived} arrived",
                            result.bytes,
                        )));
                    }
                    return Ok(result);
                }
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

/// `work` within `bound`, where there is one.
pub(super) async fn within<T>(
    bound: Option<Duration>,
    work: impl Future<Output = Result<T>>,
) -> Result<T> {
    let Some(timeout) = bound else {
        return work.await;
    };
    (tokio::time::timeout(timeout, work).await)
        .ok()
        .context(TimeoutSnafu { timeout })?
}

fn workspace(id: &str) -> WorkspaceRequest {
    WorkspaceRequest {
        workspace_id: id.to_string(),
    }
}

#[cfg(test)]
#[path = "agent.test.rs"]
mod tests;
