//! The guests' workload: the agent core behind each simulated VM's agent port, over a platform
//! of host processes. The simulated backend's own agent answers readiness and the node's
//! lifecycle requests but runs no workload, so exec, file transfers and PTY sessions are served
//! by this mock behind the agent core's platform interface: commands run as processes of this
//! host and each VM's files live under a directory of its own, its `/`.
//!
//! What it answers for the node's lifecycle requests is what the simulated guest answers:
//! reclaim steps that ran, the CPUs and memory asked for, and a declared application running
//! (none is launched). Each guest holds a hook at each
//! point, which the agent core runs as it runs a template's; [`Controls`] make a hook fail or
//! hold, as a test double of the guest.
//!
//! The double runs no tools (the simulated backend boots no tools drive), so it stands in for
//! the SDK daemon a template's start runs: it takes the metadata document the node serves, answers
//! the daemon's start with a stand-in execution of no host process that runs until a signal ends
//! it, and serves the daemon's port through the forward while it runs: `/init` is taken with the
//! credential whose hash the document names, `/health` answers. A guest's ports are the host's,
//! so the agent core's liveness checks of every guest's daemon reach one listener of the host on
//! the daemon's port, which answers its health, and a forward of any other port dials the host's
//! loopback as the agent dials the guest's. The SDK's data plane is not served.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_agent_core::{
    Agent, BoxFuture, DownloadSource, ExitInfo, GuestPlatform, LaunchKind, LaunchSpec,
    PlatformOperation, ProcessControl, ReadyEvidence, Signal, SpawnError, SpawnedProcess,
    UploadOpen, UploadSink,
};
use agentrun_agent_state::{AgentBounds, SeedPlan};
use agentrun_guest_wire::boot::TOOLS_MOUNT;
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, ApplicationPhase, ApplicationStatus, BootMarks,
    EnvironmentApplyMode, EnvironmentSnapshot, ExecHookAction, FileStatRequest, FileStatResponse,
    Hook, HookAction, HookFailure, HookMode, HookOutcome, HookPoint, MemoryMetricScope,
    MetricsResponse, OutputStream, ReclaimGuestResponse, ReclaimResult, ReclaimStepOutcome,
    RootfsState, RootfsTransport, SetHooksRequest, SetOnlineMemoryResponse, SetOnlineVcpusResponse,
    StartApplicationRequest,
};
use agentrun_guest_wire::{
    AgentError, AgentErrorCode, ErrorFrame, FRAME_HEADER_BYTES, ForwardRefusal, ForwardReply,
    GuestFrame, GuestWireVersion, HelloAck, encode_control, frame_header, payload_length,
};
use agentrun_identity::BackendId;
use agentrun_vmm_simulated::GuestWorkload;
use parking_lot::{Condvar, Mutex};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

/// How the guests' agents greet the node, where a scenario has them greet it otherwise than they
/// should.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Greeting {
    /// As they should, once the guest has run this long: until then a connection is taken and
    /// not answered.
    Late(Duration),
    /// As they should, each write broken into pieces of a few bytes, on this connection's whole life.
    InPieces,
    /// With another major of the wire.
    AnotherMajor,
    /// With a refusal that is final.
    Refusal,
    /// With a whole frame that is none of the wire's.
    Noise,
    /// Not at all: a connection is taken and not answered.
    Silence,
    /// With the first half of the answer, and never with `Ready`.
    Half,
}

/// The test double's knobs, shared by every guest of a workload.
#[derive(Debug, Default)]
pub struct Controls {
    /// How the agents greet the node; as they should where none is set.
    pub greeting: Mutex<Option<Greeting>>,
    /// Hook points whose hook exits non-zero.
    pub failing_hooks: Mutex<Vec<HookPoint>>,
    /// A hook point whose hook does not answer until released.
    held_hook: Mutex<Option<(HookPoint, bool)>>,
    held_changed: Condvar,
    /// The hooks run, in order.
    pub hooks_run: Mutex<Vec<HookPoint>>,
}

impl Controls {
    /// Holds the next run of the hook at `point` until [`Controls::release_hook`].
    pub fn hold_hook(&self, point: HookPoint) {
        *self.held_hook.lock() = Some((point, false));
    }

    /// Waits until a held hook is reached.
    pub fn wait_hook_held(&self, timeout: Duration) -> bool {
        let mut held = self.held_hook.lock();
        let deadline = Instant::now() + timeout;
        while !matches!(*held, Some((_, true))) {
            if self
                .held_changed
                .wait_until(&mut held, deadline)
                .timed_out()
            {
                return false;
            }
        }
        true
    }

    /// Lets a held hook answer.
    pub fn release_hook(&self) {
        *self.held_hook.lock() = None;
        self.held_changed.notify_all();
    }

