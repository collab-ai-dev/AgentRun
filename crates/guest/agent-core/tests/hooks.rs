//! Hooks over in-memory connections: the hand-over, sync and async runs, a run past its time,
//! the record in the metrics, the points in `Ready`, and keys kept within one restore.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::Duration;

use agentrun_agent_core::Signal;
use agentrun_agent_state::AgentBounds;
use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::operations::{
    GuestFrame, HookOutcome, HookPoints, MetricsResponse, RunHookResponse,
};
use serde_json::{Value, json};
use support::{Answer, Client, agent};

fn exec_hook(argv: &[&str], mode: &str, on_failure: &str, timeout_ms: u64) -> Value {
    json!({
        "action": {"kind": "exec", "argv": argv},
        "mode": mode,
        "on_failure": on_failure,
        "timeout_ms": timeout_ms,
    })
}

fn ran(answer: &Answer) -> RunHookResponse {
    assert_eq!(answer.operation, "hook_ran");
    serde_json::from_value(answer.payload.clone().unwrap()).unwrap()
}

async fn set(client: &mut Client, key: &str, payload: Value) {
    let id = client.request(key, "set_hooks", Some(payload)).await;
    assert_eq!(client.answer(id).await.operation, "hooks_set");
}

async fn run(client: &mut Client, key: &str, point: &str, wait_ms: u64) -> RunHookResponse {
    let id = client
        .request(
            key,
            "run_hook",
            Some(json!({"point": point, "reason": "checkpoint", "wait_ms": wait_ms})),
        )
        .await;
    ran(&client.answer(id).await)
}

#[tokio::test]
async fn a_sync_exec_hook_runs_as_the_start_runs() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    set(
        &mut client,
        "s1",
        json!({
            "cwd": "/app",
            "env": {"MODE": "prod"},
            "before_checkpoint": exec_hook(&["exit", "0"], "sync", "abort", 5000),
        }),
    )
    .await;
    let answer = run(&mut client, "r1", "before_checkpoint", 5000).await;
    assert_eq!(answer.outcome, HookOutcome::Passed);
    assert_eq!(answer.exit_code, Some(0));
    assert_eq!(answer.stderr_tail, None);
    let spec = record.spawns.lock().last().cloned().unwrap();
    assert_eq!(spec.argv, vec!["exit", "0"]);
    assert_eq!(spec.cwd.as_deref(), Some("/app"));
    assert!(spec.env.contains(&("MODE".to_string(), "prod".to_string())));
    assert!(
        spec.env
            .contains(&("AGENTRUN_HOOK".to_string(), "before_checkpoint".to_string()))
    );
    assert!(
        spec.env
            .contains(&("AGENTRUN_HOOK_REASON".to_string(), "checkpoint".to_string()))
    );

    // The record reaches the metrics; the points reach the next `Ready`.
    let id = client.request("m", "get_metrics", None).await;
    let metrics: MetricsResponse =
        serde_json::from_value(client.answer(id).await.payload.unwrap()).unwrap();
    let hooks = metrics.hooks.unwrap();
    assert_eq!(hooks.len(), 1);
    assert_eq!(hooks[0].outcome, HookOutcome::Passed);
    let mut other = Client::connect(&agent);
    let ready = other.hello().await;
    assert_eq!(
        ready.hooks,
        Some(HookPoints {
            before_checkpoint: Some(true),
            after_restore: Some(false),
        })
    );
}

#[tokio::test]
async fn a_failed_hook_answers_its_code_and_the_end_of_its_stderr() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    set(
        &mut client,
        "s1",
        json!({"env": {}, "before_checkpoint": exec_hook(&["stderr", "boom"], "sync", "abort", 5000)}),
    )
    .await;
    let answer = run(&mut client, "r1", "before_checkpoint", 5000).await;
    assert_eq!(answer.outcome, HookOutcome::Failed);
    assert_eq!(answer.exit_code, Some(3));
    assert_eq!(answer.stderr_tail.as_deref(), Some("boom\n"));
    assert_eq!(
        answer.on_failure,
        Some(agentrun_guest_wire::operations::HookFailure::Abort)
    );
}

