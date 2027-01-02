//! An in-memory guest for the agent core: a platform whose processes are scripted tasks over
//! duplex pipes, and a host client that speaks the wire over another duplex pipe.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use agentrun_agent_core::{
    Agent, AnswerData, BoxFuture, ConnectionSlot, DownloadSource, ExitInfo, FileChange,
    FileWatcher, GuestPlatform, LaunchKind, LaunchSpec, PlatformOperation, ProcessControl,
    ReadyEvidence, Signal, SpawnError, SpawnedProcess, UploadOpen, UploadSink,
};
use agentrun_agent_state::{AgentBounds, SeedPlan};
use agentrun_guest_wire::agent::v1::output_credit::Process as Credited;
use agentrun_guest_wire::agent::v1::{
    self as pb, ExecutionInput, FileCredit, FileInput, GuestEnvelope, HostEnvelope, OutputCredit,
    SessionInput, guest_envelope, host_envelope,
};
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, ApplicationPhase, ApplicationStatus, BootMarks, FileStatRequest,
    FileStatResponse, FileWatchRequest, GuestFrame, HostFrame, IdleReclaim, MemoryMetricScope,
    MetricsResponse, OutputStream, QuiesceGuestResponse, Ready, RootfsState, RootfsTransport,
    ThawGuestResponse, WorkspaceDiffResponse,
};
use agentrun_guest_wire::{
    AgentError, AgentErrorCode, GuestWireVersion, Hello, HelloAck, RestoreSeed, encode_control,
};
use bytes::Bytes;
use parking_lot::Mutex;
use prost::Message;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, ReadHalf, WriteHalf};
use tokio::sync::{Notify, mpsc, oneshot};

/// How long a test waits for any one frame. A frame can stand behind the agent's disk sync (an
/// atomic upload commits with one), which a loaded host's disk holds for tens of seconds: the
/// bound is spent only by a test that fails, so it is generous.
pub const WAIT: Duration = Duration::from_secs(90);

/// An answer as the wire spells it: its name and its payload, for a test to read.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub operation: String,
    pub payload: Option<Value>,
}

impl From<AgentResponse> for Answer {
    fn from(response: AgentResponse) -> Answer {
        let value = serde_json::to_value(&response).unwrap();
        Answer {
            operation: value["operation"].as_str().unwrap().to_string(),
            payload: value.get("payload").cloned(),
        }
    }
}

/// What the platform did, for the tests to check.
#[derive(Default)]
pub struct Record {
    pub seeds: Mutex<Vec<SeedPlan>>,
    pub spawns: Mutex<Vec<LaunchSpec>>,
    pub signals: Mutex<Vec<(u32, Signal)>>,
    pub resizes: Mutex<Vec<(u32, u16, u16)>>,
    pub reaped: Mutex<Vec<u32>>,
    /// The processes that left something running after their end.
    pub left: Mutex<std::collections::HashSet<u32>>,
    /// Signals sent to a process that was reaped.
    pub after_reap: AtomicU32,
    pub blocking: Mutex<Vec<(String, String)>>,
    /// What hellos said of a resting guest, in their order.
    pub resting: Mutex<Vec<String>>,
}

/// The guest's disk, which stands still while a test holds it: every call to it waits.
#[derive(Default)]
pub struct Disk {
    still: Mutex<bool>,
    moves: parking_lot::Condvar,
    waiting: AtomicU32,
}

impl Disk {
    /// Holds the disk until the answer is dropped, with a test that fails too: a runtime waits
    /// for its blocked threads.
    pub fn hold(self: &Arc<Disk>) -> StillDisk {
        *self.still.lock() = true;
        StillDisk(Arc::clone(self))
    }

    fn call(&self) {
        let mut still = self.still.lock();
        self.waiting.fetch_add(1, Ordering::AcqRel);
        while *still {
            self.moves.wait(&mut still);
        }
        self.waiting.fetch_sub(1, Ordering::AcqRel);
    }

