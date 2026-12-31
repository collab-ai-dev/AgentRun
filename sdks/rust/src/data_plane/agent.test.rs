use std::sync::Arc;
use std::time::Duration;

use agentrun_guest_wire::AgentErrorCode;
use parking_lot::Mutex;

use super::*;
use crate::data_plane::process::{ExecEvent, SessionEvent};
use crate::data_plane::wire::{OutputStream, RunAs, TransferCommit};

#[path = "../../tests/support/agent.rs"]
mod mock;

async fn handshake(io: impl AsyncRead + AsyncWrite + Send + 'static) -> Result<AgentConnection> {
    AgentConnection::handshake(io, Duration::from_secs(2), REQUEST_TIMEOUT).await
}

async fn connect(hello: mock::Hello) -> (Result<AgentConnection>, Arc<Mutex<mock::Seen>>) {
    let (client, agent) = tokio::io::duplex(64 << 10);
    let seen = Arc::new(Mutex::new(mock::Seen::default()));
    tokio::spawn(mock::serve(agent, hello, Arc::clone(&seen)));
    (handshake(client).await, seen)
}

async fn ready() -> (AgentConnection, Arc<Mutex<mock::Seen>>) {
    let (connection, seen) = connect(mock::Hello::Ready).await;
    (connection.unwrap(), seen)
}

#[tokio::test]
async fn the_handshake_sends_the_current_wire_and_reads_the_agent_build() {
    let (connection, seen) = ready().await;
    assert_eq!(connection.wire(), GuestWireVersion::CURRENT);
    assert_eq!(connection.agent_build(), "mock-agent/1");
    assert!(!connection.is_closed());
    let hello = seen.lock().control[0].clone();
    assert_eq!(
        hello,
        serde_json::json!({"op": "hello", "wire": GuestWireVersion::CURRENT.to_string()})
    );
    connection.probe().await.unwrap();
}

#[tokio::test]
async fn an_agent_of_another_major_is_refused() {
    let (connection, _) = connect(mock::Hello::OtherMajor).await;
    let error = connection.unwrap_err();
    assert!(matches!(error, Error::Wire { .. }), "{error:?}");
}

#[tokio::test]
async fn a_refused_hello_is_the_agent_s_error() {
    let (connection, _) = connect(mock::Hello::Refuse).await;
    let error = connection.unwrap_err();
    assert!(error.is_agent(AgentErrorCode::Internal), "{error:?}");
}

#[tokio::test(start_paused = true)]
async fn a_silent_agent_fails_the_handshake_at_its_bound() {
    let (connection, _) = connect(mock::Hello::Silent).await;
    let error = connection.unwrap_err();
    assert!(matches!(error, Error::Timeout { .. }), "{error:?}");
}

#[tokio::test]
async fn a_stream_closed_during_the_handshake_is_a_lost_connection() {
    let (client, agent) = tokio::io::duplex(1024);
    drop(agent);
    let error = handshake(client).await.unwrap_err();
    assert!(
        matches!(error, Error::Io { .. } | Error::ConnectionClosed { .. }),
        "{error:?}"
    );
}

#[tokio::test]
async fn run_collects_stdout_and_the_exit() {
    let (connection, seen) = ready().await;
    let output = connection
        .run(&ExecRequest::new(["echo", "hello", "guest"]))
        .await
        .unwrap();
    assert_eq!(output.stdout, b"hello guest\n");
    assert!(output.stderr.is_empty());
    assert_eq!(output.exit_code, 0);
    assert!(!output.oom_killed);
    let keys = seen.lock().keys.clone();
    assert_eq!(keys.len(), 1);
    assert!(
        keys[0].starts_with("sdk-") && keys[0].len() == 36,
        "{keys:?}"
    );
}

#[tokio::test]
async fn stderr_and_a_failing_exit_are_kept_apart() {
    let (connection, _) = ready().await;
    let output = connection.run(&ExecRequest::new(["fail"])).await.unwrap();
    assert_eq!(output.stderr, b"boom\n");
    assert!(output.stdout.is_empty());
    assert_eq!(output.exit_code, 3);
}

