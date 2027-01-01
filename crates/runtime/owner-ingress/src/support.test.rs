//! Fakes and builders the unit tests share.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_guest_wire::agent::v1::{
    ExecutionOutput, OutputStream, guest_envelope, host_envelope,
};
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, BootMarks, ExecAccepted, ExecResult, ExitFrame, GuestFrame,
    HostFrame, Response, RootfsState, RootfsTransport,
};
use agentrun_guest_wire::{
    AgentError, AgentErrorCode, ErrorFrame, FRAME_HEADER_BYTES, GuestWireVersion, HelloAck, Ready,
    StreamFrame, decode_control_json, decode_host, encode_control, payload_length,
};
use agentrun_identity::{ExecutionId, NodeTag, Run, SandboxId, Tenancy, TenantId, Uuid};
use agentrun_ticket::{KeyId, KeySet, TicketIssuer, TicketKind};
use bytes::Bytes;
use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

use crate::route::{DataPlane, DesktopSystem, Lifecycle, ResumeMode, Route};

/// The sandbox of number `n`.
pub(crate) fn sandbox(n: u128) -> SandboxId {
    SandboxId::new(
        TenantId::parse("t0a1b2c3").unwrap(),
        n,
        NodeTag::parse("n9x8y7w6").unwrap(),
    )
}

/// The run of number `n` at tenancy `tenancy`.
pub(crate) fn run(tenancy: u64, n: u8) -> Run {
    Run {
        tenancy: Tenancy(tenancy),
        execution: ExecutionId::from_uuid(Uuid::from_bytes([n; 16])),
    }
}

/// A running route of `sandbox` on `run`, its data plane open.
pub(crate) fn running(sandbox: SandboxId, run: Run) -> Route {
    Route {
        sandbox_id: sandbox,
        state: Lifecycle::Running,
        resume_mode: Some(ResumeMode::MemoryRestore),
        auto_resume: Some(true),
        vsock: Some(PathBuf::from("/run/vm/vsock.sock")),
        run: Some(run),
        sdk: None,
        data_plane: DataPlane::Open,
        desktop: None,
        desktop_system: DesktopSystem::Unspecified,
    }
}

/// The same route in `state`.
pub(crate) fn in_state(mut route: Route, state: Lifecycle) -> Route {
    route.state = state;
    route
}

/// A signer and the key set that verifies it.
pub(crate) fn issuer() -> (TicketIssuer, KeySet) {
    let issuer = TicketIssuer::new(KeyId::parse("test").unwrap(), &[7u8; 32]);
    let keys = KeySet::new([issuer.issuer_key()]).unwrap();
    (issuer, keys)
}

/// A connect ticket of `sandbox`, valid now.
pub(crate) fn connect_ticket(issuer: &TicketIssuer, sandbox: SandboxId) -> String {
    let now = crate::clock::unix_secs();
    issuer
        .sign(TicketKind::Connect, sandbox, now, now + 300)
        .into_token()
}

/// An ingress ticket of `sandbox` for `port`, valid now.
pub(crate) fn ingress_ticket(issuer: &TicketIssuer, sandbox: SandboxId, port: u16) -> String {
    let issued = issuer.issue_ingress(sandbox, port, None, crate::clock::unix_secs());
    issued.unwrap().into_token()
}

/// A ticket of `sandbox` for a raw stream to `port`, valid now.
pub(crate) fn port_ticket(issuer: &TicketIssuer, sandbox: SandboxId, port: u16) -> String {
    let issued = issuer.issue_port(sandbox, port, None, crate::clock::unix_secs());
    issued.unwrap().into_token()
}

/// What becomes of a program in a scripted guest.
#[derive(Clone, Debug)]
pub(crate) enum Play {
    /// It reads its whole input, writes both of its outputs and ends.
    Ends {
        status: i64,
        output: Vec<u8>,
        reason: String,
    },
    /// The agent refuses the start, with whether it says to try again.
    Refused(AgentErrorCode, bool),
    /// The agent took the start, and there is no such program.
    NotThere,
    /// The connection ends before the start is answered.
    NoAnswer,
    /// The connection ends once the program has its input.
    Breaks,
    /// It reads its input and goes on for ever.
    Stays,
    /// It writes so many bytes and goes on for ever.
    Writes(usize),
}

impl Play {
    /// One that ends well with `output`.
    pub(crate) fn answers(output: impl Into<Vec<u8>>) -> Self {
        Play::ends(0, output, "")
    }

    pub(crate) fn ends(status: i64, output: impl Into<Vec<u8>>, reason: &str) -> Self {
        Play::Ends {
            status,
            output: output.into(),
            reason: reason.to_owned(),
        }
    }
}

/// A guest whose agent runs programs as its script says, one play for each start.
#[derive(Debug, Default)]
pub(crate) struct Programs {
    pub(crate) plays: Mutex<VecDeque<Play>>,
    /// The words and the input of each program that got both.
    pub(crate) asked: Mutex<Vec<(Vec<String>, Vec<u8>)>>,
    kills: AtomicUsize,
}