    /// Waits until `calls` calls stand in the disk.
    pub async fn stands(&self, calls: u32) {
        let reached = async {
            while self.waiting.load(Ordering::Acquire) < calls {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        };
        tokio::time::timeout(WAIT, reached)
            .await
            .expect("calls that wait for the disk");
    }
}

/// A disk that stands still.
pub struct StillDisk(Arc<Disk>);

impl Drop for StillDisk {
    fn drop(&mut self) {
        *self.0.still.lock() = false;
        self.0.moves.notify_all();
    }
}

/// An upload's file on the disk.
struct OnDisk {
    file: Box<dyn UploadSink>,
    disk: Arc<Disk>,
}

impl UploadSink for OnDisk {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> std::io::Result<()> {
        self.disk.call();
        self.file.write_at(offset, data)
    }

    fn commit(self: Box<Self>) -> std::io::Result<()> {
        self.disk.call();
        self.file.commit()
    }

    fn abort(self: Box<Self>) {
        self.file.abort();
    }
}

/// The scripted guest.
pub struct FakePlatform {
    /// The disk under its files.
    pub disk: Arc<Disk>,
    pub record: Arc<Record>,
    pub fail_seed: AtomicBool,
    pub gate: Arc<Notify>,
    /// While set, a write-back of a disk does not end.
    pub write_backs_hang: Mutex<bool>,
    pub write_backs_go: parking_lot::Condvar,
    /// The sandbox's environment.
    pub environment: Mutex<Vec<(String, String)>>,
    /// Whether the guest takes what a hello says of its rest.
    pub rests: AtomicBool,
    /// The restore that a binding on another port gave the guest.
    pub bound_restore: Mutex<Option<String>>,
    /// What each file watch to come tells; without one the guest watches no files.
    pub watches: Mutex<Vec<mpsc::UnboundedReceiver<Vec<FileChange>>>>,
    next_pid: AtomicU32,
}

/// A file watch that tells what a test says, and fails where the test is over with it.
struct FakeWatcher(mpsc::UnboundedReceiver<Vec<FileChange>>);

impl FileWatcher for FakeWatcher {
    fn next(
        &mut self,
    ) -> Pin<Box<dyn Future<Output = std::io::Result<Vec<FileChange>>> + Send + '_>> {
        Box::pin(async {
            let told = self.0.recv().await;
            told.ok_or_else(|| std::io::Error::other("the watch broke"))
        })
    }
}

impl FakePlatform {
    pub fn new() -> FakePlatform {
        FakePlatform {
            disk: Arc::default(),
            record: Arc::new(Record::default()),
            fail_seed: AtomicBool::new(false),
            gate: Arc::new(Notify::new()),
            write_backs_hang: Mutex::new(false),
            write_backs_go: parking_lot::Condvar::new(),
            environment: Mutex::default(),
            rests: AtomicBool::new(true),
            bound_restore: Mutex::default(),
            watches: Mutex::default(),
            next_pid: AtomicU32::new(100),
        }
    }
}

struct FakeControl {
    pid: u32,
    record: Arc<Record>,
    signals: mpsc::UnboundedSender<Signal>,
    exit: Mutex<Option<oneshot::Receiver<ExitInfo>>>,
}

impl ProcessControl for FakeControl {
    fn signal(&self, signal: Signal) -> std::io::Result<()> {
        self.record.signals.lock().push((self.pid, signal));
        if self.record.reaped.lock().contains(&self.pid) {
            self.record.after_reap.fetch_add(1, Ordering::AcqRel);
        }
        let _ = self.signals.send(signal);
        Ok(())
    }

    fn resize(&self, rows: u16, columns: u16) -> std::io::Result<()> {
        self.record.resizes.lock().push((self.pid, rows, columns));
        Ok(())
    }

    fn exited(&self) -> BoxFuture<ExitInfo> {
        let exit = self.exit.lock().take();
        Box::pin(async move {
            match exit {
                Some(exit) => (exit.await).unwrap_or_else(|_| ExitInfo::unknown("no exit")),
                None => std::future::pending().await,
            }
        })
    }

