#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The macOS platform under the agent core, over in-memory connections, with real processes:
//! these start `posix_spawn` children and watch their ends with kqueue, so they need macOS. The
//! service's binding runs over a system that sets no clock and runs no command.
#![cfg(target_os = "macos")]

use std::sync::Arc;
use std::time::Duration;

use agentrun_agent_core::{Agent, GuestPlatform};
use agentrun_agent_state::AgentBounds;
use agentrun_guest_wire::agent::v1::{ExecutionInput, HostEnvelope, guest_envelope, host_envelope};
use agentrun_guest_wire::operations::{AgentResponse, GuestFrame, HostFrame};
use agentrun_guest_wire::{
    AgentError, AgentErrorCode, decode_control_json, decode_guest, encode_control, encode_host,
};
use agentrun_macos_agent::net::{CommandRunner, Outcome, Step};
use agentrun_macos_agent::spawn::SpawnGate;
use agentrun_macos_agent::{MacosCore, MacosGuest, ManagementPort, Service, ServiceSystem};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, ReadHalf, WriteHalf};

const WAIT: Duration = Duration::from_secs(10);

struct Quiet;

impl CommandRunner for Quiet {
    fn run(&self, _step: &Step) -> std::io::Result<Outcome> {
        Ok(Outcome::default())
    }
}

impl ServiceSystem for Quiet {
    fn set_clock(&self, _unix_nanos: u64) -> std::io::Result<()> {
        Ok(())
    }

    fn mix_entropy(&self, _bytes: &[u8; 32]) -> std::io::Result<()> {
        Ok(())
    }

    fn runner(&self) -> &dyn CommandRunner {
        self
    }

    fn note(&self, _line: &str) {}
}

fn core() -> Arc<MacosCore> {
    let service = Arc::new(Service::new(Arc::new(Quiet)));
    Arc::new(MacosCore::new(
        agentrun_macos_agent::rootfs::evidence(None),
        1,
        service,
    ))
}

