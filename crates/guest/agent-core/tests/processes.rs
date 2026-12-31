//! Executions and sessions over in-memory connections: output by offset, input taken once,
//! idempotency and its replay, names, kills, attach after a lost connection.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_agent_core::{Agent, LaunchKind, Signal};
use agentrun_agent_state::{AgentBounds, ProcessKind, ProcessRef};
use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::boot::ENVD_NAME;
use agentrun_guest_wire::operations::{
    AttachResponse, CloseSessionResponse, CreateSessionResponse, ExecAccepted, GuestFrame,
    HostFrame, KillExecutionFrame, OutputStream, OutputStreamName,
};
use serde_json::{Value, json};
use support::{Answer, Client, Event, FakePlatform, agent};

fn exec(argv: &[&str]) -> Option<Value> {
    Some(json!({ "argv": argv }))
}

fn accepted(answer: &Answer) -> ExecAccepted {
    assert_eq!(answer.operation, "exec_accepted");
    serde_json::from_value(answer.payload.clone().unwrap()).unwrap()
}

fn exit_code(frame: &GuestFrame) -> i64 {
    match frame {
        GuestFrame::Exit(exit) => exit.result.exit_code,
        GuestFrame::SessionExit(exit) => exit.exit_code,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn an_execution_answers_then_its_output_then_its_exit() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            "e1",
            "execute",
            Some(json!({"argv": ["echo", "ok"], "env": {"A": "1"}, "cwd": "/tmp"})),
        )
        .await;
    let answer = client.answer(id).await;
    let start = accepted(&answer);
    assert!(start.started);
    assert_eq!(start.execution_id, 1);
    assert_eq!(start.input_credit, Some(AgentBounds::DEFAULT.input_floor));
    let (out, err, exit) = client.until_exit().await;
    assert_eq!(out, b"ok\n");
    assert!(err.is_empty());
    let GuestFrame::Exit(exit) = exit else {
        panic!()
    };
    assert_eq!(exit.result.execution_id, 1);
    assert_eq!(exit.result.exit_code, 0);
    assert_eq!(exit.result.oom_killed, None);
    let spec = record.spawns.lock()[0].clone();
    assert_eq!(spec.kind, LaunchKind::Pipes);
    assert_eq!(spec.env, vec![("A".to_string(), "1".to_string())]);
    assert_eq!(spec.cwd.as_deref(), Some("/tmp"));
    // The leader was released after its output drained.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(record.reaped.lock().len(), 1);
    assert_eq!(
        agent.exit_code(ProcessRef {
            kind: ProcessKind::Execution,
            id: 1
        }),
        Some(Some(0))
    );
    assert_eq!(agent.running_processes(), 0);
}

#[tokio::test]
async fn stderr_and_the_exit_status_travel_apart() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request("e", "execute", exec(&["stderr", "bad"]))
        .await;
    client.answer(id).await;
    let (out, err, exit) = client.until_exit().await;
    assert!(out.is_empty());
    assert_eq!(err, b"bad\n");
    assert_eq!(exit_code(&exit), 3);
}

#[tokio::test]
async fn a_remembered_start_is_replayed_and_attaches_the_retrying_connection_from_the_first_byte() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut first = Client::connect(&agent);
    first.hello().await;
    let id = first
        .request("same", "execute", exec(&["echo", "once"]))
        .await;
    let original = accepted(&first.answer(id).await);
    first.until_exit().await;
    // The same key and content on another connection: the remembered answer, the output from
    // its first byte, and the exit; nothing starts again.
    let mut second = Client::connect(&agent);
    second.hello().await;
    let id = second
        .request("same", "execute", exec(&["echo", "once"]))
        .await;
    let again = accepted(&second.answer(id).await);
    assert_eq!(again.execution_id, original.execution_id);
    assert!(again.started);
    let (out, _, exit) = second.until_exit().await;
    assert_eq!(out, b"once\n");
    assert_eq!(exit_code(&exit), 0);
    assert_eq!(record.spawns.lock().len(), 1);
}

#[tokio::test]
async fn different_content_under_a_remembered_key_is_a_conflict() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client.request("k", "execute", exec(&["echo", "a"])).await;
    client.answer(id).await;
    client.until_exit().await;
    let id = client.request("k", "execute", exec(&["echo", "b"])).await;
    assert_eq!(client.refusal(id).await.code, AgentErrorCode::Conflict);
}

