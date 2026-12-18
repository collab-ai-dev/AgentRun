//! The simulated guest: an in-process agent behind a real Unix socket compatible with hybrid
//! vsock. A host client writes `CONNECT <port>\n` and reads `OK <n>\n`; on the agent port it
//! speaks the guest wire's handshake: the host's `Hello` (with a restore's seed) answered by
//! `HelloAck` and `Ready` (naming the seed it took), a request before the hello refused
//! `conflict`. It answers the probe and the node's lifecycle requests as a guest with no workload
//! does: a hook point it holds no hook for, reclaim steps that ran, and the CPUs and memory it is
//! asked to bring online; every other operation is `unsupported`. On the forward port every
//! guest port refuses, unless a workload serves the forward. A guest whose vCPUs are stopped
//! answers nothing until they run again.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use agentrun_guest_wire::forward::MAX_PRELUDE_BYTES;
use agentrun_guest_wire::operations::{
    BootMarks, HookOutcome, ReclaimGuestResponse, ReclaimResult, ReclaimStepOutcome, RootfsState,
    RootfsTransport, RunHookResponse, SetOnlineMemoryResponse, SetOnlineVcpusResponse,
};
use agentrun_guest_wire::transport::{MAX_CONNECT_LINE_BYTES, connect_reply, parse_connect_line};
use agentrun_guest_wire::{
    AgentError, AgentErrorCode, AgentRequest, AgentResponse, ErrorFrame, ForwardPrelude,
    ForwardRefusal, ForwardReply, GuestFrame, GuestWireVersion, HelloAck, HostFrame, Ready,
    Response, RestoreSeed, decode_control, encode_control, read_frame,
};
use agentrun_identity::BackendId;
use parking_lot::{Condvar, Mutex};

pub use agentrun_guest_wire::transport::{AGENT_PORT, FORWARD_PORT};
/// The agent build the simulated guest reports.
pub const SIMULATED_AGENT: &str = concat!("agentrun-simulated/", env!("CARGO_PKG_VERSION"));

/// A workload a simulated guest runs behind its agent port, in place of the built-in agent: an
/// agent that serves the guest wire over a stream, from the host's hello on.
pub trait GuestWorkload: Send + Sync + std::fmt::Debug + 'static {
    /// Serves one connection the host opened to the agent port of the VM `vm`, its `CONNECT`
    /// line already answered. The stream ends when the host's connection or the VM ends.
    fn serve_agent(&self, vm: BackendId, stream: UnixStream);

    /// Serves one connection the host opened to the forward port of the VM `vm`, its `CONNECT`
    /// line already answered and the forward's prelude next, as the guest's agent forwards a
    /// port. Answers whether it took the connection; the default takes none, and the guest then
    /// refuses every port.
    fn serve_forward(&self, vm: BackendId, stream: UnixStream) -> bool {
        let _ = (vm, stream);
        false
    }
}

/// What the guest's agent does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentBehavior {
    /// Answers the handshake and probes.
    Answers,
    /// Accepts connections and never answers the hello.
    NeverHello,
}

#[derive(Debug)]
struct State {
    running: bool,
    ended: bool,
    behavior: AgentBehavior,
    machine_id: Option<String>,
    seeds_taken: u32,
    hellos: u32,
    last_seed: Option<RestoreSeed>,
    online_vcpus: Option<u32>,
    plugged_mib: Option<u64>,
}

/// The guest's state, shared by its VMM and its agent's connections.
#[derive(Debug)]
pub struct SimulatedGuest {
    state: Mutex<State>,
    changed: Condvar,
}

impl SimulatedGuest {
    pub(crate) fn new(behavior: AgentBehavior, machine_id: Option<String>) -> Arc<Self> {
        Arc::new(SimulatedGuest {
            state: Mutex::new(State {
                running: false,
                ended: false,
                behavior,
                machine_id,
                seeds_taken: 0,
                hellos: 0,
                last_seed: None,
                online_vcpus: None,
                plugged_mib: None,
            }),
            changed: Condvar::new(),
        })
    }

