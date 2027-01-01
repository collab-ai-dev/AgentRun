//! The handshake, the restore seed, framing refusals, keepalive and admission, over in-memory
//! connections.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_agent_state::AgentBounds;
use agentrun_guest_wire::operations::{
    AgentRequest, GuestFrame, HostFrame, IdleReclaim, RequestFrame, RestoreSeed, RootfsTransport,
};
use agentrun_guest_wire::{AgentErrorCode, GuestWireVersion, Hello, IdempotencyKey, Keepalive};
use serde_json::json;
use support::{Client, Event, agent};

const MACHINE: &str = "4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978";

#[tokio::test]
async fn a_hello_is_answered_with_hello_ack_and_ready() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    let (ack, ready) = client
        .hello_with(Hello {
            wire: GuestWireVersion { major: 1, minor: 2 },
            restore: None,
            reclaim_min_age_ms: None,
            trim_free_lists_secs: None,
            idle_reclaim: None,
        })
        .await;
    assert_eq!(ack.wire, GuestWireVersion::CURRENT);
    assert_eq!(ack.agent, "agentrun-agent test");
    let Some(GuestFrame::Ready(ready)) = ready else {
        panic!("no ready: {ready:?}");
    };
    assert_eq!(ready.boot.agent_start_uptime_us, 1000);
    assert_eq!(ready.rootfs.transport, RootfsTransport::Block);
    assert_eq!(ready.vm_generation_device, Some(true));
    assert_eq!(ready.restored, None);
    let exchange = ready.exchange.unwrap();
    assert_eq!(exchange.accepted_uptime_us, Some(42));
    assert!(exchange.hello_us <= exchange.ready_us);
}

#[tokio::test]
async fn a_host_of_another_major_hears_unsupported_and_the_agent_closes() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    let (ack, then) = client
        .hello_with(Hello {
            wire: GuestWireVersion { major: 2, minor: 0 },
            restore: None,
            reclaim_min_age_ms: None,
            trim_free_lists_secs: None,
            idle_reclaim: None,
        })
        .await;
    assert_eq!(ack.wire, GuestWireVersion::CURRENT);
    let Some(GuestFrame::Error(error)) = then else {
        panic!("no error: {then:?}");
    };
    assert_eq!(error.request_id, None);
    assert_eq!(error.error.code, AgentErrorCode::Unsupported);
    assert_eq!(client.next().await, None);
}

#[tokio::test]
async fn a_request_before_hello_answers_conflict() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    let id = client.request("k", "probe", None).await;
    let error = client.refusal(id).await;
    assert_eq!(error.code, AgentErrorCode::Conflict);
    // The connection stays: a hello then a probe work.
    client.hello().await;
    let id = client.request("k2", "probe", None).await;
    assert_eq!(client.answer(id).await.operation, "alive");
}