#[tokio::test]
async fn a_failure_that_changed_nothing_is_not_remembered() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client.request("k", "execute", exec(&["missing"])).await;
    assert_eq!(
        client.refusal(id).await.code,
        AgentErrorCode::InvalidRequest
    );
    let id = client.request("k", "execute", exec(&["missing"])).await;
    assert_eq!(
        client.refusal(id).await.code,
        AgentErrorCode::InvalidRequest
    );
    assert_eq!(record.spawns.lock().len(), 2);
    // The key is free for another request too.
    let id = client.request("k", "execute", exec(&["echo", "x"])).await;
    assert!(accepted(&client.answer(id).await).started);
}

#[tokio::test]
async fn an_outcome_that_cannot_be_known_stays_indeterminate() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client.request("k", "execute", exec(&["lost"])).await;
    assert_eq!(client.refusal(id).await.code, AgentErrorCode::Indeterminate);
    let id = client.request("k", "execute", exec(&["lost"])).await;
    let error = client.refusal(id).await;
    assert_eq!(error.code, AgentErrorCode::Indeterminate);
    assert!(!error.retryable);
    assert_eq!(record.spawns.lock().len(), 1);
}

#[tokio::test]
async fn a_duplicate_waits_for_the_running_request_and_hears_its_answer() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut first = Client::connect(&agent);
    first.hello().await;
    let mut second = Client::connect(&agent);
    second.hello().await;
    let a = first
        .request("k", "execute", exec(&["gated", "echo", "hi"]))
        .await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let b = second
        .request("k", "execute", exec(&["gated", "echo", "hi"]))
        .await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    agent.platform().gate.notify_one();
    let mut others = Vec::new();
    let answer_a = accepted(&first.outcome(a, &mut others).await.unwrap());
    let answer_b = accepted(&second.outcome(b, &mut others).await.unwrap());
    assert_eq!(answer_a.execution_id, answer_b.execution_id);
    assert_eq!(record.spawns.lock().len(), 1);
}

#[tokio::test]
async fn input_is_taken_once_by_offset_and_a_gap_is_refused() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client.request("cat", "execute", exec(&["cat"])).await;
    let execution = accepted(&client.answer(id).await).execution_id;
    client.execution_input(execution, 0, b"abc", false).await;
    // A resend from 0 with more bytes: only "def" is new.
    client.execution_input(execution, 0, b"abcdef", false).await;
    // A gap is refused with the offset accepted.
    client.execution_input(execution, 10, b"zz", false).await;
    let mut out = Vec::new();
    loop {
        match client.next().await {
            Some(Event::Control(GuestFrame::InputRefused(refused))) => {
                assert_eq!(refused.execution_id, execution);
                assert_eq!(refused.accepted, 6);
                break;
            }
            Some(Event::ExecutionOutput { data, .. }) => out.extend_from_slice(&data),
            other => panic!("{other:?}"),
        }
    }
    client.execution_input(execution, 6, b"gh", true).await;
    let (rest, _, exit) = client.until_exit().await;
    out.extend_from_slice(&rest);
    assert_eq!(out, b"abcdefgh");
    assert_eq!(exit_code(&exit), 0);
}