fn guest_agent(core: &Arc<MacosCore>) -> Agent<MacosGuest> {
    let guest = MacosGuest::new(Arc::clone(core), SpawnGate::default()).unwrap();
    Agent::new(Arc::new(guest), AgentBounds::DEFAULT)
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
enum Event {
    Control(GuestFrame),
    Output { stream: i32, data: Vec<u8> },
}

struct Client {
    reader: ReadHalf<DuplexStream>,
    writer: WriteHalf<DuplexStream>,
    next_request: u64,
}

impl Client {
    fn over(host: DuplexStream) -> Client {
        let (reader, writer) = tokio::io::split(host);
        Client {
            reader,
            writer,
            next_request: 1,
        }
    }

    fn connect<P: GuestPlatform>(agent: &Agent<P>) -> Client {
        let slot = agent.admit_connection().unwrap();
        let (host, guest) = tokio::io::duplex(1 << 20);
        let agent = agent.clone();
        tokio::spawn(async move { agent.serve(guest, slot, 0).await });
        Client::over(host)
    }

    async fn send_json(&mut self, json: &str) {
        let frame: HostFrame = decode_control_json(json.as_bytes()).unwrap();
        self.writer
            .write_all(&encode_control(&frame).unwrap())
            .await
            .unwrap();
    }

    async fn hello(&mut self) -> Vec<GuestFrame> {
        self.send_json(r#"{"op":"hello","wire":"1.3"}"#).await;
        let mut frames = Vec::new();
        for _ in 0..2 {
            match self.next().await {
                Some(Event::Control(frame)) => frames.push(frame),
                other => panic!("not a handshake frame: {other:?}"),
            }
        }
        frames
    }

    async fn request(&mut self, request: &str) -> u64 {
        let id = self.next_request;
        self.next_request += 1;
        self.send_json(&format!(
            r#"{{"op":"request","request_id":{id},"idempotency_key":"key-{id}","request":{request}}}"#
        ))
        .await;
        id
    }

    async fn input(&mut self, execution_id: u64, data: &[u8], eof: bool) {
        let envelope = HostEnvelope {
            payload: Some(host_envelope::Payload::ExecutionInput(ExecutionInput {
                execution_id,
                data: bytes::Bytes::copy_from_slice(data),
                eof,
                offset: 0,
            })),
        };
        self.writer
            .write_all(&encode_host(&envelope).unwrap())
            .await
            .unwrap();
    }

    async fn next(&mut self) -> Option<Event> {
        tokio::time::timeout(WAIT, self.read_event())
            .await
            .expect("the agent sent nothing in time")
    }

    async fn read_event(&mut self) -> Option<Event> {
        let mut header = [0u8; 4];
        self.reader.read_exact(&mut header).await.ok()?;
        let mut payload = vec![0u8; u32::from_be_bytes(header) as usize];
        self.reader.read_exact(&mut payload).await.ok()?;
        match decode_guest(bytes::Bytes::from(payload)).unwrap().payload? {
            guest_envelope::Payload::ControlJson(json) => {
                Some(Event::Control(decode_control_json(&json).unwrap()))
            }
            guest_envelope::Payload::ExecutionOutput(output) => Some(Event::Output {
                stream: output.stream,
                data: output.data.to_vec(),
            }),
            guest_envelope::Payload::SessionOutput(output) => Some(Event::Output {
                stream: output.stream,
                data: output.data.to_vec(),
            }),
            other => panic!("unexpected frame {other:?}"),
        }
    }

    async fn outcome(&mut self, request_id: u64) -> Result<AgentResponse, AgentError> {
        loop {
            match self.next().await {
                Some(Event::Control(GuestFrame::Response(response)))
                    if response.request_id == request_id =>
                {
                    return Ok(response.response);
                }
                Some(Event::Control(GuestFrame::Error(error)))
                    if error.request_id == Some(request_id) =>
                {
                    return Err(error.error);
                }
                Some(Event::Control(GuestFrame::Keepalive(_))) => {}
                other => panic!("before the answer of {request_id}: {other:?}"),
            }
        }
    }

    /// Output by stream until the exit frame: stdout, stderr and the exit code.
    async fn until_exit(&mut self) -> (Vec<u8>, Vec<u8>, i64) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        loop {
            match self.next().await {
                Some(Event::Output { stream, data }) => {
                    if stream == 2 { &mut err } else { &mut out }.extend_from_slice(&data);
                }
                Some(Event::Control(GuestFrame::Exit(exit))) => {
                    return (out, err, exit.result.exit_code);
                }
                Some(Event::Control(GuestFrame::SessionExit(exit))) => {
                    return (out, err, exit.exit_code);
                }
                Some(Event::Control(GuestFrame::Keepalive(_))) => {}
                other => panic!("before the exit: {other:?}"),
            }
        }
    }

    async fn execute(&mut self, argv: &[&str]) -> Result<u64, AgentError> {
        let argv: Vec<String> = argv.iter().map(|arg| format!("{arg:?}")).collect();
        let id = self
            .request(&format!(
                r#"{{"operation":"execute","payload":{{"argv":[{}]}}}}"#,
                argv.join(",")
            ))
            .await;
        match self.outcome(id).await? {
            AgentResponse::ExecAccepted(accepted) => Ok(accepted.execution_id),
            other => panic!("not accepted: {other:?}"),
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_runs_with_posix_spawn_and_its_output_and_status_come_back() {
    let core = core();
    let agent = guest_agent(&core);
    let mut client = Client::connect(&agent);
    let ready = client.hello().await;
    assert!(matches!(ready[1], GuestFrame::Ready(_)));

    client.execute(&["echo", "hello", "macOS"]).await.unwrap();
    let (out, err, code) = client.until_exit().await;
    assert_eq!(out, b"hello macOS\n");
    assert!(err.is_empty());
    assert_eq!(code, 0);

    client
        .execute(&["/bin/sh", "-c", "echo oops >&2; exit 3"])
        .await
        .unwrap();
    let (_, err, code) = client.until_exit().await;
    assert_eq!(err, b"oops\n");
    assert_eq!(code, 3);

    client
        .execute(&["/bin/sh", "-c", "kill -9 $$"])
        .await
        .unwrap();
    assert_eq!(client.until_exit().await.2, 137);

    // A command that ends at once still answers its status.
    client.execute(&["true"]).await.unwrap();
    assert_eq!(client.until_exit().await.2, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_runs_as_root_in_its_home_with_its_environment_and_input() {
    let core = core();
    let agent = guest_agent(&core);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            r#"{"operation":"execute","payload":{"argv":["/bin/sh","-c","echo $GREETING $USER; pwd; cat"],"env":{"GREETING":"hi"},"cwd":"/usr"}}"#,
        )
        .await;
    let AgentResponse::ExecAccepted(accepted) = client.outcome(id).await.unwrap() else {
        panic!("not accepted");
    };
    client.input(accepted.execution_id, b"typed\n", true).await;
    let (out, _, code) = client.until_exit().await;
    assert_eq!(String::from_utf8(out).unwrap(), "hi root\n/usr\ntyped\n");
    assert_eq!(code, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_killed_command_ends_with_its_signal() {
    let core = core();
    let agent = guest_agent(&core);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client.execute(&["/bin/sleep", "30"]).await.unwrap();
    client
        .send_json(&format!(
            r#"{{"op":"kill_execution","execution_id":{id},"grace_ms":0}}"#
        ))
        .await;
    let code = client.until_exit().await.2;
    assert!(code == 137 || code == 143, "exit {code}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_profile_refuses_a_pty_a_named_user_a_missing_program_and_linux_work() {
    let core = core();
    let agent = guest_agent(&core);
    let mut client = Client::connect(&agent);
    client.hello().await;

    let pty = client
        .request(r#"{"operation":"create_session","payload":{"argv":["/bin/sh"],"kind":"pty"}}"#)
        .await;
    assert_eq!(
        client.outcome(pty).await.unwrap_err().code,
        AgentErrorCode::Unsupported
    );
    let user = client
        .request(r#"{"operation":"execute","payload":{"argv":["/bin/echo"],"run_as":{"kind":"user","name":"nobody"}}}"#)
        .await;
    assert_eq!(
        client.outcome(user).await.unwrap_err().code,
        AgentErrorCode::Unsupported
    );
    let missing = client.execute(&["no-such-program-anywhere"]).await;
    assert_eq!(missing.unwrap_err().code, AgentErrorCode::InvalidRequest);
    let environment = client
        .request(r#"{"operation":"set_environment","payload":{"env":{},"mode":"merge"}}"#)
        .await;
    assert_eq!(
        client.outcome(environment).await.unwrap_err().code,
        AgentErrorCode::Unsupported
    );
    let bind = client
        .request(r#"{"operation":"service_bootstrap","payload":{"instance_id":"vm","adopt":false,"sandbox_id":"sbx","wall_clock_unix_nanos":1}}"#)
        .await;
    assert_eq!(
        client.outcome(bind).await.unwrap_err().code,
        AgentErrorCode::PermissionDenied
    );

    // A shell session is pipes, and admitted.
    let shell = client
        .request(r#"{"operation":"create_session","payload":{"argv":["/bin/sh","-c","echo session"],"kind":"shell"}}"#)
        .await;
    assert!(matches!(
        client.outcome(shell).await.unwrap(),
        AgentResponse::SessionCreated(_)
    ));
    let (out, _, code) = client.until_exit().await;
    assert_eq!((out.as_slice(), code), (&b"session\n"[..], 0));

    let stat = client
        .request(
            r#"{"operation":"stat_file","payload":{"path":"/etc/hosts","follow_symlinks":true}}"#,
        )
        .await;
    assert!(matches!(
        client.outcome(stat).await.unwrap(),
        AgentResponse::FileStat(_)
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_agent_port_opens_once_the_management_port_binds_the_service() {
    let core = core();
    let agent = guest_agent(&core);
    let management = Agent::new(
        Arc::new(ManagementPort::new(Arc::clone(&core))),
        agentrun_macos_agent::start::management_bounds(),
    );

    let gated = |core: &Arc<MacosCore>, agent: &Agent<MacosGuest>| {
        let (host, guest) = tokio::io::duplex(1 << 20);
        let core = Arc::clone(core);
        let agent = agent.clone();
        tokio::spawn(async move {
            if let Some(stream) =
                agentrun_macos_agent::gate::admit(guest, &core.service, "macos").await
            {
                let slot = agent.admit_connection().unwrap();
                agent.serve(stream, slot, 0).await;
            }
        });
        Client::over(host)
    };

    let mut early = gated(&core, &agent);
    let frames = early.hello().await;
    assert!(matches!(frames[0], GuestFrame::HelloAck(_)));
    let GuestFrame::Error(error) = &frames[1] else {
        panic!("no error in place of ready: {frames:?}");
    };
    assert!(error.error.retryable);
    assert!(early.next().await.is_none(), "the connection is closed");

    let mut node = Client::connect(&management);
    assert!(matches!(node.hello().await[1], GuestFrame::Ready(_)));
    let execute = node
        .request(r#"{"operation":"execute","payload":{"argv":["/bin/echo"]}}"#)
        .await;
    assert_eq!(
        node.outcome(execute).await.unwrap_err().code,
        AgentErrorCode::PermissionDenied
    );
    let bind = node
        .request(r#"{"operation":"service_bootstrap","payload":{"instance_id":"vm","adopt":false,"sandbox_id":"sbx","wall_clock_unix_nanos":1}}"#)
        .await;
    assert!(matches!(
        node.outcome(bind).await.unwrap(),
        AgentResponse::ServiceBootstrapped(_)
    ));

    let mut late = gated(&core, &agent);
    assert!(matches!(late.hello().await[1], GuestFrame::Ready(_)));
    late.execute(&["echo", "bound"]).await.unwrap();
    assert_eq!(late.until_exit().await.0, b"bound\n");
}

/// The list of wire scenarios that every guest agent keeps, over this platform's processes and
/// files.
#[tokio::test(flavor = "multi_thread")]
async fn the_agent_keeps_the_wire_scenarios() {
    use agentrun_wire_scenarios::{Commands, Retention, Stream, System, run};

    let dir = tempfile::tempdir().unwrap();
    let core = core();
    let agent = guest_agent(&core);
    let system = System {
        commands: Commands::Unix,
        directory: dir.path().to_str().unwrap().to_string(),
    };
    let retention = Retention {
        executions: AgentBounds::DEFAULT.exited_kept,
        uploads: AgentBounds::DEFAULT.completed_uploads,
    };
    let runtime = tokio::runtime::Handle::current();
    let kept = tokio::task::spawn_blocking(move || {
        let mut open = || {
            let (host, guest) = std::os::unix::net::UnixStream::pair()?;
            host.set_read_timeout(Some(Duration::from_secs(20)))?;
            guest.set_nonblocking(true)?;
            let slot = agent.admit_connection().unwrap();
            let agent = agent.clone();
            runtime.spawn(async move {
                let guest = tokio::net::UnixStream::from_std(guest).unwrap();
                agent.serve(guest, slot, 0).await;
            });
            Ok(Box::new(host) as Box<dyn Stream>)
        };
        run(&mut open, &system, retention)
    });
    kept.await.unwrap().unwrap();
}