    pub(crate) fn set_running(&self, running: bool) {
        self.state.lock().running = running;
        self.changed.notify_all();
    }

    pub(crate) fn end(&self) {
        let mut state = self.state.lock();
        state.ended = true;
        state.running = false;
        drop(state);
        self.changed.notify_all();
    }

    /// Whether the guest's vCPUs run.
    pub fn running(&self) -> bool {
        self.state.lock().running
    }

    /// The machine ID the last restore's seed wrote (or the one it booted with).
    pub fn machine_id(&self) -> Option<String> {
        self.state.lock().machine_id.clone()
    }

    /// How many distinct seeds the guest took.
    pub fn seeds_taken(&self) -> u32 {
        self.state.lock().seeds_taken
    }

    /// How many hellos the agent answered.
    pub fn hellos(&self) -> u32 {
        self.state.lock().hellos
    }

    /// The CPUs the agent was last asked to bring online.
    pub fn online_vcpus(&self) -> Option<u32> {
        self.state.lock().online_vcpus
    }

    /// The plugged memory the agent was last asked to bring online, in MiB.
    pub fn plugged_mib(&self) -> Option<u64> {
        self.state.lock().plugged_mib
    }

    fn behavior(&self) -> AgentBehavior {
        self.state.lock().behavior
    }

    /// Waits until the vCPUs run; false once the guest ended.
    fn wait_running(&self) -> bool {
        let mut state = self.state.lock();
        while !state.running && !state.ended {
            self.changed.wait(&mut state);
        }
        !state.ended
    }

    /// Takes a restore's seed: the machine ID is written once for each seed; a hello retried
    /// with the same seed takes nothing again.
    fn take_seed(&self, seed: RestoreSeed) {
        let mut state = self.state.lock();
        if state.last_seed.as_ref() == Some(&seed) {
            return;
        }
        state.machine_id = Some(seed.machine_id.clone());
        state.seeds_taken += 1;
        state.last_seed = Some(seed);
    }

    fn answered_hello(&self) {
        self.state.lock().hellos += 1;
    }
}

/// A listening socket served by a thread of its own, until stopped.
#[derive(Debug)]
pub(crate) struct Server {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    streams: Streams,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

type Streams = Arc<Mutex<HashMap<u64, UnixStream>>>;

/// The key of a connection's workload end among its server's streams: the connection's key with
/// its top bit set.
const WORKLOAD_END: u64 = 1 << 63;

/// A connection's place among its server's streams, given up when the connection ends.
struct Held {
    id: u64,
    streams: Streams,
    stop: Arc<AtomicBool>,
}

impl Held {
    /// Ends `end`, the workload's end of the connection, too when the server stops: a connection
    /// the host half-closed still waits on it.
    fn hold_workload(&self, end: &UnixStream) -> io::Result<()> {
        let copy = end.try_clone()?;
        let mut streams = self.streams.lock();
        // The server sets its stop before it ends its streams under this lock: a stop either
        // finds the end among them or is seen here.
        if self.stop.load(Ordering::SeqCst) {
            let _ = copy.shutdown(std::net::Shutdown::Both);
        } else {
            streams.insert(self.id | WORKLOAD_END, copy);
        }
        Ok(())
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut streams = self.streams.lock();
        streams.remove(&self.id);
        streams.remove(&(self.id | WORKLOAD_END));
    }
}

impl Server {
    /// Stops accepting, ends every connection, and wakes the accepting thread and waits for it,
    /// so the socket refuses connections once this returns, as a dead process's does. The
    /// socket file must still exist: the wake is a connection to it.
    pub(crate) fn stop(&self) {
        if self.stop.swap(true, Ordering::SeqCst) {
            return;
        }
        for (_, stream) in self.streams.lock().drain() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        let woken = UnixStream::connect(&self.path).is_ok();
        if let Some(thread) = self.thread.lock().take()
            && woken
        {
            let _ = thread.join();
        }
    }