#[tokio::test]
async fn a_hook_past_its_time_is_ended_and_times_out() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    set(
        &mut client,
        "s1",
        json!({"env": {}, "before_checkpoint": exec_hook(&["sleep"], "sync", "ignore", 100)}),
    )
    .await;
    // The wait is longer: the hook's own timeout bounds it.
    let answer = run(&mut client, "r1", "before_checkpoint", 60_000).await;
    assert_eq!(answer.outcome, HookOutcome::TimedOut);
    assert!(answer.duration_ms < 5000, "{answer:?}");
    assert!(
        record
            .signals
            .lock()
            .iter()
            .any(|(_, signal)| *signal == Signal::Terminate)
    );
}

#[tokio::test]
async fn a_point_with_no_hook_answers_none() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let answer = run(&mut client, "r1", "after_restore", 1000).await;
    assert_eq!(answer.outcome, HookOutcome::None);
    assert_eq!(answer.mode, None);
    assert!(record.spawns.lock().is_empty());
}

#[tokio::test]
async fn an_async_hook_answers_started_and_records_its_outcome() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    set(
        &mut client,
        "s1",
        json!({"env": {}, "after_restore": exec_hook(&["exit", "0"], "async", "ignore", 5000)}),
    )
    .await;
    let answer = run(&mut client, "r1", "after_restore", 5000).await;
    assert_eq!(answer.outcome, HookOutcome::Started);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let id = client.request("m", "get_metrics", None).await;
        let metrics: MetricsResponse =
            serde_json::from_value(client.answer(id).await.payload.unwrap()).unwrap();
        if metrics.hooks.unwrap()[0].outcome == HookOutcome::Passed {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the async run never ended"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_set_that_breaks_the_rules_is_refused() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            "s1",
            "set_hooks",
            Some(
                json!({"env": {}, "before_checkpoint": exec_hook(&["true"], "async", "ignore", 1000)}),
            ),
        )
        .await;
    assert_eq!(
        client.refusal(id).await.code,
        AgentErrorCode::InvalidRequest
    );
}

#[tokio::test]
async fn a_key_answers_within_its_restore_and_runs_again_after_one() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    set(
        &mut client,
        "s1",
        json!({"env": {}, "before_checkpoint": exec_hook(&["exit", "0"], "sync", "ignore", 5000)}),
    )
    .await;
    run(
        &mut client,
        "op:before_checkpoint",
        "before_checkpoint",
        5000,
    )
    .await;
    run(
        &mut client,
        "op:before_checkpoint",
        "before_checkpoint",
        5000,
    )
    .await;
    assert_eq!(record.spawns.lock().len(), 1);

    let mut restored = Client::connect(&agent);
    let (_, ready) = restored
        .seeded_hello("0123456789abcdef0123456789abcdef", 1)
        .await;
    assert!(matches!(ready, Some(GuestFrame::Ready(_))));
    run(
        &mut restored,
        "op:before_checkpoint",
        "before_checkpoint",
        5000,
    )
    .await;
    assert_eq!(record.spawns.lock().len(), 2);

    // A hello retried in the same restore keeps the keys.
    let mut again = Client::connect(&agent);
    again
        .seeded_hello("0123456789abcdef0123456789abcdef", 2)
        .await;
    run(
        &mut again,
        "op:before_checkpoint",
        "before_checkpoint",
        5000,
    )
    .await;
    assert_eq!(record.spawns.lock().len(), 2);
}

#[tokio::test]
async fn hooks_a_platform_hands_over_run_as_the_nodes_would() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let preloaded = serde_json::from_value(json!({
        "env": {},
        "after_restore": exec_hook(&["exit", "0"], "sync", "ignore", 5000),
    }))
    .unwrap();
    agent.set_hooks(preloaded).unwrap();
    let mut client = Client::connect(&agent);
    client.hello().await;
    let answer = run(&mut client, "r1", "after_restore", 5000).await;
    assert_eq!(answer.outcome, HookOutcome::Passed);
    assert_eq!(record.spawns.lock().last().unwrap().argv, vec!["exit", "0"]);

    // A set that breaks the points' rules is refused and the hooks held stay.
    let broken = serde_json::from_value(json!({
        "env": {},
        "after_restore": exec_hook(&["exit", "0"], "sync", "ignore", 120_000),
    }))
    .unwrap();
    assert!(agent.set_hooks(broken).is_err());
    let answer = run(&mut client, "r2", "after_restore", 5000).await;
    assert_eq!(answer.outcome, HookOutcome::Passed);
}