    /// Runs the hook at `point`: recorded, held where the controls hold it, and answered
    /// with whether it fails.
    fn run_hook(&self, point: HookPoint) -> HookOutcome {
        self.hooks_run.lock().push(point);
        {
            let mut held = self.held_hook.lock();
            if matches!(*held, Some((at, false)) if at == point) {
                *held = Some((point, true));
                self.held_changed.notify_all();
                while held.is_some() {
                    self.held_changed.wait(&mut held);
                }
            }
        }
        if self.failing_hooks.lock().contains(&point) {
            HookOutcome::Failed
        } else {
            HookOutcome::None
        }
    }
}

/// The program of the acceptance guest's hooks: its one argument names the point.
pub const HOOK_PROGRAM: &str = "acceptance-hook";

/// The hooks every acceptance guest holds: a sync hook at each point that fails only where the
/// controls say, so a failure is ignored.
fn acceptance_hooks() -> SetHooksRequest {
    let hook = |point: &str, timeout_ms: u32| Hook {
        action: HookAction::Exec(ExecHookAction {
            argv: vec![HOOK_PROGRAM.to_owned(), point.to_owned()],
        }),
        mode: HookMode::Sync,
        on_failure: HookFailure::Ignore,
        timeout_ms,
        on_expiry_abort: None,
    };
    SetHooksRequest {
        run_as: None,
        cwd: None,
        env: BTreeMap::new(),
        before_checkpoint: Some(hook("before_checkpoint", 600_000)),
        after_restore: Some(hook("after_restore", 60_000)),
    }
}

/// The workload: one agent per VM, on the guests' runtime.
#[derive(Debug)]
pub struct HostWorkload {
    root: PathBuf,
    runtime: tokio::runtime::Handle,
    agents: Mutex<HashMap<BackendId, Agent<HostGuest>>>,
    pub controls: Arc<Controls>,
}

impl HostWorkload {
    /// A workload whose guests' files live under `root`, serving on `runtime`.
    pub fn new(root: &Path, runtime: tokio::runtime::Handle) -> HostWorkload {
        HostWorkload {
            root: root.to_path_buf(),
            runtime,
            agents: Mutex::new(HashMap::new()),
            controls: Arc::default(),
        }
    }

    fn agent(&self, vm: BackendId) -> io::Result<Agent<HostGuest>> {
        let mut agents = self.agents.lock();
        if let Some(agent) = agents.get(&vm) {
            return Ok(agent.clone());
        }
        let root = self.root.join(vm.to_string());
        std::fs::create_dir_all(&root)?;
        let agent = Agent::new(
            Arc::new(HostGuest {
                root,
                booted: Instant::now(),
                controls: Arc::clone(&self.controls),
                environment: Mutex::new((
                    agentrun_identity::Uuid::now_v7().to_string(),
                    0,
                    BTreeMap::new(),
                )),
                application: Mutex::new(None),
                daemon: Mutex::new(Daemon::default()),
            }),
            AgentBounds::DEFAULT,
        );
        // The guest holds a hook at each point, as a template's start hands them over; each
        // runs through the controls.
        agent
            .set_hooks(acceptance_hooks())
            .map_err(|error| io::Error::other(error.message))?;
        agents.insert(vm, agent.clone());
        Ok(agent)
    }
}

impl HostWorkload {
    /// Lets go of every guest whose VM is not among `live`, as its memory goes with it. `live` is
    /// asked once no guest can be added, so it names the VM of each guest that is there.
    pub fn forget_ended(&self, live: impl FnOnce() -> Vec<BackendId>) {
        let mut agents = self.agents.lock();
        let live = live();
        let ended = agents.extract_if(|vm, _| !live.contains(vm));
        for (_, agent) in ended {
            // The agent waits for the daemon's end, which nothing else brings.
            if let Some((_, stand_in)) = &agent.platform().daemon.lock().started {
                let _ = stand_in.signal(Signal::Kill);
            }
        }
    }
}

/// Copies between an agent and the node until either ends: what the agent writes goes out a few
/// bytes at a time.
async fn in_pieces(agent: tokio::io::DuplexStream, node: tokio::net::UnixStream) {
    let (mut from_node, mut to_node) = node.into_split();
    let (mut from_agent, mut to_agent) = tokio::io::split(agent);
    let outbound = async {
        let mut piece = [0_u8; 7];
        loop {
            match from_agent.read(&mut piece).await {
                Ok(read) if read > 0 => to_node.write_all(&piece[..read]).await?,
                ended => return ended.map(|_| ()),
            }
            tokio::task::yield_now().await;
        }
    };
    tokio::select! {
        _ = tokio::io::copy(&mut from_node, &mut to_agent) => {}
        _ = outbound => {}
    }
}