impl Programs {
    pub(crate) fn playing(plays: impl IntoIterator<Item = Play>) -> Arc<Self> {
        let plays = Mutex::new(plays.into_iter().collect());
        Arc::new(Programs {
            plays,
            ..Programs::default()
        })
    }

    pub(crate) fn killed(&self) -> usize {
        self.kills.load(Ordering::SeqCst)
    }

    /// Serves one connection of the agent port.
    pub(crate) async fn serve(self: Arc<Self>, mut stream: DuplexStream) {
        let mut running: Option<(Vec<String>, Vec<u8>, Play)> = None;
        loop {
            let mut header = [0u8; FRAME_HEADER_BYTES];
            if stream.read_exact(&mut header).await.is_err() {
                return;
            }
            let mut payload = vec![0; payload_length(header).unwrap()];
            if stream.read_exact(&mut payload).await.is_err() {
                return;
            }
            let frames = match decode_host(payload.into()).unwrap().payload.unwrap() {
                host_envelope::Payload::ControlJson(json) => {
                    match decode_control_json(&json).unwrap() {
                        HostFrame::Hello(hello) => greeting(hello.wire),
                        HostFrame::Request(request) => {
                            let AgentRequest::Execute(exec) = request.request else {
                                panic!("a request that runs no program");
                            };
                            let play = self.plays.lock().pop_front().unwrap();
                            let frame = match play {
                                Play::NoAnswer => return,
                                Play::Refused(code, retryable) => GuestFrame::Error(ErrorFrame {
                                    request_id: Some(request.request_id),
                                    error: AgentError {
                                        code,
                                        message: "refused".to_owned(),
                                        retryable,
                                    },
                                }),
                                play => {
                                    running = Some((exec.argv, Vec::new(), play));
                                    GuestFrame::Response(Response {
                                        request_id: request.request_id,
                                        response: AgentResponse::ExecAccepted(ExecAccepted {
                                            started: true,
                                            execution_id: 1,
                                            input_credit: Some(1 << 20),
                                        }),
                                    })
                                }
                            };
                            vec![encode_control(&frame).unwrap()]
                        }
                        HostFrame::KillExecution(_) => {
                            self.kills.fetch_add(1, Ordering::SeqCst);
                            vec![exit(137, None)]
                        }
                        _ => Vec::new(),
                    }
                }
                host_envelope::Payload::ExecutionInput(part) => {
                    let (words, mut input, play) = running.take().unwrap();
                    input.extend_from_slice(&part.data);
                    if part.eof {
                        self.asked.lock().push((words, input));
                        match play {
                            Play::Ends {
                                status,
                                output,
                                reason,
                            } => {
                                let mut frames = written(OutputStream::Stdout, &output);
                                frames.extend(written(OutputStream::Stderr, reason.as_bytes()));
                                frames.push(exit(status, None));
                                frames
                            }
                            Play::NotThere => vec![exit(-1, Some("no such program"))],
                            Play::Breaks => return,
                            Play::Writes(bytes) => written(OutputStream::Stdout, &vec![0; bytes]),
                            _ => Vec::new(),
                        }
                    } else {
                        running = Some((words, input, play));
                        Vec::new()
                    }
                }
                _ => Vec::new(),
            };
            for frame in frames {
                if stream.write_all(&frame).await.is_err() {
                    return;
                }
            }
        }
    }
}

fn greeting(wire: GuestWireVersion) -> Vec<Vec<u8>> {
    let ack = GuestFrame::HelloAck(HelloAck {
        wire,
        agent: "scripted 1".to_owned(),
    });
    let ready = GuestFrame::Ready(Ready {
        boot: BootMarks {
            agent_start_uptime_us: 1,
            ready_uptime_us: 2,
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
        exchange: None,
        restored: None,
        vm_generation_device: None,
        hooks: None,
    });
    [ack, ready]
        .iter()
        .map(|frame| encode_control(frame).unwrap())
        .collect()
}

fn written(stream: OutputStream, data: &[u8]) -> Vec<Vec<u8>> {
    let mut offset = 0;
    data.chunks(16 << 10)
        .map(|part| {
            let output = ExecutionOutput {
                execution_id: 1,
                stream: stream as i32,
                data: Bytes::copy_from_slice(part),
                offset,
            };
            offset += part.len() as u64;
            StreamFrame::guest(guest_envelope::Payload::ExecutionOutput(output))
                .unwrap()
                .to_vec()
        })
        .collect()
}

fn exit(status: i64, setup_error: Option<&str>) -> Vec<u8> {
    let frame = GuestFrame::Exit(ExitFrame {
        result: ExecResult {
            execution_id: 1,
            exit_code: status,
            setup_error: setup_error.map(str::to_owned),
            oom_killed: None,
            sentry_end: None,
            cpu_time_us: None,
        },
    });
    encode_control(&frame).unwrap()
}
