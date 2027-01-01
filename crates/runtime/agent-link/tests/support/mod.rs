//! An in-memory fake agent speaking the guest wire's agent side, and a fake VMM serving it
//! behind a hybrid vsock Unix socket.

#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use agentrun_guest_wire::agent::v1::{
    ExecutionOutput, FileCredit, FileOutput, OutputStream as WireStream, ResponseData,
    guest_envelope, host_envelope,
};
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, BootMarks, CreateSessionResponse, DownloadOpened, ExecAccepted,
    ExecResult, ExitFrame, FileWatchEvent, FileWatchEventFrame, FileWatchResponse, GuestFrame,
    HostFrame, ReclaimGuestResponse, Response, RootfsState, RootfsTransport, ServiceBootstrapped,
    ServiceResumed, TransferDirection, TransferEndedFrame, TransferResult, UploadOpened,
    WatchEventKind, WorkspaceDiffResponse,
};
use agentrun_guest_wire::{
    AgentError, AgentErrorCode, ErrorFrame, FRAME_HEADER_BYTES, GuestWireVersion, HelloAck, Ready,
    StreamFrame, decode_control_json, decode_host, encode_control, payload_length,
};
use bytes::{Bytes, BytesMut};
use parking_lot::Mutex;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::UnixListener;
use tokio::sync::mpsc;

/// The file a download reads.
pub const FILE: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
/// What every execution writes to its standard output first.
const GREETING: &[u8] = b"hello world\n";
/// The credit the agent grants an upload at a time.
pub const UPLOAD_WINDOW: u64 = 8;
/// The room for input that a process begins with, more than these tests send.
const INPUT_CREDIT: u64 = 1 << 20;

/// What the fake agent does.
#[derive(Debug)]
pub struct Agent {
    /// The wire it speaks.
    pub wire: Mutex<GuestWireVersion>,
    /// Sends what is no frame in place of its first answer, this many times.
    pub garbled: AtomicU32,
    /// Answers nothing at all once set (a frozen guest).
    pub silent: AtomicBool,
    /// Answers `HelloAck` but never `Ready`.
    pub no_ready: AtomicBool,
    /// Names this machine ID in `Ready` instead of the seed's.
    pub wrong_seed: AtomicBool,
    /// The root `Ready` shows.
    pub rootfs: Mutex<RootfsState>,
    /// Whether `Ready` shows a bound VM generation device.
    pub generation_device: Mutex<Option<bool>>,
    /// Holds the answers of `get_metrics` forever.
    pub hold_metrics: AtomicBool,
    pub hellos: AtomicU32,
    pub keepalives: AtomicU32,
    pub seeds_taken: AtomicU32,
    pub machine_id: Mutex<Option<String>>,
    /// Remembered answers by key: the request's JSON and the answer.
    remembered: Mutex<HashMap<String, (String, AgentResponse)>>,
    next_id: AtomicU64,
    pub uploaded: Mutex<Vec<u8>>,
    /// How the management port answers the next requests to bind the service; past them, as it
    /// is asked.
    pub binding_answers: Mutex<VecDeque<Bind>>,
    /// The requests that asked to bind the service, in order.
    pub binding_asked: Mutex<Vec<AgentRequest>>,
}

/// An answer of the management port.
#[derive(Clone, Copy, Debug)]
pub enum Bind {
    /// A refusal, with whether it is marked retryable.
    Refused(AgentErrorCode, bool),
    /// A binding to another VMM than the request names.
    AnotherInstance,
    /// None: the connection stays open.
    Silent,
}

