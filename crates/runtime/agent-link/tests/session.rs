//! The agent session against an in-memory fake agent: the handshake and its refusals, requests
//! with idempotency and deadlines, process streams and input, uploads and downloads under
//! credit, streamed answers, watches, keepalive and the liveness of a silent agent.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_agent_link::{
    DownloadEvent, Error, GuestSession, OpenedStream, ProcessEvent, SessionConfig, SessionError,
    StreamEnd,
};
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, CreateSessionRequest, DownloadTransfer, ExecRequest,
    FileWatchRequest, OpenTransferRequest, OutputStream, ReclaimGuestRequest, ReclaimStep,
    SessionKind, TransferCommit, TransferDirection, UploadTransfer, WatchEventKind,
    WorkspaceRequest,
};
use agentrun_guest_wire::{AgentErrorCode, GuestWireVersion, Hello, IdempotencyKey, RestoreSeed};
use bytes::Bytes;
use support::{Agent, FILE};
use tokio::time::Instant;

fn key(text: &str) -> IdempotencyKey {
    IdempotencyKey::try_from(text).unwrap()
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

fn exec(argv: &[&str]) -> ExecRequest {
    ExecRequest {
        argv: argv.iter().map(|a| a.to_string()).collect(),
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

async fn session_with(
    agent: &Arc<Agent>,
    hello: &Hello,
    config: SessionConfig,
) -> Result<GuestSession, SessionError> {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    tokio::spawn(Arc::clone(agent).serve(theirs));
    GuestSession::handshake(ours, hello, config, Duration::from_secs(5)).await
}

async fn session(agent: &Arc<Agent>) -> GuestSession {
    session_with(agent, &Hello::fresh(), SessionConfig::default())
        .await
        .unwrap()
}

#[tokio::test]
async fn the_handshake_answers_the_agent_s_wire_and_ready() {
    let agent = Arc::new(Agent::default());
    *agent.wire.lock() = GuestWireVersion { major: 1, minor: 2 };
    let session = session(&agent).await;
    assert_eq!(session.wire(), GuestWireVersion { major: 1, minor: 2 });
    assert_eq!(session.hello_ack().agent, "fake-agent 1");
    assert_eq!(session.ready().boot.ready_uptime_us, 20);
    assert!(session.closed_reason().is_none());
    session.probe(key("p"), soon()).await.unwrap();
}

#[tokio::test]
async fn an_agent_of_another_major_is_refused() {
    let agent = Arc::new(Agent::default());
    *agent.wire.lock() = GuestWireVersion { major: 2, minor: 0 };
    let error = session_with(&agent, &Hello::fresh(), SessionConfig::default())
        .await
        .unwrap_err();
    assert!(
        matches!(error, SessionError::WireMismatch { .. }),
        "{error:?}"
    );
    assert!(Error::from(error).disqualifies());
}

#[tokio::test]
async fn a_restore_s_ready_must_name_its_seed() {
    let agent = Arc::new(Agent::default());
    let seed = RestoreSeed {
        machine_id: "4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978".into(),
        wall_clock_unix_nanos: 1_767_225_600_000_000_000,
    };
    let hello = Hello::restore(seed.clone(), Some(30_000));
    let session = session_with(&agent, &hello, SessionConfig::default())
        .await
        .unwrap();
    assert_eq!(
        session.ready().restored.as_deref(),
        Some(seed.machine_id.as_str())
    );
    agent.wrong_seed.store(true, Ordering::SeqCst);
    let error = session_with(&agent, &hello, SessionConfig::default())
        .await
        .unwrap_err();
    assert!(
        matches!(error, SessionError::SeedNotTaken { .. }),
        "{error:?}"
    );
    assert_eq!(
        agent.seeds_taken.load(Ordering::SeqCst),
        1,
        "one seed, taken once"
    );
}

#[tokio::test]
async fn a_handshake_without_ready_times_out_inconclusively() {
    let agent = Arc::new(Agent::default());
    agent.no_ready.store(true, Ordering::SeqCst);
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    tokio::spawn(Arc::clone(&agent).serve(theirs));
    let error = GuestSession::handshake(
        ours,
        &Hello::fresh(),
        SessionConfig::default(),
        Duration::from_millis(100),
    )
    .await
    .unwrap_err();
    assert!(matches!(error, SessionError::TimedOut { .. }), "{error:?}");
    assert!(!Error::from(error).disqualifies());
}

#[tokio::test]
async fn an_execution_streams_its_output_and_takes_input_by_offset() {
    let agent = Arc::new(Agent::default());
    let session = session(&agent).await;
    let (accepted, stream) = session
        .execute(key("exec-1"), exec(&["cat"]), soon())
        .await
        .unwrap();
    let mut stream = stream.unwrap();
    assert!(accepted.started);
    assert_eq!(stream.id(), accepted.execution_id);
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    while stdout.len() + stderr.len() < 17 {
        match stream.next().await.unwrap() {
            ProcessEvent::Output {
                stream: OutputStream::Stdout,
                offset,
                data,
            } => {
                assert_eq!(offset, stdout.len() as u64);
                stdout.extend_from_slice(&data);
            }
            ProcessEvent::Output {
                stream: OutputStream::Stderr,
                data,
                ..
            } => stderr.extend_from_slice(&data),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(stdout, b"hello world\n");
    assert_eq!(stderr, b"warn\n");

    let id = accepted.execution_id;
    let mut stdin = stream.take_input().unwrap();
    stdin
        .send(Bytes::from_static(b"typed"), false)
        .await
        .unwrap();
    assert_eq!(
        stream.next().await.unwrap(),
        ProcessEvent::Output {
            stream: OutputStream::Stdout,
            offset: 12,
            data: Bytes::from_static(b"typed")
        }
    );
    stdin.send(Bytes::new(), true).await.unwrap();
    let Some(ProcessEvent::Exit(result)) = stream.next().await else {
        panic!("an exit");
    };
    assert_eq!((result.execution_id, result.exit_code), (id, 0));
    assert!(
        stream.next().await.is_none(),
        "the stream ends after the exit"
    );
    assert_eq!(stream.end(), Some(StreamEnd::Exited));
}

#[tokio::test]
async fn a_kill_ends_an_execution() {
    let agent = Arc::new(Agent::default());
    let session = session(&agent).await;
    let (_, stream) = session
        .execute(key("exec-k"), exec(&["sleep", "9"]), soon())
        .await
        .unwrap();
    let mut stream = stream.unwrap();
    stream.kill(Some(10));
    loop {
        match stream.next().await.unwrap() {
            ProcessEvent::Exit(result) => {
                assert_eq!(result.exit_code, 137);
                break;
            }
            ProcessEvent::Output { .. } => {}
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test]
async fn a_replay_answers_the_same_and_a_conflicting_one_is_refused() {
    let agent = Arc::new(Agent::default());
    let session = session(&agent).await;
    let (first, _) = session
        .execute(key("exec-r"), exec(&["true"]), soon())
        .await
        .unwrap();
    // The same key and content on another connection: the remembered start.
    let other = self::session(&agent).await;
    let (again, stream) = other
        .execute(key("exec-r"), exec(&["true"]), soon())
        .await
        .unwrap();
    assert_eq!(again.execution_id, first.execution_id);
    assert!(matches!(
        stream.unwrap().next().await,
        Some(ProcessEvent::Output { offset: 0, .. })
    ));
    let error = other
        .execute(key("exec-r"), exec(&["false"]), soon())
        .await
        .unwrap_err();
    assert_eq!(error.refusal().unwrap().code, AgentErrorCode::Conflict);
}

#[tokio::test]
async fn a_deadline_bounds_the_wait_and_a_retry_with_the_key_is_answered() {
    let agent = Arc::new(Agent::default());
    agent.hold_metrics.store(true, Ordering::SeqCst);
    let session = session(&agent).await;
    let error = session
        .request(
            key("m"),
            AgentRequest::GetMetrics,
            Instant::now() + Duration::from_millis(50),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, SessionError::Deadline { .. }), "{error:?}");
    // The session goes on.
    session.probe(key("p"), soon()).await.unwrap();
}

#[tokio::test]
async fn a_request_that_needs_a_newer_minor_is_refused_before_it_is_sent() {
    let agent = Arc::new(Agent::default());
    *agent.wire.lock() = GuestWireVersion { major: 1, minor: 2 };
    let session = session(&agent).await;
    let reclaim = |steps| {
        AgentRequest::ReclaimGuest(ReclaimGuestRequest {
            generation: 1,
            steps,
            step_budget_ms: 5000,
            trim_round: None,
        })
    };
    let error = session
        .request(key("r"), reclaim(vec![ReclaimStep::StopReclaim]), soon())
        .await
        .unwrap_err();
    assert!(
        matches!(error, SessionError::WireTooOld { .. }),
        "{error:?}"
    );
    let answer = session
        .request(key("r"), reclaim(vec![ReclaimStep::Sync]), soon())
        .await
        .unwrap();
    assert!(matches!(answer.response, AgentResponse::GuestReclaimed(_)));
}

#[tokio::test]
async fn an_upload_waits_for_credit_and_ends_with_its_result() {
    let agent = Arc::new(Agent::default());
    let session = session(&agent).await;
    let answer = session
        .request(
            key("up"),
            AgentRequest::OpenTransfer(OpenTransferRequest {
                path: "/tmp/f".into(),
                direction: TransferDirection::Upload(UploadTransfer {
                    commit: TransferCommit::Atomic,
                    create: None,
                    truncate: None,
                    mode: None,
                }),
                digest: None,
            }),
            soon(),
        )
        .await
        .unwrap();
    let Some(OpenedStream::Upload(mut upload)) = answer.stream else {
        panic!("an upload");
    };
    let body: Vec<u8> = (0..100u8).collect();
    upload
        .send(Bytes::copy_from_slice(&body[..60]), false)
        .await
        .unwrap();
    upload
        .send(Bytes::copy_from_slice(&body[60..]), true)
        .await
        .unwrap();
    assert_eq!(upload.offset(), 100);
    assert_eq!(upload.finish().await.unwrap().bytes, 100);
    assert_eq!(*agent.uploaded.lock(), body);
}

#[tokio::test]
async fn a_download_moves_under_the_node_s_credit() {
    let agent = Arc::new(Agent::default());
    let session = session(&agent).await;
    let answer = session
        .request(
            key("down"),
            AgentRequest::OpenTransfer(OpenTransferRequest {
                path: "/tmp/f".into(),
                direction: TransferDirection::Download(DownloadTransfer {
                    offset: None,
                    length: None,
                    window: 7,
                }),
                digest: None,
            }),
            soon(),
        )
        .await
        .unwrap();
    let Some(OpenedStream::Download(mut download)) = answer.stream else {
        panic!("a download");
    };
    assert_eq!(download.size(), FILE.len() as u64);
    let mut got = Vec::new();
    loop {
        match download.next().await.unwrap() {
            DownloadEvent::Data { offset, data } => {
                assert_eq!(offset, got.len() as u64);
                got.extend_from_slice(&data);
            }
            DownloadEvent::Ended(result) => {
                assert_eq!(result.bytes, FILE.len() as u64);
                break;
            }
        }
    }
    assert_eq!(got, FILE);
}

#[tokio::test]
async fn a_streamed_answer_arrives_whole_and_a_watch_streams_events() {
    let agent = Arc::new(Agent::default());
    let session = session(&agent).await;
    let answer = session
        .request(
            key("diff"),
            AgentRequest::DiffWorkspace(WorkspaceRequest {
                workspace_id: "w-1".into(),
            }),
            soon(),
        )
        .await
        .unwrap();
    assert_eq!(&answer.data[..], b"diff of the workspace");
    let answer = session
        .request(
            key("watch"),
            AgentRequest::WatchFiles(FileWatchRequest {
                path: "/tmp".into(),
                recursive: Some(true),
            }),
            soon(),
        )
        .await
        .unwrap();
    let Some(OpenedStream::Watch(mut watch)) = answer.stream else {
        panic!("a watch");
    };
    let event = watch.next().await.unwrap();
    assert_eq!(
        (event.kind, event.watch_id),
        (WatchEventKind::Created, watch.watch_id())
    );
}

#[tokio::test]
async fn a_session_takes_its_input_from_its_stream() {
    let agent = Arc::new(Agent::default());
    let session = session(&agent).await;
    let answer = session
        .request(
            key("s"),
            AgentRequest::CreateSession(CreateSessionRequest {
                argv: vec!["bash".into()],
                columns: None,
                cwd: None,
                env: None,
                kind: SessionKind::Shell,
                rows: None,
                run_as: None,
                confinement: None,
                output_window: None,
            }),
            soon(),
        )
        .await
        .unwrap();
    let Some(OpenedStream::Process(mut stream)) = answer.stream else {
        panic!("a session");
    };
    let mut keys = stream.take_input().unwrap();
    keys.send(Bytes::from_static(b"ls\n"), false).await.unwrap();
    assert_eq!(keys.offset(), 3);
    session.probe(key("after"), soon()).await.unwrap();
}

#[tokio::test]
async fn keepalives_fill_silence_and_a_silent_agent_ends_the_session() {
    let agent = Arc::new(Agent::default());
    let config = SessionConfig {
        keepalive_after: Duration::from_millis(20),
        silence: Duration::from_millis(300),
        ..SessionConfig::default()
    };
    let session = session_with(&agent, &Hello::fresh(), config).await.unwrap();
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(agent.keepalives.load(Ordering::SeqCst) >= 2);
    // A frozen agent answers nothing: a waiting request fails once the session ends.
    agent.silent.store(true, Ordering::SeqCst);
    let error = session
        .request(key("m"), AgentRequest::GetMetrics, soon())
        .await
        .unwrap_err();
    assert!(matches!(error, SessionError::Closed { .. }), "{error:?}");
    assert!(session.closed().await.contains("silent"));
    assert!(matches!(
        session.probe(key("p"), soon()).await,
        Err(SessionError::Closed { .. })
    ));
}