/// Answers the node's hello as `greeting` says, and holds the connection until the node ends it.
async fn greet_wrongly(mut stream: tokio::net::UnixStream, greeting: Greeting) {
    let mut header = [0_u8; FRAME_HEADER_BYTES];
    if stream.read_exact(&mut header).await.is_err() {
        return;
    }
    let Ok(length) = payload_length(header) else {
        return;
    };
    if stream.read_exact(&mut vec![0_u8; length]).await.is_err() {
        return;
    }
    let ours = GuestWireVersion::CURRENT;
    let ack = |wire| {
        encode_control(&GuestFrame::HelloAck(HelloAck {
            wire,
            agent: "agentrun-acceptance/greeting".to_owned(),
        }))
    };
    let refusal = |code, message: &str| {
        encode_control(&GuestFrame::Error(ErrorFrame {
            request_id: None,
            error: AgentError {
                code,
                message: message.to_owned(),
                retryable: false,
            },
        }))
    };
    let another = GuestWireVersion {
        major: ours.major + 1,
        minor: 0,
    };
    let frames = match greeting {
        Greeting::AnotherMajor => vec![
            ack(another),
            refusal(AgentErrorCode::Unsupported, "another wire major"),
        ],
        Greeting::Refusal => vec![refusal(
            AgentErrorCode::Internal,
            "the guest cannot be set up",
        )],
        Greeting::Noise => vec![frame_header(5).map(|header| [&header[..], b"noise"].concat())],
        Greeting::Half => vec![ack(ours)],
        Greeting::Silence | Greeting::Late(_) | Greeting::InPieces => Vec::new(),
    };
    for frame in frames.into_iter().flatten() {
        if stream.write_all(&frame).await.is_err() {
            return;
        }
    }
    let _ = tokio::io::copy(&mut stream, &mut tokio::io::sink()).await;
}

impl GuestWorkload for HostWorkload {
    fn serve_agent(&self, vm: BackendId, stream: UnixStream) {
        let Ok(agent) = self.agent(vm) else {
            return;
        };
        let Some(slot) = agent.admit_connection() else {
            return;
        };
        if stream.set_nonblocking(true).is_err() {
            return;
        }
        let guest = agent.platform().booted;
        let greeting = *self.controls.greeting.lock();
        self.runtime.spawn(async move {
            let Ok(stream) = tokio::net::UnixStream::from_std(stream) else {
                return;
            };
            let uptime = u64::try_from(guest.elapsed().as_micros()).unwrap_or(u64::MAX);
            match greeting {
                None => agent.serve(stream, slot, uptime).await,
                Some(Greeting::Late(wait)) => {
                    tokio::time::sleep_until((guest + wait).into()).await;
                    agent.serve(stream, slot, uptime).await;
                }
                Some(Greeting::InPieces) => {
                    let (agents, near) = tokio::io::duplex(64 * 1024);
                    tokio::join!(agent.serve(agents, slot, uptime), in_pieces(near, stream));
                }
                Some(greeting) => greet_wrongly(stream, greeting).await,
            }
        });
    }

    fn serve_forward(&self, vm: BackendId, stream: UnixStream) -> bool {
        let Ok(agent) = self.agent(vm) else {
            return false;
        };
        if stream.set_nonblocking(true).is_err() {
            return false;
        }
        let guest = Arc::clone(agent.platform());
        self.runtime.spawn(async move {
            let Ok(stream) = tokio::net::UnixStream::from_std(stream) else {
                return;
            };
            guest.forward(stream).await;
        });
        true
    }
}

/// One guest: its `/` on the host, its boot, the shared knobs, and the sandbox environment its
/// agent holds (the run's epoch, the revision and the map).
#[derive(Debug)]
pub struct HostGuest {
    root: PathBuf,
    booted: Instant,
    controls: Arc<Controls>,
    environment: Mutex<(String, u64, BTreeMap<String, String>)>,
    /// The application a start declared and its generation: the double runs none, and answers
    /// it running.
    application: Mutex<Option<(StartApplicationRequest, u64)>>,
    /// The SDK daemon the double stands in for.
    daemon: Mutex<Daemon>,
}

/// The SDK daemon of a guest: the metadata document the node served last, and the stand-in
/// started last with the port it serves.
#[derive(Debug, Default)]
struct Daemon {
    document: Option<String>,
    started: Option<(u16, StandIn)>,
}

/// A stand-in daemon: an execution of no host process, running until a signal ends it.
#[derive(Clone, Debug)]
struct StandIn {
    /// Its exit code once it ended.
    ended: Arc<tokio::sync::watch::Sender<Option<i64>>>,
}

impl StandIn {
    fn new() -> StandIn {
        StandIn {
            ended: Arc::new(tokio::sync::watch::Sender::new(None)),
        }
    }

    fn runs(&self) -> bool {
        self.ended.borrow().is_none()
    }
}

impl ProcessControl for StandIn {
    fn signal(&self, signal: Signal) -> io::Result<()> {
        let code = match signal {
            Signal::Terminate => 128 + 15,
            Signal::Kill => 128 + 9,
        };
        self.ended.send_if_modified(|ended| {
            let first = ended.is_none();
            if first {
                *ended = Some(code);
            }
            first
        });
        Ok(())
    }

