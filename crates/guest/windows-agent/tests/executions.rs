//! Executions: output and exit, input by offset, idempotent replay, names, kills and attach.

#![allow(clippy::unwrap_used, clippy::expect_used)]
// The stand-in platform runs Unix processes.
#![cfg(unix)]

mod support;

use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::agent::v1::{self as pb, host_envelope};
use agentrun_guest_wire::operations::{AgentResponse, GuestFrame, HostFrame, KillExecutionFrame};
use agentrun_windows_agent::Port;
use bytes::Bytes;
use serde_json::json;
use support::{Received, connect, ready, request};

fn exec(argv: &[&str]) -> agentrun_guest_wire::AgentRequest {
    request(json!({"operation": "execute", "payload": {"argv": argv}}))
}

fn started(answer: Result<AgentResponse, agentrun_guest_wire::AgentError>) -> (bool, u64) {
    match answer {
        Ok(AgentResponse::ExecAccepted(accepted)) => (accepted.started, accepted.execution_id),
        other => panic!("not accepted: {other:?}"),
    }
}

#[test]
fn an_execution_streams_its_output_then_its_exit() {
    let (_agent, mut client) = ready();
    let (fresh, id) = started(client.call(
        "a",
        exec(&["/bin/sh", "-c", "printf out; printf err >&2; exit 7"]),
    ));
    assert!(fresh);
    let (stdout, stderr, code) = client.until_exit(id);
    assert_eq!(
        (stdout.as_slice(), stderr.as_slice(), code),
        (&b"out"[..], &b"err"[..], 7)
    );
}

#[test]
fn input_is_taken_once_by_offset_and_ends_with_eof() {
    let (_agent, mut client) = ready();
    let (_, id) = started(client.call("cat", exec(&["/bin/cat"])));
    let input = |offset: u64, data: &'static [u8], eof: bool| {
        host_envelope::Payload::ExecutionInput(pb::ExecutionInput {
            execution_id: id,
            data: Bytes::from_static(data),
            eof,
            offset,
        })
    };
    client.send_binary(input(0, b"hello ", false));
    // A resend of taken bytes is skipped.
    client.send_binary(input(3, b"lo world", false));
    client.send_binary(input(11, b"!", true));
    let (stdout, _, code) = client.until_exit(id);
    assert_eq!((stdout.as_slice(), code), (&b"hello world!"[..], 0));
}

#[test]
fn a_gap_in_the_input_is_refused_with_the_offset_taken() {
    let (_agent, mut client) = ready();
    let (_, id) = started(client.call("cat", exec(&["/bin/cat"])));
    client.send_binary(host_envelope::Payload::ExecutionInput(pb::ExecutionInput {
        execution_id: id,
        data: Bytes::from_static(b"late"),
        eof: false,
        offset: 10,
    }));
    loop {
        match client.next().unwrap() {
            Received::Control(GuestFrame::InputRefused(refused)) => {
                assert_eq!((refused.execution_id, refused.accepted), (id, 0));
                break;
            }
            _ => continue,
        }
    }
    // Nothing in a Windows guest asks a process to end by itself: a grace is refused, and the
    // process runs on.
    client.send(&HostFrame::KillExecution(KillExecutionFrame {
        execution_id: id,
        grace_ms: Some(10),
    }));
    let Some(Received::Control(GuestFrame::Error(refused))) = client.next() else {
        panic!("a grace that nobody gives was taken");
    };
    assert_eq!(refused.error.code, AgentErrorCode::Unsupported);
    client.send(&HostFrame::KillExecution(KillExecutionFrame {
        execution_id: id,
        grace_ms: None,
    }));
    let (_, _, code) = client.until_exit(id);
    assert_ne!(code, 0);
}

