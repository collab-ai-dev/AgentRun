//! The service's server of the agent wire: connections, the handshake, admission and dispatch,
//! the bootstrap and the resume, executions, transfers and their frames.
//!
//! Each connection has a reader (the thread that serves it) and a writer thread. The reader
//! reads frames in order and never waits on work: it answers the handshake, applies input,
//! kills, upload bytes and download credit in frame order, and admits every request into a job
//! thread of its own or refuses it at once. An admitted request runs to its end whatever happens
//! to its connection; a job that attaches a connection to an execution, or opens a download,
//! goes on to forward its output or bytes once its answer is queued.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use agentrun_guest_wire::agent::v1::{FileCredit, FileInput};
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, AttachRequest, AttachResponse, DownloadOpened, ExchangeMarks,
    ExecAccepted, ExecRequest, GuestFrame, Hello, HelloAck, HostFrame, InputRefusedFrame,
    KillExecutionFrame, OpenTransferRequest, Ready, RequestFrame, ServiceBootstrap, ServiceResume,
    TransferDigest, TransferDirection, UploadOpened,
};
use agentrun_guest_wire::{
    AgentError, AgentErrorCode, ForwardRefusal, GuestWireVersion, IdempotencyKey, canonical_json,
    encode_control, payload_length,
};
use base64::Engine;
use bytes::Bytes;
use parking_lot::{Condvar, Mutex};
use sha2::{Digest, Sha256};

use crate::binding::{Binding, BindingState, BootstrapPlan, ResumePlan, resumed};
use crate::bounds::Bounds;
use crate::desktop;
use crate::frames::{self, HostMessage};
use crate::network::NetworkPlan;
use crate::outbox::{Outbox, run_writer};
use crate::platform::{DownloadSource, LaunchSpec, Platform, UploadOpen, boot_marks};
use crate::process::{Process, ProcessTable, Reserve};
use crate::profile::{self, Port};
use crate::refusal::{
    conflict, exhausted, indeterminate, internal, invalid, not_found, retryable, unsupported,
};
use crate::remember::{Claim, Outcome, Remembered, RememberedTable};
use crate::transfer::{
    Download, DownloadSpan, Upload, UploadEnd, UploadLedger, UploadLookup, UploadStep, failed,
};
use crate::transport::{Transport, receive_exact};

/// A bounded count of things in use.
#[derive(Debug)]
struct Slots {
    used: AtomicUsize,
    max: usize,
}

impl Slots {
    fn new(max: usize) -> Arc<Slots> {
        Arc::new(Slots {
            used: AtomicUsize::new(0),
            max,
        })
    }

    fn take(self: &Arc<Slots>) -> Option<Slot> {
        self.used
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                (used < self.max).then_some(used + 1)
            })
            .ok()
            .map(|_| Slot(Arc::clone(self)))
    }
}

/// One slot of a bound, given back when dropped.
#[derive(Debug)]
struct Slot(Arc<Slots>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.used.fetch_sub(1, Ordering::AcqRel);
    }
}

/// A connection's admission, held while it is served.
#[derive(Debug)]
pub struct ConnectionSlot {
    _slot: Slot,
}

/// A forward's admission, held while it runs.
#[derive(Debug)]
pub struct ForwardSlot {
    _slot: Slot,
}

/// Work still running for a connection: its jobs and its forwarders.
#[derive(Debug, Default)]
struct Activity {
    running: Mutex<usize>,
    idle: Condvar,
}

struct ActivityGuard(Arc<Connection>);

impl Activity {
    fn wait_idle(&self, outbox: &Outbox) {
        let mut running = self.running.lock();
        while *running > 0 && !outbox.is_closed() {
            self.idle.wait_for(&mut running, Duration::from_millis(200));
        }
    }
}

impl Drop for ActivityGuard {
    fn drop(&mut self) {
        let activity = &self.0.activity;
        let mut running = activity.running.lock();
        *running = running.saturating_sub(1);
        if *running == 0 {
            activity.idle.notify_all();
        }
    }
}

/// One connection's state, shared by its reader, its writer and its jobs.
struct Connection {
    id: u64,
    port: Port,
    outbox: Arc<Outbox>,
    transport: Arc<dyn Transport>,
    attached: Mutex<Vec<Weak<Process>>>,
    uploads: Mutex<HashMap<u64, Arc<Upload>>>,
    downloads: Mutex<HashMap<u64, Arc<Download>>>,
    request_ids: Mutex<HashSet<u64>>,
    activity: Activity,
}

impl Connection {
    fn guard(self: &Arc<Connection>) -> ActivityGuard {
        *self.activity.running.lock() += 1;
        ActivityGuard(Arc::clone(self))
    }

    fn track(&self, process: &Arc<Process>) {
        let mut attached = self.attached.lock();
        attached.retain(|weak| weak.strong_count() > 0);
        attached.push(Arc::downgrade(process));
    }

    /// Ends the connection: nothing more is written, its executions let go of it, its downloads
    /// stop and its uploads wait for another connection.
    fn close(&self) {
        self.outbox.close();
        self.transport.close();
        let attached = std::mem::take(&mut *self.attached.lock());
        for process in attached.iter().filter_map(Weak::upgrade) {
            process.detach(self.id);
        }
        for download in self.downloads.lock().values() {
            download.close();
        }
        for upload in self.uploads.lock().drain().map(|(_, upload)| upload) {
            upload.detach(self.id);
        }
    }
}

