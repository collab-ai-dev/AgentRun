//! One connection: the reader, the handshake, admission and dispatch by request class.
//!
//! The reader reads frames in order and never waits on work: it answers the handshake itself
//! (taking a restore seed is the one piece of work it does), applies the reader class (input,
//! kills, resizes, file bytes and credit) in frame order, and admits every other request into its
//! class's jobs or refuses it at once. An admitted request runs to its end whatever happens to
//! its connection.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_agent_state::{
    Claim, Outcome, ProcessKind, ProcessRef, Refusal, RememberedAnswer, Resolution, UploadLookup,
};
use agentrun_guest_wire::agent::v1::{FileCredit, FileInput, SessionInput};
use agentrun_guest_wire::boot::ENVD_NAME;
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, AttachRequest, AttachResponse, CloseSessionResponse,
    CreateSessionRequest, CreateSessionResponse, DownloadOpened, ErrorFrame, ExchangeMarks,
    ExecAccepted, ExecRequest, GuestFrame, Hello, HelloAck, HostFrame, InputRefusedFrame,
    KillExecutionFrame, OpenTransferRequest, ProcessKind as WireProcessKind, Ready, RequestFrame,
    Response, SessionKind, TransferDigest, TransferDirection, TransferFailedFrame, UploadOpened,
};
use agentrun_guest_wire::requests::{OperationRules, RequestClass};
use agentrun_guest_wire::{
    AgentError, GuestWireVersion, IdempotencyKey, canonical_json, payload_length,
};
use base64::Engine;
use bytes::{Bytes, BytesMut};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, oneshot};
use tokio::time::Instant;

use crate::agent::{ConnectionSlot, Reply, Shared};
use crate::error::{conflict, exhausted, indeterminate, internal, invalid, not_found, unsupported};
use crate::frames::{HostMessage, decode_host};
use crate::hooks::check_set;
use crate::operations::check;
use crate::platform::{
    DownloadSource, GuestPlatform, LaunchKind, LaunchSpec, PlatformOperation, UploadOpen,
};
use crate::process::{Drain, InputResult, Process, feed, forward, pump, wait_exit};
use crate::transfer::{Download, InputStep, Upload, UploadEnd, send_download, write_job};
use crate::writer::{self, ControlLane, LaneSizes, Outbox};

/// A PTY's size when the request names none.
const DEFAULT_ROWS: u16 = 24;
const DEFAULT_COLUMNS: u16 = 80;

/// What the reader does after a frame.
enum Flow {
    Continue,
    Close,
}

/// How the reader ended.
enum Ending {
    /// The peer ended its side between frames.
    Clean,
    /// A broken frame, a failed read, or a close the protocol asks for.
    Broken,
}

/// Work still running for a connection: its jobs and the forwards of its attachments.
#[derive(Clone, Debug, Default)]
struct Activity {
    inner: Arc<(AtomicUsize, Notify)>,
}

struct ActivityGuard(Activity);

impl Activity {
    fn guard(&self) -> ActivityGuard {
        self.inner.0.fetch_add(1, Ordering::AcqRel);
        ActivityGuard(self.clone())
    }

    async fn idle(&self) {
        loop {
            let notified = self.inner.1.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.inner.0.load(Ordering::Acquire) == 0 {
                return;
            }
            notified.await;
        }
    }
}

impl Drop for ActivityGuard {
    fn drop(&mut self) {
        if self.0.inner.0.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.0.inner.1.notify_waiters();
        }
    }
}

/// What the connection's jobs share with its reader.
struct Context<P> {
    id: u64,
    shared: Arc<Shared<P>>,
    outbox: Outbox,
    uploads: Mutex<HashMap<u64, Arc<Upload>>>,
    downloads: Mutex<HashMap<u64, Arc<Download>>>,
    request_ids: Mutex<HashSet<u64>>,
    activity: Activity,
}

/// A request's failure, and whether its outcome cannot be known.
pub(crate) struct Failure {
    pub(crate) error: AgentError,
    indeterminate: bool,
}

impl From<AgentError> for Failure {
    fn from(error: AgentError) -> Failure {
        Failure {
            error,
            indeterminate: false,
        }
    }
}

/// What follows an answer on the connection.
enum Then {
    /// The attached process's output, from the attachment's offsets.
    Attach(Arc<Process>, u64),
    /// A download's bytes.
    Download {
        download: Arc<Download>,
        source: Box<dyn DownloadSource>,
        digest: bool,
    },
}

/// A request's answer, what follows it, and the process it started.
struct Handled {
    answer: AgentResponse,
    then: Option<Then>,
    started: Option<ProcessRef>,
}

impl Handled {
    fn answer(answer: AgentResponse) -> Handled {
        Handled {
            answer,
            then: None,
            started: None,
        }
    }
}

/// An admitted request.
struct Job<P> {
    context: Arc<Context<P>>,
    request_id: u64,
    key: IdempotencyKey,
    request: AgentRequest,
    rules: &'static OperationRules,
    _permits: Vec<OwnedSemaphorePermit>,
    _activity: ActivityGuard,
}

impl<P> Drop for Job<P> {
    fn drop(&mut self) {
        self.context.request_ids.lock().remove(&self.request_id);
    }
}

fn error_frame(request_id: Option<u64>, error: AgentError) -> GuestFrame {
    GuestFrame::Error(ErrorFrame { request_id, error })
}

fn response(request_id: u64, response: AgentResponse) -> GuestFrame {
    GuestFrame::Response(Response {
        request_id,
        response,
    })
}