#[tokio::test]
async fn a_second_hello_answers_conflict() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    client
        .send(&HostFrame::Hello(Hello {
            wire: GuestWireVersion::CURRENT,
            restore: None,
            reclaim_min_age_ms: None,
            trim_free_lists_secs: None,
            idle_reclaim: None,
        }))
        .await;
    match client.next().await {
        Some(Event::Control(GuestFrame::Error(error))) => {
            assert_eq!(error.error.code, AgentErrorCode::Conflict)
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_restore_seed_is_taken_before_ready_and_named_by_it() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    let (_, ready) = client
        .seeded_hello(MACHINE, 1_767_225_600_000_000_000)
        .await;
    let Some(GuestFrame::Ready(ready)) = ready else {
        panic!("no ready: {ready:?}");
    };
    assert_eq!(ready.restored.as_deref(), Some(MACHINE));
    {
        let seeds = record.seeds.lock();
        assert_eq!(seeds.len(), 1);
        assert_eq!(seeds[0].write_machine_id.as_deref(), Some(MACHINE));
        assert_eq!(
            seeds[0].set_clock_unix_nanos,
            Some(1_767_225_600_000_000_000)
        );
    }
    // A hello retried on a fresh connection carries the same seed: the machine ID is written
    // once for each seed, and the clock is not set back.
    let mut retry = Client::connect(&agent);
    let (_, ready) = retry.seeded_hello(MACHINE, 1_767_225_600_000_000_000).await;
    assert!(matches!(ready, Some(GuestFrame::Ready(_))));
    let seeds = record.seeds.lock();
    assert_eq!(seeds.len(), 2);
    assert_eq!(seeds[1].write_machine_id, None);
    assert_eq!(seeds[1].set_clock_unix_nanos, None);
}

/// Waits until the agent ends the connection of `client`, whatever it says before.
async fn ends(client: &mut Client) {
    let ended = async { while client.next().await.is_some() {} };
    let ended = tokio::time::timeout(support::WAIT, ended).await;
    ended.expect("the connection of an earlier run stays open");
}

/// A guest whose agent is a service is bound to its new run on another port. Its captured run's
/// connections have nobody at their other end, and a copy must not answer for what its original
/// was asked.
#[tokio::test]
async fn a_run_bound_on_another_port_is_named_and_ends_the_captured_one() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let run = |key: &'static str| {
        let agent = agent.clone();
        async move {
            let mut client = Client::connect(&agent);
            let ready = client.hello().await;
            let payload = json!({"argv": ["echo", "once"]});
            client.request(key, "execute", Some(payload)).await;
            client.next().await.unwrap();
            (client, ready.restored)
        }
    };
    let (mut captured, restored) = run("asked").await;
    assert_eq!(restored, None);
    let started = || record.spawns.lock().len();
    assert_eq!(started(), 1);

    // The same sandbox again: it remembers what it was asked.
    *agent.platform().bound_restore.lock() = Some("first".into());
    agent.bound_to_new_run(false);
    ends(&mut captured).await;
    let (mut resumed, restored) = run("asked").await;
    assert_eq!(restored.as_deref(), Some("first"));
    assert_eq!(started(), 1, "the answer is remembered");

    // A copy: its own requests start from nothing.
    *agent.platform().bound_restore.lock() = Some("second".into());
    agent.bound_to_new_run(true);
    ends(&mut resumed).await;
    let (_copy, restored) = run("asked").await;
    assert_eq!(restored.as_deref(), Some("second"));
    assert_eq!(started(), 2);
}

#[tokio::test]
async fn a_guest_that_cannot_take_its_seed_answers_an_error_in_place_of_ready() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    agent.platform().fail_seed.store(true, Ordering::Release);
    let mut client = Client::connect(&agent);
    let (_, then) = client.seeded_hello(MACHINE, 1).await;
    let Some(GuestFrame::Error(error)) = then else {
        panic!("no error: {then:?}");
    };
    assert_eq!(error.error.code, AgentErrorCode::Internal);
    assert_eq!(client.next().await, None);
    assert!(record.seeds.lock().is_empty());
    // A malformed machine ID is refused the same way.
    agent.platform().fail_seed.store(false, Ordering::Release);
    let mut client = Client::connect(&agent);
    let (_, then) = client.seeded_hello("not-a-machine-id", 1).await;
    assert!(matches!(then, Some(GuestFrame::Error(_))));
}

/// A boot and a take of stock carry no seed, and are told what a restore is told. Every other
/// connection says a hello that names neither setting, and changes nothing.
#[tokio::test]
async fn what_a_hello_says_of_a_resting_guest_is_taken_with_a_seed_and_without() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let ask = IdleReclaim {
        after_secs: 60,
        ..IdleReclaim::OFF
    };
    let seed = RestoreSeed {
        machine_id: MACHINE.to_owned(),
        wall_clock_unix_nanos: 1,
    };
    for (hello, taken) in [
        (
            Hello::restore(seed, None).resting(Some(10), Some(IdleReclaim::OFF)),
            vec!["lists 10", "caches 0"],
        ),
        (Hello::fresh().resting(None, Some(ask)), vec!["caches 60"]),
        (Hello::fresh().resting(Some(0), None), vec!["lists 0"]),
        (Hello::fresh(), vec![]),
    ] {
        let (_, ready) = Client::connect(&agent).hello_with(hello).await;
        assert!(matches!(ready, Some(GuestFrame::Ready(_))), "{ready:?}");
        assert_eq!(std::mem::take(&mut *record.resting.lock()), taken);
    }
    assert_eq!(record.seeds.lock().len(), 1);
}