/// Waits until the metrics' only hook run has `outcome`.
async fn until_recorded(client: &mut Client, outcome: HookOutcome) {
    let deadline = tokio::time::Instant::now() + support::WAIT;
    loop {
        let id = client.request("m", "get_metrics", None).await;
        let metrics: MetricsResponse =
            serde_json::from_value(client.answer(id).await.payload.unwrap()).unwrap();
        let hooks = metrics.hooks.unwrap_or_default();
        if hooks.iter().any(|run| run.outcome == outcome) {
            return;
        }
        assert!(tokio::time::Instant::now() < deadline, "{hooks:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn one_hook_runs_at_a_time_and_waits_for_its_turn_within_its_wait() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    set(
        &mut client,
        "s1",
        json!({
            "env": {},
            "before_checkpoint": exec_hook(&["exit", "0"], "sync", "ignore", 5000),
            "after_restore": exec_hook(&["last", "700"], "async", "ignore", 5000),
        }),
    )
    .await;
    let opens = run(&mut client, "r1", "after_restore", 5000).await;
    assert_eq!(opens.outcome, HookOutcome::Started);
    // Its turn does not come in this wait: the hook does not run at all.
    let late = run(&mut client, "r2", "before_checkpoint", 50).await;
    assert_eq!(late.outcome, HookOutcome::TimedOut);
    assert_eq!(late.stderr_tail.as_deref(), Some("another hook still runs"));
    assert_eq!(record.spawns.lock().len(), 1);
    // It comes in this one, once the first is over.
    let closes = run(&mut client, "r3", "before_checkpoint", 30_000).await;
    assert_eq!(closes.outcome, HookOutcome::Passed);
    assert_eq!(record.spawns.lock().len(), 2);
    until_recorded(&mut client, HookOutcome::Passed).await;
}

#[tokio::test]
async fn the_same_run_asked_again_with_another_wait_is_the_same_run() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    set(
        &mut client,
        "s1",
        json!({"env": {}, "before_checkpoint": exec_hook(&["exit", "0"], "sync", "ignore", 5000)}),
    )
    .await;
    for wait_ms in [5000, 60_000] {
        let answer = run(&mut client, "op", "before_checkpoint", wait_ms).await;
        assert_eq!(answer.outcome, HookOutcome::Passed);
    }
    assert_eq!(record.spawns.lock().len(), 1);
}

#[tokio::test]
async fn a_run_that_the_capture_cut_through_runs_again_in_the_restored_guest() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    set(
        &mut client,
        "s1",
        json!({"env": {}, "before_checkpoint": exec_hook(&["last", "300"], "sync", "ignore", 5000)}),
    )
    .await;
    let body = json!({"point": "before_checkpoint", "reason": "checkpoint", "wait_ms": 5000});
    client.request("op", "run_hook", Some(body)).await;
    while record.spawns.lock().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let mut restored = Client::connect(&agent);
    restored
        .seeded_hello("0123456789abcdef0123456789abcdef", 1)
        .await;
    let answer = run(&mut restored, "op", "before_checkpoint", 5000).await;
    assert_eq!(answer.outcome, HookOutcome::Passed);
    assert_eq!(record.spawns.lock().len(), 2);
}

#[tokio::test]
async fn a_hook_past_its_time_leaves_nothing_of_its_group() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    set(
        &mut client,
        "s1",
        json!({"env": {}, "before_checkpoint": exec_hook(&["sleep"], "sync", "ignore", 100)}),
    )
    .await;
    // The leader ends at the first signal; what it started may not.
    let answer = run(&mut client, "r1", "before_checkpoint", 5000).await;
    assert_eq!(answer.outcome, HookOutcome::TimedOut);
    let signals: Vec<Signal> = record
        .signals
        .lock()
        .iter()
        .map(|(_, sent)| *sent)
        .collect();
    assert_eq!(signals, [Signal::Terminate, Signal::Kill]);
    assert_eq!(
        record.after_reap.load(std::sync::atomic::Ordering::Acquire),
        0
    );

    // One that ended in its time may have started a service on purpose.
    record.signals.lock().clear();
    let quick =
        json!({"env": {}, "before_checkpoint": exec_hook(&["exit", "0"], "sync", "ignore", 5000)});
    set(&mut client, "s2", quick).await;
    let answer = run(&mut client, "r2", "before_checkpoint", 5000).await;
    assert_eq!(answer.outcome, HookOutcome::Passed);
    assert!(record.signals.lock().is_empty());
}