/// Serves a connection until it ends.
pub(crate) async fn serve<P, T>(
    shared: Arc<Shared<P>>,
    transport: T,
    slot: ConnectionSlot,
    accepted_uptime_us: u64,
) where
    P: GuestPlatform,
    T: AsyncRead + AsyncWrite + Send + 'static,
{
    let accepted = Instant::now();
    let bounds = shared.bounds;
    let mut runs = shared.runs.subscribe();
    let (reader, write_half) = tokio::io::split(transport);
    let (control, outbox, parts) = writer::lanes(LaneSizes {
        control_frames: bounds.reader_control_frames,
        data_slots: bounds.data_lane_slots,
        data_bytes: bounds.connection_queue_bytes,
        file_slots: bounds.file_lane_slots,
        file_bytes: bounds.download_queue_bytes,
    });
    let keepalive = Arc::new(AtomicBool::new(false));
    let silence = Duration::from_millis(shared.keepalive_after_ms.load(Ordering::Acquire));
    let mut writer_task = tokio::spawn(writer::run(
        write_half,
        parts,
        Arc::clone(&keepalive),
        silence,
    ));
    let context = Arc::new(Context {
        id: shared.next_connection.fetch_add(1, Ordering::AcqRel),
        shared,
        outbox,
        uploads: Mutex::new(HashMap::new()),
        downloads: Mutex::new(HashMap::new()),
        request_ids: Mutex::new(HashSet::new()),
        activity: Activity::default(),
    });
    let mut connection = Connection {
        context: Arc::clone(&context),
        control,
        keepalive,
        hello: None,
        accepted,
        accepted_uptime_us,
        in_flight: Arc::new(Semaphore::new(bounds.in_flight_per_connection)),
        recovery_only: slot.recovery_only,
    };
    let ending = tokio::select! {
        ending = connection.read(reader) => ending,
        // Nobody of the captured run is at the other end any more: what is queued goes nowhere.
        _ = runs.changed() => {
            writer_task.abort();
            Ending::Broken
        }
    };
    if let Ending::Clean = ending {
        // A peer that ended only its side still hears its answers and its attached output.
        tokio::select! {
            () = context.activity.idle() => {}
            _ = &mut writer_task => {}
        }
    }
    for upload in context.uploads.lock().drain().map(|(_, upload)| upload) {
        if upload.detach(context.id) {
            context.shared.uploads.lock().detached(&upload.key);
        }
    }
    drop(connection);
    if !writer_task.is_finished() {
        let _ = writer_task.await;
    }
    drop(slot);
}

struct Connection<P> {
    context: Arc<Context<P>>,
    control: ControlLane,
    keepalive: Arc<AtomicBool>,
    hello: Option<GuestWireVersion>,
    accepted: Instant,
    accepted_uptime_us: u64,
    in_flight: Arc<Semaphore>,
    recovery_only: bool,
}

impl<P: GuestPlatform> Connection<P> {
    async fn read<R: AsyncRead + Unpin>(&mut self, mut reader: R) -> Ending {
        let mut buffer = BytesMut::with_capacity(16 * 1024);
        loop {
            let mut header = [0u8; 4];
            let mut filled = 0;
            while filled < header.len() {
                match reader.read(&mut header[filled..]).await {
                    Ok(0) if filled == 0 => return Ending::Clean,
                    Ok(0) | Err(_) => return Ending::Broken,
                    Ok(read) => filled += read,
                }
            }
            let length = match payload_length(header) {
                Ok(length) => length,
                Err(_) => {
                    let _ = self.control.send(&error_frame(
                        None,
                        invalid("a frame's length is 1 byte to 1 MiB"),
                    ));
                    return Ending::Broken;
                }
            };
            buffer.reserve(length);
            while buffer.len() < length {
                let want = (length - buffer.len()) as u64;
                match (&mut reader).take(want).read_buf(&mut buffer).await {
                    Ok(0) | Err(_) => return Ending::Broken,
                    Ok(_) => {}
                }
            }
            let payload = buffer.split_to(length).freeze();
            let message = match decode_host(payload) {
                Ok(message) => message,
                Err(error) => {
                    let _ = self.control.send(&error_frame(
                        None,
                        invalid(format!("a malformed frame: {error}")),
                    ));
                    return Ending::Broken;
                }
            };
            match self.handle(message) {
                Ok(Flow::Continue) => {}
                Ok(Flow::Close) | Err(_) => return Ending::Broken,
            }
        }
    }

    fn send(&self, frame: &GuestFrame) -> Result<Flow, crate::error::Error> {
        self.control.send(frame).map(|()| Flow::Continue)
    }

    fn handle(&mut self, message: HostMessage) -> Result<Flow, crate::error::Error> {
        if self.hello.is_none() {
            return match message {
                HostMessage::Control(HostFrame::Hello(hello)) => self.hello(hello),
                HostMessage::Control(HostFrame::Keepalive(_)) => Ok(Flow::Continue),
                HostMessage::Control(HostFrame::Request(RequestFrame { request_id, .. }))
                | HostMessage::Refused { request_id, .. } => self.send(&error_frame(
                    Some(request_id),
                    conflict("the connection has no hello yet"),
                )),
                HostMessage::SessionInput(input) => self.send(&error_frame(
                    Some(input.request_id),
                    conflict("the connection has no hello yet"),
                )),
                _ => self.send(&error_frame(
                    None,
                    conflict("the connection has no hello yet"),
                )),
            };
        }
        match message {
            HostMessage::Control(HostFrame::Hello(_)) => self.send(&error_frame(
                None,
                conflict("the connection already said hello"),
            )),
            HostMessage::Control(HostFrame::Keepalive(_)) => Ok(Flow::Continue),
            HostMessage::Control(HostFrame::Request(request)) => self.request(request),
            HostMessage::Refused { request_id, error } => {
                self.send(&error_frame(Some(request_id), error))
            }
            HostMessage::Control(HostFrame::ExecutionInput(input)) => {
                let data = match input.data.as_deref().map(decode_base64).transpose() {
                    Ok(data) => data.unwrap_or_default(),
                    Err(error) => return self.send(&error_frame(None, error)),
                };
                self.execution_input(
                    input.execution_id,
                    input.offset.unwrap_or(0),
                    data,
                    input.eof.unwrap_or(false),
                )
            }
            HostMessage::ExecutionInput {
                execution_id,
                offset,
                data,
                eof,
            } => self.execution_input(execution_id, offset, data, eof),
            HostMessage::Control(HostFrame::KillExecution(kill)) => self.kill_execution(kill),
            HostMessage::SessionInput(input) => self.session_input_frame(input),
            HostMessage::FileInput(input) => self.file_input(input),
            HostMessage::FileCredit(credit) => self.file_credit(credit),
        }
    }