/// The state every connection shares.
struct Shared<P> {
    platform: P,
    bounds: Bounds,
    started_uptime_us: u64,
    ready_uptime_us: AtomicU64,
    binding: Mutex<BindingState>,
    /// Serializes bootstraps and resumes: each is one step from planning to holding.
    binding_step: Mutex<()>,
    processes: Mutex<ProcessTable>,
    remembered: Mutex<RememberedTable>,
    uploads: Mutex<UploadLedger>,
    connections: Mutex<HashMap<u64, Arc<Connection>>>,
    jobs: Arc<Slots>,
    connection_slots: Arc<Slots>,
    management_slots: Arc<Slots>,
    forward_slots: Arc<Slots>,
    open_transfers: AtomicUsize,
    next_connection: AtomicU64,
    next_transfer: AtomicU64,
    keepalive_frame: Vec<u8>,
}

/// The service's server over one platform. Clones share the server.
pub struct Agent<P> {
    shared: Arc<Shared<P>>,
}

impl<P> Clone for Agent<P> {
    fn clone(&self) -> Self {
        Agent {
            shared: Arc::clone(&self.shared),
        }
    }
}

impl<P> std::fmt::Debug for Agent<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Agent")
            .field("bounds", &self.shared.bounds)
            .finish()
    }
}

/// What follows an answer on the connection.
enum Then {
    /// The execution's output, from the attachment's offsets.
    Attach(Arc<Process>, u64),
    /// A download's bytes.
    Download {
        download: Arc<Download>,
        source: Box<dyn DownloadSource>,
        span: DownloadSpan,
        digest: bool,
    },
}

/// A request's answer and what follows it.
struct Handled {
    answer: AgentResponse,
    then: Option<Then>,
    started: Option<u64>,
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

/// A request's failure, and whether its outcome cannot be known.
struct Failure {
    error: AgentError,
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

/// An admitted request.
struct Job<P> {
    shared: Arc<Shared<P>>,
    connection: Arc<Connection>,
    request_id: u64,
    key: IdempotencyKey,
    request: AgentRequest,
    slot: Option<Slot>,
    _activity: ActivityGuard,
}

impl<P> Drop for Job<P> {
    fn drop(&mut self) {
        self.connection.request_ids.lock().remove(&self.request_id);
    }
}

fn elapsed_us(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_micros()).unwrap_or(u64::MAX)
}

fn spawn_thread(
    name: &str,
    stack: usize,
    work: impl FnOnce() + Send + 'static,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name(name.to_string())
        .stack_size(stack)
        .spawn(work)
        .map(drop)
}

impl<P: Platform> Agent<P> {
    /// A server over `platform`, held to `bounds`.
    pub fn new(platform: P, bounds: Bounds) -> Agent<P> {
        let started_uptime_us = platform.uptime_us();
        let keepalive_frame =
            encode_control(&GuestFrame::Keepalive(Default::default())).unwrap_or_default();
        Agent {
            shared: Arc::new(Shared {
                platform,
                bounds,
                started_uptime_us,
                ready_uptime_us: AtomicU64::new(started_uptime_us),
                binding: Mutex::new(BindingState::default()),
                binding_step: Mutex::new(()),
                processes: Mutex::new(ProcessTable::new(
                    bounds.running_executions,
                    bounds.exited_kept,
                )),
                remembered: Mutex::new(RememberedTable::default()),
                uploads: Mutex::new(UploadLedger::new(bounds.upload_records)),
                connections: Mutex::new(HashMap::new()),
                jobs: Slots::new(bounds.jobs),
                connection_slots: Slots::new(bounds.connections),
                management_slots: Slots::new(bounds.management_connections),
                forward_slots: Slots::new(bounds.forwards),
                open_transfers: AtomicUsize::new(0),
                next_connection: AtomicU64::new(1),
                next_transfer: AtomicU64::new(1),
                keepalive_frame,
            }),
        }
    }

    /// Why a forward that asks now is refused: the node has not bound the service, or `slot`
    /// says that forwards are at their bound.
    pub fn forward_refusal(&self, slot: Option<&ForwardSlot>) -> Option<ForwardRefusal> {
        if self.shared.binding.lock().binding.is_none() {
            return Some(ForwardRefusal::GuestPortUnavailable);
        }
        slot.is_none().then_some(ForwardRefusal::ForwardExhausted)
    }

    /// Ends every execution: the service stops.
    pub fn end_executions(&self) {
        for process in self.shared.processes.lock().all() {
            process.kill();
        }
    }

    /// The platform.
    pub fn platform(&self) -> &P {
        &self.shared.platform
    }

    /// The bounds.
    pub fn bounds(&self) -> &Bounds {
        &self.shared.bounds
    }

    /// The listeners are bound: `Ready` reports this moment.
    pub fn mark_ready(&self) {
        self.shared
            .ready_uptime_us
            .store(self.shared.platform.uptime_us(), Ordering::Release);
    }

    /// Admits a connection on `port`, or `None` at the bound (the caller closes it).
    pub fn admit_connection(&self, port: Port) -> Option<ConnectionSlot> {
        let slots = match port {
            Port::Agent => &self.shared.connection_slots,
            Port::Management => &self.shared.management_slots,
        };
        slots.take().map(|slot| ConnectionSlot { _slot: slot })
    }