    fn resize(&self, _rows: u16, _columns: u16) -> io::Result<()> {
        Err(io::Error::other("no PTY"))
    }

    fn exited(&self) -> BoxFuture<ExitInfo> {
        let mut ended = self.ended.subscribe();
        Box::pin(async move {
            let code = match ended.wait_for(Option::is_some).await {
                Ok(code) => code.unwrap_or(-1),
                Err(_) => -1,
            };
            ExitInfo {
                code,
                setup_error: None,
            }
        })
    }

    fn reap(&self) {}
}

/// The port the start of the tools' SDK daemon names, where `argv` is one: the node starts it
/// through the tools' shell as `exec <tools>/bin/envd -port <port>`.
fn daemon_port(argv: &[String]) -> Option<u16> {
    let [shell, flag, script] = argv else {
        return None;
    };
    if *shell != format!("{TOOLS_MOUNT}/bin/sh") || flag != "-c" {
        return None;
    }
    let daemon = format!("{TOOLS_MOUNT}/bin/envd");
    let mut words = script
        .split_ascii_whitespace()
        .skip_while(|word| *word != daemon)
        .skip(1);
    while let Some(word) = words.next() {
        if word == "-port" {
            return words.next()?.parse().ok();
        }
    }
    None
}

/// The ports of the host whose stand-in health listener runs.
static HEALTH_PORTS: Mutex<Vec<u16>> = Mutex::new(Vec::new());

/// Answers the stand-in daemons' health on the host's `port`, once for the run: a guest's ports
/// are the host's, so every guest's liveness check of its daemon reaches this listener. A port
/// another process holds is left to it; the checks then reach that process.
fn answer_health(port: u16) {
    let mut bound = HEALTH_PORTS.lock();
    if bound.contains(&port) {
        return;
    }
    bound.push(port);
    let listener = match std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("the stand-in SDK daemons' health port {port} is not bound: {error}");
            return;
        }
    };
    let served = std::thread::Builder::new()
        .name("acceptance-daemon-health".to_owned())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut head = Vec::new();
                let mut chunk = [0u8; 1024];
                while !head.windows(4).any(|window| window == b"\r\n\r\n")
                    && head.len() < HTTP_HEAD_MAX
                {
                    match io::Read::read(&mut stream, &mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(read) => head.extend_from_slice(&chunk[..read]),
                    }
                }
                let health = head.starts_with(b"GET /health ");
                let answer = http_answer(if health { 204 } else { 404 }, "");
                let _ = io::Write::write_all(&mut stream, answer.as_bytes());
            }
        });
    if let Err(error) = served {
        eprintln!("the stand-in SDK daemons' health listener did not start: {error}");
    }
}

/// The most bytes of an HTTP request's head the stand-in daemon reads.
const HTTP_HEAD_MAX: usize = 16 * 1024;

/// The most bytes of an HTTP request's body the stand-in daemon reads.
const HTTP_BODY_MAX: usize = 64 * 1024;

/// An HTTP/1.1 answer of `status` with `body`, closing the connection.
fn http_answer(status: u16, body: &str) -> String {
    let reason = match status {
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        _ => "Not Implemented",
    };
    if status == 204 {
        return format!("HTTP/1.1 204 {reason}\r\nConnection: close\r\n\r\n");
    }
    format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    )
}