    fn hello(&mut self, hello: Hello) -> Result<Flow, crate::error::Error> {
        let shared = &self.context.shared;
        let hello_us = elapsed_us(self.accepted);
        let ack = GuestFrame::HelloAck(HelloAck {
            wire: GuestWireVersion::CURRENT,
            agent: shared.platform.build(),
        });
        let Ok(version) = GuestWireVersion::CURRENT.admit(hello.wire) else {
            self.send(&ack)?;
            self.send(&error_frame(
                None,
                unsupported(format!(
                    "this agent speaks wire {}; the host speaks {}",
                    GuestWireVersion::CURRENT,
                    hello.wire
                )),
            ))?;
            return Ok(Flow::Close);
        };
        let restored = match &hello.restore {
            None => shared.platform.bound_restore_id(),
            Some(seed) => {
                let mut seeds = shared.seeds.lock();
                let taken = seeds
                    .plan(seed, hello.reclaim_min_age_ms)
                    .map_err(|error| invalid(error.to_string()))
                    .and_then(|plan| {
                        shared.platform.take_seed(&plan)?;
                        seeds.commit(&plan);
                        Ok(plan.write_machine_id.is_some())
                    });
                drop(seeds);
                if let Ok(true) = taken {
                    shared.restored();
                }
                if let Err(error) = taken {
                    shared
                        .platform
                        .note(&format!("cannot take the restore seed: {}", error.message));
                    self.send(&ack)?;
                    self.send(&error_frame(None, error))?;
                    return Ok(Flow::Close);
                }
                Some(seed.machine_id.clone())
            }
        };
        // With a seed or without: a boot and a take of stock carry none.
        if let Err(error) = self.take_resting(&hello) {
            shared.platform.note(&format!(
                "cannot take what the hello says of a resting guest: {}",
                error.message
            ));
            self.send(&ack)?;
            self.send(&error_frame(None, error))?;
            return Ok(Flow::Close);
        }
        let evidence = shared.platform.ready_evidence();
        let ready = GuestFrame::Ready(Ready {
            boot: evidence.boot,
            rootfs: evidence.rootfs,
            exchange: Some(ExchangeMarks {
                accepted_uptime_us: Some(self.accepted_uptime_us),
                hello_us,
                ready_us: elapsed_us(self.accepted),
            }),
            restored,
            vm_generation_device: Some(evidence.vm_generation_device),
            hooks: evidence.hooks.or_else(|| Some(shared.hooks.points())),
        });
        self.send(&ack)?;
        self.send(&ready)?;
        self.hello = Some(version);
        self.keepalive.store(true, Ordering::Release);
        Ok(Flow::Continue)
    }

    /// Takes what `hello` says of a resting guest. What it does not name stays as it is: every
    /// connection after a start's says a hello with neither.
    fn take_resting(&self, hello: &Hello) -> Result<(), AgentError> {
        let platform = &self.context.shared.platform;
        if let Some(secs) = hello.trim_free_lists_secs {
            platform.trim_free_lists_every(secs);
        }
        if let Some(when) = hello.idle_reclaim {
            platform.reclaim_idle_caches(when)?;
        }
        Ok(())
    }

    fn request(&mut self, frame: RequestFrame) -> Result<Flow, crate::error::Error> {
        let RequestFrame {
            request_id,
            idempotency_key,
            request,
        } = frame;
        if let Err(error) = check(&request) {
            return self.send(&error_frame(Some(request_id), error));
        }
        let rules = request.rules();
        if rules.class == RequestClass::Reader {
            return self.reader_request(request_id, request);
        }
        if !self.context.request_ids.lock().insert(request_id) {
            return self.send(&error_frame(
                Some(request_id),
                conflict(format!("request {request_id} is already in flight")),
            ));
        }
        let permits = match self.admit(rules.class) {
            Ok(permits) => permits,
            Err(error) => {
                self.context.request_ids.lock().remove(&request_id);
                return self.send(&error_frame(Some(request_id), error));
            }
        };
        let job = Job {
            context: Arc::clone(&self.context),
            request_id,
            key: idempotency_key,
            request,
            rules,
            _permits: permits,
            _activity: self.context.activity.guard(),
        };
        match rules.class {
            RequestClass::Lifecycle | RequestClass::Recovery | RequestClass::WriteBack => {
                run_dedicated(job)
            }
            _ => {
                tokio::spawn(run_job(job));
            }
        }
        Ok(Flow::Continue)
    }

    /// Admits a request of `class`: a slot of this connection and a job of its class.
    fn admit(&self, class: RequestClass) -> Result<Vec<OwnedSemaphorePermit>, AgentError> {
        let admission = &self.context.shared.admission;
        if self.recovery_only && class == RequestClass::Ordinary {
            return Err(exhausted(
                "connections are full; this one takes only lifecycle and control work",
            ));
        }
        let slot = Arc::clone(&self.in_flight)
            .try_acquire_owned()
            .map_err(|_| exhausted("requests in flight on this connection are full"))?;
        let (jobs, what) = match class {
            RequestClass::Control => (&admission.control, "control jobs are full"),
            RequestClass::Lifecycle => (&admission.lifecycle, "lifecycle jobs are full"),
            RequestClass::Recovery => (&admission.recovery, "recovery jobs are full"),
            RequestClass::WriteBack => (&admission.write_back, "write-backs of disks are full"),
            RequestClass::Ordinary | RequestClass::Reader => (&admission.jobs, "jobs are full"),
        };
        let job = Arc::clone(jobs)
            .try_acquire_owned()
            .map_err(|_| exhausted(what))?;
        Ok(vec![slot, job])
    }