#[tokio::test]
async fn input_past_its_room_is_refused_where_room_ended() {
    let bounds = AgentBounds {
        input_floor: 2,
        process_input_bytes: 4,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let mut client = Client::connect(&agent);
    client.hello().await;
    // `sleep` never reads its input, so the queue fills.
    let id = client.request("s", "execute", exec(&["sleep"])).await;
    let execution = accepted(&client.answer(id).await).execution_id;
    client
        .execution_input(execution, 0, b"0123456789", false)
        .await;
    match client.next().await {
        Some(Event::Control(GuestFrame::InputRefused(refused))) => {
            assert!(refused.accepted <= 4, "{refused:?}");
        }
        other => panic!("{other:?}"),
    }
    client
        .send(&HostFrame::KillExecution(KillExecutionFrame {
            execution_id: execution,
            grace_ms: None,
        }))
        .await;
    let (_, _, exit) = client.until_exit().await;
    assert_eq!(exit_code(&exit), 137);
}

#[tokio::test]
async fn a_process_runs_on_after_its_connection_and_is_attached_again_by_offset() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut first = Client::connect(&agent);
    first.hello().await;
    let id = first.request("cat", "execute", exec(&["cat"])).await;
    let execution = accepted(&first.answer(id).await).execution_id;
    first.execution_input(execution, 0, b"hello", false).await;
    let mut seen = Vec::new();
    while seen.len() < 5 {
        match first.next().await {
            Some(Event::ExecutionOutput { data, .. }) => seen.extend_from_slice(&data),
            other => panic!("{other:?}"),
        }
    }
    drop(first);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut second = Client::connect(&agent);
    second.hello().await;
    let id = second
        .request(
            "attach",
            "attach",
            Some(json!({"kind": "execution", "id": execution, "output": [{"stream": "stdout", "offset": 2}]})),
        )
        .await;
    let answer = second.answer(id).await;
    assert_eq!(answer.operation, "attached");
    let attached: AttachResponse = serde_json::from_value(answer.payload.unwrap()).unwrap();
    assert_eq!(attached.input_offset, 5);
    assert_eq!(attached.exit_code, None);
    let stdout = attached
        .output
        .iter()
        .find(|replay| replay.stream == OutputStreamName::Stdout)
        .unwrap();
    assert_eq!((stdout.from, stdout.to), (2, 5));
    match second.next().await {
        Some(Event::ExecutionOutput { offset, data, .. }) => {
            assert_eq!(offset, 2);
            assert_eq!(&data[..], b"llo");
        }
        other => panic!("{other:?}"),
    }
    // Input continues from the offset the process accepted.
    second.execution_input(execution, 5, b"!", true).await;
    let mut out = Vec::new();
    let exit = loop {
        match second.next().await {
            Some(Event::ExecutionOutput { offset, data, .. }) => {
                assert_eq!(offset, 5 + out.len() as u64);
                out.extend_from_slice(&data);
            }
            Some(Event::Control(exit @ GuestFrame::Exit(_))) => break exit,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(out, b"!");
    assert_eq!(exit_code(&exit), 0);
    // An attach after the exit replays the retained output and the exit.
    let id = second
        .request(
            "again",
            "attach",
            Some(json!({"kind": "execution", "id": execution})),
        )
        .await;
    let attached: AttachResponse =
        serde_json::from_value(second.answer(id).await.payload.unwrap()).unwrap();
    assert_eq!(attached.exit_code, Some(0));
    let (out, _, _) = second.until_exit().await;
    assert_eq!(out, b"hello!");
}

#[tokio::test]
async fn an_attach_to_no_process_is_not_found() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request("a", "attach", Some(json!({"kind": "session", "id": 3})))
        .await;
    assert_eq!(client.refusal(id).await.code, AgentErrorCode::NotFound);
    let id = client
        .request("a", "attach", Some(json!({"kind": "session", "id": 0})))
        .await;
    assert_eq!(
        client.refusal(id).await.code,
        AgentErrorCode::InvalidRequest
    );
}

#[tokio::test]
async fn a_kill_signals_the_group_and_a_grace_sends_sigterm_first() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client.request("s", "execute", exec(&["sleep"])).await;
    let execution = accepted(&client.answer(id).await).execution_id;
    client
        .send(&HostFrame::KillExecution(KillExecutionFrame {
            execution_id: execution,
            grace_ms: Some(5_000),
        }))
        .await;
    let (_, _, exit) = client.until_exit().await;
    assert_eq!(exit_code(&exit), 143);
    // After the leader ended, the group is killed.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let signals: Vec<Signal> = record.signals.lock().iter().map(|(_, s)| *s).collect();
    assert_eq!(signals, vec![Signal::Terminate, Signal::Kill]);

    // A process that ignores SIGTERM is killed when the grace passes.
    let id = client.request("t", "execute", exec(&["ignore-term"])).await;
    let execution = accepted(&client.answer(id).await).execution_id;
    client
        .send(&HostFrame::KillExecution(KillExecutionFrame {
            execution_id: execution,
            grace_ms: Some(100),
        }))
        .await;
    let (_, _, exit) = client.until_exit().await;
    assert_eq!(exit_code(&exit), 137);

    // A kill of no execution has nothing to end, and one that ended is no execution any more.
    client
        .send(&HostFrame::KillExecution(KillExecutionFrame {
            execution_id: 99,
            grace_ms: None,
        }))
        .await;
    assert!(client.quiet_for(Duration::from_millis(50)).await);
    let id = client.request("p", "probe", None).await;
    client.answer(id).await;
}

/// A client of an agent whose clock is the test's: it moves on while everything waits.
#[tokio::test(start_paused = true)]
async fn an_exit_waits_for_what_the_leader_left_running() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request("a", "execute", exec(&["leave", "10000"]))
        .await;
    accepted(&client.answer(id).await);
    let started = tokio::time::Instant::now();
    let (out, _, exit) = client.until_exit().await;
    assert_eq!(out, b"now\nlate\n");
    assert_eq!(exit_code(&exit), 0);
    assert!(started.elapsed() >= Duration::from_secs(10));
}

