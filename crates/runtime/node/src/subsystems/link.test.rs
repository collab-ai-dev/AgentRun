#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use agentrun_guest_wire::ReclaimStep;
use agentrun_guest_wire::operations::AgentRequest;
use agentrun_guest_wire::operations::validate::validate;

use super::{STDERR_KEPT, Tail, hello_of, reclaim_request};
use crate::subsystems::{GuestHello, RestoreHello};

fn checked(request: super::ReclaimGuestRequest) {
    let value = serde_json::to_value(AgentRequest::ReclaimGuest(request)).unwrap();
    validate("AgentRequest", &value).unwrap().unwrap();
}

#[test]
fn a_shed_before_a_capture_is_a_request_the_agent_wire_takes() {
    for (budget, step_budget_ms) in [
        (Duration::ZERO, 1),
        (Duration::from_millis(500), 500),
        (Duration::from_secs(600), 60_000),
    ] {
        for steps in [
            vec![ReclaimStep::Sync],
            vec![ReclaimStep::Sync, ReclaimStep::DropCaches],
            vec![ReclaimStep::CompactMemory],
        ] {
            let request = reclaim_request(3, &steps, budget);
            assert_eq!(
                (request.step_budget_ms, &request.steps),
                (step_budget_ms, &steps)
            );
            checked(request);
        }
    }
}

#[test]
fn a_restores_hello_carries_its_seed_its_age_and_what_the_guest_does_at_rest() {
    use agentrun_guest_wire::operations::IdleReclaim;
    let seed = agentrun_guest_wire::RestoreSeed {
        machine_id: "0123456789abcdef0123456789abcdef".to_owned(),
        wall_clock_unix_nanos: 1,
    };
    let settings = crate::GuestSettings {
        trim_free_lists_secs: Some(0),
        idle_reclaim: Some(IdleReclaim::OFF),
    };
    let restored = hello_of(GuestHello {
        restore: Some(RestoreHello {
            seed: &seed,
            reclaim_min_age_ms: 5_000,
        }),
        settings,
    });
    assert_eq!(restored.restore.as_ref(), Some(&seed));
    assert_eq!(restored.reclaim_min_age_ms, Some(5_000));
    let booted = hello_of(GuestHello {
        restore: None,
        settings,
    });
    assert!(booted.restore.is_none() && booted.reclaim_min_age_ms.is_none());
    for hello in [restored, booted] {
        assert_eq!(hello.trim_free_lists_secs, Some(0));
        assert_eq!(hello.idle_reclaim, Some(IdleReclaim::OFF));
    }
    assert_eq!(
        hello_of(GuestHello::default()),
        agentrun_guest_wire::operations::Hello::fresh()
    );
}