    fn reader_request(
        &mut self,
        request_id: u64,
        request: AgentRequest,
    ) -> Result<Flow, crate::error::Error> {
        let shared = &self.context.shared;
        match request {
            AgentRequest::SessionInput(input) => {
                let data = match input.data.as_deref().map(decode_base64).transpose() {
                    Ok(data) => data.unwrap_or_default(),
                    Err(error) => return self.send(&error_frame(Some(request_id), error)),
                };
                self.session_input(
                    request_id,
                    input.session_id,
                    input.offset.unwrap_or(0),
                    data,
                    input.eof.unwrap_or(false),
                )
            }
            AgentRequest::ResizePty(resize) => {
                let session = ProcessRef {
                    kind: ProcessKind::Session,
                    id: resize.session_id,
                };
                let answer = match shared.processes.lock().get(session) {
                    None => Err(not_found(format!("no session {}", resize.session_id))),
                    Some(process) if !process.has_pty() => Err(invalid("the session has no PTY")),
                    Some(process) => process
                        .resize(
                            u16::try_from(resize.request.rows).unwrap_or(u16::MAX),
                            u16::try_from(resize.request.columns).unwrap_or(u16::MAX),
                        )
                        .map_err(|error| internal(format!("cannot resize the PTY: {error}"))),
                };
                match answer {
                    Ok(()) => self.send(&response(request_id, AgentResponse::PtyResized)),
                    Err(error) => self.send(&error_frame(Some(request_id), error)),
                }
            }
            _ => self.send(&error_frame(
                Some(request_id),
                internal("the request is not of the reader's class"),
            )),
        }
    }

    fn session_input_frame(&mut self, input: SessionInput) -> Result<Flow, crate::error::Error> {
        if IdempotencyKey::try_from(input.idempotency_key.clone()).is_err() {
            return self.send(&error_frame(
                Some(input.request_id),
                invalid("an idempotency key is 1 to 128 bytes"),
            ));
        }
        self.session_input(
            input.request_id,
            input.session_id,
            input.offset,
            input.data,
            input.eof,
        )
    }

    fn session_input(
        &mut self,
        request_id: u64,
        session_id: u64,
        offset: u64,
        data: Bytes,
        eof: bool,
    ) -> Result<Flow, crate::error::Error> {
        let shared = &self.context.shared;
        let session = ProcessRef {
            kind: ProcessKind::Session,
            id: session_id,
        };
        let Some(process) = shared.processes.lock().get(session) else {
            return self.send(&error_frame(
                Some(request_id),
                not_found(format!("no session {session_id}")),
            ));
        };
        let answer = match process.offer_input(offset, data, eof, &shared.budgets) {
            InputResult::Taken { .. } => Ok(AgentResponse::SessionInputAccepted),
            InputResult::Short { accepted } => Err(exhausted(format!(
                "the session's input room ended at offset {accepted}"
            ))),
            InputResult::Gap { accepted } => Err(invalid(format!(
                "the input leaves a gap: the session accepted {accepted} bytes"
            ))),
            InputResult::Closed { accepted } => Err(conflict(format!(
                "the session's input ended at offset {accepted}"
            ))),
        };
        match answer {
            Ok(answer) => self.send(&response(request_id, answer)),
            Err(error) => self.send(&error_frame(Some(request_id), error)),
        }
    }

    fn execution_input(
        &mut self,
        execution_id: u64,
        offset: u64,
        data: Bytes,
        eof: bool,
    ) -> Result<Flow, crate::error::Error> {
        let shared = &self.context.shared;
        let execution = ProcessRef {
            kind: ProcessKind::Execution,
            id: execution_id,
        };
        let Some(process) = shared.processes.lock().get(execution) else {
            return self.send(&error_frame(
                None,
                not_found(format!("no execution {execution_id}")),
            ));
        };
        match process.offer_input(offset, data, eof, &shared.budgets) {
            InputResult::Taken { .. } => Ok(Flow::Continue),
            InputResult::Short { accepted }
            | InputResult::Gap { accepted }
            | InputResult::Closed { accepted } => {
                self.send(&GuestFrame::InputRefused(InputRefusedFrame {
                    execution_id,
                    accepted,
                }))
            }
        }
    }

    fn kill_execution(&mut self, kill: KillExecutionFrame) -> Result<Flow, crate::error::Error> {
        let execution = ProcessRef {
            kind: ProcessKind::Execution,
            id: kill.execution_id,
        };
        let process = self.context.shared.processes.lock().get(execution);
        match process {
            Some(process) => {
                self.context.shared.rest.signalled(process.pid);
                process.kill(kill.grace_ms.map(Duration::from_millis));
                Ok(Flow::Continue)
            }
            None => self.send(&error_frame(
                None,
                not_found(format!("no execution {}", kill.execution_id)),
            )),
        }
    }

    fn file_input(&mut self, input: FileInput) -> Result<Flow, crate::error::Error> {
        let upload = self.context.uploads.lock().get(&input.transfer_id).cloned();
        let Some(upload) = upload else {
            return self.send(&failed(
                input.transfer_id,
                not_found(format!(
                    "no upload {} on this connection",
                    input.transfer_id
                )),
            ));
        };
        if !upload.attached_to(self.context.id) {
            self.context.uploads.lock().remove(&input.transfer_id);
            return self.send(&failed(
                input.transfer_id,
                conflict("the upload was taken over by another connection"),
            ));
        }
        match upload.receive(input.offset, input.data, input.eof) {
            InputStep::Queued => Ok(Flow::Continue),
            InputStep::StartJob => {
                start_upload_job(Arc::clone(&self.context.shared), upload);
                Ok(Flow::Continue)
            }
            InputStep::Broken(error) => {
                let shared = &self.context.shared;
                if let Some(sink) = upload.end(&shared.upload_budget) {
                    tokio::task::spawn_blocking(move || sink.abort());
                }
                shared.upload_ended(&upload, UploadEnd::Failed(error.clone()));
                self.context.uploads.lock().remove(&input.transfer_id);
                self.send(&failed(input.transfer_id, error))
            }
        }
    }