#[tokio::test]
async fn a_hook_born_after_its_time_is_ended() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    set(
        &mut client,
        "s1",
        json!({"env": {}, "before_checkpoint": exec_hook(&["gated", "sleep"], "sync", "ignore", 100)}),
    )
    .await;
    let answer = run(&mut client, "r1", "before_checkpoint", 5000).await;
    assert_eq!(answer.outcome, HookOutcome::TimedOut);
    assert!(answer.stderr_tail.unwrap().contains("did not start"));
    agent.platform().gate.notify_one();
    let ended = async {
        while record.reaped.lock().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(support::WAIT, ended).await.unwrap();
    assert_eq!(record.signals.lock()[0].1, Signal::Kill);
}

#[tokio::test]
async fn a_hook_that_left_a_program_on_its_stderr_still_says_what_broke() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    set(
        &mut client,
        "s1",
        json!({"env": {}, "before_checkpoint": exec_hook(&["broken", "60000", "no", "disk"], "sync", "abort", 5000)}),
    )
    .await;
    let answer = run(&mut client, "r1", "before_checkpoint", 60_000).await;
    assert_eq!(answer.exit_code, Some(3));
    assert_eq!(answer.stderr_tail.as_deref(), Some("no disk"));
    assert!(answer.duration_ms < 30_000, "{answer:?}");
}

#[tokio::test]
async fn an_http_hook_that_fails_says_why() {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    set(
        &mut client,
        "s1",
        json!({"env": {}, "after_restore": {
            "action": {"kind": "http", "port": port, "path": "/open"},
            "mode": "sync", "on_failure": "ignore", "timeout_ms": 500,
        }}),
    )
    .await;
    let server = tokio::spawn(async move {
        let mut requests = Vec::new();
        for answer in [
            "SSH-2.0-x\r\n",
            "HTTP/1.1 503 Busy\r\n\r\n",
            "HTTP/1.1 302 Found\r\n\r\n",
            "",
        ] {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut head = vec![0u8; 512];
            let read = stream.read(&mut head).await.unwrap();
            requests.push(String::from_utf8_lossy(&head[..read]).into_owned());
            stream.write_all(answer.as_bytes()).await.unwrap();
            if answer.is_empty() {
                // It takes the request and never answers.
                let _ = stream.read(&mut head).await;
            }
        }
        requests
    });
    let odd = run(&mut client, "odd", "after_restore", 5000).await;
    assert_eq!((odd.outcome, odd.http_status), (HookOutcome::Failed, None));
    assert!(odd.stderr_tail.unwrap().contains("no HTTP status line"));
    for status in [503, 302] {
        let answer = run(&mut client, &format!("s{status}"), "after_restore", 5000).await;
        assert_eq!(answer.outcome, HookOutcome::Failed);
        assert_eq!(answer.http_status, Some(status));
    }
    let silent = run(&mut client, "silent", "after_restore", 5000).await;
    assert_eq!(silent.outcome, HookOutcome::TimedOut);
    assert!(silent.stderr_tail.unwrap().contains("no answer within"));
    let requests = server.await.unwrap();
    assert_eq!(requests.len(), 4, "no redirect is followed");
    assert!(requests[0].starts_with("POST /open HTTP/1.1\r\n"));
    assert!(requests[0].contains("AgentRun-Hook: after_restore\r\n"));
    // Nothing listens there any more.
    let gone = run(&mut client, "gone", "after_restore", 5000).await;
    assert_eq!(gone.outcome, HookOutcome::Failed);
    assert!(gone.stderr_tail.unwrap().contains("refused"));
}

#[tokio::test]
async fn a_guest_whose_jobs_are_all_taken_still_runs_its_hook() {
    let bounds = AgentBounds {
        jobs: 1,
        ..AgentBounds::DEFAULT
    };
    let (agent, record) = agent(bounds);
    let mut client = Client::connect(&agent);
    client.hello().await;
    set(
        &mut client,
        "s1",
        json!({"env": {}, "before_checkpoint": exec_hook(&["exit", "0"], "sync", "ignore", 5000)}),
    )
    .await;
    // The only job waits for the start of its process.
    let taken = json!({"argv": ["gated", "echo"]});
    client.request("e1", "execute", Some(taken)).await;
    while record.spawns.lock().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let id = client
        .request("e2", "execute", Some(json!({"argv": ["echo"]})))
        .await;
    assert_eq!(
        client.refusal(id).await.code,
        AgentErrorCode::ResourceExhausted
    );
    let answer = run(&mut client, "r1", "before_checkpoint", 5000).await;
    assert_eq!(answer.outcome, HookOutcome::Passed);
    agent.platform().gate.notify_one();
}
