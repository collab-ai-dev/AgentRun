//! A stand-in platform over the standard library's processes and files, and a wire client over
//! loopback TCP, so that the service's server is driven end to end away from Windows.

#![allow(dead_code)]

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_guest_wire::agent::v1::{guest_envelope, host_envelope};
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, FileStatRequest, FileStatResponse, GuestFrame, Hello, HelloAck,
    HostFrame, Ready, RequestFrame, RootfsState, RootfsTransport,
};
use agentrun_guest_wire::{
    AgentError, GuestWireVersion, IdempotencyKey, StreamFrame, decode_control_json, decode_guest,
    encode_control, read_frame,
};
use agentrun_windows_agent::binding::Generation;
use agentrun_windows_agent::network::NetworkPlan;
use agentrun_windows_agent::platform::{
    DownloadSource, LaunchSpec, ProcessControl, Readiness, SpawnError, Spawned, UploadOpen,
    UploadSink,
};
use agentrun_windows_agent::refusal::{internal, invalid};
use agentrun_windows_agent::{Agent, Bounds, Platform, Port, files};
use bytes::Bytes;
use parking_lot::Mutex;

/// What the platform was asked to do, in order.
#[derive(Default)]
pub struct Log {
    pub steps: Mutex<Vec<String>>,
}

/// The stand-in platform.
pub struct TestPlatform {
    started: Instant,
    pub log: Arc<Log>,
    pub clock: Mutex<u64>,
    /// None while the guest has no counter.
    pub counter: Mutex<Option<Generation>>,
    pub desktop: Mutex<bool>,
    /// How many threads start before one is refused, once.
    pub refuse_thread: Mutex<Option<usize>>,
}

impl TestPlatform {
    pub fn new() -> TestPlatform {
        TestPlatform {
            started: Instant::now(),
            log: Arc::new(Log::default()),
            clock: Mutex::new(1),
            counter: Mutex::new(Some([1; 16])),
            desktop: Mutex::new(false),
            refuse_thread: Mutex::new(None),
        }
    }

    fn step(&self, step: String) {
        self.log.steps.lock().push(step);
    }

    pub fn steps(&self) -> Vec<String> {
        self.log.steps.lock().clone()
    }
}

struct ChildControl {
    child: Mutex<Child>,
}

impl ProcessControl for ChildControl {
    fn kill(&self) -> std::io::Result<()> {
        self.child.lock().kill()
    }