    /// Serves the VMM's vsock socket: each connection on its own thread.
    pub(crate) fn vsock(
        path: &Path,
        guest: Arc<SimulatedGuest>,
        workload: Option<(Arc<dyn GuestWorkload>, BackendId)>,
    ) -> io::Result<Server> {
        let ports = Arc::new(AtomicU32::new(1 << 30));
        Server::spawn(path, move |stream, held| {
            let guest = Arc::clone(&guest);
            let ports = Arc::clone(&ports);
            let workload = workload.clone();
            std::thread::spawn(move || {
                let _ = connection(stream, &guest, &ports, workload, &held);
                drop(held);
            });
        })
    }

    /// Serves the VMM's API socket: it accepts and answers nothing, which is all discovery
    /// asks of a live VMM.
    pub(crate) fn api(path: &Path) -> io::Result<Server> {
        Server::spawn(path, |_, _| {})
    }

    fn spawn(
        path: &Path,
        mut each: impl FnMut(UnixStream, Held) + Send + 'static,
    ) -> io::Result<Server> {
        let listener = UnixListener::bind(path)?;
        let stop = Arc::new(AtomicBool::new(false));
        let streams: Streams = Arc::new(Mutex::new(HashMap::new()));
        let mut server = Server {
            path: path.to_path_buf(),
            stop: Arc::clone(&stop),
            streams: Arc::clone(&streams),
            thread: Mutex::new(None),
        };
        let thread = std::thread::Builder::new()
            .name("sim-vmm-socket".into())
            .spawn(move || {
                let mut next = 0u64;
                for stream in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    let Ok(copy) = stream.try_clone() else {
                        continue;
                    };
                    next += 1;
                    if stop.load(Ordering::SeqCst) {
                        let _ = copy.shutdown(std::net::Shutdown::Both);
                        break;
                    }
                    streams.lock().insert(next, copy);
                    let held = Held {
                        id: next,
                        streams: Arc::clone(&streams),
                        stop: Arc::clone(&stop),
                    };
                    each(stream, held);
                }
            })?;
        server.thread = Mutex::new(Some(thread));
        Ok(server)
    }
}

/// One connection to the vsock socket: the `CONNECT` line, then the port's protocol.
fn connection(
    stream: UnixStream,
    guest: &Arc<SimulatedGuest>,
    ports: &AtomicU32,
    workload: Option<(Arc<dyn GuestWorkload>, BackendId)>,
    held: &Held,
) -> io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream;
    let Some(line) = read_line(&mut reader, MAX_CONNECT_LINE_BYTES)? else {
        return Ok(());
    };
    let Ok(port) = parse_connect_line(&line) else {
        return Ok(());
    };
    match port {
        AGENT_PORT => {
            let local = ports.fetch_add(1, Ordering::SeqCst);
            writer.write_all(connect_reply(local).as_bytes())?;
            match workload {
                Some((workload, vm)) => relay(reader, writer, guest, &*workload, vm, held),
                None => agent(&mut reader, &mut writer, guest),
            }
        }
        FORWARD_PORT => {
            let local = ports.fetch_add(1, Ordering::SeqCst);
            writer.write_all(connect_reply(local).as_bytes())?;
            if let Some((workload, vm)) = workload {
                let (ours, theirs) = UnixStream::pair()?;
                if workload.serve_forward(vm, theirs) {
                    held.hold_workload(&ours)?;
                    return carry(reader, writer, guest, ours);
                }
            }
            // A guest whose workload serves no forward runs nothing: every guest port refuses.
            let refusal = match read_line(&mut reader, MAX_PRELUDE_BYTES)? {
                Some(prelude) if ForwardPrelude::parse(&prelude).is_ok() => {
                    ForwardRefusal::GuestPortRefused
                }
                _ => ForwardRefusal::InvalidPrelude,
            };
            writer.write_all(ForwardReply::Refused(refusal).line().as_bytes())
        }
        // No listener on any other port: the connection closes.
        _ => Ok(()),
    }
}