    fn file_credit(&mut self, credit: FileCredit) -> Result<Flow, crate::error::Error> {
        if let Some(download) = self.context.downloads.lock().get(&credit.transfer_id) {
            download.grant(credit.up_to);
        }
        Ok(Flow::Continue)
    }
}

fn failed(transfer_id: u64, error: AgentError) -> GuestFrame {
    GuestFrame::TransferFailed(TransferFailedFrame { transfer_id, error })
}

fn decode_base64(text: &str) -> Result<Bytes, AgentError> {
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .map(Bytes::from)
        .map_err(|_| invalid("the bytes are not standard base64"))
}

fn elapsed_us(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_micros()).unwrap_or(u64::MAX)
}

fn start_upload_job<P: GuestPlatform>(shared: Arc<Shared<P>>, upload: Arc<Upload>) {
    tokio::spawn(async move {
        let end = write_job(Arc::clone(&upload), Arc::clone(&shared.upload_budget)).await;
        match end {
            Some(end) => shared.upload_ended(&upload, end),
            None => {
                if upload.starved() {
                    shared.starved_uploads.lock().push(Arc::downgrade(&upload));
                }
                shared.feed_starved();
            }
        }
    });
}

/// Runs a lifecycle or recovery request on a thread of its own.
fn run_dedicated<P: GuestPlatform>(job: Job<P>) {
    let operation = PlatformOperation {
        request: job.request.clone(),
        idempotency_key: job.key.clone(),
    };
    let platform = Arc::clone(&job.context.shared.platform);
    let (done, result) = oneshot::channel();
    let started = std::thread::Builder::new()
        .name("agentrun-lifecycle".to_string())
        .spawn(move || {
            let _ = done.send(platform.operate_blocking(operation));
        });
    tokio::spawn(async move {
        let outcome = match started {
            Ok(_) => match result.await {
                Ok(Ok(answer)) => Ok(Handled::answer(answer)),
                Ok(Err(error)) => Err(error),
                Err(_) => Err(internal("the lifecycle thread stopped")),
            },
            Err(error) => Err(exhausted(format!(
                "cannot start a lifecycle thread: {error}"
            ))),
        };
        respond(&job, outcome).await;
    });
}

async fn run_job<P: GuestPlatform>(job: Job<P>) {
    let outcome = if job.rules.remembered {
        remembered(&job).await
    } else {
        handle(&job).await.map_err(|failure| failure.error)
    };
    respond(&job, outcome).await;
}

async fn respond<P: GuestPlatform>(job: &Job<P>, outcome: Result<Handled, AgentError>) {
    let outbox = &job.context.outbox;
    match outcome {
        Ok(handled) => {
            let frame = response(job.request_id, handled.answer);
            if outbox.send_control(&frame).await.is_err() {
                return;
            }
            match handled.then {
                None => {}
                Some(Then::Attach(process, generation)) => {
                    let guard = job.context.activity.guard();
                    let outbox = outbox.clone();
                    tokio::spawn(async move {
                        forward(process, generation, outbox).await;
                        drop(guard);
                    });
                }
                Some(Then::Download {
                    download,
                    source,
                    digest,
                }) => {
                    let guard = job.context.activity.guard();
                    let context = Arc::clone(&job.context);
                    tokio::spawn(async move {
                        send_download(
                            Arc::clone(&download),
                            source,
                            digest,
                            context.outbox.clone(),
                        )
                        .await;
                        context.downloads.lock().remove(&download.transfer_id);
                        context.shared.open_transfers.fetch_sub(1, Ordering::AcqRel);
                        drop(guard);
                    });
                }
            }
        }
        Err(error) => {
            let _ = outbox
                .send_control(&error_frame(Some(job.request_id), error))
                .await;
        }
    }
}

/// The digest of a request's content: its canonical JSON.
fn digest(request: &AgentRequest) -> Option<[u8; 32]> {
    let bytes = canonical_json(request).ok()?;
    Some(Sha256::digest(&bytes).into())
}

/// Runs a request remembered under its key.
async fn remembered<P: GuestPlatform>(job: &Job<P>) -> Result<Handled, AgentError> {
    let shared = &job.context.shared;
    let digest = digest(&job.request)
        .ok_or_else(|| invalid("the request holds a number that is not an integer"))?;
    let (waiter, heard) = oneshot::channel();
    let claim = shared
        .idempotency
        .lock()
        .claim(&job.key, digest, job.rules.uncertain, move || waiter);
    match claim {
        Claim::Run(ticket) => {
            let result = handle(job).await;
            let outcome = match &result {
                Ok(handled) => Outcome::Answer {
                    bytes: serde_json::to_vec(&handled.answer).map_or(usize::MAX, |b| b.len()),
                    answer: RememberedAnswer {
                        answer: Reply::Answer(handled.answer.clone()),
                        started: handled.started,
                    },
                },
                Err(failure) if failure.indeterminate => Outcome::Indeterminate,
                Err(failure) => Outcome::Unchanged(Reply::Refused(failure.error.clone())),
            };
            if matches!(job.request, AgentRequest::RunHook(_)) && result.is_ok() {
                shared.hooks.answered(job.key.as_str());
            }
            let woken = shared.idempotency.lock().finish(ticket, outcome);
            for (waiter, resolution) in woken {
                let _ = waiter.send(resolution);
            }
            result.map_err(|failure| {
                if failure.indeterminate {
                    indeterminate(failure.error.message)
                } else {
                    failure.error
                }
            })
        }
        Claim::Wait => match heard.await {
            Ok(Resolution::Answer(remembered)) => replay(job, remembered),
            Ok(Resolution::Unchanged(Reply::Refused(error))) => Err(error),
            Ok(Resolution::Unchanged(Reply::Answer(answer))) => Ok(Handled::answer(answer)),
            Ok(Resolution::Indeterminate) => Err(indeterminate(
                "the outcome of the request under this key cannot be known",
            )),
            Err(_) => Err(internal("the request under this key stopped")),
        },
        Claim::Answer(remembered) => replay(job, remembered),
        Claim::Conflict => Err(conflict("the key holds a different request")),
        Claim::Indeterminate => Err(indeterminate(
            "the outcome of the request under this key cannot be known",
        )),
        Claim::Exhausted(what) => Err(exhausted(format!("{what} are full"))),
    }
}