    fn wait(&self) -> std::io::Result<u32> {
        loop {
            if let Some(status) = self.child.lock().try_wait()? {
                let code = match (status.code(), status.signal()) {
                    (Some(code), _) => code as u32,
                    (None, Some(signal)) => 128 + signal as u32,
                    (None, None) => u32::MAX,
                };
                return Ok(code);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn end_descendants(&self) {}
}

impl Platform for TestPlatform {
    fn build(&self) -> String {
        "agentrun-agent-windows test".to_string()
    }

    fn uptime_us(&self) -> u64 {
        self.started.elapsed().as_micros() as u64
    }

    fn readiness(&self) -> Result<Readiness, AgentError> {
        Ok(Readiness {
            rootfs: RootfsState {
                transport: RootfsTransport::WholeDisk,
                device: "C:".to_string(),
                source: r"\\?\Volume{00000000-0000-0000-0000-000000000000}\".to_string(),
                filesystem: "NTFS".to_string(),
                read_only: false,
                dax: false,
                lower: None,
            },
            vm_generation_device: true,
        })
    }

    fn check_path(&self, path: &str) -> Result<(), AgentError> {
        if std::path::Path::new(path).is_absolute() {
            Ok(())
        } else {
            Err(invalid(format!("{path} is not absolute")))
        }
    }

    fn spawn(&self, spec: &LaunchSpec) -> Result<Spawned, SpawnError> {
        let mut command = Command::new(&spec.argv[0]);
        command
            .args(&spec.argv[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(env) = &spec.env {
            command.envs(env);
        }
        if let Some(cwd) = &spec.cwd {
            command.current_dir(cwd);
        }
        let mut child = command
            .spawn()
            .map_err(|error| SpawnError::refused(internal(format!("cannot start: {error}"))))?;
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        Ok(Spawned {
            pid: child.id(),
            stdin: Box::new(stdin),
            stdout: Box::new(stdout),
            stderr: Box::new(stderr),
            control: Arc::new(ChildControl {
                child: Mutex::new(child),
            }),
        })
    }

    fn open_upload(&self, open: &UploadOpen) -> Result<Box<dyn UploadSink>, AgentError> {
        files::open_upload(open)
    }

    fn open_download(&self, path: &str) -> Result<(Box<dyn DownloadSource>, u64), AgentError> {
        files::open_download(path)
    }

    fn stat(&self, request: &FileStatRequest) -> Result<FileStatResponse, AgentError> {
        files::stat(request)
    }

    fn now_unix_nanos(&self) -> u64 {
        *self.clock.lock()
    }

    fn set_clock(&self, unix_nanos: u64) -> Result<(), AgentError> {
        *self.clock.lock() = unix_nanos;
        self.step(format!("clock {unix_nanos}"));
        Ok(())
    }

    fn apply_network(&self, plan: &NetworkPlan) -> Result<(), AgentError> {
        self.step(format!("network mtu {}", plan.mtu));
        Ok(())
    }

    fn generation_counter(&self) -> Result<Generation, AgentError> {
        (*self.counter.lock()).ok_or_else(|| internal("no VM generation counter"))
    }

    fn has_desktop(&self) -> bool {
        *self.desktop.lock()
    }

    fn revoke_desktop(&self, sandbox_id: &str) -> Result<(), AgentError> {
        self.step(format!("revoke {sandbox_id}"));
        Ok(())
    }

    fn start_thread(
        &self,
        _name: &str,
        _stack: usize,
        work: Box<dyn FnOnce() + Send>,
    ) -> std::io::Result<()> {
        let mut refuse = self.refuse_thread.lock();
        match refuse.take() {
            Some(0) => return Err(std::io::ErrorKind::OutOfMemory.into()),
            Some(left) => *refuse = Some(left - 1),
            None => {}
        }
        std::thread::spawn(work);
        Ok(())
    }
}

/// A frame the client read.
#[derive(Clone, Debug, PartialEq)]
pub enum Received {
    Control(GuestFrame),
    Output {
        execution_id: u64,
        stream: i32,
        offset: u64,
        data: Vec<u8>,
    },
    FileOutput {
        transfer_id: u64,
        offset: u64,
        data: Vec<u8>,
    },
    FileCredit {
        transfer_id: u64,
        up_to: u64,
    },
    InputCredit {
        execution_id: u64,
        up_to: u64,
    },
}

/// A client of the service's wire.
pub struct Client {
    pub stream: TcpStream,
    pending: VecDeque<Received>,
    next_request: u64,
}

/// A server with short bounds for tests.
pub fn agent() -> Agent<TestPlatform> {
    let mut bounds = Bounds::DEFAULT;
    bounds.io_timeout = Duration::from_secs(10);
    Agent::new(TestPlatform::new(), bounds)
}

/// Connects a client to `agent` on `port`.
pub fn connect(agent: &Agent<TestPlatform>, port: Port) -> Client {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    let slot = agent.admit_connection(port).unwrap();
    let agent = agent.clone();
    std::thread::spawn(move || agent.serve(Arc::new(server), port, slot, 1));
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    Client {
        stream,
        pending: VecDeque::new(),
        next_request: 1,
    }
}

impl Client {
    pub fn send(&mut self, frame: &HostFrame) {
        self.stream
            .write_all(&encode_control(frame).unwrap())
            .unwrap();
    }

    pub fn send_binary(&mut self, payload: host_envelope::Payload) {
        let frame = StreamFrame::host(payload).unwrap();
        self.stream.write_all(&frame.to_vec()).unwrap();
    }

    /// The next frame, or `None` once the service closed the connection.
    pub fn next(&mut self) -> Option<Received> {
        if let Some(frame) = self.pending.pop_front() {
            return Some(frame);
        }
        let mut payload = Vec::new();
        read_frame(&mut self.stream, &mut payload).ok()?;
        let envelope = decode_guest(Bytes::from(payload)).unwrap();
        Some(match envelope.payload.unwrap() {
            guest_envelope::Payload::ControlJson(json) => {
                Received::Control(decode_control_json(&json).unwrap())
            }
            guest_envelope::Payload::ExecutionOutput(output) => Received::Output {
                execution_id: output.execution_id,
                stream: output.stream,
                offset: output.offset,
                data: output.data.to_vec(),
            },
            guest_envelope::Payload::FileOutput(output) => Received::FileOutput {
                transfer_id: output.transfer_id,
                offset: output.offset,
                data: output.data.to_vec(),
            },
            guest_envelope::Payload::FileCredit(credit) => Received::FileCredit {
                transfer_id: credit.transfer_id,
                up_to: credit.up_to,
            },
            guest_envelope::Payload::ExecutionCredit(credit) => Received::InputCredit {
                execution_id: credit.execution_id,
                up_to: credit.up_to,
            },
            other => panic!("unexpected frame {other:?}"),
        })
    }

    /// Says hello: the agent's ack and its `Ready` or refusal.
    pub fn hello(&mut self) -> (HelloAck, Result<Ready, AgentError>) {
        self.hello_with(Hello::fresh())
    }

    pub fn hello_with(&mut self, hello: Hello) -> (HelloAck, Result<Ready, AgentError>) {
        self.send(&HostFrame::Hello(hello));
        let Some(Received::Control(GuestFrame::HelloAck(ack))) = self.next() else {
            panic!("no hello ack");
        };
        let answer = match self.next() {
            Some(Received::Control(GuestFrame::Ready(ready))) => Ok(ready),
            Some(Received::Control(GuestFrame::Error(error))) => Err(error.error),
            other => panic!("neither ready nor an error: {other:?}"),
        };
        assert_eq!(ack.wire, GuestWireVersion::CURRENT);
        (ack, answer)
    }

    /// Sends a request under `key`: its ID.
    pub fn request(&mut self, key: &str, request: AgentRequest) -> u64 {
        let request_id = self.next_request;
        self.next_request += 1;
        self.send(&HostFrame::Request(RequestFrame {
            request_id,
            idempotency_key: IdempotencyKey::try_from(key).unwrap(),
            request,
        }));
        request_id
    }

    /// Reads until the answer to `request_id`; other frames stay for later reads.
    pub fn answer(&mut self, request_id: u64) -> Result<AgentResponse, AgentError> {
        let mut kept = VecDeque::new();
        let answer = loop {
            let frame = self
                .next()
                .expect("the connection closed before the answer");
            match frame {
                Received::Control(GuestFrame::Response(response))
                    if response.request_id == request_id =>
                {
                    break Ok(response.response);
                }
                Received::Control(GuestFrame::Error(error))
                    if error.request_id == Some(request_id) =>
                {
                    break Err(error.error);
                }
                other => kept.push_back(other),
            }
        };
        kept.extend(self.pending.drain(..));
        self.pending = kept;
        answer
    }

    /// Sends a request and reads its answer.
    pub fn call(&mut self, key: &str, request: AgentRequest) -> Result<AgentResponse, AgentError> {
        let id = self.request(key, request);
        self.answer(id)
    }

    /// Reads an execution's output until its exit: stdout, stderr and the exit code.
    pub fn until_exit(&mut self, execution_id: u64) -> (Vec<u8>, Vec<u8>, i64) {
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        loop {
            match self.next().expect("the connection closed before the exit") {
                Received::Output {
                    execution_id: id,
                    stream,
                    data,
                    ..
                } if id == execution_id => {
                    if stream == 1 {
                        stdout.extend(data);
                    } else {
                        stderr.extend(data);
                    }
                }
                Received::Control(GuestFrame::Exit(exit))
                    if exit.result.execution_id == execution_id =>
                {
                    return (stdout, stderr, exit.result.exit_code);
                }
                _ => {}
            }
        }
    }

    /// Whether the service closed the connection.
    pub fn closed(&mut self) -> bool {
        let mut byte = [0u8; 1];
        matches!(self.stream.read(&mut byte), Ok(0) | Err(_))
    }
}

/// A request from its JSON.
pub fn request(json: serde_json::Value) -> AgentRequest {
    serde_json::from_value(json).unwrap()
}

/// The first bind of a guest.
pub fn bootstrap_request() -> AgentRequest {
    request(serde_json::json!({
        "operation": "service_bootstrap",
        "payload": {
            "instance_id": "vm-1",
            "adopt": false,
            "sandbox_id": "sbx",
            "wall_clock_unix_nanos": 1_700_000_000_000_000_000u64,
            "network": {
                "mtu": 1500,
                "gateway_mac": "02:00:00:00:00:01",
                "ipv4": {"address": "10.0.0.2", "prefix_len": 24, "gateway": "10.0.0.1"}
            }
        }
    }))
}

/// Binds the service on the management port.
pub fn bootstrap(agent: &Agent<TestPlatform>) {
    let mut management = connect(agent, Port::Management);
    management.hello().1.unwrap();
    management.call("bootstrap", bootstrap_request()).unwrap();
}

/// A bound service and a client past its handshake on the agent port.
pub fn ready() -> (Agent<TestPlatform>, Client) {
    let agent = agent();
    bootstrap(&agent);
    let mut client = connect(&agent, Port::Agent);
    client.hello().1.unwrap();
    (agent, client)
}