/// Hands an agent-port connection to `workload` through a stream pair, carried as [`carry`]
/// carries it.
fn relay(
    reader: BufReader<UnixStream>,
    writer: UnixStream,
    guest: &Arc<SimulatedGuest>,
    workload: &dyn GuestWorkload,
    vm: BackendId,
    held: &Held,
) -> io::Result<()> {
    let (ours, theirs) = UnixStream::pair()?;
    workload.serve_agent(vm, theirs);
    held.hold_workload(&ours)?;
    carry(reader, writer, guest, ours)
}

/// Carries a host connection to the workload's end `ours` of a stream pair and back, each chunk
/// only while the guest's vCPUs run, so a stopped guest answers nothing. The end of one side's
/// stream is passed on as a half-close, as the guest's agent passes it: the other side reads the
/// end and may still send, and the connection ends once both sides ended. A failed read or write,
/// or the guest's end, ends both.
fn carry(
    reader: BufReader<UnixStream>,
    mut writer: UnixStream,
    guest: &Arc<SimulatedGuest>,
    ours: UnixStream,
) -> io::Result<()> {
    let mut to_guest = ours.try_clone()?;
    let mut from_guest = ours;
    let host_side = writer.try_clone()?;
    let outbound = {
        let guest = Arc::clone(guest);
        let to_host_end = host_side.try_clone()?;
        std::thread::spawn(move || {
            if copy_until_end(&mut from_guest, &mut writer, &guest) {
                let _ = to_host_end.shutdown(std::net::Shutdown::Write);
            } else {
                let _ = to_host_end.shutdown(std::net::Shutdown::Both);
                let _ = from_guest.shutdown(std::net::Shutdown::Both);
            }
        })
    };
    let buffered = reader.buffer().to_vec();
    let mut inbound = reader.into_inner();
    let ended = (buffered.is_empty() || to_guest.write_all(&buffered).is_ok())
        && copy_until_end(&mut inbound, &mut to_guest, guest);
    if ended {
        // The host's half-close: the guest may still answer, until its own side ends.
        let _ = to_guest.shutdown(std::net::Shutdown::Write);
    } else {
        let _ = to_guest.shutdown(std::net::Shutdown::Both);
        let _ = host_side.shutdown(std::net::Shutdown::Both);
    }
    let _ = outbound.join();
    let _ = to_guest.shutdown(std::net::Shutdown::Both);
    let _ = host_side.shutdown(std::net::Shutdown::Both);
    Ok(())
}

/// Copies `from` into `to`, each chunk once the guest's vCPUs run: true where `from` ended (a
/// half-close to pass on), false where a read or a write failed or the guest ended.
fn copy_until_end(from: &mut impl Read, to: &mut impl Write, guest: &SimulatedGuest) -> bool {
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        match from.read(&mut chunk) {
            Ok(0) => return true,
            Ok(read) => {
                if !guest.wait_running() || to.write_all(&chunk[..read]).is_err() {
                    return false;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return false,
        }
    }
}

/// Reads one line of at most `max` bytes, its newline included; `None` for a longer or cut one.
fn read_line(reader: &mut impl BufRead, max: usize) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::with_capacity(max);
    let mut limited = reader.take(max as u64);
    limited.read_until(b'\n', &mut line)?;
    Ok((line.last() == Some(&b'\n')).then_some(line))
}