/// The stream in which the daemon tells of a command that ran and ended with 0: its messages, each
/// in an envelope of its flags and its length, the last one with the flag that ends the stream.
fn command_ended() -> Vec<u8> {
    let messages = [
        (0, r#"{"event":{"start":{"pid":2}}}"#),
        (
            0,
            r#"{"event":{"end":{"exited":true,"status":"exit status 0"}}}"#,
        ),
        (2, "{}"),
    ];
    let mut body = Vec::new();
    for (flags, message) in messages {
        body.push(flags);
        body.extend_from_slice(&u32::try_from(message.len()).unwrap().to_be_bytes());
        body.extend_from_slice(message.as_bytes());
    }
    let mut answer = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/connect+json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    answer.extend_from_slice(&body);
    answer
}

/// The lowercase hexadecimal SHA-512 of `text`.
fn sha512_hex(text: &str) -> String {
    use sha2::Digest as _;
    hex::encode(sha2::Sha512::digest(text.as_bytes()))
}

/// Serves a forward of a port of the host's loopback, as the agent serves one of the guest's:
/// the dial is answered, the bytes past the prelude go first, then both ways with half-close.
async fn forward_to_host(
    mut stream: tokio::net::UnixStream,
    prelude: &agentrun_guest_wire::ForwardPrelude,
    leftover: &[u8],
) {
    let wait = prelude
        .wait_ms
        .map(|ms| Duration::from_millis(u64::from(ms)));
    let timings = agentrun_agent_core::ForwardTimings::default();
    let mut port = match agentrun_agent_core::dial(prelude.port, wait, timings).await {
        Ok(port) => port,
        Err(refusal) => return refuse_forward(&mut stream, refusal).await,
    };
    if stream
        .write_all(ForwardReply::Ok.line().as_bytes())
        .await
        .is_err()
        || (!leftover.is_empty() && port.write_all(leftover).await.is_err())
    {
        return;
    }
    let _ = tokio::io::copy_bidirectional(&mut stream, &mut port).await;
}

/// Refuses a forward with `refusal` and ends it.
async fn refuse_forward(stream: &mut tokio::net::UnixStream, refusal: ForwardRefusal) {
    let _ = stream
        .write_all(ForwardReply::Refused(refusal).line().as_bytes())
        .await;
    let _ = stream.shutdown().await;
}

/// Reads one HTTP request after `read` (the bytes a prelude carried past its line): its head
/// and its body, as long as its `Content-Length` says; none for a cut or oversized one.
async fn read_request(
    stream: &mut tokio::net::UnixStream,
    read: Vec<u8>,
) -> Option<(String, Vec<u8>)> {
    let mut bytes = read;
    let mut chunk = [0u8; 4096];
    let end = loop {
        if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break end;
        }
        if bytes.len() >= HTTP_HEAD_MAX {
            return None;
        }
        match stream.read(&mut chunk).await {
            Ok(0) | Err(_) => return None,
            Ok(read) => bytes.extend_from_slice(&chunk[..read]),
        }
    };
    let head = String::from_utf8_lossy(&bytes[..end]).into_owned();
    let length = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())?
        })
        .unwrap_or(0);
    if length > HTTP_BODY_MAX {
        return None;
    }
    let mut body = bytes.split_off(end + 4);
    while body.len() < length {
        match stream.read(&mut chunk).await {
            Ok(0) | Err(_) => return None,
            Ok(read) => body.extend_from_slice(&chunk[..read]),
        }
    }
    body.truncate(length);
    Some((head, body))
}

impl HostGuest {
    /// The application as the guest answers it: absent, or the declared one running.
    fn application_status(&self) -> ApplicationStatus {
        let environment = self.environment.lock();
        let (generation, phase) = match self.application.lock().as_ref() {
            Some((_, generation)) => (*generation, ApplicationPhase::Running),
            None => (0, ApplicationPhase::Absent),
        };
        ApplicationStatus {
            generation,
            phase,
            environment_epoch: environment.0.clone(),
            environment_revision: environment.1,
            execution_id: None,
            failure: None,
            exit_code: None,
            last_output: None,
            operation_id: None,
        }
    }

    /// Starts a stand-in daemon serving `port`, in place of the tools' SDK daemon.
    fn start_daemon(&self, port: u16) -> SpawnedProcess {
        let stand_in = StandIn::new();
        self.daemon.lock().started = Some((port, stand_in.clone()));
        answer_health(port);
        SpawnedProcess {
            pid: 0,
            input: None,
            outputs: Vec::new(),
            control: Box::new(stand_in),
        }
    }

    /// Serves a forward of a guest port: the stand-in daemon's while it runs; every other port
    /// is the host's, dialed on its loopback and copied both ways with half-close, as the agent
    /// forwards a guest's.
    async fn forward(&self, mut stream: tokio::net::UnixStream) {
        let (prelude, leftover) = match agentrun_agent_core::read_prelude(&mut stream).await {
            Ok(read) => read,
            Err(refusal) => return refuse_forward(&mut stream, refusal).await,
        };
        let serves = matches!(
            &self.daemon.lock().started,
            Some((port, stand_in)) if *port == prelude.port && stand_in.runs()
        );
        if !serves {
            return forward_to_host(stream, &prelude, &leftover).await;
        }
        if stream
            .write_all(ForwardReply::Ok.line().as_bytes())
            .await
            .is_err()
        {
            return;
        }
        let answer = match read_request(&mut stream, leftover).await {
            Some((head, body)) => self.answer_daemon(&head, &body),
            None => http_answer(400, "no HTTP request").into_bytes(),
        };
        let _ = stream.write_all(&answer).await;
        let _ = stream.shutdown().await;
    }