    /// Admits a forward, or `None` at the bound (the forward is refused after its prelude).
    pub fn admit_forward(&self) -> Option<ForwardSlot> {
        self.shared
            .forward_slots
            .take()
            .map(|slot| ForwardSlot { _slot: slot })
    }

    /// The binding the service holds.
    pub fn binding(&self) -> Option<Binding> {
        self.shared.binding.lock().binding.clone()
    }

    /// Executions running.
    pub fn running_executions(&self) -> usize {
        self.shared.processes.lock().running()
    }

    /// Serves one connection until it ends. `accepted_uptime_us` is the guest's uptime when it
    /// was accepted.
    pub fn serve(
        &self,
        transport: Arc<dyn Transport>,
        port: Port,
        slot: ConnectionSlot,
        accepted_uptime_us: u64,
    ) {
        let shared = &self.shared;
        let bounds = shared.bounds;
        let accepted = Instant::now();
        let id = shared.next_connection.fetch_add(1, Ordering::AcqRel);
        let outbox = Outbox::new(bounds.control_frames, bounds.output_chunks);
        let connection = Arc::new(Connection {
            id,
            port,
            outbox: Arc::clone(&outbox),
            transport: Arc::clone(&transport),
            attached: Mutex::new(Vec::new()),
            uploads: Mutex::new(HashMap::new()),
            downloads: Mutex::new(HashMap::new()),
            request_ids: Mutex::new(HashSet::new()),
            activity: Activity::default(),
        });
        shared
            .connections
            .lock()
            .insert(id, Arc::clone(&connection));
        let keepalive = Arc::new(AtomicBool::new(false));
        let writer = {
            let transport = Arc::clone(&transport);
            let outbox = Arc::clone(&outbox);
            let keepalive = Arc::clone(&keepalive);
            let shared = Arc::clone(shared);
            std::thread::Builder::new()
                .name("agentrun-writer".to_string())
                .stack_size(bounds.thread_stack)
                .spawn(move || {
                    run_writer(
                        &*transport,
                        &outbox,
                        &keepalive,
                        &shared.keepalive_frame,
                        shared.bounds.keepalive_after,
                    );
                })
        };
        let Ok(writer) = writer else {
            connection.close();
            shared.connections.lock().remove(&id);
            return;
        };
        let _ = transport.set_read_deadline(Some(bounds.io_timeout));
        let mut reader = Reader {
            shared: Arc::clone(shared),
            connection: Arc::clone(&connection),
            keepalive,
            hello: false,
            accepted,
            accepted_uptime_us,
        };
        match reader.read() {
            Ending::Clean => {
                // A peer that ended only its side still hears its answers and its output.
                connection.activity.wait_idle(&outbox);
                outbox.finish();
            }
            // The refusal that ends the connection is written first.
            Ending::Close => outbox.finish(),
            Ending::Broken => outbox.close(),
        }
        let _ = writer.join();
        connection.close();
        shared.connections.lock().remove(&id);
        drop(slot);
    }
}

/// A connection's reader.
struct Reader<P> {
    shared: Arc<Shared<P>>,
    connection: Arc<Connection>,
    keepalive: Arc<AtomicBool>,
    hello: bool,
    accepted: Instant,
    accepted_uptime_us: u64,
}

/// Whether the reader goes on.
type Flow = Result<(), ()>;

/// How a connection's reader ended.
enum Ending {
    /// The peer ended its side between frames.
    Clean,
    /// The protocol ends the connection after what is queued.
    Close,
    /// The transport failed.
    Broken,
}

impl<P: Platform> Reader<P> {
    /// Reads frames until the connection ends.
    fn read(&mut self) -> Ending {
        let transport = Arc::clone(&self.connection.transport);
        let mut header = [0u8; 4];
        loop {
            match receive_exact(&*transport, &mut header) {
                Ok(true) => {}
                Ok(false) => return Ending::Clean,
                Err(_) => return Ending::Broken,
            }
            let Ok(length) = payload_length(header) else {
                let _ = self.send(&frames::error(
                    None,
                    invalid("a frame's length is 1 byte to 1 MiB"),
                ));
                return Ending::Close;
            };
            let mut payload = vec![0u8; length];
            if !matches!(receive_exact(&*transport, &mut payload), Ok(true)) {
                return Ending::Broken;
            }
            let message = match frames::decode_host(Bytes::from(payload)) {
                Ok(message) => message,
                Err(malformed) => {
                    let _ = self.send(&frames::error(
                        None,
                        invalid(format!("a malformed frame: {}", malformed.0)),
                    ));
                    return Ending::Close;
                }
            };
            if self.handle(message).is_err() {
                return Ending::Close;
            }
        }
    }

    fn send(&self, frame: &GuestFrame) -> Flow {
        let frame = frames::control(frame).ok_or(())?;
        self.connection.outbox.control(frame).map_err(drop)
    }