/// Answers a remembered outcome; a remembered start attaches this connection from the first
/// byte, and one whose process was forgotten since is answered alone.
fn replay<P: GuestPlatform>(
    job: &Job<P>,
    remembered: RememberedAnswer<Reply>,
) -> Result<Handled, AgentError> {
    let answer = match remembered.answer {
        Reply::Answer(answer) => answer,
        Reply::Refused(error) => return Err(error),
    };
    let then = remembered.started.and_then(|reference| {
        let process = job.context.shared.processes.lock().get(reference)?;
        let (_, _, _, generation) = process.attach(&[]);
        Some(Then::Attach(process, generation))
    });
    Ok(Handled {
        answer,
        then,
        started: remembered.started,
    })
}

async fn handle<P: GuestPlatform>(job: &Job<P>) -> Result<Handled, Failure> {
    let shared = &job.context.shared;
    match &job.request {
        AgentRequest::Probe => Ok(Handled::answer(AgentResponse::Alive)),
        AgentRequest::Execute(request) => execute(job, request.clone()).await,
        AgentRequest::CreateSession(request) => create_session(job, request.clone()).await,
        AgentRequest::CloseSession(close) => {
            let session = ProcessRef {
                kind: ProcessKind::Session,
                id: close.session_id,
            };
            let process = shared
                .processes
                .lock()
                .get(session)
                .ok_or_else(|| not_found(format!("no session {}", close.session_id)))?;
            let closed = if process.finished().is_some() {
                process.end_left()
            } else {
                let first = !process.killed();
                if first {
                    process.kill(None);
                }
                first
            };
            Ok(Handled::answer(AgentResponse::SessionClosed(
                CloseSessionResponse { closed },
            )))
        }
        AgentRequest::Attach(request) => attach(job, request),
        AgentRequest::OpenTransfer(request) => open_transfer(job, request).await,
        AgentRequest::StatFile(request) => {
            let platform = Arc::clone(&shared.platform);
            let request = request.clone();
            let stat = tokio::task::spawn_blocking(move || platform.stat(&request))
                .await
                .map_err(|_| internal("the stat stopped"))??;
            Ok(Handled::answer(AgentResponse::FileStat(stat)))
        }
        AgentRequest::SessionInput(_) | AgentRequest::ResizePty(_) => {
            Err(internal("the request is of the reader's class").into())
        }
        AgentRequest::SetHooks(request) => {
            check_set(request)?;
            shared.hooks.set(request.clone());
            Ok(Handled::answer(AgentResponse::HooksSet))
        }
        AgentRequest::RunHook(request) => {
            let ran = shared.hooks.run(&shared.platform, *request).await;
            Ok(Handled::answer(AgentResponse::HookRan(ran)))
        }
        request => {
            let operation = PlatformOperation {
                request: request.clone(),
                idempotency_key: job.key.clone(),
            };
            let mut answer = shared.platform.operate(operation).await?;
            if let AgentResponse::Metrics(metrics) = &mut answer {
                if metrics.hooks.is_none() {
                    metrics.hooks = shared.hooks.latest();
                }
                if metrics.supervised.is_empty() {
                    metrics.supervised = shared.supervisor.report();
                }
            }
            Ok(Handled::answer(answer))
        }
    }
}

/// The start of the names that no request may set in a process's environment: the node's own.
pub const RESERVED_ENV_PREFIX: &str = "AGENTRUN_INTERNAL_";

/// What the process of a request finds in its environment over the agent's own: the sandbox's
/// defaults, and what the request names over them.
///
/// The SDK daemon, known by its `name`, takes no defaults: its first message carries the whole
/// map, and a later one takes the place of that. A default it was born with would stay.
pub(crate) fn environment_of<P: GuestPlatform>(
    platform: &P,
    name: Option<&str>,
    env: &Option<BTreeMap<String, String>>,
) -> Result<Vec<(String, String)>, AgentError> {
    let mut entries = if name == Some(ENVD_NAME) {
        BTreeMap::new()
    } else {
        platform.sandbox_environment().into_iter().collect()
    };
    for (name, value) in env.iter().flatten() {
        if name.is_empty() || name.contains(['=', '\0']) {
            return Err(invalid(format!("{name:?} is not an environment name")));
        }
        if name.starts_with(RESERVED_ENV_PREFIX) {
            return Err(invalid(format!("{name} is a name the node keeps")));
        }
        if value.contains('\0') {
            return Err(invalid(format!("the value of {name} holds a zero byte")));
        }
        entries.insert(name.clone(), value.clone());
    }
    Ok(entries.into_iter().collect())
}