    /// The stand-in daemon's answer to a request: `/init` is taken with the credential whose
    /// hash the metadata document names, `/health` answers, and a command asked for with that
    /// credential ends with 0 and runs nothing. The rest of the SDK's data plane is not served.
    fn answer_daemon(&self, head: &str, body: &[u8]) -> Vec<u8> {
        let mut lines = head.lines();
        let mut words = lines.next().unwrap_or_default().split_ascii_whitespace();
        match (words.next(), words.next()) {
            (Some("GET"), Some("/health")) => http_answer(204, ""),
            (Some("POST"), Some("/init")) => {
                let token = serde_json::from_slice::<serde_json::Value>(body)
                    .ok()
                    .and_then(|init| init["accessToken"].as_str().map(str::to_owned));
                match self.refused_credential(token.as_deref()) {
                    Some(refusal) => refusal,
                    None => http_answer(204, ""),
                }
            }
            (Some("POST"), Some("/process.Process/Start")) => {
                let token = lines.find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.trim()
                        .eq_ignore_ascii_case("x-access-token")
                        .then(|| value.trim())
                });
                match self.refused_credential(token) {
                    Some(refusal) => refusal,
                    None => return command_ended(),
                }
            }
            _ => http_answer(
                501,
                "the acceptance guest's SDK daemon serves no more of the data plane",
            ),
        }
        .into_bytes()
    }

    /// The answer that refuses `token`; none where it is the credential whose hash the metadata
    /// document names.
    fn refused_credential(&self, token: Option<&str>) -> Option<String> {
        let document = self.daemon.lock().document.clone();
        let Some(hash) = document
            .and_then(|document| serde_json::from_str::<serde_json::Value>(&document).ok())
            .and_then(|document| document["accessTokenHash"].as_str().map(str::to_owned))
        else {
            return Some(http_answer(
                401,
                "no metadata document names a credential's hash",
            ));
        };
        match token {
            Some(token) if sha512_hex(token) == hash => None,
            Some(_) => Some(http_answer(
                401,
                "the credential is not the one the document names",
            )),
            None => Some(http_answer(400, "the request names no credential")),
        }
    }

    /// The host path of the guest's absolute path.
    fn host_path(&self, path: &str) -> Result<String, AgentError> {
        let relative = path.strip_prefix('/').ok_or_else(|| {
            agentrun_agent_core::refusal(
                AgentErrorCode::InvalidRequest,
                format!("{path} is not absolute"),
            )
        })?;
        let mapped = self.root.join(relative);
        if let Some(parent) = mapped.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        Ok(mapped.display().to_string())
    }

    fn answer(&self, request: AgentRequest) -> Result<AgentResponse, AgentError> {
        Ok(match request {
            AgentRequest::Probe => AgentResponse::Alive,
            AgentRequest::ReclaimGuest(reclaim) => {
                AgentResponse::GuestReclaimed(ReclaimGuestResponse {
                    steps: reclaim
                        .steps
                        .into_iter()
                        .map(|step| ReclaimStepOutcome {
                            step,
                            outcome: ReclaimResult::Ran,
                            elapsed_ms: 0,
                            bytes: None,
                        })
                        .collect(),
                })
            }
            AgentRequest::SetOnlineVcpus(vcpus) => {
                AgentResponse::OnlineVcpusSet(SetOnlineVcpusResponse {
                    online: vcpus.count,
                    possible: vcpus.count,
                })
            }
            AgentRequest::SetOnlineMemory(memory) => {
                AgentResponse::OnlineMemorySet(SetOnlineMemoryResponse {
                    plugged_mib: memory.plugged_mib,
                    reclaim_ranges: 0,
                })
            }
            // The environment as the agent keeps it: another run's epoch, a lower revision and
            // an equal revision with other values are refused.
            AgentRequest::SetEnvironment(set) => {
                let mut held = self.environment.lock();
                if set.epoch.as_ref().is_some_and(|epoch| *epoch != held.0) {
                    return Err(agentrun_agent_core::refusal(
                        AgentErrorCode::InvalidRequest,
                        "another guest run",
                    ));
                }
                let map = match set.mode {
                    EnvironmentApplyMode::Inherit => held.2.clone(),
                    EnvironmentApplyMode::Merge => {
                        let mut map = held.2.clone();
                        map.extend(set.env);
                        map
                    }
                    EnvironmentApplyMode::Replace => set.env,
                };
                let revision = match set.mode {
                    EnvironmentApplyMode::Inherit => held.1,
                    _ => set.revision.unwrap_or(held.1 + 1),
                };
                if revision < held.1 || (revision == held.1 && map != held.2) {
                    return Err(agentrun_agent_core::refusal(
                        AgentErrorCode::InvalidRequest,
                        "a revision the guest does not take",
                    ));
                }
                held.1 = revision;
                held.2 = map;
                AgentResponse::EnvironmentSet(EnvironmentSnapshot {
                    epoch: held.0.clone(),
                    revision: held.1,
                    env: held.2.clone(),
                    reader_gid: None,
                })
            }
            // The double runs no application: one a start declares is answered running, its
            // readiness the node's own probe.
            AgentRequest::StartApplication(request) => {
                let mut held = self.application.lock();
                match held.as_ref() {
                    Some((declared, _)) if *declared != request => {
                        return Err(agentrun_agent_core::refusal(
                            AgentErrorCode::Conflict,
                            "another application is declared",
                        ));
                    }
                    Some(_) => {}
                    None => *held = Some((request, 1)),
                }
                drop(held);
                AgentResponse::Application(self.application_status())
            }
            AgentRequest::RestartApplication(_) => {
                if let Some((_, generation)) = self.application.lock().as_mut() {
                    *generation += 1;
                }
                AgentResponse::Application(self.application_status())
            }
            AgentRequest::GetApplication => AgentResponse::Application(self.application_status()),
            // The document the daemon reads at its initialization, kept for the stand-in.
            AgentRequest::ServeMetadata(metadata) => {
                self.daemon.lock().document = Some(metadata.document);
                AgentResponse::MetadataServed
            }
            AgentRequest::GetMetrics => AgentResponse::Metrics(MetricsResponse {
                load1_milli: 0,
                mem_available_bytes: 0,
                mem_total_bytes: 0,
                memory_scope: MemoryMetricScope::GuestVisibleNotHostResident,
                process_count: 1,
                uptime_us: u64::try_from(self.booted.elapsed().as_micros()).unwrap_or(u64::MAX),
                oom_kills: 0,
                recent_oom_kills: Vec::new(),
                supervised: Vec::new(),
                hooks: None,
            }),
            other => {
                return Err(agentrun_agent_core::unsupported(format!(
                    "the acceptance guest does not run `{}`",
                    other.operation()
                )));
            }
        })
    }
}