#[tokio::test]
async fn what_a_guest_cannot_do_at_rest_is_an_answer_and_never_is_no_ask() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    agent.platform().rests.store(false, Ordering::Release);
    let ask = IdleReclaim {
        after_secs: 60,
        ..IdleReclaim::OFF
    };
    let mut client = Client::connect(&agent);
    let (ack, then) = client
        .hello_with(Hello::fresh().resting(None, Some(ask)))
        .await;
    assert_eq!(ack.wire, GuestWireVersion::CURRENT);
    let Some(GuestFrame::Error(error)) = then else {
        panic!("no error: {then:?}");
    };
    assert_eq!(error.error.code, AgentErrorCode::Unsupported);
    assert_eq!(client.next().await, None);
    let (_, ready) = Client::connect(&agent)
        .hello_with(Hello::fresh().resting(None, Some(IdleReclaim::OFF)))
        .await;
    assert!(matches!(ready, Some(GuestFrame::Ready(_))), "{ready:?}");
}

#[tokio::test]
async fn a_zero_length_frame_is_refused_and_the_connection_closes() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    client.send_raw(&[0, 0, 0, 0]).await;
    match client.next().await {
        Some(Event::Control(GuestFrame::Error(error))) => {
            assert_eq!(error.error.code, AgentErrorCode::InvalidRequest)
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(client.next().await, None);
}

#[tokio::test]
async fn a_frame_over_1_mib_is_refused_before_it_is_read() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.send_raw(&[0x00, 0x10, 0x00, 0x01]).await;
    assert!(matches!(
        client.next().await,
        Some(Event::Control(GuestFrame::Error(_)))
    ));
    assert_eq!(client.next().await, None);
}

#[tokio::test]
async fn an_unknown_field_or_op_is_a_malformed_frame() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    // {"op":"reboot"} in a control envelope.
    let json = br#"{"op":"reboot"}"#;
    let mut frame = vec![0, 0, 0, (json.len() + 2) as u8, 0x0a, json.len() as u8];
    frame.extend_from_slice(json);
    client.send_raw(&frame).await;
    assert!(matches!(
        client.next().await,
        Some(Event::Control(GuestFrame::Error(_)))
    ));
    assert_eq!(client.next().await, None);
}

#[tokio::test]
async fn an_unknown_operation_is_refused_and_the_connection_stays() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client.request("k", "reboot", None).await;
    assert_eq!(
        client.refusal(id).await.code,
        AgentErrorCode::InvalidRequest
    );
    let id = client.request("k", "probe", Some(json!({}))).await;
    assert_eq!(
        client.refusal(id).await.code,
        AgentErrorCode::InvalidRequest
    );
    let id = client
        .request("k", "watch_files", Some(json!({"path": "/"})))
        .await;
    assert_eq!(client.refusal(id).await.code, AgentErrorCode::Unsupported);
    let id = client.request("k", "probe", None).await;
    assert_eq!(client.answer(id).await.operation, "alive");
    let id = client.request("k", "get_metrics", None).await;
    assert_eq!(client.answer(id).await.operation, "metrics");
}

#[tokio::test]
async fn keepalives_follow_silence_after_the_handshake_only() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    agent.set_keepalive_after(Duration::from_millis(50));
    let mut client = Client::connect(&agent);
    assert!(client.quiet_for(Duration::from_millis(200)).await);
    client.hello().await;
    match client.next().await {
        Some(Event::Control(GuestFrame::Keepalive(Keepalive {}))) => {}
        other => panic!("{other:?}"),
    }
    // The host's keepalive needs no answer.
    client.send(&HostFrame::Keepalive(Keepalive {})).await;
    let id = client.request("k", "probe", None).await;
    let mut others = Vec::new();
    assert!(client.outcome(id, &mut others).await.is_ok());
    assert!(
        others
            .iter()
            .all(|event| matches!(event, Event::Control(GuestFrame::Keepalive(_))))
    );
}

#[tokio::test]
async fn lifecycle_and_recovery_requests_run_on_a_thread_of_their_own_and_are_never_remembered() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let payload = json!({"generation": 1});
    let id = client
        .request("q", "quiesce_guest", Some(payload.clone()))
        .await;
    assert_eq!(client.answer(id).await.operation, "guest_quiesced");
    let id = client.request("q", "quiesce_guest", Some(payload)).await;
    assert_eq!(client.answer(id).await.operation, "guest_quiesced");
    let id = client
        .request("t", "thaw_guest", Some(json!({"generation": 1})))
        .await;
    assert_eq!(client.answer(id).await.operation, "guest_thawed");
    let calls = record.blocking.lock();
    assert_eq!(calls.len(), 3);
    assert!(
        calls
            .iter()
            .all(|(_, thread)| thread == "agentrun-lifecycle")
    );
}