#[test]
fn a_retry_under_the_same_key_attaches_from_the_first_byte() {
    let (agent, mut client) = ready();
    let request = exec(&["/bin/sh", "-c", "printf replayed"]);
    let (_, id) = started(client.call("same", request.clone()));
    let (first, _, _) = client.until_exit(id);
    let mut retry = connect(&agent, Port::Agent);
    retry.hello().1.unwrap();
    let (fresh, again) = started(retry.call("same", request));
    assert!(fresh, "a remembered answer is answered as it was");
    assert_eq!(again, id);
    let (replayed, _, code) = retry.until_exit(id);
    assert_eq!((replayed, code), (first, 0));
    let conflict = retry.call("same", exec(&["/bin/echo", "other"]));
    assert_eq!(conflict.unwrap_err().code, AgentErrorCode::Conflict);
}

#[test]
fn a_named_execution_runs_once_while_it_runs() {
    let (agent, mut client) = ready();
    let named = request(json!({
        "operation": "execute",
        "payload": {"argv": ["/bin/sleep", "30"], "name": "server"}
    }));
    let (fresh, id) = started(client.call("one", named.clone()));
    assert!(fresh);
    // Whoever asks again gets its ID, and takes its output from nobody.
    let mut other = connect(&agent, Port::Agent);
    other.hello().1.unwrap();
    for key in ["two", "two"] {
        let (fresh, again) = started(other.call(key, named.clone()));
        assert_eq!((fresh, again), (false, id));
    }
    client.send(&HostFrame::KillExecution(KillExecutionFrame {
        execution_id: id,
        grace_ms: None,
    }));
    let (_, _, code) = client.until_exit(id);
    assert_eq!(code, 137);
}

#[test]
fn another_connection_attaches_by_offset() {
    let (agent, mut client) = ready();
    let (_, id) = started(client.call("x", exec(&["/bin/sh", "-c", "printf 0123456789"])));
    let (stdout, _, _) = client.until_exit(id);
    assert_eq!(stdout, b"0123456789");
    drop(client);
    let mut other = connect(&agent, Port::Agent);
    other.hello().1.unwrap();
    let attached = other.call(
        "attach",
        request(json!({
            "operation": "attach",
            "payload": {"kind": "execution", "id": id, "output": [{"stream": "stdout", "offset": 4}]}
        })),
    );
    let Ok(AgentResponse::Attached(attached)) = attached else {
        panic!("not attached: {attached:?}");
    };
    assert_eq!(attached.exit_code, Some(0));
    assert_eq!((attached.output[0].from, attached.output[0].to), (4, 10));
    let (replayed, _, _) = other.until_exit(id);
    assert_eq!(replayed, b"456789");
    let missing = other.call(
        "missing",
        request(json!({"operation": "attach", "payload": {"kind": "execution", "id": 999}})),
    );
    assert_eq!(missing.unwrap_err().code, AgentErrorCode::NotFound);
}

#[test]
fn a_missing_program_is_refused_before_anything_starts() {
    let (_agent, mut client) = ready();
    let missing = client.call("m", exec(&["/nonexistent/program"]));
    assert_eq!(missing.unwrap_err().code, AgentErrorCode::Internal);
    let relative = client.call("r", exec(&["program"]));
    assert_eq!(relative.unwrap_err().code, AgentErrorCode::InvalidRequest);
}

/// A guest short of memory refuses a thread: each such start would else keep its place for good.
#[test]
fn a_start_whose_threads_do_not_start_gives_its_place_back() {
    let (agent, mut client) = ready();
    let named = request(json!({
        "operation": "execute",
        "payload": {"argv": ["/bin/sleep", "30"], "name": "server"}
    }));
    for refused_at in 0..4 {
        *agent.platform().refuse_thread.lock() = Some(refused_at);
        let answer = client.call(&format!("k{refused_at}"), named.clone());
        assert_eq!(answer.unwrap_err().code, AgentErrorCode::Indeterminate);
        assert_eq!(agent.running_executions(), 0, "thread {refused_at}");
    }
    let (fresh, _) = started(client.call("last", named));
    assert!(fresh);
    agent.end_executions();
}

fn kill(execution_id: u64) -> HostFrame {
    HostFrame::KillExecution(KillExecutionFrame {
        execution_id,
        grace_ms: None,
    })
}