/// A started process of the guest.
struct HostProcess {
    pid: u32,
    child: Mutex<Option<tokio::process::Child>>,
    pty: Option<std::fs::File>,
}

impl ProcessControl for HostProcess {
    fn signal(&self, signal: Signal) -> io::Result<()> {
        let pid = rustix::process::Pid::from_raw(i32::try_from(self.pid).unwrap_or(i32::MAX))
            .ok_or_else(|| io::Error::other("no process"))?;
        let signal = match signal {
            Signal::Terminate => rustix::process::Signal::TERM,
            Signal::Kill => rustix::process::Signal::KILL,
        };
        rustix::process::kill_process(pid, signal).map_err(io::Error::from)
    }

    fn resize(&self, rows: u16, columns: u16) -> io::Result<()> {
        let Some(pty) = &self.pty else {
            return Err(io::Error::other("no PTY"));
        };
        rustix::termios::tcsetwinsize(
            pty,
            rustix::termios::Winsize {
                ws_row: rows,
                ws_col: columns,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )
        .map_err(io::Error::from)
    }

    fn exited(&self) -> BoxFuture<ExitInfo> {
        let child = self.child.lock().take();
        Box::pin(async move {
            let Some(mut child) = child else {
                return ExitInfo {
                    code: -1,
                    setup_error: Some("waited twice".to_owned()),
                };
            };
            match child.wait().await {
                Ok(status) => {
                    use std::os::unix::process::ExitStatusExt as _;
                    let code = status
                        .code()
                        .map(i64::from)
                        .or_else(|| status.signal().map(|signal| 128 + i64::from(signal)))
                        .unwrap_or(-1);
                    ExitInfo {
                        code,
                        setup_error: None,
                    }
                }
                Err(error) => ExitInfo {
                    code: -1,
                    setup_error: Some(error.to_string()),
                },
            }
        })
    }

    fn reap(&self) {}
}

fn refused(error: impl std::fmt::Display) -> SpawnError {
    SpawnError::refused(agentrun_agent_core::refusal(
        AgentErrorCode::NotFound,
        error.to_string(),
    ))
}

fn pty_pair(rows: u16, columns: u16) -> io::Result<(std::fs::File, std::fs::File)> {
    use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY)?;
    grantpt(&master)?;
    unlockpt(&master)?;
    let name = ptsname(&master, Vec::new())?;
    let slave = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(name.to_string_lossy().as_ref())?;
    let master = std::fs::File::from(master);
    rustix::termios::tcsetwinsize(
        &master,
        rustix::termios::Winsize {
            ws_row: rows,
            ws_col: columns,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )?;
    Ok((master, slave))
}

impl GuestPlatform for HostGuest {
    fn build(&self) -> String {
        "agentrun-acceptance-guest/1".to_owned()
    }

    fn ready_evidence(&self) -> ReadyEvidence {
        ReadyEvidence {
            boot: BootMarks {
                agent_start_uptime_us: 0,
                ready_uptime_us: 0,
            },
            rootfs: RootfsState {
                transport: RootfsTransport::Block,
                device: "vda".to_owned(),
                source: "/dev/vda".to_owned(),
                filesystem: "ext4".to_owned(),
                read_only: false,
                dax: false,
                lower: None,
            },
            vm_generation_device: false,
            hooks: None,
        }
    }

    fn uptime_us(&self) -> u64 {
        u64::try_from(self.booted.elapsed().as_micros()).unwrap_or(u64::MAX)
    }

    fn take_seed(&self, _plan: &SeedPlan) -> Result<(), AgentError> {
        Ok(())
    }

