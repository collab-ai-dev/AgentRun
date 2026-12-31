//! The service's server of the agent wire: connections, the handshake, admission and dispatch,
//! the bootstrap and the resume, executions, transfers and their frames.
//!
//! Each connection has a reader (the thread that serves it) and a writer thread. The reader
//! reads frames in order and never waits on work: it answers the handshake, applies input,
//! kills, upload bytes and credit in frame order, and admits every request into a job thread of
//! its own or refuses it at once. An admitted request runs to its end whatever happens to its
//! connection; a job that attaches a connection to an execution, or opens a download, goes on to
//! forward its output or bytes once its answer is queued. A frame about a process or a transfer
//! that ended meanwhile is no error: its sender could not know.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use agentrun_guest_wire::agent::v1::output_credit::Process as Credited;
use agentrun_guest_wire::agent::v1::{self as pb, FileCredit, FileInput, OutputCredit};
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, AttachRequest, AttachResponse, DownloadOpened, ExchangeMarks,
    ExecAccepted, ExecRequest, GuestFrame, Hello, HelloAck, HostFrame, InputRefusedFrame,
    KillExecutionFrame, OpenTransferRequest, OutputStream, Ready, RequestFrame, ServiceBootstrap,
    ServiceResume, StreamOffset, TransferDigest, TransferDirection, UploadOpened,
};
use agentrun_guest_wire::{
    AgentError, AgentErrorCode, ForwardRefusal, GuestWireVersion, IdempotencyKey, canonical_json,
    encode_control, payload_length,
};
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
use crate::process::{Attached, ExitWatch, Process, ProcessTable, Reserve, Wanted};
use crate::profile::{self, Port};
use crate::refusal::{
    conflict, exhausted, indeterminate, internal, invalid, not_found, retryable, unsupported,
};
use crate::remember::{Claim, Outcome, Remembered, RememberedTable};
use crate::slots::{Slot, Slots};
use crate::transfer::{
    Download, DownloadSpan, Upload, UploadEnd, UploadLedger, UploadLookup, UploadStep, failed,
};
use crate::transport::{Transport, receive_exact};