impl Default for Agent {
    fn default() -> Self {
        Agent {
            wire: Mutex::new(GuestWireVersion::CURRENT),
            garbled: AtomicU32::new(0),
            silent: AtomicBool::new(false),
            no_ready: AtomicBool::new(false),
            wrong_seed: AtomicBool::new(false),
            rootfs: Mutex::new(block_root()),
            generation_device: Mutex::new(Some(true)),
            hold_metrics: AtomicBool::new(false),
            hellos: AtomicU32::new(0),
            keepalives: AtomicU32::new(0),
            seeds_taken: AtomicU32::new(0),
            machine_id: Mutex::new(None),
            remembered: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            uploaded: Mutex::new(Vec::new()),
            binding_answers: Mutex::new(VecDeque::new()),
            binding_asked: Mutex::new(Vec::new()),
        }
    }
}

/// A writable ext4 root on block device `vda`, with no lower.
pub fn block_root() -> RootfsState {
    RootfsState {
        transport: RootfsTransport::Block,
        device: "vda".into(),
        source: "/dev/vda".into(),
        filesystem: "ext4".into(),
        read_only: false,
        dax: false,
        lower: None,
    }
}

fn ready(agent: &Agent, restored: Option<String>) -> Ready {
    Ready {
        boot: BootMarks {
            agent_start_uptime_us: 10,
            ready_uptime_us: 20,
        },
        rootfs: agent.rootfs.lock().clone(),
        exchange: None,
        restored,
        vm_generation_device: *agent.generation_device.lock(),
        hooks: None,
    }
}

fn refusal(request_id: Option<u64>, code: AgentErrorCode, message: &str) -> GuestFrame {
    GuestFrame::Error(ErrorFrame {
        request_id,
        error: AgentError {
            code,
            message: message.into(),
            retryable: code == AgentErrorCode::ResourceExhausted,
        },
    })
}

type Out = mpsc::UnboundedSender<Vec<u8>>;

fn send(out: &Out, frame: &GuestFrame) {
    let _ = out.send(encode_control(frame).unwrap());
}

fn send_stream(out: &Out, payload: guest_envelope::Payload) {
    let _ = out.send(StreamFrame::guest(payload).unwrap().to_vec());
}

#[derive(Default)]
struct Connection {
    greeted: bool,
    /// Each upload's bytes received and the credit granted.
    uploads: HashMap<u64, (u64, u64)>,
    downloads: HashMap<u64, (u64, u64)>,
    echo: HashMap<u64, u64>,
}

impl Agent {
    /// Answers a request to bind the service.
    fn bind(&self, id: u64, request: AgentRequest, out: &Out) {
        let answer = self.binding_answers.lock().pop_front();
        self.binding_asked.lock().push(request.clone());
        let another = matches!(answer, Some(Bind::AnotherInstance));
        let instance = |asked: String| if another { "another".to_owned() } else { asked };
        match answer {
            Some(Bind::Silent) => return,
            Some(Bind::Refused(code, retryable)) => {
                let error = AgentError {
                    code,
                    message: "not bound".into(),
                    retryable,
                };
                let request_id = Some(id);
                return send(out, &GuestFrame::Error(ErrorFrame { request_id, error }));
            }
            Some(Bind::AnotherInstance) | None => {}
        }
        let response = match request {
            AgentRequest::ServiceBootstrap(asked) => {
                AgentResponse::ServiceBootstrapped(ServiceBootstrapped {
                    instance_id: instance(asked.instance_id),
                    sandbox_id: asked.sandbox_id,
                })
            }
            AgentRequest::ServiceResume(asked) => AgentResponse::ServiceResumed(ServiceResumed {
                instance_id: instance(asked.instance_id),
                sandbox_id: asked.sandbox_id,
                tenancy: asked.tenancy,
                generation: asked.generation,
                restore_id: asked.restore_id,
            }),
            _ => return,
        };
        let request_id = id;
        send(
            out,
            &GuestFrame::Response(Response {
                request_id,
                response,
            }),
        );
    }