    fn spawn(&self, spec: LaunchSpec) -> BoxFuture<Result<SpawnedProcess, SpawnError>> {
        // The tools' SDK daemon: the double runs no tools, a stand-in serves its port.
        if let Some(port) = daemon_port(&spec.argv) {
            let started = self.start_daemon(port);
            return Box::pin(async move { Ok(started) });
        }
        let root = self.root.clone();
        let controls = Arc::clone(&self.controls);
        Box::pin(async move {
            let mut spec = spec;
            // A hook of the acceptance guest: the controls decide, then a shell exits as told.
            if let [program, point] = spec.argv.as_slice()
                && program == HOOK_PROGRAM
            {
                let point = match point.as_str() {
                    "before_checkpoint" => HookPoint::BeforeCheckpoint,
                    _ => HookPoint::AfterRestore,
                };
                let outcome = tokio::task::spawn_blocking(move || controls.run_hook(point))
                    .await
                    .map_err(refused)?;
                let code = if outcome == HookOutcome::Failed { 1 } else { 0 };
                spec.argv = vec!["/bin/sh".into(), "-c".into(), format!("exit {code}")];
            }
            let Some((program, arguments)) = spec.argv.split_first() else {
                return Err(refused("an empty argv"));
            };
            let mut command = tokio::process::Command::new(program);
            command.args(arguments);
            command.env("HOME", &root);
            for (name, value) in &spec.env {
                command.env(name, value);
            }
            let cwd = match &spec.cwd {
                Some(cwd) => root.join(cwd.trim_start_matches('/')),
                None => root.clone(),
            };
            let _ = std::fs::create_dir_all(&cwd);
            command.current_dir(cwd);
            command.kill_on_drop(false);
            match spec.kind {
                LaunchKind::Pipes => {
                    command
                        .stdin(Stdio::piped())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::piped());
                    let mut child = command.spawn().map_err(refused)?;
                    let pid = child.id().unwrap_or(0);
                    let input = child
                        .stdin
                        .take()
                        .map(|stdin| Box::new(stdin) as agentrun_agent_core::ProcessInput);
                    let mut outputs: Vec<(OutputStream, agentrun_agent_core::ProcessOutput)> =
                        Vec::new();
                    if let Some(stdout) = child.stdout.take() {
                        outputs.push((OutputStream::Stdout, Box::new(stdout)));
                    }
                    if let Some(stderr) = child.stderr.take() {
                        outputs.push((OutputStream::Stderr, Box::new(stderr)));
                    }
                    Ok(SpawnedProcess {
                        pid,
                        input,
                        outputs,
                        control: Box::new(HostProcess {
                            pid,
                            child: Mutex::new(Some(child)),
                            pty: None,
                        }),
                    })
                }
                LaunchKind::Pty { rows, columns } => {
                    let (master, slave) = pty_pair(rows, columns).map_err(refused)?;
                    let stdin = slave.try_clone().map_err(refused)?;
                    let stdout = slave.try_clone().map_err(refused)?;
                    command
                        .stdin(Stdio::from(stdin))
                        .stdout(Stdio::from(stdout))
                        .stderr(Stdio::from(slave));
                    let child = command.spawn().map_err(refused)?;
                    let pid = child.id().unwrap_or(0);
                    let reader = master.try_clone().map_err(refused)?;
                    let writer = master.try_clone().map_err(refused)?;
                    Ok(SpawnedProcess {
                        pid,
                        input: Some(Box::new(tokio::fs::File::from_std(writer))),
                        outputs: vec![(
                            OutputStream::Pty,
                            Box::new(tokio::fs::File::from_std(reader)),
                        )],
                        control: Box::new(HostProcess {
                            pid,
                            child: Mutex::new(Some(child)),
                            pty: Some(master),
                        }),
                    })
                }
            }
        })
    }

    fn open_upload(&self, open: &UploadOpen) -> Result<Box<dyn UploadSink>, AgentError> {
        let mut mapped = open.clone();
        mapped.path = self.host_path(&open.path)?;
        agentrun_agent_core::files::open_upload(&mapped)
    }

    fn open_download(&self, path: &str) -> Result<(Box<dyn DownloadSource>, u64), AgentError> {
        agentrun_agent_core::files::open_download(&self.host_path(path)?)
    }

    fn stat(&self, request: &FileStatRequest) -> Result<FileStatResponse, AgentError> {
        let mut mapped = request.clone();
        mapped.path = self.host_path(&request.path)?;
        agentrun_agent_core::files::stat(&mapped)
    }

    fn operate(
        &self,
        operation: PlatformOperation,
    ) -> BoxFuture<Result<AgentResponse, AgentError>> {
        let answer = self.answer(operation.request);
        Box::pin(async move { answer })
    }

    fn operate_blocking(&self, operation: PlatformOperation) -> Result<AgentResponse, AgentError> {
        self.answer(operation.request)
    }
}