/// The executions whose ended input a connection was told of, at most: past them it may hear of
/// one again.
const TOLD_MOST: usize = 1024;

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
    /// The peer ended its side: it sends no byte and grants none.
    peer_ended: AtomicBool,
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

    /// Holds an upload that this connection attached to. One that was closed meanwhile lets go of
    /// it: whoever takes it over finds it.
    fn hold_upload(&self, upload: &Arc<Upload>) {
        let mut uploads = self.uploads.lock();
        uploads.insert(upload.transfer_id, Arc::clone(upload));
        if self.outbox.is_closed() {
            uploads.remove(&upload.transfer_id);
            drop(uploads);
            upload.detach(self.id);
        }
    }

    /// Holds a download of this connection, as [`Connection::hold_upload`] does an upload.
    fn hold_download(&self, download: &Arc<Download>) {
        let mut downloads = self.downloads.lock();
        downloads.insert(download.transfer_id, Arc::clone(download));
        if self.outbox.is_closed() {
            download.close();
        } else if self.peer_ended.load(Ordering::Acquire) {
            download.grant(u64::MAX);
        }
    }

    /// The peer ended its side and can grant no more: what it asked for is sent whole.
    fn grant_everything(&self) {
        self.peer_ended.store(true, Ordering::Release);
        for download in self.downloads.lock().values() {
            download.grant(u64::MAX);
        }
        let attached = self.attached.lock();
        for process in attached.iter().filter_map(Weak::upgrade) {
            process.grant_all_output(self.id);
        }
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
    transfer_slots: Arc<Slots>,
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
    /// The execution's exit alone.
    Exit(Arc<Process>, ExitWatch),
    /// What becomes of an upload whose answer said this credit.
    Upload(Arc<Upload>, u64),
    /// A download's bytes.
    Download {
        download: Arc<Download>,
        source: Box<dyn DownloadSource>,
        span: DownloadSpan,
        digest: bool,
        place: Slot,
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
                transfer_slots: Slots::new(bounds.open_transfers),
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
        let outbox = Outbox::new(
            bounds.control_frames,
            bounds.output_chunks,
            bounds.output_bytes,
        );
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
            peer_ended: AtomicBool::new(false),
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
        let _ = transport.set_read_deadline(Some(bounds.hello_timeout));
        let mut reader = Reader {
            shared: Arc::clone(shared),
            connection: Arc::clone(&connection),
            keepalive,
            hello: false,
            told: HashSet::new(),
            accepted,
            accepted_uptime_us,
        };
        match reader.read() {
            Ending::Clean => {
                // A peer that ended only its side still hears its answers and its output.
                connection.grant_everything();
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
    /// The executions whose input ended, as this connection heard.
    told: HashSet<u64>,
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
        let patience = self.shared.bounds.answer_timeout;
        (self.connection.outbox.control(frame, patience)).map_err(drop)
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
            HostMessage::ExecutionInput {
                execution_id,
                offset,
                data,
                eof,
            } => self.execution_input(execution_id, offset, data, eof),
            HostMessage::Control(HostFrame::KillExecution(kill)) => self.kill(kill),
            HostMessage::Control(HostFrame::EndTransfer(end)) => {
                self.end_transfer(end.transfer_id);
                Ok(())
            }
            HostMessage::SessionInput { request_id } => self.send(&frames::error(
                Some(request_id),
                unsupported("a Windows guest has no sessions"),
            )),
            HostMessage::OutputCredit(credit) => {
                self.output_credit(credit);
                Ok(())
            }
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
        let transport = &self.connection.transport;
        let _ = transport.set_read_deadline(Some(self.shared.bounds.io_timeout));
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
        let refused = {
            let mut waiting = self.connection.request_ids.lock();
            if waiting.len() >= self.shared.bounds.jobs {
                // Their answers wait for a peer that does not read them.
                Some(exhausted("the connection's requests are full"))
            } else if waiting.insert(request_id) {
                None
            } else {
                Some(conflict(format!(
                    "request {request_id} is already in flight"
                )))
            }
        };
        if let Some(refused) = refused {
            return self.send(&frames::error(Some(request_id), refused));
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
        let offered = process.map(|process| process.offer_input(offset, data, eof));
        let (accepted, ended) = match offered {
            Some(Ok(())) => return Ok(()),
            Some(Err(refused)) => (refused.accepted, refused.ended),
            None => (0, true),
        };
        if ended {
            // Once, whatever the peer had sent before it heard.
            if self.told.len() >= TOLD_MOST {
                self.told.clear();
            }
            if !self.told.insert(execution_id) {
                return Ok(());
            }
        }
        self.send(&GuestFrame::InputRefused(InputRefusedFrame {
            execution_id,
            accepted,
            ended: ended.then_some(true),
        }))
    }

    /// The peer takes a stream of an execution that it attached to as far as the credit says.
    fn output_credit(&self, credit: OutputCredit) {
        let Some(Credited::ExecutionId(execution_id)) = credit.process else {
            return;
        };
        let stream = match pb::OutputStream::try_from(credit.stream) {
            Ok(pb::OutputStream::Stdout) => OutputStream::Stdout,
            Ok(pb::OutputStream::Stderr) => OutputStream::Stderr,
            _ => return,
        };
        let process = self.shared.processes.lock().get(execution_id);
        if let Some(process) = process {
            process.grant_output(self.connection.id, stream, credit.up_to);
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
        // One that is gone needs no kill, and its exit was told.
        let process = self.shared.processes.lock().get(kill.execution_id);
        if let Some(process) = process {
            process.kill();
        }
        Ok(())
    }

    fn file_input(&mut self, input: FileInput) -> Flow {
        let connection = &self.connection;
        let upload = connection.uploads.lock().get(&input.transfer_id).cloned();
        let Some(upload) = upload else {
            // Of one that ended or went to another connection this one heard.
            if input.transfer_id < self.shared.next_transfer.load(Ordering::Acquire) {
                return Ok(());
            }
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
            return Ok(());
        }
        match upload.receive(input.offset, input.data, input.eof) {
            UploadStep::Queued => Ok(()),
            UploadStep::StartWriter => {
                start_writer(Arc::clone(&self.shared), upload, connection.guard());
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

    /// The peer gives a transfer of this connection up.
    fn end_transfer(&self, transfer_id: u64) {
        let connection = &self.connection;
        let upload = connection.uploads.lock().remove(&transfer_id);
        if let Some(upload) = upload.filter(|upload| upload.attached_to(connection.id)) {
            forget_upload(&self.shared, &upload);
            upload.end();
        }
        if let Some(download) = connection.downloads.lock().remove(&transfer_id) {
            download.close();
        }
    }
}

/// Forgets an upload that ended without a result.
fn forget_upload<P>(shared: &Shared<P>, upload: &Arc<Upload>) {
    shared.uploads.lock().remove(upload);
}

/// Starts an upload's writer, which writes its queued bytes, records how it ended and tells it:
/// in this order, so that an open of its key after its end finds the result. Its connection stays
/// for it while the peer ended only its side.
fn start_writer<P: Platform>(shared: Arc<Shared<P>>, upload: Arc<Upload>, activity: ActivityGuard) {
    let stack = shared.bounds.thread_stack;
    let work = {
        let upload = Arc::clone(&upload);
        let shared = Arc::clone(&shared);
        move || {
            match upload.write() {
                // Whoever ended it has forgotten it.
                UploadEnd::Idle | UploadEnd::Ended => {}
                UploadEnd::Done(result) => {
                    shared.uploads.lock().complete(&upload, result);
                }
                UploadEnd::Failed(_) => forget_upload(&shared, &upload),
            }
            upload.tell();
            drop(activity);
        }
    };
    if spawn_thread("agentrun-upload", stack, work).is_err() {
        upload.refuse(exhausted("cannot start the upload's writer"));
        forget_upload(&shared, &upload);
        upload.tell();
    }
}

fn run_job<P: Platform>(mut job: Job<P>) {
    let outcome = if job.request.remembered() {
        remembered(&job)
    } else {
        handle(&job).map_err(|failure| failure.error)
    };
    // The work is done: a peer that does not read its answer holds no place of the others.
    drop(job.slot.take());
    let connection = Arc::clone(&job.connection);
    let outbox = Arc::clone(&connection.outbox);
    let (frame, then) = match outcome {
        Ok(handled) => (
            frames::response(job.request_id, handled.answer),
            handled.then,
        ),
        Err(error) => (frames::error(Some(job.request_id), error), None),
    };
    let answered = frames::control(&frame).is_some_and(|frame| outbox.data(frame).is_ok());
    // Its ID is free while its output follows.
    connection.request_ids.lock().remove(&job.request_id);
    match then {
        None => {}
        Some(Then::Attach(process, generation)) => {
            if answered {
                connection.track(&process);
                if connection.peer_ended.load(Ordering::Acquire) {
                    process.grant_all_output(connection.id);
                }
                process.forward(generation, &outbox, job.shared.bounds.output_read_bytes);
            } else {
                process.detach(connection.id);
            }
        }
        Some(Then::Exit(process, watch)) => {
            if answered {
                connection.track(&process);
                watch.follow(&outbox);
            }
        }
        // Without the answer its connection is gone, and it waits for another.
        Some(Then::Upload(upload, credit)) => {
            if answered {
                upload.announce(connection.id, credit);
            }
        }
        Some(Then::Download {
            download,
            mut source,
            span,
            digest,
            place,
        }) => {
            download.send(
                &mut *source,
                span,
                digest,
                &outbox,
                job.shared.bounds.download_chunk,
            );
            let mut downloads = connection.downloads.lock();
            downloads.remove(&download.transfer_id);
            drop(downloads);
            drop(place);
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
            Ok(Outcome::Answer(remembered)) => replay(job, remembered),
            Ok(Outcome::Unchanged(error)) => Err(error),
            Ok(Outcome::Indeterminate) => Err(indeterminate(
                "the outcome of the request under this key cannot be known",
            )),
            Err(_) => Err(internal("the request under this key stopped")),
        },
        Claim::Answer(remembered) => replay(job, remembered),
        Claim::Conflict => Err(conflict("the key holds a different request")),
        Claim::Indeterminate => Err(indeterminate(
            "the outcome of the request under this key cannot be known",
        )),
        Claim::Exhausted => Err(exhausted("remembered keys are full")),
    }
}

/// Answers a remembered outcome. A remembered start attaches this connection from the first byte
/// kept; one whose execution was forgotten since has nothing to follow, and says so.
fn replay<P: Platform>(job: &Job<P>, remembered: Remembered) -> Result<Handled, AgentError> {
    let mut answer = remembered.answer;
    let Some(id) = remembered.started else {
        return Ok(Handled::answer(answer));
    };
    let process = (job.shared.processes.lock().get(id))
        .ok_or_else(|| not_found("the process that this request started is forgotten"))?;
    let window = match &job.request {
        AgentRequest::Execute(request) => request.output_window,
        _ => None,
    };
    let attached = attached(job, &process, &[], window);
    if let AgentResponse::ExecAccepted(accepted) = &mut answer {
        accepted.input_credit = Some(attached.input_credit);
    }
    Ok(Handled {
        answer,
        then: Some(Then::Attach(process, attached.generation)),
        started: Some(id),
    })
}

/// Attaches the job's connection to `process`.
fn attached<P>(
    job: &Job<P>,
    process: &Process,
    offsets: &[StreamOffset],
    window: Option<u64>,
) -> Attached {
    let outbox = Arc::clone(&job.connection.outbox);
    process.attach(job.connection.id, outbox, Wanted { offsets, window })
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
    let reserved = shared.processes.lock().reserve(request.name.as_deref());
    let reservation = match reserved {
        Ok(reservation) => reservation,
        // Its client keeps it: whoever wants its output attaches.
        Err(Reserve::NameRunning(running)) => {
            return Ok(Handled::answer(AgentResponse::ExecAccepted(ExecAccepted {
                started: false,
                execution_id: running,
                input_credit: None,
            })));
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
    let attached = attached(job, &process, &[], request.output_window);
    Ok(Handled {
        answer: AgentResponse::ExecAccepted(ExecAccepted {
            started: true,
            execution_id: id,
            input_credit: Some(attached.input_credit),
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
    if request.exit_only == Some(true) {
        let watch = process
            .watch(job.shared.bounds.exit_watches)
            .ok_or_else(|| exhausted("the execution's exit is waited for at its bound"))?;
        let (input_offset, exit_code) = process.standing();
        return Ok(Handled {
            answer: AgentResponse::Attached(AttachResponse {
                kind: request.kind,
                id: request.id,
                output: Vec::new(),
                input_offset,
                exit_code,
                input_credit: None,
            }),
            then: Some(Then::Exit(process, watch)),
            started: None,
        });
    }
    let held = request.output.as_deref().unwrap_or_default();
    let attached = attached(job, &process, held, request.output_window);
    Ok(Handled {
        answer: AgentResponse::Attached(AttachResponse {
            kind: request.kind,
            id: request.id,
            output: attached.output,
            input_offset: attached.input_offset,
            exit_code: attached.exit_code,
            input_credit: Some(attached.input_credit),
        }),
        then: Some(Then::Attach(process, attached.generation)),
        started: None,
    })
}

/// A place for one more transfer: at the bound, that of the upload without a connection longest.
fn place_for_transfer<P>(shared: &Shared<P>) -> Result<Slot, AgentError> {
    if let Some(place) = shared.transfer_slots.take() {
        return Ok(place);
    }
    let reclaimed = {
        let mut ledger = shared.uploads.lock();
        let oldest = ledger.longest_detached();
        oldest.filter(|upload| ledger.remove(upload))
    };
    if let Some(upload) = reclaimed {
        upload.end();
    }
    (shared.transfer_slots.take()).ok_or_else(|| exhausted("open transfers are full"))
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
            let place = place_for_transfer(shared)?;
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
                // Attached before another can find it: it never waits for a connection in vain.
                let opened = attach_upload(connection, &upload);
                ledger.insert(upload, place);
                Ok(opened)
            }
        }
        TransferDirection::Download(download) => {
            let place = place_for_transfer(shared)?;
            let (source, size) = shared.platform.open_download(&request.path)?;
            let offset = download.offset.unwrap_or(0);
            let span = DownloadSpan::of(offset, download.length, size)?;
            let transfer_id = shared.next_transfer.fetch_add(1, Ordering::AcqRel);
            let opened = Arc::new(Download::new(
                transfer_id,
                offset.saturating_add(download.window),
            ));
            connection.hold_download(&opened);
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
                    place,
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
        UploadLookup::Open(upload) => Some(attach_upload(connection, &upload)),
    }
}

/// Attaches `upload` to `connection`, and answers where it stands.
fn attach_upload(connection: &Connection, upload: &Arc<Upload>) -> Handled {
    let (offset, credit) = upload.attach(connection.id, Arc::clone(&connection.outbox));
    connection.hold_upload(upload);
    Handled {
        answer: AgentResponse::UploadOpened(UploadOpened {
            transfer_id: upload.transfer_id,
            offset,
            credit,
        }),
        then: Some(Then::Upload(Arc::clone(upload), credit)),
        started: None,
    }
}