    /// Serves one connection of the agent port until it ends.
    pub async fn serve<S: AsyncRead + AsyncWrite + Send + 'static>(self: Arc<Self>, stream: S) {
        let (mut reader, mut writer) = tokio::io::split(stream);
        let (out, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let writer_task = tokio::spawn(async move {
            while let Some(frame) = rx.recv().await {
                if writer.write_all(&frame).await.is_err() {
                    return;
                }
            }
            let _ = writer.shutdown().await;
        });
        let mut state = Connection::default();
        let mut buffer = BytesMut::new();
        loop {
            let mut header = [0u8; FRAME_HEADER_BYTES];
            if reader.read_exact(&mut header).await.is_err() {
                break;
            }
            let Ok(length) = payload_length(header) else {
                break;
            };
            buffer.clear();
            buffer.resize(length, 0);
            if reader.read_exact(&mut buffer[..]).await.is_err() {
                break;
            }
            if self.silent.load(Ordering::SeqCst) {
                continue;
            }
            let envelope = decode_host(buffer.split().freeze()).unwrap();
            if !self.handle(&mut state, envelope.payload.unwrap(), &out) {
                break;
            }
        }
        drop(out);
        let _ = writer_task.await;
    }

    /// Handles one frame; answers whether the connection goes on.
    fn handle(&self, state: &mut Connection, payload: host_envelope::Payload, out: &Out) -> bool {
        match payload {
            host_envelope::Payload::ControlJson(json) => {
                let frame: HostFrame = decode_control_json(&json).unwrap();
                self.control(state, frame, out)
            }
            host_envelope::Payload::ExecutionInput(input) => {
                // An echo: input comes back as output behind the greeting; eof ends it.
                let id = input.execution_id;
                if !input.data.is_empty() {
                    send_stream(
                        out,
                        guest_envelope::Payload::ExecutionOutput(ExecutionOutput {
                            execution_id: id,
                            stream: WireStream::Stdout as i32,
                            data: input.data.clone(),
                            offset: GREETING.len() as u64 + input.offset,
                        }),
                    );
                }
                if input.eof {
                    send(
                        out,
                        &GuestFrame::Exit(ExitFrame {
                            result: ExecResult {
                                execution_id: id,
                                exit_code: 0,
                                setup_error: None,
                                oom_killed: None,
                                sentry_end: None,
                                cpu_time_us: None,
                            },
                        }),
                    );
                }
                state
                    .echo
                    .insert(id, input.offset + input.data.len() as u64);
                true
            }
            host_envelope::Payload::SessionInput(input) => {
                send(
                    out,
                    &GuestFrame::Response(Response {
                        request_id: input.request_id,
                        response: AgentResponse::SessionInputAccepted,
                    }),
                );
                true
            }
            host_envelope::Payload::FileInput(input) => {
                let (held, granted) = state.uploads[&input.transfer_id];
                let mut uploaded = self.uploaded.lock();
                assert_eq!(input.offset, held, "no gap and no replay in these tests");
                assert!(
                    input.offset + input.data.len() as u64 <= granted,
                    "past the credit"
                );
                uploaded.extend_from_slice(&input.data);
                let received = held + input.data.len() as u64;
                state
                    .uploads
                    .insert(input.transfer_id, (received, received + UPLOAD_WINDOW));
                if input.eof {
                    send(
                        out,
                        &GuestFrame::TransferEnded(TransferEndedFrame {
                            transfer_id: input.transfer_id,
                            result: TransferResult {
                                bytes: received,
                                sha256: None,
                            },
                        }),
                    );
                } else {
                    send_stream(
                        out,
                        guest_envelope::Payload::FileCredit(FileCredit {
                            transfer_id: input.transfer_id,
                            up_to: received + UPLOAD_WINDOW,
                        }),
                    );
                }
                true
            }
            host_envelope::Payload::OutputCredit(_) => true,
            host_envelope::Payload::FileCredit(credit) => {
                self.download(state, credit.transfer_id, Some(credit.up_to), out);
                true
            }
        }
    }