#[tokio::test(start_paused = true)]
async fn a_kill_after_the_leader_gives_its_streams_two_seconds() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request("a", "execute", exec(&["leave", "60000"]))
        .await;
    let execution = accepted(&client.answer(id).await).execution_id;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let killed = tokio::time::Instant::now();
    client
        .send(&HostFrame::KillExecution(KillExecutionFrame {
            execution_id: execution,
            grace_ms: None,
        }))
        .await;
    let (out, _, exit) = client.until_exit().await;
    assert_eq!(out, b"now\n");
    assert_eq!(exit_code(&exit), 0, "the leader ended by itself");
    let waited = killed.elapsed();
    assert!(waited >= Duration::from_secs(2) && waited < Duration::from_secs(3));
}

#[tokio::test(start_paused = true)]
async fn a_supervised_execution_ends_within_two_seconds_of_its_leader() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let request = json!({
        "argv": ["leave", "60000"],
        "name": "service",
        "supervision": {"restart": "never"},
    });
    let id = client.request("a", "execute", Some(request)).await;
    accepted(&client.answer(id).await);
    let started = tokio::time::Instant::now();
    let (out, _, _) = client.until_exit().await;
    assert_eq!(out, b"now\n");
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[tokio::test]
async fn a_name_runs_once_and_a_second_start_answers_the_running_one() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let start = json!({"argv": ["sleep"], "name": "daemon"});
    let id = client.request("a", "execute", Some(start.clone())).await;
    let first = accepted(&client.answer(id).await);
    assert!(first.started);
    let id = client.request("b", "execute", Some(start.clone())).await;
    let second = accepted(&client.answer(id).await);
    assert_eq!(
        second,
        ExecAccepted {
            started: false,
            execution_id: first.execution_id,
            input_credit: None,
        }
    );
    assert_eq!(record.spawns.lock().len(), 1);
    client
        .send(&HostFrame::KillExecution(KillExecutionFrame {
            execution_id: first.execution_id,
            grace_ms: None,
        }))
        .await;
    client.until_exit().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    // Once it ended, the name is free.
    let id = client.request("c", "execute", Some(start)).await;
    assert!(accepted(&client.answer(id).await).started);
}

#[tokio::test]
async fn live_processes_are_bounded() {
    let bounds = AgentBounds {
        live_processes: 1,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client.request("a", "execute", exec(&["sleep"])).await;
    client.answer(id).await;
    let id = client.request("b", "execute", exec(&["sleep"])).await;
    let error = client.refusal(id).await;
    assert_eq!(error.code, AgentErrorCode::ResourceExhausted);
    assert!(error.retryable);
    let id = client
        .request(
            "c",
            "create_session",
            Some(json!({"argv": ["cat"], "kind": "shell"})),
        )
        .await;
    assert_eq!(
        client.refusal(id).await.code,
        AgentErrorCode::ResourceExhausted
    );
}

#[tokio::test]
async fn a_shell_session_takes_input_requests_and_closes() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            "s",
            "create_session",
            Some(json!({"argv": ["cat"], "kind": "shell"})),
        )
        .await;
    let answer = client.answer(id).await;
    assert_eq!(answer.operation, "session_created");
    let created: CreateSessionResponse = serde_json::from_value(answer.payload.unwrap()).unwrap();
    let session = created.session_id;
    client.session_input(76, session, 0, b"hi", false).await;
    let mut others = Vec::new();
    let answer = client.outcome(76, &mut others).await.unwrap();
    assert_eq!(answer.operation, "session_input_accepted");
    client.session_input(77, session, 2, b"!", false).await;
    let answer = client.outcome(77, &mut others).await.unwrap();
    assert_eq!(answer.operation, "session_input_accepted");
    // A gap is refused.
    client.session_input(78, session, 9, b"x", false).await;
    let error = client.outcome(78, &mut others).await.unwrap_err();
    assert_eq!(error.code, AgentErrorCode::InvalidRequest);
    // A resize of a shell session is refused.
    let id = client
        .request(
            "r",
            "resize_pty",
            Some(json!({"session_id": session, "request": {"rows": 10, "columns": 20}})),
        )
        .await;
    assert_eq!(
        client.outcome(id, &mut others).await.unwrap_err().code,
        AgentErrorCode::InvalidRequest
    );
    let id = client
        .request("c", "close_session", Some(json!({"session_id": session})))
        .await;
    let answer = client.outcome(id, &mut others).await.unwrap();
    let closed: CloseSessionResponse = serde_json::from_value(answer.payload.unwrap()).unwrap();
    assert!(closed.closed);
    let mut out: Vec<u8> = others
        .iter()
        .filter_map(|event| match event {
            Event::SessionOutput { data, .. } => Some(data.to_vec()),
            _ => None,
        })
        .flatten()
        .collect();
    let (rest, _, exit) = client.until_exit().await;
    out.extend_from_slice(&rest);
    assert_eq!(out, b"hi!");
    assert_eq!(exit_code(&exit), 137);
    // A second close finds it ended.
    let id = client
        .request("c2", "close_session", Some(json!({"session_id": session})))
        .await;
    let closed: CloseSessionResponse =
        serde_json::from_value(client.answer(id).await.payload.unwrap()).unwrap();
    assert!(!closed.closed);
}