    fn handle(&mut self, message: HostMessage) -> Flow {
        if !self.hello {
            let early = conflict("the connection has no hello yet");
            return match message {
                HostMessage::Control(HostFrame::Hello(hello)) => self.hello(hello),
                HostMessage::Control(HostFrame::Keepalive(_)) => Ok(()),
                HostMessage::Control(HostFrame::Request(RequestFrame { request_id, .. }))
                | HostMessage::Refused { request_id, .. }
                | HostMessage::SessionInput { request_id } => {
                    self.send(&frames::error(Some(request_id), early))
                }
                _ => self.send(&frames::error(None, early)),
            };
        }
        match message {
            HostMessage::Control(HostFrame::Hello(_)) => self.send(&frames::error(
                None,
                conflict("the connection already said hello"),
            )),
            HostMessage::Control(HostFrame::Keepalive(_)) => Ok(()),
            HostMessage::Control(HostFrame::Request(request)) => self.request(request),
            HostMessage::Refused { request_id, error } => {
                self.send(&frames::error(Some(request_id), error))
            }
            HostMessage::Control(HostFrame::ExecutionInput(input)) => {
                let data = match input.data.as_deref().map(decode_base64).transpose() {
                    Ok(data) => data.unwrap_or_default(),
                    Err(error) => return self.send(&frames::error(None, error)),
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
            HostMessage::Control(HostFrame::KillExecution(kill)) => self.kill(kill),
            HostMessage::SessionInput { request_id } => self.send(&frames::error(
                Some(request_id),
                unsupported("a Windows guest has no sessions"),
            )),
            HostMessage::FileInput(input) => self.file_input(input),
            HostMessage::FileCredit(credit) => self.file_credit(credit),
        }
    }

    fn hello(&mut self, hello: Hello) -> Flow {
        let shared = &self.shared;
        let hello_us = elapsed_us(self.accepted);
        let ack = GuestFrame::HelloAck(HelloAck {
            wire: GuestWireVersion::CURRENT,
            agent: shared.platform.build(),
        });
        if GuestWireVersion::CURRENT.admit(hello.wire).is_err() {
            self.send(&ack)?;
            self.send(&frames::error(
                None,
                unsupported(format!(
                    "this agent speaks wire {}; the host speaks {}",
                    GuestWireVersion::CURRENT,
                    hello.wire
                )),
            ))?;
            return Err(());
        }
        let bound = shared.binding.lock().binding.is_some();
        if self.connection.port == Port::Agent && !bound {
            self.send(&ack)?;
            self.send(&frames::error(
                None,
                retryable(
                    AgentErrorCode::Conflict,
                    "the service holds no binding yet: the node bootstraps it on the management port",
                ),
            ))?;
            return Err(());
        }
        let readiness = match shared.platform.readiness() {
            Ok(readiness) => readiness,
            Err(error) => {
                self.send(&ack)?;
                self.send(&frames::error(None, error))?;
                return Err(());
            }
        };
        // A seed would name a run beside the binding, whose sandbox and network it does not carry.
        if hello.restore.is_some() {
            self.send(&ack)?;
            self.send(&frames::error(
                None,
                unsupported(
                    "a Windows guest takes no restore seed: the node binds its new run on the management port",
                ),
            ))?;
            return Err(());
        }
        // A Windows guest has neither mechanism. It keeps no lists that a node would have it
        // empty, and that its caches are never given back it can promise.
        if hello.idle_reclaim.is_some_and(|when| when.after_secs != 0) {
            self.send(&ack)?;
            self.send(&frames::error(
                None,
                unsupported("a Windows guest gives back no caches while it rests"),
            ))?;
            return Err(());
        }
        let ready = GuestFrame::Ready(Ready {
            boot: boot_marks(
                shared.started_uptime_us,
                shared.ready_uptime_us.load(Ordering::Acquire),
            ),
            rootfs: readiness.rootfs,
            exchange: Some(ExchangeMarks {
                accepted_uptime_us: Some(self.accepted_uptime_us),
                hello_us,
                ready_us: elapsed_us(self.accepted),
            }),
            restored: (shared.binding.lock().binding.as_ref())
                .and_then(|binding| binding.restore_id.clone()),
            vm_generation_device: Some(readiness.vm_generation_device),
            hooks: None,
        });
        self.send(&ack)?;
        self.send(&ready)?;
        self.hello = true;
        self.keepalive.store(true, Ordering::Release);
        Ok(())
    }

    fn check_paths(&self, request: &AgentRequest) -> Result<(), AgentError> {
        let platform = &self.shared.platform;
        match request {
            AgentRequest::Execute(exec) => {
                if let Some(program) = exec.argv.first() {
                    platform.check_path(program)?;
                }
                if let Some(cwd) = &exec.cwd {
                    platform.check_path(cwd)?;
                }
                Ok(())
            }
            AgentRequest::OpenTransfer(open) => platform.check_path(&open.path),
            AgentRequest::StatFile(stat) => platform.check_path(&stat.path),
            _ => Ok(()),
        }
    }

    fn request(&mut self, frame: RequestFrame) -> Flow {
        let RequestFrame {
            request_id,
            idempotency_key,
            request,
        } = frame;
        let admitted = profile::admit(&request, self.connection.port)
            .and_then(|()| self.check_paths(&request));
        if let Err(error) = admitted {
            return self.send(&frames::error(Some(request_id), error));
        }
        if !self.connection.request_ids.lock().insert(request_id) {
            return self.send(&frames::error(
                Some(request_id),
                conflict(format!("request {request_id} is already in flight")),
            ));
        }
        let Some(slot) = self.shared.jobs.take() else {
            self.connection.request_ids.lock().remove(&request_id);
            return self.send(&frames::error(Some(request_id), exhausted("jobs are full")));
        };
        let job = Job {
            shared: Arc::clone(&self.shared),
            connection: Arc::clone(&self.connection),
            request_id,
            key: idempotency_key,
            request,
            slot: Some(slot),
            _activity: self.connection.guard(),
        };
        let stack = self.shared.bounds.thread_stack;
        if spawn_thread("agentrun-job", stack, move || run_job(job)).is_err() {
            self.connection.request_ids.lock().remove(&request_id);
            return self.send(&frames::error(
                Some(request_id),
                exhausted("cannot start a job thread"),
            ));
        }
        Ok(())
    }

    fn execution_input(&mut self, execution_id: u64, offset: u64, data: Bytes, eof: bool) -> Flow {
        let process = self.shared.processes.lock().get(execution_id);
        let Some(process) = process else {
            return self.send(&frames::error(
                None,
                not_found(format!("no execution {execution_id}")),
            ));
        };
        match process.offer_input(offset, data, eof) {
            Ok(()) => Ok(()),
            Err(refused) => self.send(&GuestFrame::InputRefused(InputRefusedFrame {
                execution_id,
                accepted: refused.accepted,
            })),
        }
    }

    fn kill(&mut self, kill: KillExecutionFrame) -> Flow {
        // Windows has no gentle signal for a windowless process: the job ends at once. A caller
        // that asked for a grace hears that there is none, and its process runs on.
        if kill.grace_ms.is_some_and(|grace| grace > 0) {
            return self.send(&frames::error(
                None,
                unsupported("a Windows guest ends an execution at once: a kill has no grace"),
            ));
        }
        let process = self.shared.processes.lock().get(kill.execution_id);
        match process {
            Some(process) => {
                process.kill();
                Ok(())
            }
            None => self.send(&frames::error(
                None,
                not_found(format!("no execution {}", kill.execution_id)),
            )),
        }
    }

    fn file_input(&mut self, input: FileInput) -> Flow {
        let connection = &self.connection;
        let upload = connection.uploads.lock().get(&input.transfer_id).cloned();
        let Some(upload) = upload else {
            return self.send(&failed(
                input.transfer_id,
                not_found(format!(
                    "no upload {} on this connection",
                    input.transfer_id
                )),
            ));
        };
        if !upload.attached_to(connection.id) {
            connection.uploads.lock().remove(&input.transfer_id);
            return self.send(&failed(
                input.transfer_id,
                conflict("another connection took the upload over"),
            ));
        }
        match upload.receive(input.offset, input.data, input.eof) {
            UploadStep::Queued => Ok(()),
            UploadStep::StartWriter => {
                start_writer(Arc::clone(&self.shared), upload);
                Ok(())
            }
            UploadStep::Broken(error) => {
                upload.end();
                forget_upload(&self.shared, &upload);
                connection.uploads.lock().remove(&input.transfer_id);
                self.send(&failed(input.transfer_id, error))
            }
        }
    }

    fn file_credit(&mut self, credit: FileCredit) -> Flow {
        if let Some(download) = self.connection.downloads.lock().get(&credit.transfer_id) {
            download.grant(credit.up_to);
        }
        Ok(())
    }
}

fn decode_base64(text: &str) -> Result<Bytes, AgentError> {
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .map(Bytes::from)
        .map_err(|_| invalid("the bytes are not standard base64"))
}

/// Forgets an upload that ended without a result.
fn forget_upload<P>(shared: &Shared<P>, upload: &Arc<Upload>) {
    if shared.uploads.lock().remove(upload) {
        shared.open_transfers.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Starts an upload's writer, which writes its queued bytes and records how it ended.
fn start_writer<P: Platform>(shared: Arc<Shared<P>>, upload: Arc<Upload>) {
    let stack = shared.bounds.thread_stack;
    let work = {
        let upload = Arc::clone(&upload);
        let shared = Arc::clone(&shared);
        move || match upload.write() {
            // Whoever ended it has forgotten it.
            UploadEnd::Idle | UploadEnd::Ended => {}
            UploadEnd::Done(result) => {
                if shared.uploads.lock().complete(&upload, result) {
                    shared.open_transfers.fetch_sub(1, Ordering::AcqRel);
                }
            }
            UploadEnd::Failed(_) => forget_upload(&shared, &upload),
        }
    };
    if spawn_thread("agentrun-upload", stack, work).is_err() {
        upload.end();
        forget_upload(&shared, &upload);
    }
}

fn run_job<P: Platform>(mut job: Job<P>) {
    let outcome = if job.request.remembered() {
        remembered(&job)
    } else {
        handle(&job).map_err(|failure| failure.error)
    };
    let outbox = Arc::clone(&job.connection.outbox);
    let then = match outcome {
        Ok(handled) => {
            let frame = frames::control(&frames::response(job.request_id, handled.answer));
            match frame.map(|frame| outbox.data(frame)) {
                Some(Ok(())) => handled.then,
                _ => None,
            }
        }
        Err(error) => {
            if let Some(frame) = frames::control(&frames::error(Some(job.request_id), error)) {
                let _ = outbox.data(frame);
            }
            None
        }
    };
    // The request is answered: its job slot and ID are free while its output follows.
    drop(job.slot.take());
    job.connection.request_ids.lock().remove(&job.request_id);
    match then {
        None => {}
        Some(Then::Attach(process, generation)) => {
            job.connection.track(&process);
            process.forward(generation, job.shared.bounds.output_read_bytes);
        }
        Some(Then::Download {
            download,
            mut source,
            span,
            digest,
        }) => {
            download.send(
                &mut *source,
                span,
                digest,
                &outbox,
                job.shared.bounds.download_chunk,
            );
            job.connection
                .downloads
                .lock()
                .remove(&download.transfer_id);
            job.shared.open_transfers.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

/// The digest of a request's content: its canonical JSON.
fn digest(request: &AgentRequest) -> Option<[u8; 32]> {
    let bytes = canonical_json(request).ok()?;
    Some(Sha256::digest(&bytes).into())
}

/// Runs a request remembered under its key.
fn remembered<P: Platform>(job: &Job<P>) -> Result<Handled, AgentError> {
    let shared = &job.shared;
    let digest = digest(&job.request)
        .ok_or_else(|| invalid("the request holds a number that is not an integer"))?;
    let key = job.key.as_str();
    let claim = shared.remembered.lock().claim(key, digest);
    match claim {
        Claim::Run => {
            let result = handle(job);
            let (outcome, bytes) = match &result {
                Ok(handled) => (
                    Outcome::Answer(Remembered {
                        answer: handled.answer.clone(),
                        started: handled.started,
                    }),
                    serde_json::to_vec(&handled.answer).map_or(usize::MAX, |bytes| bytes.len()),
                ),
                Err(failure) if failure.indeterminate => (Outcome::Indeterminate, 0),
                Err(failure) => (Outcome::Unchanged(failure.error.clone()), 0),
            };
            shared.remembered.lock().finish(key, outcome, bytes);
            result.map_err(|failure| {
                if failure.indeterminate {
                    indeterminate(failure.error.message)
                } else {
                    failure.error
                }
            })
        }
        Claim::Wait(heard) => match heard.recv() {
            Ok(Outcome::Answer(remembered)) => Ok(replay(job, remembered)),
            Ok(Outcome::Unchanged(error)) => Err(error),
            Ok(Outcome::Indeterminate) => Err(indeterminate(
                "the outcome of the request under this key cannot be known",
            )),
            Err(_) => Err(internal("the request under this key stopped")),
        },
        Claim::Answer(remembered) => Ok(replay(job, remembered)),
        Claim::Conflict => Err(conflict("the key holds a different request")),
        Claim::Indeterminate => Err(indeterminate(
            "the outcome of the request under this key cannot be known",
        )),
        Claim::Exhausted => Err(exhausted("remembered keys are full")),
    }
}

/// Answers a remembered outcome; a remembered start attaches this connection from the first
/// byte, and one whose execution was forgotten since is answered alone.
fn replay<P: Platform>(job: &Job<P>, remembered: Remembered) -> Handled {
    let then = remembered.started.and_then(|id| {
        let process = job.shared.processes.lock().get(id)?;
        let attached = process.attach(job.connection.id, Arc::clone(&job.connection.outbox), &[]);
        Some(Then::Attach(process, attached.generation))
    });
    Handled {
        answer: remembered.answer,
        then,
        started: remembered.started,
    }
}

fn handle<P: Platform>(job: &Job<P>) -> Result<Handled, Failure> {
    let shared = &job.shared;
    match &job.request {
        AgentRequest::Probe => Ok(Handled::answer(AgentResponse::Alive)),
        AgentRequest::ServiceBootstrap(request) => bootstrap(job, request).map_err(Failure::from),
        AgentRequest::ServiceResume(request) => resume(job, request).map_err(Failure::from),
        AgentRequest::Execute(request) => execute(job, request),
        AgentRequest::Attach(request) => attach(job, request).map_err(Failure::from),
        AgentRequest::OpenTransfer(request) => open_transfer(job, request).map_err(Failure::from),
        AgentRequest::StatFile(request) => shared
            .platform
            .stat(request)
            .map(|stat| Handled::answer(AgentResponse::FileStat(stat)))
            .map_err(Failure::from),
        other => Err(unsupported(format!(
            "a Windows guest does not run `{}`",
            other.operation()
        ))
        .into()),
    }
}

fn bootstrap<P: Platform>(job: &Job<P>, request: &ServiceBootstrap) -> Result<Handled, AgentError> {
    let shared = &job.shared;
    let _step = shared.binding_step.lock();
    let plan = shared.binding.lock().plan_bootstrap(request)?;
    if let BootstrapPlan::Bind {
        clock_unix_nanos,
        network,
    } = plan
    {
        let network = network.as_ref().map(NetworkPlan::of).transpose()?;
        // The counter before anything changes: a service that does not hold it could not tell a
        // later restore from the run before it.
        let counter = shared.platform.generation_counter()?;
        // Then the clock: a guest's clock at boot can be off, and the network's work is timed.
        shared.platform.set_clock(clock_unix_nanos)?;
        if let Some(network) = &network {
            shared.platform.apply_network(network)?;
        }
        shared.binding.lock().bind(request, counter);
        shared.platform.note(&format!(
            "bound to instance {} of sandbox {}",
            request.instance_id, request.sandbox_id
        ));
    }
    let answer = shared
        .binding
        .lock()
        .bootstrapped()
        .ok_or_else(|| internal("the binding was lost"))?;
    Ok(Handled::answer(AgentResponse::ServiceBootstrapped(answer)))
}

fn resume<P: Platform>(job: &Job<P>, request: &ServiceResume) -> Result<Handled, AgentError> {
    let shared = &job.shared;
    let _step = shared.binding_step.lock();
    // The service reseeds from the counter: the request's entropy is not used.
    let counter = shared.platform.generation_counter()?;
    let plan = shared.binding.lock().plan_resume(counter, request)?;
    match plan {
        ResumePlan::Repeat { clock_unix_nanos } => {
            if clock_unix_nanos > shared.platform.now_unix_nanos() {
                shared.platform.set_clock(clock_unix_nanos)?;
            }
        }
        ResumePlan::NewRun {
            clock_unix_nanos,
            network,
            clone,
        } => {
            let network = network.as_ref().map(NetworkPlan::of).transpose()?;
            if clone && shared.processes.lock().runs_desktop_helper() {
                // It would go on and open the captured desktop, and its first record may come
                // only later. It ends within its own deadline.
                return Err(retryable(
                    AgentErrorCode::Conflict,
                    "a desktop helper of the captured run still works",
                ));
            }
            shared.platform.set_clock(clock_unix_nanos)?;
            if let Some(network) = &network {
                shared.platform.apply_network(network)?;
            }
            retire_captured(shared, job.connection.id);
            if clone {
                shared.remembered.lock().clear();
                let open = shared.uploads.lock().clear();
                for upload in &open {
                    upload.end();
                    shared.open_transfers.fetch_sub(1, Ordering::AcqRel);
                }
                if shared.platform.has_desktop() {
                    shared.platform.revoke_desktop(&request.sandbox_id)?;
                }
            }
            shared.binding.lock().resume(request, counter);
            shared.platform.note(&format!(
                "resumed as generation {} of sandbox {}",
                request.generation, request.sandbox_id
            ));
        }
    }
    Ok(Handled::answer(AgentResponse::ServiceResumed(resumed(
        request,
    ))))
}

/// A restore ends the connections the capture held: their executions' output is let go, and the
/// connections close.
fn retire_captured<P>(shared: &Shared<P>, keep: u64) {
    let processes = shared.processes.lock().all();
    for process in processes {
        process.retire_attachment();
    }
    let captured: Vec<Arc<Connection>> = shared
        .connections
        .lock()
        .values()
        .filter(|connection| connection.id != keep)
        .cloned()
        .collect();
    for connection in captured {
        connection.close();
    }
}

fn execute<P: Platform>(job: &Job<P>, request: &ExecRequest) -> Result<Handled, Failure> {
    let shared = &job.shared;
    let connection = &job.connection;
    let reserved = shared.processes.lock().reserve(request.name.as_deref());
    let reservation = match reserved {
        Ok(reservation) => reservation,
        Err(Reserve::NameRunning(running)) => {
            let process = shared.processes.lock().get(running);
            let then = process.map(|process| {
                let attached = process.attach(connection.id, Arc::clone(&connection.outbox), &[]);
                Then::Attach(process, attached.generation)
            });
            return Ok(Handled {
                answer: AgentResponse::ExecAccepted(ExecAccepted {
                    started: false,
                    execution_id: running,
                }),
                then,
                started: Some(running),
            });
        }
        Err(Reserve::Exhausted) => {
            return Err(exhausted("executions running are at their bound").into());
        }
    };
    drop(reservation.evicted);
    let id = reservation.id;
    let spec = LaunchSpec {
        argv: request.argv.clone(),
        env: request.env.clone(),
        cwd: request.cwd.clone(),
    };
    let spawned = match shared.platform.spawn(&spec) {
        Ok(spawned) => spawned,
        Err(error) => {
            shared.processes.lock().abandon(id, request.name.as_deref());
            return Err(Failure {
                error: error.error,
                indeterminate: error.indeterminate,
            });
        }
    };
    let bounds = &shared.bounds;
    let process = Arc::new(Process::new(
        id,
        request.name.clone(),
        spawned.pid,
        Arc::clone(&spawned.control),
        bounds.stream_replay_bytes,
        bounds.process_input_bytes,
        desktop::is_helper(&request.argv),
    ));
    shared.processes.lock().insert(Arc::clone(&process));
    if start_threads(shared, &process, spawned).is_err() {
        // Nobody waits for its end: it is recorded here, and its place is free.
        process.abandon();
        shared.processes.lock().finished(id);
        return Err(Failure {
            error: internal("cannot start the execution's threads; it was ended"),
            indeterminate: true,
        });
    }
    let attached = process.attach(connection.id, Arc::clone(&connection.outbox), &[]);
    Ok(Handled {
        answer: AgentResponse::ExecAccepted(ExecAccepted {
            started: true,
            execution_id: id,
        }),
        then: Some(Then::Attach(process, attached.generation)),
        started: Some(id),
    })
}

/// Starts an execution's threads: a reader of each output pipe, a feeder of its input and a
/// waiter for its exit.
fn start_threads<P: Platform>(
    shared: &Arc<Shared<P>>,
    process: &Arc<Process>,
    spawned: crate::platform::Spawned,
) -> std::io::Result<()> {
    let stack = shared.bounds.thread_stack;
    let read_max = shared.bounds.output_read_bytes;
    let finished = |shared: Arc<Shared<P>>, id: u64| {
        move |done: bool| {
            if done {
                shared.processes.lock().finished(id);
            }
        }
    };
    for (index, pipe) in [spawned.stdout, spawned.stderr].into_iter().enumerate() {
        let process = Arc::clone(process);
        let done = finished(Arc::clone(shared), process.id);
        let work = Box::new(move || done(process.pump(index, pipe, read_max)));
        shared
            .platform
            .start_thread("agentrun-output", stack, work)?;
    }
    {
        let process = Arc::clone(process);
        let stdin = spawned.stdin;
        let work = Box::new(move || process.feed(stdin));
        shared
            .platform
            .start_thread("agentrun-input", stack, work)?;
    }
    let process = Arc::clone(process);
    let done = finished(Arc::clone(shared), process.id);
    let work = Box::new(move || done(process.wait()));
    shared.platform.start_thread("agentrun-wait", stack, work)
}

fn attach<P: Platform>(job: &Job<P>, request: &AttachRequest) -> Result<Handled, AgentError> {
    let process = job
        .shared
        .processes
        .lock()
        .get(request.id)
        .ok_or_else(|| not_found(format!("no execution {}", request.id)))?;
    let connection = &job.connection;
    let attached = process.attach(
        connection.id,
        Arc::clone(&connection.outbox),
        request.output.as_deref().unwrap_or_default(),
    );
    Ok(Handled {
        answer: AgentResponse::Attached(AttachResponse {
            kind: request.kind,
            id: request.id,
            output: attached.output,
            input_offset: attached.input_offset,
            exit_code: attached.exit_code,
        }),
        then: Some(Then::Attach(process, attached.generation)),
        started: None,
    })
}

/// Makes room for one more transfer: at the bound, the upload without a connection longest is
/// forgotten.
fn room_for_transfer<P>(shared: &Shared<P>) -> Result<(), AgentError> {
    if shared.open_transfers.load(Ordering::Acquire) < shared.bounds.open_transfers {
        return Ok(());
    }
    let reclaimed = {
        let mut ledger = shared.uploads.lock();
        let oldest = ledger.longest_detached();
        oldest.filter(|upload| ledger.remove(upload))
    };
    match reclaimed {
        Some(upload) => {
            upload.end();
            shared.open_transfers.fetch_sub(1, Ordering::AcqRel);
            Ok(())
        }
        None => Err(exhausted("open transfers are full")),
    }
}

fn open_transfer<P: Platform>(
    job: &Job<P>,
    request: &OpenTransferRequest,
) -> Result<Handled, AgentError> {
    let shared = &job.shared;
    let connection = &job.connection;
    let digest = request.digest == Some(TransferDigest::Sha256);
    match request.direction {
        TransferDirection::Upload(upload) => {
            if let Some(handled) = take_over_upload(job) {
                return Ok(handled);
            }
            room_for_transfer(shared)?;
            let transfer_id = shared.next_transfer.fetch_add(1, Ordering::AcqRel);
            let sink = shared.platform.open_upload(&UploadOpen {
                path: request.path.clone(),
                commit: upload.commit,
                create: upload.create.unwrap_or(true),
                truncate: upload.truncate.unwrap_or(true),
            })?;
            let upload = Arc::new(Upload::new(
                transfer_id,
                job.key.as_str(),
                sink,
                shared.bounds.upload_window,
                shared.bounds.upload_chunk,
                digest,
            ));
            {
                let mut ledger = shared.uploads.lock();
                if !matches!(ledger.lookup(job.key.as_str()), UploadLookup::Absent) {
                    drop(ledger);
                    upload.end();
                    return take_over_upload(job)
                        .ok_or_else(|| conflict("the upload under this key changed"));
                }
                ledger.insert(Arc::clone(&upload));
            }
            shared.open_transfers.fetch_add(1, Ordering::AcqRel);
            let (offset, credit) = upload.attach(connection.id, Arc::clone(&connection.outbox));
            connection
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
            let (source, size) = shared.platform.open_download(&request.path)?;
            let offset = download.offset.unwrap_or(0);
            let span = DownloadSpan::of(offset, download.length, size)?;
            let transfer_id = shared.next_transfer.fetch_add(1, Ordering::AcqRel);
            let opened = Arc::new(Download::new(
                transfer_id,
                offset.saturating_add(download.window),
            ));
            shared.open_transfers.fetch_add(1, Ordering::AcqRel);
            connection
                .downloads
                .lock()
                .insert(transfer_id, Arc::clone(&opened));
            Ok(Handled {
                answer: AgentResponse::DownloadOpened(DownloadOpened {
                    transfer_id,
                    offset,
                    size,
                }),
                then: Some(Then::Download {
                    download: opened,
                    source,
                    span,
                    digest,
                }),
                started: None,
            })
        }
    }
}

/// An open with the key of an upload that has not ended takes it over; one with the key of an
/// upload that ended answers its result.
fn take_over_upload<P>(job: &Job<P>) -> Option<Handled> {
    let connection = &job.connection;
    let found = job.shared.uploads.lock().lookup(job.key.as_str());
    match found {
        UploadLookup::Absent => None,
        UploadLookup::Ended(result) => {
            Some(Handled::answer(AgentResponse::UploadCompleted(result)))
        }
        UploadLookup::Open(upload) => {
            let (offset, credit) = upload.attach(connection.id, Arc::clone(&connection.outbox));
            connection
                .uploads
                .lock()
                .insert(upload.transfer_id, Arc::clone(&upload));
            Some(Handled::answer(AgentResponse::UploadOpened(UploadOpened {
                transfer_id: upload.transfer_id,
                offset,
                credit,
            })))
        }
    }
}