    fn control(&self, state: &mut Connection, frame: HostFrame, out: &Out) -> bool {
        match frame {
            HostFrame::Hello(hello) => {
                self.hellos.fetch_add(1, Ordering::SeqCst);
                let garble = |left: u32| left.checked_sub(1);
                if (self.garbled)
                    .fetch_update(Ordering::SeqCst, Ordering::SeqCst, garble)
                    .is_ok()
                {
                    let _ = out.send(vec![0, 0, 0, 3, 0xff, 0xff, 0xff]);
                    return false;
                }
                let ours = *self.wire.lock();
                let ack = |wire| {
                    GuestFrame::HelloAck(HelloAck {
                        wire,
                        agent: "fake-agent 1".into(),
                    })
                };
                let Ok(spoken) = ours.admit(hello.wire) else {
                    send(out, &ack(ours));
                    send(
                        out,
                        &refusal(None, AgentErrorCode::Unsupported, "another major"),
                    );
                    return false;
                };
                let restored = hello.restore.map(|seed| {
                    let mut held = self.machine_id.lock();
                    if held.as_deref() != Some(seed.machine_id.as_str()) {
                        self.seeds_taken.fetch_add(1, Ordering::SeqCst);
                        *held = Some(seed.machine_id.clone());
                    }
                    if self.wrong_seed.load(Ordering::SeqCst) {
                        "someone-else".to_string()
                    } else {
                        seed.machine_id
                    }
                });
                send(out, &ack(spoken));
                if !self.no_ready.load(Ordering::SeqCst) {
                    send(out, &GuestFrame::Ready(ready(self, restored)));
                }
                state.greeted = true;
                true
            }
            HostFrame::Keepalive(_) => {
                self.keepalives.fetch_add(1, Ordering::SeqCst);
                true
            }
            HostFrame::Request(request) if !state.greeted => {
                send(
                    out,
                    &refusal(
                        Some(request.request_id),
                        AgentErrorCode::Conflict,
                        "before hello",
                    ),
                );
                true
            }
            HostFrame::Request(request) => {
                let id = request.request_id;
                let key = request.idempotency_key.as_str().to_string();
                let content = serde_json::to_string(&request.request).unwrap();
                if matches!(
                    request.request,
                    AgentRequest::ServiceBootstrap(_) | AgentRequest::ServiceResume(_)
                ) {
                    self.bind(id, request.request, out);
                    return true;
                }
                if request.request.remembered() {
                    let remembered = self.remembered.lock().get(&key).cloned();
                    if let Some((held, answer)) = remembered {
                        if held != content {
                            send(
                                out,
                                &refusal(
                                    Some(id),
                                    AgentErrorCode::Conflict,
                                    "the key's request differs",
                                ),
                            );
                        } else {
                            self.answer(state, id, answer, out);
                        }
                        return true;
                    }
                }
                let response = match &request.request {
                    AgentRequest::Probe => AgentResponse::Alive,
                    AgentRequest::GetMetrics if self.hold_metrics.load(Ordering::SeqCst) => {
                        return true;
                    }
                    AgentRequest::ReclaimGuest(reclaim) => {
                        AgentResponse::GuestReclaimed(ReclaimGuestResponse {
                            steps: reclaim
                                .steps
                                .iter()
                                .map(|step| agentrun_guest_wire::operations::ReclaimStepOutcome {
                                    step: *step,
                                    outcome: agentrun_guest_wire::operations::ReclaimResult::Ran,
                                    elapsed_ms: 1,
                                    bytes: None,
                                })
                                .collect(),
                        })
                    }
                    AgentRequest::Execute(_) => AgentResponse::ExecAccepted(ExecAccepted {
                        started: true,
                        execution_id: self.next_id.fetch_add(1, Ordering::SeqCst),
                        input_credit: Some(INPUT_CREDIT),
                    }),
                    AgentRequest::CreateSession(create) => {
                        AgentResponse::SessionCreated(CreateSessionResponse {
                            kind: create.kind,
                            session_id: self.next_id.fetch_add(1, Ordering::SeqCst),
                            input_credit: Some(INPUT_CREDIT),
                        })
                    }
                    AgentRequest::OpenTransfer(open) => match &open.direction {
                        TransferDirection::Upload(_) => {
                            let transfer_id = self.next_id.fetch_add(1, Ordering::SeqCst);
                            state.uploads.insert(transfer_id, (0, UPLOAD_WINDOW));
                            AgentResponse::UploadOpened(UploadOpened {
                                transfer_id,
                                offset: 0,
                                credit: UPLOAD_WINDOW,
                            })
                        }
                        TransferDirection::Download(download) => {
                            let offset = download.offset.unwrap_or(0);
                            let transfer_id = self.next_id.fetch_add(1, Ordering::SeqCst);
                            state
                                .downloads
                                .insert(transfer_id, (offset, offset + download.window));
                            AgentResponse::DownloadOpened(DownloadOpened {
                                transfer_id,
                                offset,
                                size: FILE.len() as u64,
                            })
                        }
                    },
                    AgentRequest::WatchFiles(_) => {
                        AgentResponse::FileWatchStarted(FileWatchResponse {
                            watch_id: self.next_id.fetch_add(1, Ordering::SeqCst),
                        })
                    }
                    AgentRequest::DiffWorkspace(request) => {
                        for (offset, part) in [(0u64, &b"diff "[..]), (5, b"of the workspace")] {
                            send_stream(
                                out,
                                guest_envelope::Payload::ResponseData(ResponseData {
                                    request_id: id,
                                    data: Bytes::copy_from_slice(part),
                                    offset,
                                }),
                            );
                        }
                        AgentResponse::WorkspaceDiff(WorkspaceDiffResponse {
                            bytes: 21,
                            workspace_id: request.workspace_id.clone(),
                        })
                    }
                    _ => {
                        send(
                            out,
                            &refusal(Some(id), AgentErrorCode::Unsupported, "not in the fake"),
                        );
                        return true;
                    }
                };
                if request.request.remembered() {
                    self.remembered
                        .lock()
                        .insert(key, (content, response.clone()));
                }
                self.answer(state, id, response, out);
                true
            }
            HostFrame::KillExecution(kill) => {
                send(
                    out,
                    &GuestFrame::Exit(ExitFrame {
                        result: ExecResult {
                            execution_id: kill.execution_id,
                            exit_code: 137,
                            setup_error: None,
                            oom_killed: None,
                            sentry_end: None,
                            cpu_time_us: None,
                        },
                    }),
                );
                true
            }
            HostFrame::EndTransfer(end) => {
                state.uploads.remove(&end.transfer_id);
                state.downloads.remove(&end.transfer_id);
                true
            }
        }
    }