    fn reap(&self) {
        self.record.reaped.lock().push(self.pid);
    }

    fn end_left(&self) -> bool {
        self.record.left.lock().remove(&self.pid)
    }
}

fn signal_code(signal: Signal) -> i64 {
    match signal {
        Signal::Terminate => 143,
        Signal::Kill => 137,
    }
}

/// One scripted process: `echo WORDS`, `cat`, `sleep`, `exit CODE`, `spew BYTES`, `stderr
/// WORDS`, `ignore-term`, `leave MS`: a leader that says `now` and ends, and leaves a program
/// that says `late` on the same stream after `MS`; `broken MS WORDS`: a leader that fails with
/// `WORDS` on its standard error, which a program it left holds open for `MS`; `last MS`: one that
/// ends well after `MS`.
async fn run_program(
    argv: Vec<String>,
    mut stdin: DuplexStream,
    mut stdout: DuplexStream,
    mut stderr: Option<DuplexStream>,
    mut signals: mpsc::UnboundedReceiver<Signal>,
    exit: oneshot::Sender<ExitInfo>,
) {
    let code = match argv[0].as_str() {
        "echo" => {
            let line = format!("{}\n", argv[1..].join(" "));
            let _ = stdout.write_all(line.as_bytes()).await;
            0
        }
        "stderr" => {
            let line = format!("{}\n", argv[1..].join(" "));
            if let Some(stderr) = &mut stderr {
                let _ = stderr.write_all(line.as_bytes()).await;
            }
            3
        }
        "exit" => argv[1].parse().unwrap(),
        "broken" => {
            let held = Duration::from_millis(argv[1].parse().unwrap());
            if let Some(stderr) = &mut stderr {
                let _ = stderr.write_all(argv[2..].join(" ").as_bytes()).await;
            }
            let _ = exit.send(ExitInfo::ended(3));
            tokio::time::sleep(held).await;
            return;
        }
        "last" => {
            let wait = Duration::from_millis(argv[1].parse().unwrap());
            tokio::select! {
                () = tokio::time::sleep(wait) => 0,
                signal = signals.recv() => signal.map_or(0, signal_code),
            }
        }
        "leave" => {
            let wait = std::time::Duration::from_millis(argv[1].parse().unwrap());
            let _ = stdout.write_all(b"now\n").await;
            let _ = exit.send(ExitInfo::ended(0));
            tokio::time::sleep(wait).await;
            let _ = stdout.write_all(b"late\n").await;
            return;
        }
        "spew" => {
            let bytes: usize = argv[1].parse().unwrap();
            let chunk = vec![b'x'; 4096];
            let mut left = bytes;
            while left > 0 {
                let n = left.min(chunk.len());
                if stdout.write_all(&chunk[..n]).await.is_err() {
                    break;
                }
                left -= n;
            }
            0
        }
        "cat" => {
            let mut buffer = [0u8; 4096];
            loop {
                tokio::select! {
                    read = stdin.read(&mut buffer) => match read {
                        Ok(0) | Err(_) => break 0,
                        Ok(n) => { let _ = stdout.write_all(&buffer[..n]).await; }
                    },
                    signal = signals.recv() => break signal.map_or(0, signal_code),
                }
            }
        }
        "ignore-term" => loop {
            match signals.recv().await {
                Some(Signal::Kill) | None => break 137,
                Some(Signal::Terminate) => {}
            }
        },
        _ => signals.recv().await.map_or(0, signal_code),
    };
    drop(stdout);
    drop(stderr);
    let _ = exit.send(ExitInfo::ended(code));
}

impl GuestPlatform for FakePlatform {
    fn build(&self) -> String {
        "agentrun-agent test".to_string()
    }