async fn execute<P: GuestPlatform>(job: &Job<P>, request: ExecRequest) -> Result<Handled, Failure> {
    let shared = &job.context.shared;
    if request.supervision.is_some()
        && let Some(name) = &request.name
    {
        shared.supervisor.room(name)?;
    }
    let env = environment_of(
        shared.platform.as_ref(),
        request.name.as_deref(),
        &request.env,
    )?;
    let reserved = shared
        .processes
        .lock()
        .reserve(ProcessKind::Execution, request.name.as_deref());
    let reference = match reserved {
        Ok(reference) => reference,
        Err(Refusal::NameRunning(running)) => {
            let process = shared.processes.lock().get(running);
            let then = process.map(|process| {
                let (_, _, _, generation) = process.attach(&[]);
                Then::Attach(process, generation)
            });
            return Ok(Handled {
                answer: AgentResponse::ExecAccepted(ExecAccepted {
                    started: false,
                    execution_id: running.id,
                }),
                then,
                started: Some(running),
            });
        }
        Err(Refusal::Exhausted) => return Err(exhausted("live processes are full").into()),
    };
    let spec = LaunchSpec {
        kind: LaunchKind::Pipes,
        argv: request.argv.clone(),
        env,
        cwd: request.cwd.clone(),
        run_as: request.run_as.clone(),
        confinement: request.confinement.clone(),
        oom_score_adj: request.oom_score_adj,
    };
    shared.rest.starting(request.name.as_deref());
    // The restart of a supervised execution waits for no program that its leader left running.
    let drain = match request.supervision {
        Some(_) => Drain::Bounded,
        None => Drain::Whole,
    };
    let process = launch(shared, reference, request.name.clone(), spec, drain).await?;
    match (&request.name, request.supervision.is_some()) {
        (Some(_), true) => crate::supervise::adopt(shared, request, Arc::clone(&process)),
        (Some(name), false) => shared.supervisor.release(name),
        (None, _) => {}
    }
    let (_, _, _, generation) = process.attach(&[]);
    Ok(Handled {
        answer: AgentResponse::ExecAccepted(ExecAccepted {
            started: true,
            execution_id: reference.id,
        }),
        then: Some(Then::Attach(process, generation)),
        started: Some(reference),
    })
}

async fn create_session<P: GuestPlatform>(
    job: &Job<P>,
    request: CreateSessionRequest,
) -> Result<Handled, Failure> {
    let shared = &job.context.shared;
    let env = environment_of(shared.platform.as_ref(), None, &request.env)?;
    let reference = match shared.processes.lock().reserve(ProcessKind::Session, None) {
        Ok(reference) => reference,
        Err(_) => return Err(exhausted("live processes are full").into()),
    };
    let kind = match request.kind {
        SessionKind::Shell => LaunchKind::Pipes,
        SessionKind::Pty => LaunchKind::Pty {
            rows: request
                .rows
                .and_then(|rows| u16::try_from(rows).ok())
                .unwrap_or(DEFAULT_ROWS),
            columns: request
                .columns
                .and_then(|columns| u16::try_from(columns).ok())
                .unwrap_or(DEFAULT_COLUMNS),
        },
    };
    let spec = LaunchSpec {
        kind,
        argv: request.argv,
        env,
        cwd: request.cwd,
        run_as: request.run_as,
        confinement: request.confinement,
        oom_score_adj: None,
    };
    let process = launch(shared, reference, None, spec, Drain::Bounded).await?;
    let (_, _, _, generation) = process.attach(&[]);
    Ok(Handled {
        answer: AgentResponse::SessionCreated(CreateSessionResponse {
            kind: request.kind,
            session_id: reference.id,
        }),
        then: Some(Then::Attach(process, generation)),
        started: Some(reference),
    })
}

/// Starts a reserved process and its tasks: a reader for each stream, a feeder for its input,
/// and a waiter for its end, which waits for its streams as `drain` says.
pub(crate) async fn launch<P: GuestPlatform>(
    shared: &Arc<Shared<P>>,
    reference: ProcessRef,
    name: Option<String>,
    spec: LaunchSpec,
    drain: Drain,
) -> Result<Arc<Process>, Failure> {
    let spawned = match shared.platform.spawn(spec).await {
        Ok(spawned) => spawned,
        Err(error) => {
            shared.processes.lock().abandon(reference, name.as_deref());
            return Err(Failure {
                error: error.error,
                indeterminate: error.indeterminate,
            });
        }
    };
    let streams: Vec<_> = spawned.outputs.iter().map(|(stream, _)| *stream).collect();
    let pid = spawned.pid;
    let process = Arc::new(Process::new(
        reference,
        name.clone(),
        pid,
        &streams,
        spawned.control,
    ));
    shared
        .processes
        .lock()
        .insert(reference, Arc::clone(&process));
    // A leader with no guest PID is named by no OOM kill of the kernel's log.
    if pid != 0 {
        shared.leaders.lock().insert(pid, Arc::clone(&process));
    }
    for (index, (_, output)) in spawned.outputs.into_iter().enumerate() {
        let reclaimer = Arc::clone(shared);
        let task = tokio::spawn(pump(
            Arc::clone(&process),
            index,
            output,
            Arc::clone(&shared.budgets),
            move |need| reclaimer.reclaim_output(need),
        ));
        process.add_task(task);
    }
    if let Some(input) = spawned.input {
        let task = tokio::spawn(feed(
            Arc::clone(&process),
            input,
            Arc::clone(&shared.budgets),
        ));
        process.add_task(task);
    }
    let waiter_shared = Arc::clone(shared);
    let waited = Arc::clone(&process);
    tokio::spawn(async move {
        let budgets = Arc::clone(&waiter_shared.budgets);
        wait_exit(Arc::clone(&waited), budgets, drain).await;
        {
            let mut leaders = waiter_shared.leaders.lock();
            if leaders
                .get(&pid)
                .is_some_and(|leader| Arc::ptr_eq(leader, &waited))
            {
                leaders.remove(&pid);
            }
        }
        let evicted = waiter_shared
            .processes
            .lock()
            .exited(reference, name.as_deref());
        for record in evicted {
            record.release_output(&waiter_shared.budgets);
        }
    });
    Ok(process)
}