#[tokio::test]
async fn a_pty_session_has_one_stream_and_resizes() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            "p",
            "create_session",
            Some(json!({"argv": ["cat"], "kind": "pty", "rows": 30, "columns": 100})),
        )
        .await;
    let created: CreateSessionResponse =
        serde_json::from_value(client.answer(id).await.payload.unwrap()).unwrap();
    assert_eq!(
        record.spawns.lock()[0].kind,
        LaunchKind::Pty {
            rows: 30,
            columns: 100
        }
    );
    let id = client
        .request(
            "r",
            "resize_pty",
            Some(
                json!({"session_id": created.session_id, "request": {"rows": 50, "columns": 132}}),
            ),
        )
        .await;
    assert_eq!(client.answer(id).await.operation, "pty_resized");
    assert_eq!(record.resizes.lock().len(), 1);
    assert_eq!(record.resizes.lock()[0].1, 50);
    client
        .session_input(9, created.session_id, 0, b"tty", true)
        .await;
    let mut others = Vec::new();
    client.outcome(9, &mut others).await.unwrap();
    let mut out: Vec<u8> = others
        .iter()
        .filter_map(|event| match event {
            Event::SessionOutput { stream, data, .. } => {
                assert_eq!(*stream, 3);
                Some(data.to_vec())
            }
            _ => None,
        })
        .flatten()
        .collect();
    let (rest, _, exit) = client.until_exit().await;
    out.extend_from_slice(&rest);
    assert_eq!(out, b"tty");
    assert_eq!(exit_code(&exit), 0);
}

#[tokio::test]
async fn an_oom_kill_marks_its_leader_while_it_is_unreaped() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client.request("s", "execute", exec(&["sleep"])).await;
    let execution = accepted(&client.answer(id).await).execution_id;
    // The fake's first PID is 100.
    assert!(agent.mark_oom_killed(100));
    assert!(!agent.mark_oom_killed(4242));
    client
        .send(&HostFrame::KillExecution(KillExecutionFrame {
            execution_id: execution,
            grace_ms: None,
        }))
        .await;
    let (_, _, exit) = client.until_exit().await;
    let GuestFrame::Exit(exit) = exit else {
        panic!()
    };
    assert_eq!(exit.result.oom_killed, Some(true));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!agent.mark_oom_killed(100));
}

