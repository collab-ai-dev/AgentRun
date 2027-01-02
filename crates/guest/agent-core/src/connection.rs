//! One connection: the reader, the handshake, admission and dispatch by request class.
//!
//! The reader reads frames in order and never waits on work: it answers the handshake itself
//! (taking a restore seed is the one piece of work it does), applies the reader class (input,
//! kills, resizes, file bytes and credit) in frame order, and admits every other request into its
//! class's jobs or refuses it at once. An admitted request runs to its end whatever happens to
//! its connection. It holds its class's place while it works, and none while it waits for the peer
//! to read its answer or for another request of its key.
//!
//! A peer that ends its side still gets its answers, its attached processes and its downloads. It
//! can grant no more, so what it asked for comes as fast as it reads.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use agentrun_agent_state::{
    Claim, ClaimTicket, Outcome, ProcessKind, ProcessRef, Refusal, RememberedAnswer, Resolution,
    UploadLedger, UploadLookup,
};
use agentrun_guest_wire::agent::v1::output_credit::Process as Credited;
use agentrun_guest_wire::agent::v1::{FileCredit, FileInput, OutputCredit, SessionInput};
use agentrun_guest_wire::boot::ENVD_NAME;
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, AttachRequest, AttachResponse, CloseSessionResponse,
    CreateSessionRequest, CreateSessionResponse, DownloadOpened, EndTransferFrame, ErrorFrame,
    ExchangeMarks, ExecAccepted, ExecRequest, FileWatchResponse, GuestFrame, Hello, HelloAck,
    HostFrame, InputRefusedFrame, KillExecutionFrame, OpenTransferRequest,
    ProcessKind as WireProcessKind, Ready, RequestFrame, Response, RestartApplicationRequest,
    RunHookRequest, SessionKind, TransferDigest, TransferDirection, TransferFailedFrame,
    TransferResult, UploadOpened,
};
use agentrun_guest_wire::requests::{OperationRules, RequestClass};
use agentrun_guest_wire::{
    AgentError, FrameBuffer, GuestWireVersion, IdempotencyKey, canonical_json,
};
use bytes::Bytes;
use parking_lot::{Mutex, MutexGuard};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, oneshot, watch};
use tokio::time::{Instant, sleep_until};

use crate::agent::{ConnectionSlot, Reply, Shared};
use crate::error::{conflict, exhausted, indeterminate, internal, invalid, not_found, unsupported};
use crate::frames::{HostMessage, decode_host, encode_guest, stream_of};
use crate::hooks::check_set;
use crate::operations::check;
use crate::platform::{
    GuestPlatform, LaunchKind, LaunchSpec, PlatformOperation, UploadOpen, WholeTree,
};
use crate::process::{
    Attach, Attached, Drain, Found, InputResult, Process, feed, forward, pump, tell_exit, wait_exit,
};
use crate::transfer::{
    self, Download, InputStep, OpenSink, OpenSource, TransferEnd, end_frame, send_download,
    write_job,
};
use crate::watch::OpenWatch;
use crate::writer::{self, AnswerData, ControlLane, Credit, Ending, LaneSizes, Outbox};

/// A PTY's size when the request names none.
const DEFAULT_ROWS: u16 = 24;
const DEFAULT_COLUMNS: u16 = 80;

/// The reader's buffer: what it reads at once of small frames.
const READ_BLOCK: usize = 16 * 1024;

/// How long a connection may take to say hello.
const HELLO_WITHIN: Duration = Duration::from_secs(10);

/// The executions whose ended input a connection remembers it was told of.
const TOLD_MOST: usize = 1024;

/// An upload of a connection.
type Upload = transfer::Upload<ActivityGuard>;

/// What the reader does after a frame.
enum Flow {
    Continue,
    Close,
}

/// Work still running for a connection: its jobs and the forwards of its attachments.
#[derive(Clone, Debug, Default)]
struct Activity {
    inner: Arc<(AtomicUsize, Notify)>,
}

/// Holds a connection whose peer ended its side open for work that still answers it.
#[derive(Debug)]
pub(crate) struct ActivityGuard(Activity);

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
    transfers: Mutex<Transfers>,
    request_ids: Mutex<HashSet<u64>>,
    activity: Activity,
}

/// The transfers of a connection, by their IDs.
#[derive(Default)]
struct Transfers {
    /// Uploads, for as long as they are open.
    uploads: HashMap<u64, Weak<Upload>>,
    downloads: HashMap<u64, Arc<Download>>,
    /// The peer ended its side: it sends no byte and grants none.
    ended: bool,
}

