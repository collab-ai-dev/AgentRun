//! The agent's end of a connection, held by the test: it reads what the client sends frame by
//! frame and answers what the test says.

use std::time::Duration;

use agentrun_guest_client::{GuestSession, SessionConfig};
use agentrun_guest_wire::agent::v1::{
    self as pb, ExecutionOutput, guest_envelope, host_envelope::Payload,
};
use agentrun_guest_wire::operations::{
    AgentError, AgentRequest, AgentResponse, BootMarks, ErrorFrame, ExecRequest, GuestFrame,
    HostFrame, Ready, RequestFrame, Response, RootfsState, RootfsTransport,
};
use agentrun_guest_wire::{
    AgentErrorCode, FrameBuffer, GuestWireVersion, Hello, HelloAck, IdempotencyKey, StreamFrame,
    decode_control_json, decode_host, encode_control,
};
use bytes::Bytes;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::time::Instant;

pub struct Agent {
    stream: DuplexStream,
    buffer: FrameBuffer,
}

/// A session on the current wire and the agent's end of it.
pub async fn connected() -> (GuestSession, Agent) {
    connected_with(SessionConfig::default(), GuestWireVersion::CURRENT, 1 << 20).await
}

/// A session whose agent speaks `wire`, over a connection that holds `room` bytes each way.
pub async fn connected_with(
    config: SessionConfig,
    wire: GuestWireVersion,
    room: usize,
) -> (GuestSession, Agent) {
    let (ours, theirs) = tokio::io::duplex(room);
    let mut agent = Agent {
        stream: theirs,
        buffer: FrameBuffer::new(4096),
    };
    let hello = Hello::fresh();
    let handshake = GuestSession::handshake(ours, &hello, config, Duration::from_secs(5));
    let greet = async {
        assert!(matches!(agent.control().await, HostFrame::Hello(_)));
        agent
            .send(&GuestFrame::HelloAck(HelloAck {
                wire,
                agent: "scripted 1".into(),
            }))
            .await;
        agent.send(&GuestFrame::Ready(ready())).await;
    };
    let (session, ()) = tokio::join!(handshake, greet);
    (session.unwrap(), agent)
}

pub fn ready() -> Ready {
    Ready {
        boot: BootMarks {
            agent_start_uptime_us: 10,
            ready_uptime_us: 20,
        },
        rootfs: RootfsState {
            transport: RootfsTransport::Block,
            device: "vda".into(),
            source: "/dev/vda".into(),
            filesystem: "ext4".into(),
            read_only: false,
            dax: false,
            lower: None,
        },
        exchange: None,
        restored: None,
        vm_generation_device: Some(true),
        hooks: None,
    }
}

impl Agent {
    /// The next frame's payload; `None` where the client ended the connection.
    pub async fn next(&mut self) -> Option<Payload> {
        loop {
            if let Some(frame) = self.buffer.next_frame().unwrap() {
                return decode_host(frame).unwrap().payload;
            }
            if self.stream.read_buf(self.buffer.space()).await.unwrap() == 0 {
                assert!(self.buffer.is_empty(), "an end inside a frame");
                return None;
            }
        }
    }

    /// The next frame, which is a control frame.
    pub async fn control(&mut self) -> HostFrame {
        match self.next().await.unwrap() {
            Payload::ControlJson(json) => decode_control_json(&json).unwrap(),
            other => panic!("{other:?}"),
        }
    }

    /// The next frame, which is a request.
    pub async fn request(&mut self) -> RequestFrame {
        match self.control().await {
            HostFrame::Request(request) => request,
            other => panic!("{other:?}"),
        }
    }

    pub async fn send(&mut self, frame: &GuestFrame) {
        let frame = encode_control(frame).unwrap();
        self.stream.write_all(&frame).await.unwrap();
    }

    pub async fn answer(&mut self, request_id: u64, response: AgentResponse) {
        self.send(&GuestFrame::Response(Response {
            request_id,
            response,
        }))
        .await;
    }

    pub async fn refuse(&mut self, request_id: Option<u64>, code: AgentErrorCode) {
        self.send(&GuestFrame::Error(ErrorFrame {
            request_id,
            error: AgentError {
                code,
                message: "no".into(),
                retryable: false,
            },
        }))
        .await;
    }

    pub async fn stream(&mut self, payload: guest_envelope::Payload) {
        let frame = StreamFrame::guest(payload).unwrap().to_vec();
        self.stream.write_all(&frame).await.unwrap();
    }

    /// Standard output of an execution.
    pub async fn stdout(&mut self, execution_id: u64, offset: u64, data: &[u8]) {
        self.stream(guest_envelope::Payload::ExecutionOutput(ExecutionOutput {
            execution_id,
            stream: pb::OutputStream::Stdout as i32,
            data: Bytes::copy_from_slice(data),
            offset,
        }))
        .await;
    }
}

pub fn key(text: &str) -> IdempotencyKey {
    IdempotencyKey::try_from(text).unwrap()
}

pub fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

pub fn exec() -> ExecRequest {
    ExecRequest {
        argv: vec!["cat".into()],
        cwd: None,
        env: None,
        run_as: None,
        confinement: None,
        name: None,
        supervision: None,
        whole_tree: None,
        oom_score_adj: None,
        output_window: None,
    }
}

/// The window that a request asks for its process's output.
pub fn window_of(request: &AgentRequest) -> Option<u64> {
    match request {
        AgentRequest::Execute(exec) => exec.output_window,
        AgentRequest::CreateSession(create) => create.output_window,
        AgentRequest::Attach(attach) => attach.output_window,
        other => panic!("{other:?}"),
    }
}