fn attach<P: GuestPlatform>(job: &Job<P>, request: &AttachRequest) -> Result<Handled, Failure> {
    let kind = match request.kind {
        WireProcessKind::Execution => ProcessKind::Execution,
        WireProcessKind::Session => ProcessKind::Session,
    };
    let reference = ProcessRef {
        kind,
        id: request.id,
    };
    let process = job
        .context
        .shared
        .processes
        .lock()
        .get(reference)
        .ok_or_else(|| not_found(format!("no process {} of that kind", request.id)))?;
    let (output, input_offset, exit_code, generation) =
        process.attach(request.output.as_deref().unwrap_or_default());
    Ok(Handled {
        answer: AgentResponse::Attached(AttachResponse {
            kind: request.kind,
            id: request.id,
            output,
            input_offset,
            exit_code,
        }),
        then: Some(Then::Attach(process, generation)),
        started: None,
    })
}

/// Makes room for one more transfer: at the cap, the upload without a connection longest is
/// reclaimed.
fn room_for_transfer<P: GuestPlatform>(shared: &Shared<P>) -> Result<(), AgentError> {
    if shared.open_transfers.load(Ordering::Acquire) < shared.bounds.open_transfers {
        return Ok(());
    }
    let reclaimed = {
        let mut ledger = shared.uploads.lock();
        let key = ledger.longest_detached().map(str::to_string);
        key.and_then(|key| ledger.remove(&key))
    };
    match reclaimed {
        Some(upload) => {
            if let Some(sink) = upload.end(&shared.upload_budget) {
                tokio::task::spawn_blocking(move || sink.abort());
            }
            shared.open_transfers.fetch_sub(1, Ordering::AcqRel);
            Ok(())
        }
        None => Err(exhausted("open transfers are full")),
    }
}

async fn open_transfer<P: GuestPlatform>(
    job: &Job<P>,
    request: &OpenTransferRequest,
) -> Result<Handled, Failure> {
    let context = &job.context;
    let shared = &context.shared;
    let digest = request.digest == Some(TransferDigest::Sha256);
    match request.direction {
        TransferDirection::Upload(upload) => {
            if let Some(handled) = take_over_upload(job)? {
                return Ok(handled);
            }
            room_for_transfer(shared)?;
            let transfer_id = shared.next_transfer.fetch_add(1, Ordering::AcqRel);
            let open = UploadOpen {
                path: request.path.clone(),
                commit: upload.commit,
                create: upload.create.unwrap_or(true),
                truncate: upload.truncate.unwrap_or(true),
                mode: upload.mode,
                transfer_id,
            };
            let platform = Arc::clone(&shared.platform);
            let sink = tokio::task::spawn_blocking(move || platform.open_upload(&open))
                .await
                .map_err(|_| internal("the open stopped"))??;
            let upload = Arc::new(Upload::new(
                transfer_id,
                job.key.as_str(),
                sink,
                shared.bounds.upload_window,
                digest,
            ));
            {
                let mut ledger = shared.uploads.lock();
                if !matches!(ledger.lookup(job.key.as_str()), UploadLookup::Absent) {
                    drop(ledger);
                    if let Some(sink) = upload.end(&shared.upload_budget) {
                        tokio::task::spawn_blocking(move || sink.abort());
                    }
                    return take_over_upload(job)?
                        .ok_or_else(|| conflict("the upload under this key changed").into());
                }
                ledger.insert(job.key.as_str(), Arc::clone(&upload));
            }
            shared.open_transfers.fetch_add(1, Ordering::AcqRel);
            let (offset, credit) =
                upload.attach(context.id, context.outbox.clone(), &shared.upload_budget);
            if upload.starved() {
                shared.starved_uploads.lock().push(Arc::downgrade(&upload));
            }
            context
                .uploads
                .lock()
                .insert(transfer_id, Arc::clone(&upload));
            Ok(Handled::answer(AgentResponse::UploadOpened(UploadOpened {
                transfer_id,
                offset,
                credit,
            })))
        }
        TransferDirection::Download(download) => {
            room_for_transfer(shared)?;
            let platform = Arc::clone(&shared.platform);
            let path = request.path.clone();
            let (source, size) = tokio::task::spawn_blocking(move || platform.open_download(&path))
                .await
                .map_err(|_| internal("the open stopped"))??;
            let offset = download.offset.unwrap_or(0);
            let end = match download.length {
                Some(length) => offset.saturating_add(length),
                None if size > 0 => size,
                None => u64::MAX,
            };
            let transfer_id = shared.next_transfer.fetch_add(1, Ordering::AcqRel);
            let download = Arc::new(Download::new(transfer_id, offset, end, download.window));
            shared.open_transfers.fetch_add(1, Ordering::AcqRel);
            context
                .downloads
                .lock()
                .insert(transfer_id, Arc::clone(&download));
            Ok(Handled {
                answer: AgentResponse::DownloadOpened(DownloadOpened {
                    transfer_id,
                    offset,
                    size,
                }),
                then: Some(Then::Download {
                    download,
                    source,
                    digest,
                }),
                started: None,
            })
        }
    }
}

/// An open with the key of an upload that has not ended takes it over; one with the key of an
/// upload that ended answers its result.
fn take_over_upload<P: GuestPlatform>(job: &Job<P>) -> Result<Option<Handled>, Failure> {
    let context = &job.context;
    let shared = &context.shared;
    let found = {
        let ledger = shared.uploads.lock();
        match ledger.lookup(job.key.as_str()) {
            UploadLookup::Open(upload) => Some(Ok(Arc::clone(upload))),
            UploadLookup::Completed(result) => Some(Err(result.clone())),
            UploadLookup::Absent => None,
        }
    };
    match found {
        None => Ok(None),
        Some(Err(result)) => Ok(Some(Handled::answer(AgentResponse::UploadCompleted(
            result,
        )))),
        Some(Ok(upload)) => {
            shared.uploads.lock().attached(job.key.as_str());
            let (offset, credit) =
                upload.attach(context.id, context.outbox.clone(), &shared.upload_budget);
            context
                .uploads
                .lock()
                .insert(upload.transfer_id, Arc::clone(&upload));
            Ok(Some(Handled::answer(AgentResponse::UploadOpened(
                UploadOpened {
                    transfer_id: upload.transfer_id,
                    offset,
                    credit,
                },
            ))))
        }
    }
}