    /// Sends an answer, then what it started: an execution's output and exit, a download's
    /// first bytes, a watch's first event.
    fn answer(&self, state: &mut Connection, request_id: u64, response: AgentResponse, out: &Out) {
        send(
            out,
            &GuestFrame::Response(Response {
                request_id,
                response: response.clone(),
            }),
        );
        match response {
            AgentResponse::ExecAccepted(accepted) => {
                let id = accepted.execution_id;
                for (stream, offset, data) in [
                    (WireStream::Stdout, 0u64, &GREETING[..6]),
                    (WireStream::Stdout, 6, &GREETING[6..]),
                    (WireStream::Stderr, 0, b"warn\n"),
                ] {
                    send_stream(
                        out,
                        guest_envelope::Payload::ExecutionOutput(ExecutionOutput {
                            execution_id: id,
                            stream: stream as i32,
                            data: Bytes::copy_from_slice(data),
                            offset,
                        }),
                    );
                }
            }
            AgentResponse::DownloadOpened(opened) => {
                self.download(state, opened.transfer_id, None, out);
            }
            AgentResponse::FileWatchStarted(started) => send(
                out,
                &GuestFrame::FileWatchEvent(FileWatchEventFrame {
                    event: FileWatchEvent {
                        kind: WatchEventKind::Created,
                        path: "/tmp/a".into(),
                        watch_id: started.watch_id,
                    },
                }),
            ),
            _ => {}
        }
    }