impl<P> Context<P> {
    /// Files `upload` among this connection's; where the peer ended its side meanwhile, one that
    /// waits for bytes is let go at once.
    fn hold_upload(&self, upload: &Arc<Upload>) {
        let ended = {
            let mut transfers = self.transfers.lock();
            let open = &mut transfers.uploads;
            open.retain(|_, upload| upload.strong_count() > 0);
            open.insert(upload.transfer_id, Arc::downgrade(upload));
            transfers.ended
        };
        if ended {
            self.let_go(upload, true);
        }
    }

    /// Detaches `upload`, for another connection to go on with; with `unfinished`, only one whose
    /// last byte did not come.
    fn let_go(&self, upload: &Upload, unfinished: bool) {
        let mut ledger = self.shared.uploads.lock();
        if upload.detach(self.id, unfinished) {
            ledger.detached(&upload.key, upload.transfer_id);
        }
    }

    fn uploads(&self) -> Vec<Arc<Upload>> {
        let transfers = self.transfers.lock();
        (transfers.uploads.values())
            .filter_map(Weak::upgrade)
            .collect()
    }

    /// The peer ended its side. It can send no more bytes, so uploads that wait for some are for
    /// others to go on with; and it can grant no more, so all that it asked for goes to it.
    fn reader_ended(&self) {
        let downloads: Vec<_> = {
            let mut transfers = self.transfers.lock();
            transfers.ended = true;
            transfers.downloads.values().cloned().collect()
        };
        for upload in self.uploads() {
            self.let_go(&upload, true);
        }
        for download in downloads {
            download.grant(u64::MAX);
        }
        let processes: Vec<_> = {
            let table = self.shared.processes.lock();
            table
                .records()
                .map(|(_, process)| process.clone())
                .collect()
        };
        for process in processes {
            process.grant_all(self.id);
        }
    }

    /// Attaches this connection to `process`.
    fn attach(
        &self,
        process: &Arc<Process>,
        held: &[agentrun_guest_wire::operations::StreamOffset],
        window: Option<u64>,
    ) -> Found {
        let found = process.attach(Attach {
            connection: self.id,
            outbox: &self.outbox,
            held,
            window,
        });
        if self.transfers.lock().ended {
            process.grant_all(self.id);
        }
        found
    }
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
    /// The attached process's output, from the attachment's offsets, and its exit.
    Attach(Attached),
    /// The process's exit alone.
    Exit(Arc<Process>),
    /// A download's bytes.
    Download {
        download: Arc<Download>,
        source: OpenSource,
        digest: bool,
    },
    /// What changes under a file watch.
    Watch(OpenWatch),
}

/// A request's answer, what follows it, and the process it started.
struct Handled {
    answer: AgentResponse,
    then: Option<Then>,
    /// The credit whose first value the answer carries.
    credit: Option<Arc<Credit>>,
    started: Option<ProcessRef>,
}

impl Handled {
    fn answer(answer: AgentResponse) -> Handled {
        Handled {
            answer,
            then: None,
            credit: None,
            started: None,
        }
    }