    fn ready_evidence(&self) -> ReadyEvidence {
        ReadyEvidence {
            boot: BootMarks {
                agent_start_uptime_us: 1000,
                ready_uptime_us: 2000,
            },
            rootfs: RootfsState {
                transport: RootfsTransport::Block,
                device: "vda".to_string(),
                source: "/dev/vda".to_string(),
                filesystem: "ext4".to_string(),
                read_only: false,
                dax: false,
                lower: None,
            },
            vm_generation_device: true,
            hooks: None,
        }
    }

    fn uptime_us(&self) -> u64 {
        5000
    }

    fn take_seed(&self, plan: &SeedPlan) -> Result<(), AgentError> {
        if self.fail_seed.load(Ordering::Acquire) {
            return Err(agentrun_agent_core::internal("the clock cannot be set"));
        }
        self.record.seeds.lock().push(plan.clone());
        Ok(())
    }

    fn bound_restore_id(&self) -> Option<String> {
        self.bound_restore.lock().clone()
    }

    fn trim_free_lists_every(&self, secs: u32) {
        self.record.resting.lock().push(format!("lists {secs}"));
    }

    fn reclaim_idle_caches(&self, when: IdleReclaim) -> Result<(), AgentError> {
        if when.after_secs != 0 && !self.rests.load(Ordering::Acquire) {
            return Err(agentrun_agent_core::unsupported("no caches"));
        }
        let mut resting = self.record.resting.lock();
        resting.push(format!("caches {}", when.after_secs));
        Ok(())
    }

    fn sandbox_environment(&self) -> Vec<(String, String)> {
        self.environment.lock().clone()
    }

    fn spawn(&self, spec: LaunchSpec) -> BoxFuture<Result<SpawnedProcess, SpawnError>> {
        self.record.spawns.lock().push(spec.clone());
        let pid = self.next_pid.fetch_add(1, Ordering::AcqRel);
        let record = Arc::clone(&self.record);
        let gate = Arc::clone(&self.gate);
        Box::pin(async move {
            match spec.argv[0].as_str() {
                "missing" => {
                    return Err(SpawnError::refused(agentrun_agent_core::invalid(
                        "no such program",
                    )));
                }
                "lost" => {
                    return Err(SpawnError {
                        error: agentrun_agent_core::internal("the child could not be driven"),
                        indeterminate: true,
                    });
                }
                "gated" => gate.notified().await,
                _ => {}
            }
            let argv = if spec.argv[0] == "gated" {
                spec.argv[1..].to_vec()
            } else {
                spec.argv.clone()
            };
            let (stdin_agent, stdin_process) = tokio::io::duplex(64 * 1024);
            let (stdout_process, stdout_agent) = tokio::io::duplex(64 * 1024);
            let (signals_tx, signals_rx) = mpsc::unbounded_channel();
            let (exit_tx, exit_rx) = oneshot::channel();
            let (outputs, stderr_process): (Vec<_>, _) = match spec.kind {
                LaunchKind::Pipes => {
                    let (stderr_process, stderr_agent) = tokio::io::duplex(64 * 1024);
                    (
                        vec![
                            (
                                OutputStream::Stdout,
                                Box::new(stdout_agent) as agentrun_agent_core::ProcessOutput,
                            ),
                            (
                                OutputStream::Stderr,
                                Box::new(stderr_agent) as agentrun_agent_core::ProcessOutput,
                            ),
                        ],
                        Some(stderr_process),
                    )
                }
                LaunchKind::Pty { .. } => (
                    vec![(
                        OutputStream::Pty,
                        Box::new(stdout_agent) as agentrun_agent_core::ProcessOutput,
                    )],
                    None,
                ),
            };
            tokio::spawn(run_program(
                argv,
                stdin_process,
                stdout_process,
                stderr_process,
                signals_rx,
                exit_tx,
            ));
            Ok(SpawnedProcess {
                pid,
                input: Some(Box::new(stdin_agent)),
                outputs,
                control: Box::new(FakeControl {
                    pid,
                    record,
                    signals: signals_tx,
                    exit: Mutex::new(Some(exit_rx)),
                }),
            })
        })
    }