/// The agent port: frames until the connection or the guest ends.
fn agent(
    reader: &mut impl Read,
    writer: &mut impl Write,
    guest: &SimulatedGuest,
) -> io::Result<()> {
    let mut payload = Vec::new();
    let mut greeted = false;
    loop {
        if read_frame(reader, &mut payload).is_err() {
            return Ok(());
        }
        // A stopped guest answers nothing until its vCPUs run again.
        if !guest.wait_running() {
            return Ok(());
        }
        let Ok(frame) = decode_control::<HostFrame>(&payload) else {
            send(
                writer,
                &refusal(
                    None,
                    AgentErrorCode::InvalidRequest,
                    "a frame that does not decode",
                ),
            )?;
            return Ok(());
        };
        match frame {
            HostFrame::Hello(hello) => {
                if guest.behavior() == AgentBehavior::NeverHello {
                    continue;
                }
                let ours = GuestWireVersion::CURRENT;
                let Ok(spoken) = ours.admit(hello.wire) else {
                    send(
                        writer,
                        &GuestFrame::HelloAck(HelloAck {
                            wire: ours,
                            agent: SIMULATED_AGENT.to_string(),
                        }),
                    )?;
                    send(
                        writer,
                        &refusal(None, AgentErrorCode::Unsupported, "another wire major"),
                    )?;
                    return Ok(());
                };
                let restored = hello.restore.map(|seed| {
                    let machine_id = seed.machine_id.clone();
                    guest.take_seed(seed);
                    machine_id
                });
                send(
                    writer,
                    &GuestFrame::HelloAck(HelloAck {
                        wire: spoken,
                        agent: SIMULATED_AGENT.to_string(),
                    }),
                )?;
                send(writer, &GuestFrame::Ready(ready(restored)))?;
                guest.answered_hello();
                greeted = true;
            }
            HostFrame::Request(request) if !greeted => send(
                writer,
                &refusal(
                    Some(request.request_id),
                    AgentErrorCode::Conflict,
                    "a request before the hello",
                ),
            )?,
            HostFrame::Request(request) => {
                let frame = match answer(guest, request.request) {
                    Ok(response) => GuestFrame::Response(Response {
                        request_id: request.request_id,
                        response,
                    }),
                    Err(error) => GuestFrame::Error(ErrorFrame {
                        request_id: Some(request.request_id),
                        error,
                    }),
                };
                send(writer, &frame)?;
            }
            HostFrame::ExecutionInput(_) => {}
            HostFrame::KillExecution(kill) => send(
                writer,
                &refusal(
                    None,
                    AgentErrorCode::NotFound,
                    &format!("no execution {}", kill.execution_id),
                ),
            )?,
            HostFrame::Keepalive(_) => {}
        }
    }
}

/// What the simulated guest reports ready: a root on a block device, the seed it took.
fn ready(restored: Option<String>) -> Ready {
    Ready {
        boot: BootMarks {
            agent_start_uptime_us: 0,
            ready_uptime_us: 0,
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
        exchange: None,
        restored,
        vm_generation_device: Some(false),
        hooks: None,
    }
}

/// Answers one request as a guest with no workload does.
fn answer(guest: &SimulatedGuest, request: AgentRequest) -> Result<AgentResponse, AgentError> {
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
        AgentRequest::RunHook(hook) => AgentResponse::HookRan(RunHookResponse {
            point: hook.point,
            outcome: HookOutcome::None,
            mode: None,
            on_failure: None,
            on_expiry_abort: None,
            exit_code: None,
            http_status: None,
            stderr_tail: None,
            duration_ms: 0,
        }),
        AgentRequest::SetOnlineVcpus(vcpus) => {
            guest.state.lock().online_vcpus = Some(vcpus.count);
            AgentResponse::OnlineVcpusSet(SetOnlineVcpusResponse {
                online: vcpus.count,
                possible: vcpus.count,
            })
        }
        AgentRequest::SetOnlineMemory(memory) => {
            guest.state.lock().plugged_mib = Some(memory.plugged_mib);
            AgentResponse::OnlineMemorySet(SetOnlineMemoryResponse {
                plugged_mib: memory.plugged_mib,
                reclaim_ranges: 0,
            })
        }
        other => {
            return Err(AgentError {
                code: AgentErrorCode::Unsupported,
                message: format!("the simulated guest does not run `{}`", other.operation()),
                retryable: false,
            });
        }
    })
}

fn refusal(request_id: Option<u64>, code: AgentErrorCode, message: &str) -> GuestFrame {
    GuestFrame::Error(ErrorFrame {
        request_id,
        error: AgentError {
            code,
            message: message.to_string(),
            retryable: false,
        },
    })
}

fn send(writer: &mut impl Write, frame: &GuestFrame) -> io::Result<()> {
    let bytes = encode_control(frame).map_err(|error| io::Error::other(error.to_string()))?;
    writer.write_all(&bytes)?;
    writer.flush()
}

#[cfg(test)]
#[path = "guest.test.rs"]
mod tests;