#[tokio::test]
async fn a_request_past_its_class_jobs_is_refused_at_once_and_retryable() {
    let bounds = AgentBounds {
        jobs: 1,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let mut client = Client::connect(&agent);
    client.hello().await;
    // `get_application` waits on the gate, holding the one job.
    let held = client.request("a", "get_application", None).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let refused = client.request("b", "probe", None).await;
    let error = client.refusal(refused).await;
    assert_eq!(error.code, AgentErrorCode::ResourceExhausted);
    assert!(error.retryable);
    agent.platform().gate.notify_one();
    assert_eq!(client.answer(held).await.operation, "application");
    let id = client.request("c", "probe", None).await;
    assert_eq!(client.answer(id).await.operation, "alive");
}

#[tokio::test]
async fn a_write_back_has_places_of_its_own_beside_ordinary_and_lifecycle_work() {
    let bounds = AgentBounds {
        jobs: 1,
        write_back_jobs: 2,
        ..AgentBounds::DEFAULT
    };
    let (agent, record) = agent(bounds);
    let mut client = Client::connect(&agent);
    client.hello().await;
    // Every ordinary place is taken, and a write-back still runs, on a thread of its own.
    let held = client.request("a", "get_application", None).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let disk = json!({"name": "work"});
    let id = client
        .request("w1", "write_back_block", Some(disk.clone()))
        .await;
    assert_eq!(client.answer(id).await.operation, "block_written_back");
    // A key answers nothing twice: the same key writes back again.
    let id = client
        .request("w1", "write_back_block", Some(disk.clone()))
        .await;
    assert_eq!(client.answer(id).await.operation, "block_written_back");
    assert_eq!(
        *record.blocking.lock(),
        [
            (
                "write_back_block".to_owned(),
                "agentrun-lifecycle".to_owned()
            ),
            (
                "write_back_block".to_owned(),
                "agentrun-lifecycle".to_owned()
            ),
        ]
    );
    // Two write-backs hang in a slow disk: a third is refused at once, and a pause of the
    // guest still gets its place.
    *agent.platform().write_backs_hang.lock() = true;
    let first = client
        .request("w2", "write_back_block", Some(disk.clone()))
        .await;
    let second = client
        .request("w3", "write_back_block", Some(disk.clone()))
        .await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let third = client.request("w4", "write_back_block", Some(disk)).await;
    let error = client.refusal(third).await;
    assert_eq!(error.code, AgentErrorCode::ResourceExhausted);
    assert!(error.retryable);
    for key in ["q1", "q2"] {
        let id = client
            .request(key, "quiesce_guest", Some(json!({"generation": 1})))
            .await;
        assert_eq!(client.answer(id).await.operation, "guest_quiesced");
    }
    *agent.platform().write_backs_hang.lock() = false;
    agent.platform().write_backs_go.notify_all();
    let mut answered = Vec::new();
    for _ in 0..2 {
        match client.next().await {
            Some(Event::Control(GuestFrame::Response(answer))) => answered.push(answer.request_id),
            other => panic!("{other:?}"),
        }
    }
    answered.sort_unstable();
    let mut expected = vec![first, second];
    expected.sort_unstable();
    assert_eq!(answered, expected);
    agent.platform().gate.notify_one();
    assert_eq!(client.answer(held).await.operation, "application");
}

#[tokio::test]
async fn requests_in_flight_on_a_connection_are_bounded() {
    let bounds = AgentBounds {
        in_flight_per_connection: 1,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let held = client.request("a", "get_application", None).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let refused = client.request("b", "probe", None).await;
    assert_eq!(
        client.refusal(refused).await.code,
        AgentErrorCode::ResourceExhausted
    );
    // Another connection has its own slots.
    let mut other = Client::connect(&agent);
    other.hello().await;
    let id = other.request("c", "probe", None).await;
    assert_eq!(other.answer(id).await.operation, "alive");
    agent.platform().gate.notify_one();
    client.answer(held).await;
}

#[tokio::test]
async fn a_request_id_in_flight_twice_answers_conflict() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client.request("a", "get_application", None).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    client
        .send(&HostFrame::Request(RequestFrame {
            request_id: id,
            idempotency_key: IdempotencyKey::try_from("b".to_string()).unwrap(),
            request: AgentRequest::Probe,
        }))
        .await;
    match client.next().await {
        Some(Event::Control(GuestFrame::Error(error))) => {
            assert_eq!(error.request_id, Some(id));
            assert_eq!(error.error.code, AgentErrorCode::Conflict);
        }
        other => panic!("{other:?}"),
    }
    agent.platform().gate.notify_one();
    client.answer(id).await;
}

#[tokio::test]
async fn connections_past_the_bound_take_only_lifecycle_and_control_work() {
    let bounds = AgentBounds {
        connections: 1,
        recovery_connections: 1,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let mut first = Client::connect(&agent);
    first.hello().await;
    let mut recovery = Client::connect(&agent);
    recovery.hello().await;
    assert!(agent.admit_connection().is_none());
    let id = recovery.request("p", "probe", None).await;
    assert_eq!(
        recovery.refusal(id).await.code,
        AgentErrorCode::ResourceExhausted
    );
    let id = recovery
        .request("t", "thaw_guest", Some(json!({"generation": 1})))
        .await;
    assert_eq!(recovery.answer(id).await.operation, "guest_thawed");
    let id = recovery
        .request("c", "close_session", Some(json!({"session_id": 9})))
        .await;
    assert_eq!(recovery.refusal(id).await.code, AgentErrorCode::NotFound);
}

#[tokio::test]
async fn a_connection_of_the_reserve_takes_ordinary_work_once_there_is_room() {
    let bounds = AgentBounds {
        connections: 1,
        recovery_connections: 1,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let mut first = Client::connect(&agent);
    first.hello().await;
    let mut second = Client::connect(&agent);
    second.hello().await;
    drop(first);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let id = second.request("p", "probe", None).await;
    assert_eq!(second.answer(id).await.operation, "alive");
    // It left its place in the reserve, which another takes.
    let mut third = Client::connect(&agent);
    third.hello().await;
    let id = third.request("p", "probe", None).await;
    assert_eq!(
        third.refusal(id).await.code,
        AgentErrorCode::ResourceExhausted
    );
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_says_no_hello_is_left_and_one_that_did_is_not() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut silent = Client::connect(&agent);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let began = tokio::time::Instant::now();
    assert_eq!(silent.next().await, None);
    assert_eq!(began.elapsed(), Duration::from_secs(10));
    tokio::time::sleep(Duration::from_secs(30)).await;
    let id = client.request("p", "probe", None).await;
    let mut keepalives = Vec::new();
    let answer = client.outcome(id, &mut keepalives).await.unwrap();
    assert_eq!(answer.operation, "alive");
}

/// A request that waits for another of its key holds no place that new work could take.
#[tokio::test]
async fn a_request_that_waits_for_its_key_holds_no_job() {
    let bounds = AgentBounds {
        jobs: 2,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let start = Some(serde_json::json!({"argv": ["gated", "exit", "0"]}));
    let a = client.request("k", "execute", start.clone()).await;
    let b = client.request("k", "execute", start).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let id = client.request("p", "probe", None).await;
    assert_eq!(client.answer(id).await.operation, "alive");
    agent.platform().gate.notify_one();
    let mut others = Vec::new();
    client.outcome(a, &mut others).await.unwrap();
    client.outcome(b, &mut others).await.unwrap();
}

/// Clients that take every place of theirs leave the node's own port as it is.
#[tokio::test]
async fn the_node_s_places_are_no_client_s() {
    let bounds = AgentBounds {
        connections: 1,
        recovery_connections: 1,
        node_connections: 1,
        node_recovery_connections: 1,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let _clients = (agent.admit_connection(), agent.admit_connection());
    assert!(agent.admit_connection().is_none());
    let slot = agent.admit_node_connection().unwrap();
    assert!(!slot.recovery_only());
    let mut node = Client::served(&agent, slot);
    node.hello().await;
    let id = node.request("p", "probe", None).await;
    assert_eq!(node.answer(id).await.operation, "alive");
    let id = node
        .request("t", "thaw_guest", Some(json!({"generation": 1})))
        .await;
    assert_eq!(node.answer(id).await.operation, "guest_thawed");
    assert!(agent.admit_node_connection().unwrap().recovery_only());
}