    fn open_upload(&self, open: &UploadOpen) -> Result<Box<dyn UploadSink>, AgentError> {
        Ok(Box::new(OnDisk {
            file: agentrun_agent_core::files::open_upload(open)?,
            disk: Arc::clone(&self.disk),
        }))
    }

    fn open_download(&self, path: &str) -> Result<(Box<dyn DownloadSource>, u64), AgentError> {
        agentrun_agent_core::files::open_download(path)
    }

    fn stat(&self, request: &FileStatRequest) -> Result<FileStatResponse, AgentError> {
        self.disk.call();
        agentrun_agent_core::files::stat(request)
    }

    fn watch_files(&self, _request: &FileWatchRequest) -> Result<Box<dyn FileWatcher>, AgentError> {
        match self.watches.lock().pop() {
            Some(told) => Ok(Box::new(FakeWatcher(told))),
            None => Err(agentrun_agent_core::unsupported("no file is watched")),
        }
    }

    fn operate(
        &self,
        operation: PlatformOperation,
    ) -> BoxFuture<Result<AgentResponse, AgentError>> {
        let gate = Arc::clone(&self.gate);
        Box::pin(async move {
            match operation.request {
                AgentRequest::GetMetrics => Ok(AgentResponse::Metrics(MetricsResponse {
                    load1_milli: 0,
                    mem_available_bytes: 0,
                    mem_total_bytes: 0,
                    memory_scope: MemoryMetricScope::GuestVisibleNotHostResident,
                    process_count: 1,
                    uptime_us: 5000,
                    oom_kills: 0,
                    recent_oom_kills: Vec::new(),
                    supervised: Vec::new(),
                    hooks: None,
                })),
                AgentRequest::GetApplication => {
                    gate.notified().await;
                    Ok(AgentResponse::Application(ApplicationStatus {
                        generation: 1,
                        phase: ApplicationPhase::Absent,
                        environment_epoch: "e".to_string(),
                        environment_revision: 0,
                        execution_id: None,
                        failure: None,
                        exit_code: None,
                        last_output: None,
                        operation_id: None,
                    }))
                }
                request => Err(agentrun_agent_core::unsupported(format!(
                    "no {}",
                    request.operation()
                ))),
            }
        })
    }

    fn operate_streaming(
        &self,
        operation: PlatformOperation,
        mut data: AnswerData,
    ) -> BoxFuture<Result<AgentResponse, AgentError>> {
        Box::pin(async move {
            let AgentRequest::DiffWorkspace(request) = operation.request else {
                return Err(agentrun_agent_core::unsupported("no such stream"));
            };
            // In two parts, the first of which fills more than one frame.
            let first = vec![b'a'; AnswerData::CHUNK + 1];
            data.send(first.into()).await.unwrap();
            data.send(Bytes::from_static(b"end")).await.unwrap();
            if request.workspace_id == "breaks-off" {
                return Err(agentrun_agent_core::internal("it broke off"));
            }
            Ok(AgentResponse::WorkspaceDiff(WorkspaceDiffResponse {
                bytes: AnswerData::CHUNK as u64 + 4,
                workspace_id: request.workspace_id,
            }))
        })
    }

    fn operate_blocking(&self, operation: PlatformOperation) -> Result<AgentResponse, AgentError> {
        let thread = std::thread::current().name().unwrap_or("").to_string();
        self.record
            .blocking
            .lock()
            .push((operation.name().to_string(), thread));
        match operation.request {
            AgentRequest::QuiesceGuest(_) => {
                Ok(AgentResponse::GuestQuiesced(QuiesceGuestResponse {
                    frozen: vec!["/".to_string()],
                    taken_at: 0,
                    thaws_at_reseed: Some(true),
                }))
            }
            AgentRequest::ThawGuest(_) => Ok(AgentResponse::GuestThawed(ThawGuestResponse {
                thawed: vec!["/".to_string()],
            })),
            AgentRequest::WriteBackBlock(request) => {
                let mut hang = self.write_backs_hang.lock();
                while *hang {
                    self.write_backs_go.wait(&mut hang);
                }
                Ok(AgentResponse::BlockWrittenBack(
                    agentrun_guest_wire::operations::WriteBackBlockResponse { name: request.name },
                ))
            }
            request => Err(agentrun_agent_core::unsupported(format!(
                "no {}",
                request.operation()
            ))),
        }
    }
}