#[tokio::test]
async fn stdin_reaches_the_process_by_offset_and_its_end_ends_it() {
    let (connection, seen) = ready().await;
    let mut execution = connection.exec(&ExecRequest::new(["cat"])).await.unwrap();
    assert!(execution.started);
    execution.write_stdin(b"first ").await.unwrap();
    execution.write_stdin(b"second").await.unwrap();
    execution.close_stdin().await.unwrap();
    let output = execution.wait().await.unwrap();
    assert_eq!(output.stdout, b"first second");
    assert_eq!(output.exit_code, 0);
    let control = seen.lock().control.clone();
    let execute = &control[1]["request"];
    assert_eq!(execute["operation"], "execute");
    assert_eq!(
        execute["payload"],
        serde_json::json!({"argv": ["cat"], "output_window": 1 << 20})
    );
}

#[tokio::test]
async fn events_carry_each_stream_s_offsets_then_nothing_after_the_exit() {
    let (connection, _) = ready().await;
    let mut execution = connection.exec(&ExecRequest::new(["cat"])).await.unwrap();
    execution.write_stdin(b"abc").await.unwrap();
    execution.write_stdin(b"de").await.unwrap();
    execution.close_stdin().await.unwrap();
    // Bytes that wait together may come together.
    let mut stdout = Vec::new();
    let exit = loop {
        match execution.next().await.unwrap() {
            Some(ExecEvent::Output {
                stream: OutputStream::Stdout,
                data,
                offset,
            }) => {
                assert_eq!(offset, stdout.len() as u64);
                stdout.extend_from_slice(&data);
            }
            Some(ExecEvent::Exit(exit)) => break exit,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!((&stdout[..], exit.exit_code), (&b"abcde"[..], 0));
    assert!(execution.next().await.unwrap().is_none());
}

#[tokio::test]
async fn kill_ends_a_running_process() {
    let (connection, seen) = ready().await;
    let execution = connection.exec(&ExecRequest::new(["sleep"])).await.unwrap();
    execution.kill(Some(Duration::from_millis(250)));
    let id = execution.execution_id;
    let output = execution.wait().await.unwrap();
    assert_eq!(output.exit_code, 137);
    let seen = seen.lock();
    assert_eq!(seen.killed, vec![id]);
    let kill = seen
        .control
        .iter()
        .find(|frame| frame["op"] == "kill_execution")
        .unwrap();
    assert_eq!(kill["grace_ms"], 250);
}

#[tokio::test]
async fn a_refused_exec_is_the_agent_s_retryable_error() {
    let (connection, _) = ready().await;
    let error = connection
        .exec(&ExecRequest::new(["refuse"]))
        .await
        .unwrap_err();
    assert!(error.is_agent(AgentErrorCode::ResourceExhausted));
    assert!(agentrun_error::ErrorExt::is_retryable(&error));
    // The connection stays usable.
    connection.probe().await.unwrap();
}

#[tokio::test]
async fn exec_carries_every_field_and_a_named_key() {
    let (connection, seen) = ready().await;
    let mut request = ExecRequest::new(["echo", "x"]);
    request.cwd = Some("/work".to_string());
    request.env.insert("A".to_string(), "1".to_string());
    request.run_as = Some(RunAs::User {
        name: "app".to_string(),
    });
    request.name = Some("job".to_string());
    let execution = connection
        .exec_with_key(&request, agent_key("my-key").unwrap())
        .await
        .unwrap();
    execution.wait().await.unwrap();
    let control = seen.lock().control.clone();
    assert_eq!(control[1]["idempotency_key"], "my-key");
    assert_eq!(
        control[1]["request"]["payload"],
        serde_json::json!({"argv": ["echo", "x"], "cwd": "/work", "env": {"A": "1"},
            "name": "job", "output_window": 1 << 20,
            "run_as": {"kind": "user", "name": "app"}})
    );
}

#[tokio::test]
async fn an_empty_command_is_refused_before_it_is_sent() {
    let (connection, seen) = ready().await;
    let error = connection.exec(&ExecRequest::default()).await.unwrap_err();
    assert!(matches!(error, Error::InvalidArgument { .. }));
    assert_eq!(seen.lock().control.len(), 1);
    assert!(agent_key("").is_err());
    assert!(agent_key(&"k".repeat(129)).is_err());
}

#[tokio::test]
async fn concurrent_processes_are_routed_by_execution() {
    let (connection, _) = ready().await;
    let connection = Arc::new(connection);
    let mut tasks = Vec::new();
    for index in 0..8 {
        let connection = Arc::clone(&connection);
        tasks.push(tokio::spawn(async move {
            let word = format!("word{index}");
            let output = connection
                .run(&ExecRequest::new(["echo", word.as_str()]))
                .await
                .unwrap();
            assert_eq!(output.stdout, format!("{word}\n").into_bytes());
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
}

#[tokio::test]
async fn a_pty_session_echoes_resizes_and_exits() {
    let (connection, seen) = ready().await;
    let mut session = connection
        .open_session(&SessionRequest::pty(["/bin/sh"], 24, 80))
        .await
        .unwrap();
    assert_eq!(session.kind, SessionKind::Pty);
    let prompt = session.next().await.unwrap().unwrap();
    assert_eq!(
        prompt,
        SessionEvent::Output {
            stream: OutputStream::Pty,
            data: Bytes::from_static(b"$ "),
            offset: 0
        }
    );
    session.write(b"ls\n").await.unwrap();
    let echoed = session.next().await.unwrap().unwrap();
    assert!(
        matches!(echoed, SessionEvent::Output { ref data, offset: 2, .. } if data.as_ref() == b"ls\n")
    );
    session.resize(40, 120).await.unwrap();
    let report = session.next().await.unwrap().unwrap();
    assert!(
        matches!(report, SessionEvent::Output { ref data, .. } if data.as_ref() == b"[40x120]")
    );
    session.write(b"exit\n").await.unwrap();
    let exit = session.next().await.unwrap().unwrap();
    assert!(matches!(exit, SessionEvent::Exit(ref exit) if exit.exit_code == 0));
    assert!(session.next().await.unwrap().is_none());
    assert_eq!(seen.lock().resizes, vec![(40, 120)]);
    let keys = seen.lock().keys.clone();
    // The create's key, then the resize's: input is keyed by the create's key and its offset.
    assert_eq!(keys.len(), 2);
}

#[tokio::test]
async fn refused_session_input_arrives_as_an_event() {
    let (connection, _) = ready().await;
    let mut session = connection
        .open_session(&SessionRequest::pty(["/bin/sh"], 24, 80))
        .await
        .unwrap();
    session.next().await.unwrap();
    session.write(b"bad").await.unwrap();
    let event = session.next().await.unwrap().unwrap();
    assert!(
        matches!(event, SessionEvent::InputRefused { ref reason } if reason.contains("invalid_request")),
        "{event:?}"
    );
}

#[tokio::test]
async fn closing_a_session_answers_whether_it_was_open() {
    let (connection, _) = ready().await;
    let mut session = connection
        .open_session(&SessionRequest::pty(["/bin/sh"], 24, 80))
        .await
        .unwrap();
    assert!(session.close().await.unwrap());
    assert!(!session.close().await.unwrap());
    session.next().await.unwrap();
    let exit = session.next().await.unwrap().unwrap();
    assert!(matches!(exit, SessionEvent::Exit(_)));
    assert!(session.resize(0, 80).await.is_err());
}

#[tokio::test]
async fn an_upload_waits_for_credit_and_lands_whole() {
    let (connection, seen) = ready().await;
    let source: Vec<u8> = (0..100u8).collect();
    let result = connection
        .upload_bytes("/data/blob", &source, &UploadOptions::default())
        .await
        .unwrap();
    assert_eq!(result.bytes, 100);
    assert_eq!(seen.lock().uploads["/data/blob"], source);
    let control = seen.lock().control.clone();
    let open = &control[1]["request"]["payload"];
    assert_eq!(
        open,
        &serde_json::json!({"path": "/data/blob",
            "direction": {"kind": "upload", "commit": "atomic"}})
    );
}

#[tokio::test]
async fn an_upload_carries_its_options() {
    let (connection, seen) = ready().await;
    let options = UploadOptions {
        commit: TransferCommit::InPlace,
        create: Some(false),
        truncate: Some(false),
        mode: Some(0o600),
        sha256: true,
    };
    connection
        .upload_bytes("/data/x", b"payload", &options)
        .await
        .unwrap();
    let control = seen.lock().control.clone();
    assert_eq!(
        control[1]["request"]["payload"],
        serde_json::json!({"path": "/data/x", "digest": "sha256",
            "direction": {"kind": "upload", "commit": "in_place", "create": false,
                "truncate": false, "mode": 384}})
    );
}

#[tokio::test]
async fn an_upload_taken_over_resumes_from_the_agent_s_offset() {
    let (connection, seen) = ready().await;
    let result = connection
        .upload_with_key(
            "/data/resumed",
            &b"abcdefghijklmnop"[..],
            &UploadOptions::default(),
            agent_key("resume-key").unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(result.bytes, 16);
    assert_eq!(seen.lock().uploads["/data/resumed"], b"abcdefghijklmnop");
}

#[tokio::test]
async fn an_ended_upload_answers_its_result_without_bytes() {
    let (connection, _) = ready().await;
    let result = connection
        .upload_with_key(
            "/data/done",
            &b"never read"[..],
            &UploadOptions::default(),
            agent_key("done-key").unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(result.bytes, 5);
}

#[tokio::test]
async fn a_failed_upload_is_the_agent_s_error() {
    let (connection, _) = ready().await;
    let error = connection
        .upload_bytes("/fail", &[7u8; 64], &UploadOptions::default())
        .await
        .unwrap_err();
    assert!(
        error.is_agent(AgentErrorCode::PermissionDenied),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_download_grants_credit_until_the_end() {
    let (connection, seen) = ready().await;
    let mut out = Vec::new();
    let result = connection
        .download(
            "/etc/hello",
            &mut out,
            &DownloadOptions {
                window: 8,
                ..DownloadOptions::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(out, mock::HELLO_FILE);
    assert_eq!(result.bytes, mock::HELLO_FILE.len() as u64);
    let control = seen.lock().control.clone();
    assert_eq!(
        control[1]["request"]["payload"],
        serde_json::json!({"path": "/etc/hello", "direction": {"kind": "download", "window": 8}})
    );
}

#[tokio::test]
async fn a_download_reads_a_range() {
    let (connection, _) = ready().await;
    let mut out = Vec::new();
    connection
        .download(
            "/etc/hello",
            &mut out,
            &DownloadOptions {
                offset: 6,
                length: Some(5),
                window: 3,
                sha256: false,
            },
        )
        .await
        .unwrap();
    assert_eq!(out, b"world");
    assert_eq!(
        connection.download_bytes("/etc/hello").await.unwrap(),
        mock::HELLO_FILE
    );
}

#[tokio::test]
async fn a_missing_file_is_not_found() {
    let (connection, _) = ready().await;
    let error = connection.download_bytes("/missing").await.unwrap_err();
    assert!(error.is_agent(AgentErrorCode::NotFound));
    let error = connection.stat("/missing", false).await.unwrap_err();
    assert!(error.is_agent(AgentErrorCode::NotFound));
    let error = connection
        .download(
            "/etc/hello",
            Vec::new(),
            &DownloadOptions {
                window: 0,
                ..DownloadOptions::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(error, Error::InvalidArgument { .. }));
}

#[tokio::test]
async fn stat_answers_the_file_s_metadata() {
    let (connection, _) = ready().await;
    let stat = connection.stat("/etc/hello", true).await.unwrap();
    assert_eq!(stat.path, "/etc/hello");
    assert_eq!(stat.kind, crate::data_plane::wire::FileKind::Regular);
    assert_eq!(stat.size, 41);
    assert_eq!(stat.mode, Some(0o644));
}

#[tokio::test]
async fn a_lost_stream_fails_every_waiting_request_and_stream() {
    let (client, agent) = tokio::io::duplex(64 << 10);
    let seen = Arc::new(Mutex::new(mock::Seen::default()));
    let server = tokio::spawn(mock::serve(agent, mock::Hello::Ready, Arc::clone(&seen)));
    let connection = handshake(client).await.unwrap();
    let mut execution = connection.exec(&ExecRequest::new(["sleep"])).await.unwrap();
    server.abort();
    let _ = server.await;
    let error = execution.next().await.unwrap_err();
    assert!(matches!(error, Error::ConnectionClosed { .. }), "{error:?}");
    assert!(connection.is_closed());
    let error = connection.probe().await.unwrap_err();
    assert!(matches!(error, Error::ConnectionClosed { .. }), "{error:?}");
}

#[tokio::test]
async fn a_frame_that_does_not_decode_ends_the_connection() {
    let (client, mut agent) = tokio::io::duplex(64 << 10);
    let script = tokio::spawn(async move {
        let mut header = [0u8; 4];
        agent.read_exact(&mut header).await.unwrap();
        let mut hello = vec![0u8; u32::from_be_bytes(header) as usize];
        agent.read_exact(&mut hello).await.unwrap();
        agent
            .write_all(&mock::control(
                &serde_json::json!({"op": "hello_ack", "wire": "1.1", "agent": "a"}),
            ))
            .await
            .unwrap();
        agent
            .write_all(&mock::control(&serde_json::json!({"op": "ready",
                "boot": {"agent_start_uptime_us": 1, "ready_uptime_us": 2},
                "rootfs": {"transport": "unknown", "device": "", "source": "",
                    "filesystem": "", "read_only": false, "dax": false}})))
            .await
            .unwrap();
        agent
            .write_all(&mock::control(&serde_json::json!({"op": "no_such_frame"})))
            .await
            .unwrap();
        agent
    });
    let connection = handshake(client).await.unwrap();
    assert_eq!(connection.wire(), GuestWireVersion { major: 1, minor: 1 });
    let _agent = script.await.unwrap();
    let error = connection.probe().await.unwrap_err();
    assert!(matches!(error, Error::ConnectionClosed { .. }), "{error:?}");
}

#[tokio::test]
async fn a_zero_length_frame_is_refused() {
    let (client, mut agent) = tokio::io::duplex(1024);
    tokio::spawn(async move {
        let mut header = [0u8; 4];
        agent.read_exact(&mut header).await.unwrap();
        let mut hello = vec![0u8; u32::from_be_bytes(header) as usize];
        agent.read_exact(&mut hello).await.unwrap();
        agent.write_all(&[0, 0, 0, 0]).await.unwrap();
        agent
    });
    let error = handshake(client).await.unwrap_err();
    assert!(matches!(error, Error::Wire { .. }), "{error:?}");
}

#[tokio::test(start_paused = true)]
async fn a_quiet_client_sends_keepalives() {
    let (connection, seen) = ready().await;
    tokio::time::sleep(Duration::from_secs(16)).await;
    // Let the mock read what the client wrote.
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    let keepalives = seen
        .lock()
        .control
        .iter()
        .filter(|frame| frame["op"] == "keepalive")
        .count();
    assert!(keepalives >= 1, "{keepalives}");
    drop(connection);
}

#[tokio::test]
async fn a_process_s_input_and_events_work_apart() {
    let (connection, _) = ready().await;
    let execution = connection.exec(&ExecRequest::new(["cat"])).await.unwrap();
    let (mut input, mut events) = execution.into_parts();
    assert_eq!(input.execution_id, events.execution_id);
    let feeder = tokio::spawn(async move {
        input.write(b"one ").await.unwrap();
        input.write(b"two").await.unwrap();
        assert_eq!(input.offset(), 7);
        input.close().await.unwrap();
    });
    let mut stdout = Vec::new();
    while let Some(event) = events.next().await.unwrap() {
        if let ExecEvent::Output { data, .. } = event {
            stdout.extend_from_slice(&data);
        }
    }
    feeder.await.unwrap();
    assert_eq!(stdout, b"one two");
}

#[tokio::test]
async fn a_session_s_input_and_events_work_apart() {
    let (connection, _) = ready().await;
    let session = connection
        .open_session(&SessionRequest::pty(["/bin/sh"], 24, 80))
        .await
        .unwrap();
    let (mut input, mut events) = session.into_parts();
    assert_eq!(input.session_id, events.session_id);
    events.next().await.unwrap();
    input.resize(10, 20).await.unwrap();
    assert!(matches!(
        events.next().await.unwrap(),
        Some(SessionEvent::Output { .. })
    ));
    input.close_input().await.unwrap();
    assert!(matches!(
        events.next().await.unwrap(),
        Some(SessionEvent::Exit(_))
    ));
    assert!(events.next().await.unwrap().is_none());
}

#[tokio::test]
async fn input_and_output_go_side_by_side_whatever_their_size() {
    let (connection, _) = ready().await;
    let input: Vec<u8> = (0..1_000_000u32).map(|at| (at % 251) as u8).collect();
    let output = connection
        .run_with_input(&ExecRequest::new(["copy"]), input.clone())
        .await
        .unwrap();
    assert!(output.stdout == input, "{} bytes", output.stdout.len());
    assert_eq!(output.exit_code, 0);
}

#[tokio::test]
async fn a_process_that_does_not_read_all_its_input_ends_as_it_would() {
    let (connection, _) = ready().await;
    let input = vec![b'a'; 1 << 20];
    let output = connection
        .run_with_input(&ExecRequest::new(["head"]), input.clone())
        .await
        .unwrap();
    assert_eq!((output.exit_code, &output.stdout[..]), (0, &[b'a'; 10][..]));
    // Whoever writes hears of it, and its events go on.
    let mut execution = connection.exec(&ExecRequest::new(["head"])).await.unwrap();
    let error = execution.write_stdin(&input).await.unwrap_err();
    assert!(matches!(error, Error::InputEnded { .. }), "{error:?}");
    // There is nothing left to end.
    execution.close_stdin().await.unwrap();
    assert_eq!(execution.wait().await.unwrap().stdout.len(), 10);
}

#[tokio::test]
async fn a_write_waits_for_the_process_and_holds_up_no_other_call() {
    let (connection, _) = ready().await;
    let mut execution = connection.exec(&ExecRequest::new(["deaf"])).await.unwrap();
    let write = execution.write_stdin(&[0; 100_000]);
    let waited = tokio::time::timeout(Duration::from_millis(50), write).await;
    assert!(waited.is_err());
    connection.probe().await.unwrap();
    execution.kill(None);
    assert_eq!(execution.wait().await.unwrap().exit_code, 137);
}

#[tokio::test]
async fn a_process_that_nobody_reads_holds_up_no_other_call() {
    let (connection, _) = ready().await;
    let print = |bytes: &str| ExecRequest::new(["print", bytes]);
    let unread = connection.exec(&print("8000000")).await.unwrap();
    let output = connection.run(&print("3000000")).await.unwrap();
    assert_eq!(output.stdout.len(), 3_000_000);
    let output = unread.wait().await.unwrap();
    assert_eq!(output.stdout.len(), 8_000_000);
    assert!((output.stdout.iter().enumerate()).all(|(at, byte)| (at % 251) as u8 == *byte));
}

#[tokio::test]
async fn a_long_output_keeps_its_ends() {
    let (connection, _) = ready().await;
    let options = RunOptions {
        max_output: 1000,
        ..RunOptions::default()
    };
    let print = ExecRequest::new(["print", "2000000"]);
    let output = (connection.run_with(&print, Bytes::new(), &options).await).unwrap();
    assert_eq!(output.stdout.len(), 1000);
    assert_eq!(output.omitted_stdout, 1_999_000);
    assert_eq!(output.stdout[499], (499 % 251) as u8);
    assert_eq!(output.stdout[999], (1_999_999 % 251) as u8);
}

#[tokio::test]
async fn output_that_is_gone_is_an_error_unless_it_is_allowed() {
    let (connection, _) = ready().await;
    let hole = ExecRequest::new(["hole"]);
    let error = connection.run(&hole).await.unwrap_err();
    assert!(
        matches!(
            error,
            Error::OutputLost {
                stdout: 10,
                stderr: 0,
                ..
            }
        ),
        "{error:?}"
    );
    let options = RunOptions {
        allow_gaps: true,
        ..RunOptions::default()
    };
    let output = (connection.run_with(&hole, Bytes::new(), &options).await).unwrap();
    assert_eq!(
        (&output.stdout[..], output.lost_stdout),
        (&b"0123x"[..], 10)
    );
    let mut execution = connection.exec(&hole).await.unwrap();
    execution.next().await.unwrap();
    assert_eq!(
        execution.next().await.unwrap(),
        Some(ExecEvent::Lost {
            stream: OutputStream::Stdout,
            from: 4,
            to: 14
        })
    );
}

#[tokio::test]
async fn a_run_that_is_given_up_leaves_no_process() {
    let (connection, seen) = ready().await;
    let sleep = ExecRequest::new(["sleep"]);
    let run = tokio::time::timeout(Duration::from_millis(50), connection.run(&sleep)).await;
    assert!(run.is_err());
    let options = RunOptions {
        timeout: Some(Duration::from_millis(50)),
        ..RunOptions::default()
    };
    let error = (connection.run_with(&sleep, Bytes::new(), &options).await).unwrap_err();
    assert!(matches!(error, Error::Timeout { .. }), "{error:?}");
    // One that is only started runs on.
    drop(connection.exec(&sleep).await.unwrap());
    connection.probe().await.unwrap();
    assert_eq!(seen.lock().killed, vec![1, 2]);
}

#[tokio::test]
async fn a_request_without_an_answer_ends_at_its_bound_and_the_connection_goes_on() {
    let (mut connection, _) = ready().await;
    connection.set_request_timeout(Duration::from_millis(50));
    let error = connection.stat("/never", false).await.unwrap_err();
    let Error::RequestTimedOut { key, .. } = &error else {
        panic!("{error:?}");
    };
    assert!(key.starts_with("sdk-"), "{key}");
    connection.probe().await.unwrap();
}

#[tokio::test]
async fn a_client_attaches_where_the_one_before_it_stopped() {
    let (connection, seen) = ready().await;
    let mut cursor = StreamCursor::default();
    cursor.accept(OutputStream::Stdout, 0, Bytes::from_static(b"012345"));
    let mut execution = connection.attach_execution(7, cursor).await.unwrap();
    assert_eq!(
        execution.next().await.unwrap(),
        Some(ExecEvent::Output {
            stream: OutputStream::Stdout,
            data: Bytes::from_static(b"6789"),
            offset: 6
        })
    );
    assert_eq!(execution.cursor().offset(OutputStream::Stdout), 10);
    let (input, _) = execution.into_parts();
    assert_eq!(input.offset(), 3, "its input goes on where it stopped");
    let mut session = connection
        .attach_session(9, SessionKind::Pty, StreamCursor::default())
        .await
        .unwrap();
    assert!(matches!(
        session.next().await.unwrap(),
        Some(SessionEvent::Output { .. })
    ));
    assert_eq!(
        seen.lock().attaches,
        [
            serde_json::json!({"kind": "execution", "id": 7, "output_window": 1 << 20,
                "output": [{"stream": "stdout", "offset": 6}]}),
            serde_json::json!({"kind": "session", "id": 9, "output_window": 1 << 20}),
        ]
    );
}