    /// Sends a download's bytes within the host's credit, then its end.
    fn download(&self, state: &mut Connection, transfer_id: u64, up_to: Option<u64>, out: &Out) {
        let Some((sent, granted)) = state.downloads.get_mut(&transfer_id) else {
            return;
        };
        if let Some(up_to) = up_to {
            *granted = (*granted).max(up_to);
        }
        let end = (FILE.len() as u64).min(*granted);
        while *sent < end {
            let take = (end - *sent).min(5);
            send_stream(
                out,
                guest_envelope::Payload::FileOutput(FileOutput {
                    transfer_id,
                    data: Bytes::copy_from_slice(&FILE[*sent as usize..(*sent + take) as usize]),
                    offset: *sent,
                }),
            );
            *sent += take;
        }
        if *sent == FILE.len() as u64 {
            send(
                out,
                &GuestFrame::TransferEnded(TransferEndedFrame {
                    transfer_id,
                    result: TransferResult {
                        bytes: FILE.len() as u64,
                        sha256: None,
                    },
                }),
            );
            state.downloads.remove(&transfer_id);
        }
    }
}

/// A fake VMM's hybrid vsock socket: `CONNECT 1024` reaches the agent; `CONNECT 1025` the
/// forwarder, which forwards a port named in `forwards` to an echo and refuses any other.
#[derive(Debug)]
pub struct Vmm {
    pub socket: PathBuf,
    pub agent: Arc<Agent>,
    /// Connections refused (closed before `OK`) before the agent is reachable.
    pub refuse_first: AtomicU32,
    pub connects: AtomicU32,
}

impl Vmm {
    pub fn start(dir: &Path, agent: Arc<Agent>) -> Arc<Vmm> {
        let socket = dir.join("vsock.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let vmm = Arc::new(Vmm {
            socket,
            agent,
            refuse_first: AtomicU32::new(0),
            connects: AtomicU32::new(0),
        });
        let serving = Arc::clone(&vmm);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(Arc::clone(&serving).connection(stream));
            }
        });
        vmm
    }

    async fn connection(self: Arc<Self>, mut stream: tokio::net::UnixStream) {
        self.connects.fetch_add(1, Ordering::SeqCst);
        let Some(line) = read_line(&mut stream).await else {
            return;
        };
        if self
            .refuse_first
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            return;
        }
        match line.as_str() {
            "CONNECT 1024\n" => {
                stream.write_all(b"OK 1073741824\n").await.unwrap();
                Arc::clone(&self.agent).serve(stream).await;
            }
            "CONNECT 1026\n" => {
                stream.write_all(b"OK 1073741826\n").await.unwrap();
                Arc::clone(&self.agent).serve(stream).await;
            }
            "CONNECT 1025\n" => {
                stream.write_all(b"OK 1073741825\n").await.unwrap();
                let Some(prelude) = read_line(&mut stream).await else {
                    return;
                };
                if prelude == "FORWARD 8080\n" {
                    stream.write_all(b"OK\n").await.unwrap();
                    let (mut r, mut w) = stream.into_split();
                    let _ = tokio::io::copy(&mut r, &mut w).await;
                    let _ = w.shutdown().await;
                } else {
                    stream.write_all(b"ERR guest_port_refused\n").await.unwrap();
                }
            }
            _ => {}
        }
    }
}

async fn read_line(stream: &mut tokio::net::UnixStream) -> Option<String> {
    let mut line = Vec::new();
    loop {
        let mut byte = [0u8; 1];
        if stream.read(&mut byte).await.ok()? == 0 {
            return None;
        }
        line.push(byte[0]);
        if byte[0] == b'\n' || line.len() > 64 {
            return String::from_utf8(line).ok();
        }
    }
}