/// An agent over a fresh scripted guest.
pub fn agent(bounds: AgentBounds) -> (Agent<FakePlatform>, Arc<Record>) {
    let platform = Arc::new(FakePlatform::new());
    let record = Arc::clone(&platform.record);
    (Agent::new(platform, bounds), record)
}

/// One frame the agent sent.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Control(GuestFrame),
    ExecutionOutput {
        id: u64,
        stream: i32,
        offset: u64,
        data: Bytes,
    },
    SessionOutput {
        id: u64,
        stream: i32,
        offset: u64,
        data: Bytes,
    },
    FileOutput {
        id: u64,
        offset: u64,
        data: Bytes,
    },
    FileCredit {
        id: u64,
        up_to: u64,
    },
    ResponseData {
        id: u64,
        offset: u64,
        data: Bytes,
    },
}

/// The host's end of one connection.
pub struct Client {
    reader: ReadHalf<DuplexStream>,
    writer: WriteHalf<DuplexStream>,
    next_request: u64,
    /// How far the agent takes the input of each execution, as it last said after the start.
    pub input_credit: HashMap<u64, u64>,
}

impl Client {
    /// Connects to `agent` over an in-memory pipe.
    pub fn connect<P: GuestPlatform>(agent: &Agent<P>) -> Client {
        let slot = agent.admit_connection().expect("a connection slot");
        Client::served(agent, slot)
    }

    /// Connects to `agent` with the slot that its port gave.
    pub fn served<P: GuestPlatform>(agent: &Agent<P>, slot: ConnectionSlot) -> Client {
        let (host, guest) = tokio::io::duplex(4 << 20);
        let agent = agent.clone();
        tokio::spawn(async move { agent.serve(guest, slot, 42).await });
        let (reader, writer) = tokio::io::split(host);
        Client {
            reader,
            writer,
            next_request: 1,
            input_credit: HashMap::new(),
        }
    }

    pub async fn send_raw(&mut self, bytes: &[u8]) {
        self.writer.write_all(bytes).await.unwrap();
    }

    pub async fn send(&mut self, frame: &HostFrame) {
        let bytes = encode_control(frame).unwrap();
        self.send_raw(&bytes).await;
    }

    pub async fn send_envelope(&mut self, payload: host_envelope::Payload) {
        let envelope = HostEnvelope {
            payload: Some(payload),
        };
        let mut bytes = (envelope.encoded_len() as u32).to_be_bytes().to_vec();
        envelope.encode(&mut bytes).unwrap();
        self.send_raw(&bytes).await;
    }

    pub async fn close(&mut self) {
        self.writer.shutdown().await.unwrap();
    }

    pub async fn hello_with(&mut self, hello: Hello) -> (HelloAck, Option<GuestFrame>) {
        self.send(&HostFrame::Hello(hello)).await;
        let ack = match self.next().await {
            Some(Event::Control(GuestFrame::HelloAck(ack))) => ack,
            other => panic!("no hello_ack: {other:?}"),
        };
        let then = match self.next().await {
            Some(Event::Control(frame)) => Some(frame),
            None => None,
            other => panic!("not a control frame: {other:?}"),
        };
        (ack, then)
    }

    pub async fn hello(&mut self) -> Ready {
        let (_, ready) = self
            .hello_with(Hello {
                wire: GuestWireVersion::CURRENT,
                restore: None,
                reclaim_min_age_ms: None,
                trim_free_lists_secs: None,
                idle_reclaim: None,
            })
            .await;
        match ready {
            Some(GuestFrame::Ready(ready)) => ready,
            other => panic!("no ready: {other:?}"),
        }
    }