#[tokio::test]
async fn a_slow_client_slows_its_process_and_loses_no_byte() {
    let bounds = AgentBounds {
        ring_floor: 1024,
        ring_max: 8 * 1024,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let total = 200 * 1024;
    let id = client
        .request("spew", "execute", exec(&["spew", &total.to_string()]))
        .await;
    client.answer(id).await;
    // Read slowly: every byte arrives in order although the ring holds 8 KiB.
    let mut received = 0usize;
    loop {
        match client.next().await {
            Some(Event::ExecutionOutput { offset, data, .. }) => {
                assert_eq!(offset as usize, received);
                received += data.len();
                if received % (64 * 1024) < data.len() {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            }
            Some(Event::Control(GuestFrame::Exit(exit))) => {
                assert_eq!(exit.result.exit_code, 0);
                break;
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(received, total);
}

#[tokio::test]
async fn a_detached_process_never_blocks_and_keeps_its_last_bytes() {
    let bounds = AgentBounds {
        ring_floor: 1024,
        ring_max: 4096,
        output_past_floor: 0,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request("spew", "execute", exec(&["spew", "100000"]))
        .await;
    let execution = accepted(&client.answer(id).await).execution_id;
    drop(client);
    // With no client the process runs to its end.
    let reference = ProcessRef {
        kind: ProcessKind::Execution,
        id: execution,
    };
    for _ in 0..200 {
        if agent.exit_code(reference) == Some(Some(0)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(agent.exit_code(reference), Some(Some(0)));
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            "a",
            "attach",
            Some(json!({"kind": "execution", "id": execution})),
        )
        .await;
    let attached: AttachResponse =
        serde_json::from_value(client.answer(id).await.payload.unwrap()).unwrap();
    let stdout = attached.output[0];
    // The budget past the floor is empty: the floor of 1 KiB is kept.
    assert_eq!(stdout.to, 100_000);
    assert_eq!(stdout.from, 100_000 - 1024);
    let mut bytes = 0;
    loop {
        match client.next().await {
            Some(Event::ExecutionOutput { offset, data, .. }) => {
                assert!(offset >= stdout.from);
                bytes += data.len();
            }
            Some(Event::Control(GuestFrame::Exit(_))) => break,
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(bytes, 1024);
}

#[tokio::test]
async fn a_process_takes_the_sandbox_s_defaults_under_what_its_request_names() {
    let platform = Arc::new(FakePlatform::new());
    let record = Arc::clone(&platform.record);
    let pairs = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        (pairs.iter())
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect()
    };
    *platform.environment.lock() = pairs(&[("LEVEL", "sandbox"), ("REGION", "north")]);
    let agent = Agent::new(Arc::clone(&platform), AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let env = json!({"LEVEL": "own", "OTHER": "o"});
    let merged = pairs(&[("LEVEL", "own"), ("OTHER", "o"), ("REGION", "north")]);
    let last = || record.spawns.lock().last().unwrap().env.clone();

    let request = json!({"argv": ["exit", "0"], "env": env});
    let id = client.request("a", "execute", Some(request)).await;
    accepted(&client.answer(id).await);
    assert_eq!(last(), merged);
    client.until_exit().await;

    let request = json!({"kind": "shell", "argv": ["sleep"], "env": env});
    let id = client.request("b", "create_session", Some(request)).await;
    client.answer(id).await;
    assert_eq!(last(), merged);

    // The SDK daemon is told the map by its own messages, and keeps no default of its birth.
    let request = json!({"argv": ["sleep"], "name": ENVD_NAME, "env": {"OWN": "1"}});
    let id = client.request("c", "execute", Some(request)).await;
    accepted(&client.answer(id).await);
    assert_eq!(last(), pairs(&[("OWN", "1")]));

    let births = record.spawns.lock().len();
    for (key, env) in [
        ("d", json!({"": "x"})),
        ("e", json!({"A=B": "x"})),
        ("f", json!({"A\u{0}": "x"})),
        ("g", json!({"A": "x\u{0}"})),
        ("h", json!({"AGENTRUN_INTERNAL_X": "x"})),
    ] {
        for (operation, request) in [
            ("execute", json!({"argv": ["sleep"], "env": env})),
            (
                "create_session",
                json!({"kind": "shell", "argv": ["sleep"], "env": env}),
            ),
        ] {
            let id = client
                .request(&format!("{key}-{operation}"), operation, Some(request))
                .await;
            let refused = client.refusal(id).await;
            assert_eq!(refused.code, AgentErrorCode::InvalidRequest, "{env}");
        }
    }
    assert_eq!(record.spawns.lock().len(), births, "a refused start began");
}

/// The group is ended while the leader is unreaped: afterwards its PID may be another process's.
#[tokio::test]
async fn what_a_graceful_kill_leaves_is_ended_before_the_leader_is_reaped() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client.request("s", "execute", exec(&["sleep"])).await;
    let execution = accepted(&client.answer(id).await).execution_id;
    client
        .send(&HostFrame::KillExecution(KillExecutionFrame {
            execution_id: execution,
            grace_ms: Some(60_000),
        }))
        .await;
    client.until_exit().await;
    for _ in 0..200 {
        if !record.reaped.lock().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(record.reaped.lock().len(), 1);
    let sent = || -> Vec<Signal> { record.signals.lock().iter().map(|(_, s)| *s).collect() };
    assert_eq!(sent(), [Signal::Terminate, Signal::Kill]);
    assert_eq!(record.after_reap.load(Ordering::Acquire), 0);
    // A kill of a process that is gone signals nobody.
    client
        .send(&HostFrame::KillExecution(KillExecutionFrame {
            execution_id: execution,
            grace_ms: None,
        }))
        .await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(sent().len(), 2);
}

#[tokio::test]
async fn a_kill_and_a_close_after_the_end_end_what_was_left_running() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client.request("e", "execute", exec(&["exit", "0"])).await;
    let execution = accepted(&client.answer(id).await).execution_id;
    client.until_exit().await;
    let request = json!({"kind": "shell", "argv": ["exit", "0"]});
    let id = client.request("s", "create_session", Some(request)).await;
    let session: CreateSessionResponse =
        serde_json::from_value(client.answer(id).await.payload.unwrap()).unwrap();
    client.until_exit().await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while record.reaped.lock().len() < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let ended: Vec<u32> = record.reaped.lock().clone();
    record.left.lock().extend(ended);

    client
        .send(&HostFrame::KillExecution(KillExecutionFrame {
            execution_id: execution,
            grace_ms: Some(5_000),
        }))
        .await;
    for (key, closed) in [("c", true), ("c2", false)] {
        let close = json!({"session_id": session.session_id});
        let id = client.request(key, "close_session", Some(close)).await;
        let answer: CloseSessionResponse =
            serde_json::from_value(client.answer(id).await.payload.unwrap()).unwrap();
        assert_eq!(answer.closed, closed);
    }
    assert!(record.left.lock().is_empty());
    assert_eq!(record.after_reap.load(Ordering::Acquire), 0);
}

fn attach(execution: u64, more: Value) -> Option<Value> {
    let mut request = json!({"kind": "execution", "id": execution});
    for (name, value) in more.as_object().unwrap() {
        request[name] = value.clone();
    }
    Some(request)
}

/// Reads the output of one execution until `bytes` of it came.
async fn output_of(client: &mut Client, bytes: usize) -> Vec<u8> {
    let mut out = Vec::new();
    while out.len() < bytes {
        match client.next().await {
            Some(Event::ExecutionOutput { offset, data, .. }) => {
                assert_eq!(offset as usize, out.len());
                out.extend_from_slice(&data);
            }
            other => panic!("{other:?}"),
        }
    }
    out
}

#[tokio::test]
async fn output_goes_as_far_as_its_client_granted_and_holds_up_nothing_else() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let start = json!({"argv": ["spew", "100000"], "output_window": 1000});
    let id = client.request("spew", "execute", Some(start)).await;
    let execution = accepted(&client.answer(id).await).execution_id;
    assert_eq!(output_of(&mut client, 1000).await.len(), 1000);
    assert!(client.quiet_for(Duration::from_millis(50)).await);
    // Another process of the same connection goes on.
    let id = client
        .request("echo", "execute", exec(&["echo", "x"]))
        .await;
    client.answer(id).await;
    let (out, _, _) = client.until_exit().await;
    assert_eq!(out, b"x\n");
    client
        .output_credit(execution, OutputStream::Stdout, 5000)
        .await;
    let mut got = 1000;
    while got < 5000 {
        match client.next().await {
            Some(Event::ExecutionOutput { offset, data, .. }) => {
                assert_eq!(offset, got);
                got += data.len() as u64;
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(got, 5000);
    assert!(client.quiet_for(Duration::from_millis(50)).await);
    client
        .output_credit(execution, OutputStream::Stdout, u64::MAX)
        .await;
    while got < 100_000 {
        match client.next().await {
            Some(Event::ExecutionOutput { data, .. }) => got += data.len() as u64,
            other => panic!("{other:?}"),
        }
    }
    assert!(matches!(
        client.next().await,
        Some(Event::Control(GuestFrame::Exit(_)))
    ));
}

/// A client that sends no further than it was granted is never refused, however much it sends.
#[tokio::test]
async fn input_within_its_credit_is_never_refused() {
    let bounds = AgentBounds {
        input_floor: 1024,
        process_input_bytes: 8 * 1024,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client.request("cat", "execute", exec(&["cat"])).await;
    let started = accepted(&client.answer(id).await);
    let execution = started.execution_id;
    assert_eq!(started.input_credit, Some(1024));
    client.input_credit.insert(execution, 1024);
    let input: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    let (mut sent, mut out) = (0, Vec::new());
    while out.len() < input.len() {
        let up_to = (client.input_credit[&execution] as usize).min(input.len());
        if sent < up_to {
            let eof = up_to == input.len();
            let data = &input[sent..up_to];
            client
                .execution_input(execution, sent as u64, data, eof)
                .await;
            sent = up_to;
        }
        match client.next().await {
            Some(Event::ExecutionOutput { data, .. }) => out.extend_from_slice(&data),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(out, input);
    let (_, _, exit) = client.until_exit().await;
    assert_eq!(exit_code(&exit), 0);
}

#[tokio::test]
async fn a_client_hears_once_that_an_execution_takes_no_input() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client.request("e", "execute", exec(&["exit", "0"])).await;
    let ended = accepted(&client.answer(id).await).execution_id;
    client.until_exit().await;
    for execution in [ended, 99] {
        for offset in [0, 3] {
            client
                .execution_input(execution, offset, b"abc", false)
                .await;
        }
        match client.next().await {
            Some(Event::Control(GuestFrame::InputRefused(refused))) => {
                assert_eq!(refused.execution_id, execution);
                assert_eq!(refused.ended, Some(true));
            }
            other => panic!("{other:?}"),
        }
    }
    // A kill of one that is gone is no error of the connection either.
    client
        .send(&HostFrame::KillExecution(KillExecutionFrame {
            execution_id: 99,
            grace_ms: None,
        }))
        .await;
    let id = client.request("p", "probe", None).await;
    assert_eq!(client.answer(id).await.operation, "alive");
}

#[tokio::test]
async fn the_connection_that_loses_a_process_hears_so_and_the_exit_alone_takes_it_from_nobody() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut clients = Vec::new();
    for _ in 0..3 {
        let mut client = Client::connect(&agent);
        client.hello().await;
        clients.push(client);
    }
    let [first, second, watcher] = &mut clients[..] else {
        unreachable!()
    };
    let start = json!({"argv": ["cat"], "name": "daemon"});
    let id = first.request("a", "execute", Some(start.clone())).await;
    let execution = accepted(&first.answer(id).await).execution_id;
    // Neither a start under its name nor a wait for its end takes it from its client.
    let id = second.request("b", "execute", Some(start)).await;
    assert!(!accepted(&second.answer(id).await).started);
    let exit_only = attach(execution, json!({"exit_only": true}));
    let id = watcher.request("w", "attach", exit_only).await;
    assert_eq!(watcher.answer(id).await.operation, "attached");
    first.execution_input(execution, 0, b"one", false).await;
    assert_eq!(output_of(first, 3).await, b"one");

    let id = second
        .request("c", "attach", attach(execution, json!({})))
        .await;
    assert_eq!(second.answer(id).await.operation, "attached");
    match first.next().await {
        Some(Event::Control(GuestFrame::Detached(detached))) => {
            assert_eq!(detached.id, execution);
        }
        other => panic!("{other:?}"),
    }
    second.execution_input(execution, 3, b"two", true).await;
    let (out, _, _) = second.until_exit().await;
    assert_eq!(out, b"onetwo");
    match watcher.next().await {
        Some(Event::Control(GuestFrame::Exit(exit))) => {
            assert_eq!(exit.result.execution_id, execution);
        }
        other => panic!("{other:?}"),
    }
    assert!(first.quiet_for(Duration::from_millis(50)).await);
}

/// A peer that ended its side cannot grant more: what it asked for comes to it whole.
#[tokio::test]
async fn a_client_that_ended_its_side_gets_the_rest_of_its_output() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let start = json!({"argv": ["gated", "spew", "100000"], "output_window": 10});
    client.request("spew", "execute", Some(start)).await;
    client.close().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    agent.platform().gate.notify_one();
    match client.next().await {
        Some(Event::Control(GuestFrame::Response(_))) => {}
        other => panic!("{other:?}"),
    }
    let (out, _, exit) = client.until_exit().await;
    assert_eq!(out.len(), 100_000);
    assert_eq!(exit_code(&exit), 0);
    assert_eq!(client.next().await, None);
}

#[tokio::test]
async fn a_start_whose_process_is_forgotten_is_not_answered_as_running() {
    let bounds = AgentBounds {
        exited_kept: 1,
        ..AgentBounds::DEFAULT
    };
    let (agent, record) = agent(bounds);
    let mut client = Client::connect(&agent);
    client.hello().await;
    for key in ["a", "b", "c"] {
        let id = client.request(key, "execute", exec(&["echo", key])).await;
        client.answer(id).await;
        client.until_exit().await;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let id = client.request("a", "execute", exec(&["echo", "a"])).await;
    assert_eq!(client.refusal(id).await.code, AgentErrorCode::NotFound);
    assert_eq!(record.spawns.lock().len(), 3);
}