/// A client cannot know that a process ended meanwhile: neither its kill nor its input is an error,
/// and the connection goes on.
#[test]
fn a_late_frame_about_a_process_ends_nothing() {
    let (_agent, mut client) = ready();
    let input = |offset| {
        host_envelope::Payload::ExecutionInput(pb::ExecutionInput {
            execution_id: 999,
            data: Bytes::from_static(b"late"),
            eof: false,
            offset,
        })
    };
    client.send(&kill(999));
    client.send_binary(input(0));
    client.send_binary(input(4));
    let Some(Received::Control(GuestFrame::InputRefused(refused))) = client.next() else {
        panic!("not refused");
    };
    assert_eq!((refused.execution_id, refused.ended), (999, Some(true)));
    // It is told once.
    let probe = client.request("probe", request(json!({"operation": "probe"})));
    let Some(Received::Control(GuestFrame::Response(response))) = client.next() else {
        panic!("no answer to the probe");
    };
    assert_eq!(response.request_id, probe);
}

#[test]
fn an_output_goes_as_far_as_its_client_takes_it() {
    let (_agent, mut client) = ready();
    let print = request(json!({
        "operation": "execute",
        "payload": {"argv": ["/bin/sh", "-c", "head -c 300000 /dev/zero"], "output_window": 1000}
    }));
    let (_, id) = started(client.call("print", print));
    // Neither what waits nor its client holds up another request.
    let mut taken = 0;
    while taken < 1000 {
        let Some(Received::Output { data, .. }) = client.next() else {
            panic!("no output");
        };
        taken += data.len();
    }
    assert_eq!(taken, 1000);
    assert!(
        client
            .call("probe", request(json!({"operation": "probe"})))
            .is_ok()
    );
    client.send_binary(host_envelope::Payload::OutputCredit(pb::OutputCredit {
        process: Some(pb::output_credit::Process::ExecutionId(id)),
        stream: pb::OutputStream::Stdout as i32,
        up_to: u64::MAX,
    }));
    let (rest, _, code) = client.until_exit(id);
    assert_eq!((rest.len(), code), (299_000, 0));
}

#[test]
fn the_exit_can_be_waited_for_beside_the_client() {
    let (agent, mut client) = ready();
    let (_, id) = started(client.call("cat", exec(&["/bin/cat"])));
    let mut waiting = connect(&agent, Port::Agent);
    waiting.hello().1.unwrap();
    let attach = request(json!({
        "operation": "attach",
        "payload": {"kind": "execution", "id": id, "exit_only": true}
    }));
    let Ok(AgentResponse::Attached(attached)) = waiting.call("wait", attach) else {
        panic!("not attached");
    };
    assert_eq!((attached.exit_code, attached.input_credit), (None, None));
    client.send_binary(host_envelope::Payload::ExecutionInput(pb::ExecutionInput {
        execution_id: id,
        data: Bytes::from_static(b"mine"),
        eof: true,
        offset: 0,
    }));
    let (stdout, _, code) = client.until_exit(id);
    assert_eq!((stdout.as_slice(), code), (&b"mine"[..], 0));
    let Some(Received::Control(GuestFrame::Exit(exit))) = waiting.next() else {
        panic!("no exit alone");
    };
    assert_eq!(exit.result.execution_id, id);
}

#[test]
fn the_connection_before_hears_that_it_lost_a_process() {
    let (agent, mut client) = ready();
    let (_, id) = started(client.call("cat", exec(&["/bin/cat"])));
    let mut other = connect(&agent, Port::Agent);
    other.hello().1.unwrap();
    let attach = request(json!({
        "operation": "attach", "payload": {"kind": "execution", "id": id}
    }));
    other.call("take", attach).unwrap();
    let Some(Received::Control(GuestFrame::Detached(detached))) = client.next() else {
        panic!("not told");
    };
    assert_eq!(detached.id, id);
    other.send(&kill(id));
    assert_eq!(other.until_exit(id).2, 137);
}