    pub async fn seeded_hello(
        &mut self,
        machine_id: &str,
        clock: u64,
    ) -> (HelloAck, Option<GuestFrame>) {
        self.hello_with(Hello {
            wire: GuestWireVersion::CURRENT,
            restore: Some(RestoreSeed {
                machine_id: machine_id.to_string(),
                wall_clock_unix_nanos: clock,
            }),
            reclaim_min_age_ms: None,
            trim_free_lists_secs: None,
            idle_reclaim: None,
        })
        .await
    }

    /// Sends a request as JSON, whether or not the schema holds it; answers its ID.
    pub async fn request(&mut self, key: &str, operation: &str, payload: Option<Value>) -> u64 {
        let request_id = self.next_request;
        self.next_request += 1;
        let mut request = json!({"operation": operation});
        if let Some(payload) = payload {
            request["payload"] = payload;
        }
        let frame = json!({
            "op": "request",
            "request_id": request_id,
            "idempotency_key": key,
            "request": request,
        });
        self.send_envelope(host_envelope::Payload::ControlJson(
            serde_json::to_vec(&frame).unwrap(),
        ))
        .await;
        request_id
    }

    pub async fn execution_input(&mut self, id: u64, offset: u64, data: &[u8], eof: bool) {
        self.send_envelope(host_envelope::Payload::ExecutionInput(ExecutionInput {
            execution_id: id,
            data: Bytes::copy_from_slice(data),
            eof,
            offset,
        }))
        .await;
    }

    pub async fn session_input(
        &mut self,
        request_id: u64,
        id: u64,
        offset: u64,
        data: &[u8],
        eof: bool,
    ) {
        self.send_envelope(host_envelope::Payload::SessionInput(SessionInput {
            request_id,
            idempotency_key: format!("input-{request_id}"),
            session_id: id,
            data: Bytes::copy_from_slice(data),
            eof,
            offset,
        }))
        .await;
    }

    pub async fn file_input(&mut self, id: u64, offset: u64, data: &[u8], eof: bool) {
        self.send_envelope(host_envelope::Payload::FileInput(FileInput {
            transfer_id: id,
            data: Bytes::copy_from_slice(data),
            eof,
            offset,
        }))
        .await;
    }

    pub async fn file_credit(&mut self, id: u64, up_to: u64) {
        self.send_envelope(host_envelope::Payload::FileCredit(FileCredit {
            transfer_id: id,
            up_to,
        }))
        .await;
    }

    /// Takes stream `stream` of execution `id` up to `up_to`.
    pub async fn output_credit(&mut self, id: u64, stream: OutputStream, up_to: u64) {
        self.send_envelope(host_envelope::Payload::OutputCredit(OutputCredit {
            process: Some(Credited::ExecutionId(id)),
            stream: match stream {
                OutputStream::Stdout => pb::OutputStream::Stdout,
                OutputStream::Stderr => pb::OutputStream::Stderr,
                OutputStream::Pty => pb::OutputStream::Pty,
            } as i32,
            up_to,
        }))
        .await;
    }

    /// The next frame, or `None` once the agent closed the connection. The credit for input is
    /// kept and is no event.
    pub async fn next(&mut self) -> Option<Event> {
        tokio::time::timeout(WAIT, self.read_event())
            .await
            .expect("the agent sent nothing in time")
    }

    /// Whether the agent sends nothing within `wait`.
    pub async fn quiet_for(&mut self, wait: Duration) -> bool {
        tokio::time::timeout(wait, self.read_event()).await.is_err()
    }

    async fn read_event(&mut self) -> Option<Event> {
        loop {
            match self.read_envelope().await?.payload.unwrap() {
                guest_envelope::Payload::ExecutionCredit(credit) => {
                    let before = self.input_credit.insert(credit.execution_id, credit.up_to);
                    assert!(before.unwrap_or(0) < credit.up_to, "a credit fell");
                }
                guest_envelope::Payload::SessionCredit(_) => {}
                payload => return Some(event_of(payload)),
            }
        }
    }