    /// `answer`, and then what `found` attached.
    fn attached(answer: AgentResponse, found: Attached, started: Option<ProcessRef>) -> Handled {
        Handled {
            answer,
            credit: Some(Arc::clone(&found.input)),
            then: Some(Then::Attach(found)),
            started,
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
    /// The place in its class, while it works.
    place: Mutex<Option<OwnedSemaphorePermit>>,
    /// Whether an answer was queued.
    answered: AtomicBool,
    _slot: OwnedSemaphorePermit,
    _activity: ActivityGuard,
}

impl<P> Job<P> {
    /// The work is over, or waits for others: its place in its class is free.
    fn give_place(&self) {
        drop(self.place.lock().take());
    }
}

impl<P> Drop for Job<P> {
    /// A job that stopped without an answer, for a defect, says so: its caller would wait.
    fn drop(&mut self) {
        self.context.request_ids.lock().remove(&self.request_id);
        if !self.answered.load(Ordering::Acquire)
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            let outbox = self.context.outbox.clone();
            let frame = error_frame(Some(self.request_id), internal("the request stopped"));
            runtime.spawn(async move {
                let _ = outbox.send_control(&frame).await;
            });
        }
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
    let how = watch::Sender::new(Ending::Open);
    let sizes = LaneSizes {
        control_frames: bounds.reader_control_frames,
        data_slots: bounds.data_lane_slots,
        data_bytes: bounds.connection_queue_bytes,
        file_slots: bounds.file_lane_slots,
        file_bytes: bounds.download_queue_bytes,
    };
    let (control, outbox, parts) = writer::lanes(sizes, how.subscribe());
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
        transfers: Mutex::new(Transfers::default()),
        request_ids: Mutex::new(HashSet::new()),
        activity: Activity::default(),
    });
    let said_hello = Arc::clone(&keepalive);
    let silent = async move {
        sleep_until(accepted + HELLO_WITHIN).await;
        if said_hello.load(Ordering::Acquire) {
            std::future::pending::<()>().await;
        }
    };
    let mut connection = Connection {
        context: Arc::clone(&context),
        control,
        keepalive,
        hello: None,
        accepted,
        accepted_uptime_us,
        in_flight: Arc::new(Semaphore::new(bounds.in_flight_per_connection)),
        slot,
        told: HashSet::new(),
    };
    let ending = tokio::select! {
        ending = connection.read(reader) => ending,
        // Nobody of the captured run is at the other end any more: what is queued goes nowhere.
        _ = runs.changed() => {
            writer_task.abort();
            Ending::Broken
        }
        () = silent => Ending::Broken,
    };
    how.send_replace(ending);
    context.reader_ended();
    if ending == Ending::HalfClosed {
        // A peer that ended only its side still hears its answers and its attached output.
        tokio::select! {
            () = context.activity.idle() => {}
            _ = &mut writer_task => {}
            _ = runs.changed() => writer_task.abort(),
        }
    }
    for upload in context.uploads() {
        context.let_go(&upload, false);
    }
    let Connection { control, slot, .. } = connection;
    drop(control);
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
    slot: ConnectionSlot,
    /// The executions whose input the peer was told is read no more.
    told: HashSet<u64>,
}