#[test]
fn a_daemon_s_answer_is_read_to_its_status_and_the_start_of_its_body() {
    use super::{answer_complete, http_answer};
    let done = b"HTTP/1.1 204 No Content\r\nDate: today\r\n\r\n";
    assert!(answer_complete(done, 256));
    assert_eq!(http_answer(done, 256).unwrap().status, 204);
    let refused =
        b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 22\r\n\r\n{\"message\":\"no token\"}";
    assert!(answer_complete(refused, 256));
    let answer = http_answer(refused, 256).unwrap();
    assert_eq!(answer.status, 401);
    assert_eq!(answer.excerpt, "{\"message\":\"no token\"}");
    // A head not yet whole, or a body shorter than its length, is read on.
    assert!(!answer_complete(
        b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 22\r\n",
        256
    ));
    assert!(!answer_complete(
        b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 22\r\n\r\n{\"m",
        256
    ));
    assert!(http_answer(b"SSH-2.0-OpenSSH\r\n\r\n", 256).is_none());
    assert_eq!(
        http_answer(b"HTTP/1.0 204\r\n\r\n", 256).unwrap().status,
        204
    );
}

/// A fake guest agent behind a hybrid vsock socket: it speaks `wire`, records each request's
/// operation with the connection it came on, in the order it took them, and answers a start of
/// the SDK daemon.
mod fake_agent {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use agentrun_guest_wire::agent::v1::host_envelope;
    use agentrun_guest_wire::operations::{
        AgentResponse, AttachResponse, BootMarks, EnvironmentSnapshot, ExecAccepted, ExecResult,
        ExitFrame, RootfsState, RootfsTransport,
    };
    use agentrun_guest_wire::{
        AgentError, AgentErrorCode, ErrorFrame, FRAME_HEADER_BYTES, GuestFrame, GuestWireVersion,
        HelloAck, HostFrame, Ready, Response, decode_control_json, decode_host, encode_control,
        payload_length,
    };
    use parking_lot::Mutex;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::{UnixListener, UnixStream};

    /// The execution the fake answers a start with.
    pub const EXECUTION: u64 = 41;

    /// The epoch of the environment it holds.
    pub const EPOCH: &str = "0123456789abcdef0123456789abcdef";

    pub struct Agent {
        wire: GuestWireVersion,
        /// Each request taken: its connection (from 1) and its operation.
        pub taken: Mutex<Vec<(u32, &'static str)>>,
        /// The execution ends: told once a forward to a port of the guest was asked.
        exit: tokio::sync::Notify,
    }

    /// Serves `wire` at a socket in `dir` on `runtime`; answers the socket and the agent.
    pub fn start(
        runtime: &tokio::runtime::Runtime,
        dir: &Path,
        wire: GuestWireVersion,
    ) -> (PathBuf, Arc<Agent>) {
        let socket = dir.join("vsock.sock");
        let agent = Arc::new(Agent {
            wire,
            taken: Mutex::new(Vec::new()),
            exit: tokio::sync::Notify::new(),
        });
        let listener = runtime
            .block_on(async { UnixListener::bind(&socket) })
            .unwrap();
        let serving = Arc::clone(&agent);
        runtime.spawn(async move {
            let mut connection = 0;
            while let Ok((stream, _)) = listener.accept().await {
                connection += 1;
                tokio::spawn(Arc::clone(&serving).serve(stream, connection));
            }
        });
        (socket, agent)
    }

    impl Agent {
        async fn serve(self: Arc<Self>, mut stream: UnixStream, connection: u32) {
            let mut line = Vec::new();
            while line.last() != Some(&b'\n') {
                let mut byte = [0u8; 1];
                if stream.read(&mut byte).await.unwrap_or(0) == 0 {
                    return;
                }
                line.push(byte[0]);
            }
            if line != b"CONNECT 1024\n" {
                self.exit.notify_one();
                return std::future::pending().await;
            }
            stream.write_all(b"OK 1073741824\n").await.unwrap();
            loop {
                let mut header = [0u8; FRAME_HEADER_BYTES];
                let read = tokio::select! {
                    read = stream.read_exact(&mut header) => read,
                    () = self.exit.notified() => {
                        let exit = GuestFrame::Exit(ExitFrame {
                            result: ExecResult {
                                execution_id: EXECUTION,
                                exit_code: 1,
                                setup_error: None,
                                oom_killed: None,
                            },
                        });
                        stream.write_all(&encode_control(&exit).unwrap()).await.unwrap();
                        continue;
                    }
                };
                if read.is_err() {
                    return;
                }
                let Ok(length) = payload_length(header) else {
                    return;
                };
                let mut payload = vec![0u8; length];
                if stream.read_exact(&mut payload).await.is_err() {
                    return;
                }
                let envelope = decode_host(prost::bytes::Bytes::from(payload)).unwrap();
                let Some(host_envelope::Payload::ControlJson(json)) = envelope.payload else {
                    continue;
                };
                for frame in self.answer(decode_control_json(&json).unwrap(), connection) {
                    stream
                        .write_all(&encode_control(&frame).unwrap())
                        .await
                        .unwrap();
                }
            }
        }

        fn answer(&self, frame: HostFrame, connection: u32) -> Vec<GuestFrame> {
            match frame {
                HostFrame::Hello(hello) => {
                    let wire = self.wire.admit(hello.wire).unwrap();
                    vec![
                        GuestFrame::HelloAck(HelloAck {
                            wire,
                            agent: "fake-agent 1".to_owned(),
                        }),
                        GuestFrame::Ready(Ready {
                            boot: BootMarks {
                                agent_start_uptime_us: 10,
                                ready_uptime_us: 20,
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
                            vm_generation_device: Some(true),
                            hooks: None,
                        }),
                    ]
                }
                HostFrame::Request(request) => {
                    let operation = request.request.operation();
                    self.taken.lock().push((connection, operation));
                    use agentrun_guest_wire::operations::AgentRequest as Asked;
                    let response = match request.request {
                        Asked::ServeMetadata(_) => AgentResponse::MetadataServed,
                        Asked::Execute(_) => AgentResponse::ExecAccepted(ExecAccepted {
                            started: true,
                            execution_id: EXECUTION,
                        }),
                        Asked::SetEnvironment(_) => {
                            AgentResponse::EnvironmentSet(EnvironmentSnapshot {
                                epoch: EPOCH.to_owned(),
                                revision: 4,
                                env: std::collections::BTreeMap::new(),
                                reader_gid: None,
                            })
                        }
                        // It names the disk it wrote back; for the disk `swapped` another.
                        Asked::WriteBackBlock(asked) => AgentResponse::BlockWrittenBack(
                            agentrun_guest_wire::operations::WriteBackBlockResponse {
                                name: match asked.name.as_deref() {
                                    Some("swapped") => Some("other".to_owned()),
                                    name => name.map(str::to_owned),
                                },
                            },
                        ),
                        Asked::Attach(attach) => AgentResponse::Attached(AttachResponse {
                            kind: attach.kind,
                            id: attach.id,
                            output: Vec::new(),
                            input_offset: 0,
                            exit_code: None,
                        }),
                        _ => {
                            return vec![GuestFrame::Error(ErrorFrame {
                                request_id: Some(request.request_id),
                                error: AgentError {
                                    code: AgentErrorCode::Unsupported,
                                    message: format!("{operation} is not in the fake"),
                                    retryable: false,
                                },
                            })];
                        }
                    };
                    vec![GuestFrame::Response(Response {
                        request_id: request.request_id,
                        response,
                    })]
                }
                _ => Vec::new(),
            }
        }
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn target_at(socket: std::path::PathBuf) -> crate::subsystems::GuestTarget {
    use agentrun_identity::{BackendId, BackendKind, ExecutionGeneration, ExecutionId, Tenancy};
    crate::subsystems::GuestTarget {
        sandbox_id: crate::testing::sandbox(),
        tenancy: Tenancy::BIRTH,
        execution_id: ExecutionId::new_v7(),
        generation: ExecutionGeneration(2),
        backend_id: BackendId::new(BackendKind::Firecracker, 1, 1).unwrap(),
        vsock: socket,
        gateway: Some(std::net::IpAddr::from([10, 0, 0, 1])),
    }
}

#[test]
fn a_daemon_s_session_serves_metadata_starts_by_name_and_reads_on_one_connection() {
    use crate::subsystems::{EnvdLaunch, GuestAgent as _};
    let runtime = runtime();
    let dir = tempfile::tempdir().unwrap();
    let (socket, agent) = fake_agent::start(
        &runtime,
        dir.path(),
        agentrun_guest_wire::GuestWireVersion::CURRENT,
    );
    let guest = super::LinkedGuest::new(
        runtime.handle().clone(),
        agentrun_agent_link::LinkConfig::default(),
    );
    let bound = Duration::from_secs(5);
    let mut session = guest.open_envd(&target_at(socket), bound).unwrap();
    let running = EnvdLaunch::Running {
        execution: fake_agent::EXECUTION,
        started: true,
    };
    let mut launch = |again| {
        let request = crate::envd::launch_request();
        session.launch(
            "run:envd:1",
            again,
            "{\"instanceID\":\"s\"}",
            &request,
            bound,
        )
    };
    // The start's own stream tells the end of a daemon that this start made. A start the agent
    // may have answered before is attached to: that answer says nothing of now.
    assert_eq!(launch(false).unwrap(), running);
    assert_eq!(launch(true).unwrap(), running);
    let held = session.environment(bound).unwrap();
    assert_eq!((held.epoch.as_str(), held.revision), (fake_agent::EPOCH, 4));
    assert!(session.attach(fake_agent::EXECUTION, bound).unwrap());
    assert_eq!(
        agent.taken.lock().clone(),
        vec![
            (1, "serve_metadata"),
            (1, "execute"),
            (1, "serve_metadata"),
            (1, "execute"),
            (1, "attach"),
            (1, "set_environment"),
            (1, "attach"),
        ]
    );
    // The daemon ends as its port is asked, which never answers: its exit ends the wait.
    let started = std::time::Instant::now();
    let ended = session.initialize(49_983, "{}", bound).unwrap();
    assert_eq!(ended, crate::subsystems::EnvdInit::Ended(String::new()));
    assert!(started.elapsed() < bound);
    // A watch of a session that goes hears that it was lost, and only that.
    let (told, end) = std::sync::mpsc::channel();
    session.watch(Box::new(move |end| told.send(end).unwrap()));
    assert_eq!(
        end.recv_timeout(bound).unwrap(),
        crate::subsystems::EnvdWatchEnd::Lost
    );
}

#[test]
fn a_disk_is_written_back_by_an_agent_that_knows_how_and_never_asked_of_an_older_one() {
    use crate::subsystems::{GuestAgent as _, GuestError};
    let runtime = runtime();
    let soon = || std::time::Instant::now() + Duration::from_secs(5);
    // An agent of the wire before the write-back: refused, and no request was sent.
    let dir = tempfile::tempdir().unwrap();
    let older = agentrun_guest_wire::GuestWireVersion { major: 1, minor: 4 };
    let (socket, agent) = fake_agent::start(&runtime, dir.path(), older);
    let guest = super::LinkedGuest::new(
        runtime.handle().clone(),
        agentrun_agent_link::LinkConfig::default(),
    );
    let error = guest
        .write_back_block(&target_at(socket), "take-1", Some("work"), soon())
        .unwrap_err();
    match &error {
        GuestError::Unsupported { reason } => assert!(reason.contains("1.5"), "{reason}"),
        other => panic!("the refusal is {other}"),
    }
    assert!(agent.taken.lock().is_empty(), "{:?}", agent.taken.lock());
    // The wire of this build: asked once for each call, under a key of its own.
    let dir = tempfile::tempdir().unwrap();
    let current = agentrun_guest_wire::GuestWireVersion::CURRENT;
    let (socket, agent) = fake_agent::start(&runtime, dir.path(), current);
    let target = target_at(socket);
    guest
        .write_back_block(&target, "take-1", Some("work"), soon())
        .unwrap();
    guest
        .write_back_block(&target, "take-2", Some("work"), soon())
        .unwrap();
    let asked: Vec<_> = agent.taken.lock().iter().map(|(_, name)| *name).collect();
    assert_eq!(asked, ["write_back_block", "write_back_block"]);
    // An answer that names another disk is no answer for this one.
    let error = guest
        .write_back_block(&target, "take-3", Some("swapped"), soon())
        .unwrap_err();
    assert!(
        matches!(&error, GuestError::Unanswered { reason } if reason.contains("other")),
        "{error}"
    );
}

#[test]
fn a_request_the_agent_s_wire_cannot_carry_is_an_unsupported_refusal_never_sent() {
    use crate::subsystems::{GuestAgent as _, GuestError};
    use agentrun_error::ErrorExt as _;
    let runtime = runtime();
    let dir = tempfile::tempdir().unwrap();
    let older = agentrun_guest_wire::GuestWireVersion { major: 1, minor: 3 };
    let (socket, agent) = fake_agent::start(&runtime, dir.path(), older);
    let guest = super::LinkedGuest::new(
        runtime.handle().clone(),
        agentrun_agent_link::LinkConfig::default(),
    );
    let target = target_at(socket);
    // A cached mount that bounds its attributes needs a newer wire than the agent's.
    let mount = agentrun_mounts::live::GuestLiveMount {
        name: agentrun_domain::SlotName::parse("data").unwrap(),
        guest_path: agentrun_domain::GuestPath::parse("/mnt/data").unwrap(),
        gateway_port: 2049,
        read_only: true,
        cached: true,
        cache_secs: Some(30),
        cache_lookups: None,
        options: String::new(),
        generation: agentrun_mounts::RemountGeneration::new(target.tenancy, target.generation),
    };
    let error = guest
        .mount_live(
            &target,
            std::slice::from_ref(&mount),
            std::time::Instant::now() + Duration::from_secs(5),
        )
        .unwrap_err();
    match &error {
        GuestError::Unsupported { reason } => assert!(reason.contains("1.4"), "{reason}"),
        other => panic!("the refusal is {other}"),
    }
    assert!(
        agent.taken.lock().is_empty(),
        "nothing reached the agent: {:?}",
        agent.taken.lock()
    );
    // The engine answers it as unsupported, which no retry on another node fixes, and not as a
    // guest that is not ready yet.
    let engine = crate::restore::guest_failure(target.sandbox_id, error);
    assert!(
        matches!(engine, crate::EngineError::Unsupported { .. }),
        "{engine}"
    );
    assert_eq!(
        engine.status_code(),
        agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::Unsupported)
    );
    // A mount that bounds nothing still goes to the older agent.
    let plain = agentrun_mounts::live::GuestLiveMount {
        cache_secs: None,
        ..mount
    };
    let _ = guest.mount_live(
        &target,
        std::slice::from_ref(&plain),
        std::time::Instant::now() + Duration::from_secs(5),
    );
    assert_eq!(agent.taken.lock().clone(), vec![(2, "mount_nfs")]);
}

#[test]
fn a_command_s_end_has_the_last_of_its_errors() {
    let mut tail = Tail::default();
    assert_eq!(tail.text(), "");
    tail.push(b"first\n");
    tail.push(b"no such module\n");
    assert_eq!(tail.text(), "first\nno such module");
    tail.push(&vec![b'a'; STDERR_KEPT - 1]);
    tail.push(b"bc");
    let text = tail.text();
    assert_eq!(text.len(), STDERR_KEPT);
    assert!(text.ends_with("aabc") && text.starts_with("aa"), "{text}");
    tail.push(&vec![b'z'; 3 * STDERR_KEPT]);
    assert_eq!(tail.text(), "z".repeat(STDERR_KEPT));
}