    async fn read_envelope(&mut self) -> Option<GuestEnvelope> {
        let mut header = [0u8; 4];
        if self.reader.read_exact(&mut header).await.is_err() {
            return None;
        }
        let length = u32::from_be_bytes(header) as usize;
        let mut payload = vec![0u8; length];
        self.reader.read_exact(&mut payload).await.ok()?;
        Some(GuestEnvelope::decode(&payload[..]).unwrap())
    }

    /// The answer or refusal of request `request_id`; other frames before it are kept.
    pub async fn outcome(
        &mut self,
        request_id: u64,
        others: &mut Vec<Event>,
    ) -> Result<Answer, AgentError> {
        loop {
            match self.next().await {
                Some(Event::Control(GuestFrame::Response(response)))
                    if response.request_id == request_id =>
                {
                    return Ok(response.response.into());
                }
                Some(Event::Control(GuestFrame::Error(error)))
                    if error.request_id == Some(request_id) =>
                {
                    return Err(error.error);
                }
                Some(other) => others.push(other),
                None => panic!("the connection ended before request {request_id} was answered"),
            }
        }
    }

    pub async fn answer(&mut self, request_id: u64) -> Answer {
        let mut others = Vec::new();
        let answer = self.outcome(request_id, &mut others).await;
        assert!(others.is_empty(), "frames before the answer: {others:?}");
        answer.expect("an answer")
    }

    pub async fn refusal(&mut self, request_id: u64) -> AgentError {
        let mut others = Vec::new();
        let error = self.outcome(request_id, &mut others).await;
        assert!(others.is_empty(), "frames before the refusal: {others:?}");
        error.expect_err("a refusal")
    }

    /// Collects an execution's or a session's output by stream until its exit frame.
    pub async fn until_exit(&mut self) -> (Vec<u8>, Vec<u8>, GuestFrame) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        loop {
            match self.next().await {
                Some(Event::ExecutionOutput {
                    stream,
                    offset,
                    data,
                    ..
                })
                | Some(Event::SessionOutput {
                    stream,
                    offset,
                    data,
                    ..
                }) => {
                    let target = if stream == 2 { &mut err } else { &mut out };
                    assert_eq!(offset as usize, target.len(), "output out of order");
                    target.extend_from_slice(&data);
                }
                Some(Event::Control(
                    frame @ (GuestFrame::Exit(_) | GuestFrame::SessionExit(_)),
                )) => {
                    return (out, err, frame);
                }
                Some(other) => panic!("unexpected frame: {other:?}"),
                None => panic!("the connection ended before the exit"),
            }
        }
    }
}

fn event_of(payload: guest_envelope::Payload) -> Event {
    match payload {
        guest_envelope::Payload::ControlJson(json) => {
            Event::Control(serde_json::from_slice(&json).unwrap())
        }
        guest_envelope::Payload::ExecutionOutput(output) => Event::ExecutionOutput {
            id: output.execution_id,
            stream: output.stream,
            offset: output.offset,
            data: output.data,
        },
        guest_envelope::Payload::SessionOutput(output) => Event::SessionOutput {
            id: output.session_id,
            stream: output.stream,
            offset: output.offset,
            data: output.data,
        },
        guest_envelope::Payload::FileOutput(output) => Event::FileOutput {
            id: output.transfer_id,
            offset: output.offset,
            data: output.data,
        },
        guest_envelope::Payload::FileCredit(credit) => Event::FileCredit {
            id: credit.transfer_id,
            up_to: credit.up_to,
        },
        guest_envelope::Payload::ResponseData(data) => Event::ResponseData {
            id: data.request_id,
            offset: data.offset,
            data: data.data,
        },
        other => panic!("unexpected frame {other:?}"),
    }
}

pub fn code(error: &AgentError) -> AgentErrorCode {
    error.code
}