impl<P: GuestPlatform> Connection<P> {
    async fn read<R: AsyncRead + Unpin>(&mut self, mut reader: R) -> Ending {
        let mut buffer = FrameBuffer::new(READ_BLOCK);
        loop {
            let payload = match buffer.next_frame() {
                Ok(Some(payload)) => payload,
                Ok(None) => match reader.read_buf(buffer.space()).await {
                    Ok(0) if buffer.is_empty() => return Ending::HalfClosed,
                    Ok(0) | Err(_) => return Ending::Broken,
                    Ok(_) => continue,
                },
                Err(_) => {
                    let _ = self.control.send(&error_frame(
                        None,
                        invalid("a frame's length is 1 byte to 1 MiB"),
                    ));
                    return Ending::Broken;
                }
            };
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
            if self.control.room().await.is_err() {
                return Ending::Broken;
            }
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
            HostMessage::ExecutionInput {
                execution_id,
                offset,
                data,
                eof,
            } => self.execution_input(execution_id, offset, data, eof),
            HostMessage::Control(HostFrame::KillExecution(kill)) => self.kill_execution(kill),
            HostMessage::Control(HostFrame::EndTransfer(end)) => {
                self.end_transfer(end);
                Ok(Flow::Continue)
            }
            HostMessage::SessionInput(input) => self.session_input_frame(input),
            HostMessage::FileInput(input) => self.file_input(input),
            HostMessage::FileCredit(credit) => {
                self.file_credit(credit);
                Ok(Flow::Continue)
            }
            HostMessage::OutputCredit(credit) => {
                self.output_credit(credit);
                Ok(Flow::Continue)
            }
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
        let (slot, place) = match self.admit(rules.class) {
            Ok(admitted) => admitted,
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
            place: Mutex::new(Some(place)),
            answered: AtomicBool::new(false),
            _slot: slot,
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

    /// Admits a request of `class`: a slot of this connection and a place in its class.
    fn admit(
        &mut self,
        class: RequestClass,
    ) -> Result<(OwnedSemaphorePermit, OwnedSemaphorePermit), AgentError> {
        let admission = &self.context.shared.admission;
        if class == RequestClass::Ordinary && !self.slot.takes_ordinary() {
            return Err(exhausted(
                "connections are full; this one takes only lifecycle and control work",
            ));
        }
        let slot = Arc::clone(&self.in_flight)
            .try_acquire_owned()
            .map_err(|_| exhausted("requests in flight on this connection are full"))?;
        let (jobs, what) = match class {
            RequestClass::Control => (&admission.control, "control jobs are full"),
            RequestClass::Hook => (&admission.hooks, "hooks are full"),
            RequestClass::Lifecycle => (&admission.lifecycle, "lifecycle jobs are full"),
            RequestClass::Recovery => (&admission.recovery, "recovery jobs are full"),
            RequestClass::WriteBack => (&admission.write_back, "write-backs of disks are full"),
            RequestClass::Ordinary | RequestClass::Reader => (&admission.jobs, "jobs are full"),
        };
        let place = Arc::clone(jobs)
            .try_acquire_owned()
            .map_err(|_| exhausted(what))?;
        Ok((slot, place))
    }

    fn reader_request(
        &mut self,
        request_id: u64,
        request: AgentRequest,
    ) -> Result<Flow, crate::error::Error> {
        let shared = &self.context.shared;
        match request {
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
        let answer = match process.offer_input(offset, data, eof) {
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
            return self.input_refused(execution_id, 0, true);
        };
        match process.offer_input(offset, data, eof) {
            InputResult::Taken { .. } => Ok(Flow::Continue),
            InputResult::Short { accepted } | InputResult::Gap { accepted } => {
                self.input_refused(execution_id, accepted, false)
            }
            InputResult::Closed { accepted } => self.input_refused(execution_id, accepted, true),
        }
    }

    /// Answers an execution's input that was not taken: once for each execution whose input
    /// `ended`, whatever the peer had sent before it heard.
    fn input_refused(
        &mut self,
        execution_id: u64,
        accepted: u64,
        ended: bool,
    ) -> Result<Flow, crate::error::Error> {
        if ended {
            if self.told.len() >= TOLD_MOST {
                self.told.clear();
            }
            if !self.told.insert(execution_id) {
                return Ok(Flow::Continue);
            }
        }
        self.send(&GuestFrame::InputRefused(InputRefusedFrame {
            execution_id,
            accepted,
            ended: ended.then_some(true),
        }))
    }

    fn kill_execution(&mut self, kill: KillExecutionFrame) -> Result<Flow, crate::error::Error> {
        let execution = ProcessRef {
            kind: ProcessKind::Execution,
            id: kill.execution_id,
        };
        let process = self.context.shared.processes.lock().get(execution);
        // One that is gone needs no kill, and its exit was told.
        if let Some(process) = process {
            self.context.shared.rest.signalled(process.pid);
            process.kill(kill.grace_ms.map(Duration::from_millis));
        }
        Ok(Flow::Continue)
    }

    /// The peer takes a stream of a process that it attached to as far as the credit says.
    fn output_credit(&self, credit: OutputCredit) {
        let (kind, id) = match credit.process {
            Some(Credited::ExecutionId(id)) => (ProcessKind::Execution, id),
            Some(Credited::SessionId(id)) => (ProcessKind::Session, id),
            None => return,
        };
        let process = (self.context.shared.processes.lock()).get(ProcessRef { kind, id });
        if let Some(process) = process
            && let Some(stream) = stream_of(credit.stream)
        {
            process.grant_output(self.context.id, stream, credit.up_to);
        }
    }

    fn file_input(&mut self, input: FileInput) -> Result<Flow, crate::error::Error> {
        let transfer_id = input.transfer_id;
        let shared = &self.context.shared;
        let open =
            (self.context.transfers.lock().uploads.get(&transfer_id)).and_then(Weak::upgrade);
        let Some(upload) = open else {
            // Of one that ended or went to another connection this one heard.
            if transfer_id < shared.next_transfer.load(Ordering::Acquire) {
                return Ok(Flow::Continue);
            }
            let none = not_found(format!("no upload {transfer_id} on this connection"));
            return self.send(&failed(transfer_id, none));
        };
        let context = &self.context;
        let hold = || context.activity.guard();
        match upload.receive(context.id, input.offset, input.data, input.eof, hold) {
            InputStep::Queued => Ok(Flow::Continue),
            InputStep::StartJob => {
                start_upload_job(Arc::clone(shared), upload);
                Ok(Flow::Continue)
            }
            InputStep::Gone => {
                context.transfers.lock().uploads.remove(&transfer_id);
                Ok(Flow::Continue)
            }
            InputStep::Broken(error) => {
                drop(shared.end_upload(&upload, None));
                self.send(&failed(transfer_id, error))
            }
        }
    }

    fn file_credit(&self, credit: FileCredit) {
        if let Some(download) = (self.context.transfers.lock().downloads).get(&credit.transfer_id) {
            download.grant(credit.up_to);
        }
    }

    /// The peer gives a transfer of this connection up.
    fn end_transfer(&self, end: EndTransferFrame) {
        let (upload, download) = {
            let mut transfers = self.context.transfers.lock();
            let upload = transfers.uploads.remove(&end.transfer_id);
            (
                upload.and_then(|upload| upload.upgrade()),
                transfers.downloads.remove(&end.transfer_id),
            )
        };
        if let Some(upload) = upload
            && upload.held_by(self.context.id)
        {
            drop(self.context.shared.end_upload(&upload, None));
        }
        if let Some(download) = download {
            download.stop();
        }
    }
}

fn failed(transfer_id: u64, error: AgentError) -> GuestFrame {
    GuestFrame::TransferFailed(TransferFailedFrame { transfer_id, error })
}

fn elapsed_us(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_micros()).unwrap_or(u64::MAX)
}

fn start_upload_job<P: GuestPlatform>(shared: Arc<Shared<P>>, upload: Arc<Upload>) {
    tokio::spawn(async move {
        let Some(end) = write_job(Arc::clone(&upload)).await else {
            return;
        };
        let result = match &end {
            TransferEnd::Done(result) => Some(result.clone()),
            TransferEnd::Failed(_) => None,
        };
        // Told after it is remembered: an open of its key after this finds the result.
        if let Some(client) = shared.end_upload(&upload, result) {
            let frame = end_frame(upload.transfer_id, end);
            let _ = client.outbox.send_control(&frame).await;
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
    job.give_place();
    let context = &job.context;
    let refusal = |error| error_frame(Some(job.request_id), error);
    let (frame, credit, then) = match outcome {
        Ok(handled) => {
            let frame = response(job.request_id, handled.answer);
            (frame, handled.credit, handled.then)
        }
        Err(error) => (refusal(error), None, None),
    };
    let (encoded, credit, then) = match encode_guest(&frame) {
        Ok(encoded) => (Ok(encoded), credit, then),
        Err(error) => {
            let error = internal(format!("the answer fits no frame: {error}"));
            (encode_guest(&refusal(error)), None, None)
        }
    };
    let Ok(encoded) = encoded else {
        return;
    };
    job.answered.store(true, Ordering::Release);
    if (context.outbox.send_answer(encoded, credit).await).is_err() {
        return;
    }
    let guard = context.activity.guard();
    let outbox = context.outbox.clone();
    match then {
        None => {}
        Some(Then::Attach(attached)) => {
            let connection = context.id;
            tokio::spawn(async move {
                forward(attached, connection, outbox).await;
                drop(guard);
            });
        }
        Some(Then::Exit(process)) => {
            tokio::spawn(async move {
                tell_exit(process, outbox).await;
                drop(guard);
            });
        }
        Some(Then::Download {
            download,
            source,
            digest,
        }) => {
            let context = Arc::clone(context);
            tokio::spawn(async move {
                send_download(Arc::clone(&download), source, digest, outbox).await;
                let mut transfers = context.transfers.lock();
                transfers.downloads.remove(&download.transfer_id);
                drop(transfers);
                drop(guard);
            });
        }
        Some(Then::Watch(watch)) => {
            // It keeps no connection open whose peer ended its side: it has no end of its own.
            drop(guard);
            let platform = Arc::clone(&context.shared.platform);
            tokio::spawn(async move {
                if let Err(error) = crate::watch::tell(watch, outbox).await {
                    platform.note(&format!("a file watch ended: {error}"));
                }
            });
        }
    }
}

/// The digest of a request's content: its canonical JSON. How long the caller waits is of the call
/// and not of the work: the same work asked again with less time left is the same request.
fn digest(request: &AgentRequest) -> Option<[u8; 32]> {
    let bytes = match request {
        AgentRequest::RunHook(run) => canonical_json(&AgentRequest::RunHook(RunHookRequest {
            wait_ms: 0,
            ..*run
        })),
        AgentRequest::RestartApplication(restart) => canonical_json(
            &AgentRequest::RestartApplication(RestartApplicationRequest {
                wait_ms: 0,
                ..restart.clone()
            }),
        ),
        request => canonical_json(request),
    }
    .ok()?;
    Some(Sha256::digest(&bytes).into())
}

/// A claim on a key, which ends with this whatever becomes of the request: one that stopped for a
/// defect would keep its key for good, and those that wait for it with it.
struct Claimed<'a, P> {
    shared: &'a Shared<P>,
    ticket: Option<ClaimTicket>,
    uncertain: bool,
}

impl<P> Claimed<'_, P> {
    fn settle(mut self, outcome: Outcome<Reply>) {
        if let Some(ticket) = self.ticket.take() {
            self.shared.settle(ticket, outcome);
        }
    }
}

impl<P> Drop for Claimed<'_, P> {
    fn drop(&mut self) {
        let Some(ticket) = self.ticket.take() else {
            return;
        };
        let outcome = match self.uncertain {
            true => Outcome::Indeterminate,
            false => Outcome::Unchanged(Reply::Refused(internal("the request stopped"))),
        };
        self.shared.settle(ticket, outcome);
    }
}

/// The refusal of a request whose key's outcome cannot be known.
fn unknown_outcome() -> AgentError {
    indeterminate("the outcome of the request under this key cannot be known")
}

/// Runs a request remembered under its key.
async fn remembered<P: GuestPlatform>(job: &Job<P>) -> Result<Handled, AgentError> {
    let shared = &job.context.shared;
    let digest = digest(&job.request)
        .ok_or_else(|| invalid("the request holds a number that is not an integer"))?;
    let uncertain = job.rules.uncertain;
    let of_restore;
    let key = match &job.request {
        AgentRequest::RunHook(_) => {
            of_restore = shared.hooks.key_of(&job.key)?;
            &of_restore
        }
        _ => &job.key,
    };
    let (waiter, mut heard) = oneshot::channel();
    let claim = shared
        .idempotency
        .lock()
        .claim(key, digest, uncertain, move || waiter);
    match claim {
        Claim::Run(ticket) => {
            let claimed = Claimed {
                shared: shared.as_ref(),
                ticket: Some(ticket),
                uncertain,
            };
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
            claimed.settle(outcome);
            result.map_err(|failure| {
                if failure.indeterminate {
                    indeterminate(failure.error.message)
                } else {
                    failure.error
                }
            })
        }
        Claim::Wait => {
            job.give_place();
            let resolution = tokio::select! {
                resolution = &mut heard => resolution,
                () = job.context.outbox.closed() => {
                    heard.close();
                    let mut table = shared.idempotency.lock();
                    table.drop_waiters(key, |waiter| waiter.is_closed());
                    return Err(internal("the connection ended"));
                }
            };
            match resolution {
                Ok(Resolution::Answer(remembered)) => replay(job, remembered),
                Ok(Resolution::Unchanged(Reply::Refused(error))) => Err(error),
                Ok(Resolution::Unchanged(Reply::Answer(answer))) => Ok(Handled::answer(answer)),
                Ok(Resolution::Indeterminate) => Err(unknown_outcome()),
                Err(_) => Err(internal("the request under this key stopped")),
            }
        }
        Claim::Answer(remembered) => replay(job, remembered),
        Claim::Conflict => Err(conflict("the key holds a different request")),
        Claim::Indeterminate => Err(unknown_outcome()),
        Claim::Exhausted { what, retryable } => Err(AgentError {
            retryable,
            ..exhausted(format!("{what} are full"))
        }),
    }
}

/// How far each stream of the process that `request` starts may go past what its client granted.
fn window_of(request: &AgentRequest) -> Option<u64> {
    match request {
        AgentRequest::Execute(request) => request.output_window,
        AgentRequest::CreateSession(request) => request.output_window,
        AgentRequest::Attach(request) => request.output_window,
        _ => None,
    }
}

/// Answers a remembered outcome. A remembered start attaches this connection from the first byte
/// kept; one whose process the agent forgot since has nothing to follow, and says so.
fn replay<P: GuestPlatform>(
    job: &Job<P>,
    remembered: RememberedAnswer<Reply>,
) -> Result<Handled, AgentError> {
    let mut answer = match remembered.answer {
        Reply::Answer(answer) => answer,
        Reply::Refused(error) => return Err(error),
    };
    let Some(reference) = remembered.started else {
        return Ok(Handled::answer(answer));
    };
    let process = (job.context.shared.processes.lock().get(reference))
        .ok_or_else(|| not_found("the process that this request started is forgotten"))?;
    let found = job.context.attach(&process, &[], window_of(&job.request));
    match &mut answer {
        AgentResponse::ExecAccepted(accepted) => accepted.input_credit = Some(found.input_credit),
        AgentResponse::SessionCreated(created) => created.input_credit = Some(found.input_credit),
        _ => {}
    }
    Ok(Handled::attached(answer, found.attached, Some(reference)))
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
        AgentRequest::WatchFiles(request) => {
            let place = (Arc::clone(&shared.watches).try_acquire_owned())
                .map_err(|_| exhausted("file watches are full"))?;
            let platform = Arc::clone(&shared.platform);
            let request = request.clone();
            let watcher = tokio::task::spawn_blocking(move || platform.watch_files(&request))
                .await
                .map_err(|_| internal("the start of the watch stopped"))??;
            let watch_id = shared.next_watch.fetch_add(1, Ordering::AcqRel);
            let answer = AgentResponse::FileWatchStarted(FileWatchResponse { watch_id });
            Ok(Handled {
                then: Some(Then::Watch(OpenWatch {
                    watch_id,
                    watcher,
                    place,
                })),
                ..Handled::answer(answer)
            })
        }
        AgentRequest::ResizePty(_) => Err(internal("the request is of the reader's class").into()),
        AgentRequest::SetHooks(request) => {
            check_set(request)?;
            shared.hooks.set(request.clone());
            Ok(Handled::answer(AgentResponse::HooksSet))
        }
        AgentRequest::RunHook(request) => {
            let ran = crate::hooks::run(shared, *request).await;
            Ok(Handled::answer(AgentResponse::HookRan(ran)))
        }
        request => {
            let operation = PlatformOperation {
                request: request.clone(),
                idempotency_key: job.key.clone(),
            };
            let mut answer = match &operation.request {
                AgentRequest::DiffWorkspace(_) => {
                    let data = AnswerData::new(job.context.outbox.clone(), job.request_id);
                    shared.platform.operate_streaming(operation, data).await?
                }
                _ => shared.platform.operate(operation).await?,
            };
            if let AgentResponse::Metrics(metrics) = &mut answer {
                if metrics.hooks.is_none() {
                    metrics.hooks = shared.hooks.latest();
                }
                // The platform's own come first: what it names is of the guest's template.
                metrics.supervised.extend(shared.supervisor.report());
                metrics.supervised.truncate(crate::SUPERVISED_MOST);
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
        // It keeps its client: this one attaches to it by its ID, if it wants to.
        Err(Refusal::NameRunning(running)) => {
            return Ok(Handled::answer(AgentResponse::ExecAccepted(ExecAccepted {
                started: false,
                execution_id: running.id,
                input_credit: None,
            })));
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
        whole_tree: tree_of(&request),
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
    let found = job.context.attach(&process, &[], window_of(&job.request));
    let answer = AgentResponse::ExecAccepted(ExecAccepted {
        started: true,
        execution_id: reference.id,
        input_credit: Some(found.input_credit),
    });
    Ok(Handled::attached(answer, found.attached, Some(reference)))
}

/// How an execution is held together with what it starts. The next run of a supervised one needs
/// the ports and the locks of the run before, and starts without that all the same.
pub(crate) fn tree_of(request: &ExecRequest) -> WholeTree {
    match (request.whole_tree, &request.supervision) {
        (Some(true), _) => WholeTree::Required,
        (_, Some(_)) => WholeTree::Preferred,
        _ => WholeTree::Unasked,
    }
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
        whole_tree: WholeTree::Unasked,
    };
    let process = launch(shared, reference, None, spec, Drain::Bounded).await?;
    let found = job.context.attach(&process, &[], window_of(&job.request));
    let answer = AgentResponse::SessionCreated(CreateSessionResponse {
        kind: request.kind,
        session_id: reference.id,
        input_credit: Some(found.input_credit),
    });
    Ok(Handled::attached(answer, found.attached, Some(reference)))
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
        Arc::clone(&shared.budgets),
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
        let task = tokio::spawn(pump(Arc::clone(&process), index, output, move |need| {
            reclaimer.reclaim_output(need)
        }));
        process.add_task(task);
    }
    if let Some(input) = spawned.input {
        let task = tokio::spawn(feed(Arc::clone(&process), input));
        process.add_task(task);
    }
    let waiter_shared = Arc::clone(shared);
    let waited = Arc::clone(&process);
    tokio::spawn(async move {
        wait_exit(Arc::clone(&waited), drain).await;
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
            record.forgotten();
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
    let answer = |output, input_offset, input_credit, exit_code| {
        AgentResponse::Attached(AttachResponse {
            kind: request.kind,
            id: request.id,
            output,
            input_offset,
            exit_code,
            input_credit,
        })
    };
    if request.exit_only == Some(true) {
        let (input_offset, exit_code) = process.standing();
        return Ok(Handled {
            then: Some(Then::Exit(process)),
            ..Handled::answer(answer(Vec::new(), input_offset, None, exit_code))
        });
    }
    let held = request.output.as_deref().unwrap_or_default();
    let found = job.context.attach(&process, held, request.output_window);
    let answer = answer(
        found.output,
        found.input_offset,
        Some(found.input_credit),
        found.exit_code,
    );
    Ok(Handled::attached(answer, found.attached, None))
}

/// A place for one more transfer: at the cap, that of the upload without a connection longest.
/// One whose bytes are being written has its place until they are.
fn place_for_transfer<P: GuestPlatform>(
    shared: &Shared<P>,
) -> Result<OwnedSemaphorePermit, AgentError> {
    if let Ok(place) = Arc::clone(&shared.transfers).try_acquire_owned() {
        return Ok(place);
    }
    let mut ledger = shared.uploads.lock();
    let reclaimed = (ledger.detached_first().into_iter())
        .find_map(|upload| Some((Arc::clone(upload), upload.reclaim()?)));
    let Some((upload, sink)) = reclaimed else {
        return Err(exhausted("open transfers are full"));
    };
    ledger.remove(&upload.key, upload.transfer_id);
    drop(ledger);
    Ok(sink.give_up())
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
            if let Some(handled) = known_upload(job) {
                return Ok(handled);
            }
            let place = place_for_transfer(shared)?;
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
            let sink = tokio::task::spawn_blocking(move || {
                (platform.open_upload(&open)).map(|sink| OpenSink { sink, place })
            })
            .await
            .map_err(|_| internal("the open stopped"))??;
            let window = shared.bounds.upload_window;
            let key = job.key.as_str();
            let upload = Arc::new(Upload::new(transfer_id, key, sink, window, digest));
            let mut ledger = shared.uploads.lock();
            if matches!(ledger.lookup(key), UploadLookup::Absent) {
                ledger.insert(key, transfer_id, Arc::clone(&upload));
                return Ok(take_upload(context, ledger, &upload));
            }
            drop(ledger);
            // Another open of the key was faster.
            if let Some((Some(sink), _)) = upload.end() {
                sink.abort();
            }
            known_upload(job).ok_or_else(|| conflict("the upload under this key changed").into())
        }
        TransferDirection::Download(download) => {
            let place = place_for_transfer(shared)?;
            let platform = Arc::clone(&shared.platform);
            let path = request.path.clone();
            let (source, size) = tokio::task::spawn_blocking(move || {
                (platform.open_download(&path))
                    .map(|(source, size)| (OpenSource { source, place }, size))
            })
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
            let ended = {
                let mut transfers = context.transfers.lock();
                transfers
                    .downloads
                    .insert(transfer_id, Arc::clone(&download));
                transfers.ended
            };
            if ended {
                download.grant(u64::MAX);
            }
            let answer = AgentResponse::DownloadOpened(DownloadOpened {
                transfer_id,
                offset,
                size,
            });
            Ok(Handled {
                then: Some(Then::Download {
                    download,
                    source,
                    digest,
                }),
                ..Handled::answer(answer)
            })
        }
    }
}

/// What an open finds under its key: an upload that has not ended is taken over, and one that ended
/// answers its result.
fn known_upload<P: GuestPlatform>(job: &Job<P>) -> Option<Handled> {
    let ledger = job.context.shared.uploads.lock();
    match ledger.lookup(job.key.as_str()) {
        UploadLookup::Open(upload) => {
            let upload = Arc::clone(upload);
            Some(take_upload(&job.context, ledger, &upload))
        }
        UploadLookup::Completed(result) => Some(Handled::answer(AgentResponse::UploadCompleted(
            result.clone(),
        ))),
        UploadLookup::Absent => None,
    }
}

/// Attaches `upload` to the connection of `context`, in one step of the `ledger`: its end is told
/// to the connection that has it then. The one that had it hears that it is gone.
fn take_upload<P: GuestPlatform>(
    context: &Context<P>,
    mut ledger: MutexGuard<'_, UploadLedger<Arc<Upload>, TransferResult>>,
    upload: &Arc<Upload>,
) -> Handled {
    let transfer_id = upload.transfer_id;
    let hold = || context.activity.guard();
    let (opened, before) = upload.attach(context.id, context.outbox.clone(), hold);
    ledger.attached(&upload.key, transfer_id);
    drop(ledger);
    context.hold_upload(upload);
    if let Some(before) = before {
        let gone = conflict("the upload was taken over by another connection");
        tokio::spawn(async move {
            let _ = before.outbox.send_control(&failed(transfer_id, gone)).await;
        });
    }
    Handled {
        credit: Some(opened.credit),
        ..Handled::answer(AgentResponse::UploadOpened(UploadOpened {
            transfer_id,
            offset: opened.offset,
            credit: opened.up_to,
        }))
    }
}
