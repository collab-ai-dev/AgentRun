//! The handshake on each port, the bootstrap and the resume.

#![allow(clippy::unwrap_used, clippy::expect_used)]
// The stand-in platform runs Unix processes.
#![cfg(unix)]

mod support;

use agentrun_guest_wire::operations::{
    AgentResponse, GuestFrame, Hello, HostFrame, IdleReclaim, RestoreSeed, RootfsTransport,
};
use agentrun_guest_wire::{AgentErrorCode, GuestWireVersion};
use agentrun_windows_agent::Port;
use serde_json::json;
use support::{Received, agent, bootstrap, connect, ready, request};

fn resume(sandbox: &str, generation: u64, restore: &str) -> agentrun_guest_wire::AgentRequest {
    request(json!({
        "operation": "service_resume",
        "payload": {
            "instance_id": "vm-2",
            "sandbox_id": sandbox,
            "tenancy": 0,
            "generation": generation,
            "restore_id": restore,
            "wall_clock_unix_nanos": 1_800_000_000_000_000_000u64,
            "network": {
                "mtu": 9000,
                "gateway_mac": "02:00:00:00:00:01",
                "ipv4": {"address": "10.0.0.9", "prefix_len": 24, "gateway": "10.0.0.1"}
            },
            "entropy": "aGVsbG8="
        }
    }))
}

#[test]
fn the_agent_port_answers_an_error_in_place_of_ready_until_bound() {
    let agent = agent();
    let mut early = connect(&agent, Port::Agent);
    let (_, answer) = early.hello();
    let error = answer.unwrap_err();
    assert_eq!(error.code, AgentErrorCode::Conflict);
    assert!(error.retryable);
    assert!(early.closed());

    let mut management = connect(&agent, Port::Management);
    let (ack, ready) = management.hello();
    assert!(ack.agent.starts_with("agentrun-agent-windows"));
    let ready = ready.unwrap();
    assert_eq!(ready.rootfs.transport, RootfsTransport::WholeDisk);
    assert_eq!(ready.rootfs.filesystem, "NTFS");
    assert_eq!(ready.vm_generation_device, Some(true));
    assert!(ready.exchange.is_some());

    bootstrap(&agent);
    let mut work = connect(&agent, Port::Agent);
    assert!(work.hello().1.is_ok());
    assert_eq!(
        work.call("probe", request(json!({"operation": "probe"}))),
        Ok(AgentResponse::Alive)
    );
}

#[test]
fn a_request_before_hello_and_another_major_are_refused() {
    let (agent, _client) = ready();
    let mut client = connect(&agent, Port::Agent);
    let id = client.request("k", request(json!({"operation": "probe"})));
    assert_eq!(
        client.answer(id).unwrap_err().code,
        AgentErrorCode::Conflict
    );
    let mut other = connect(&agent, Port::Agent);
    other.send(&HostFrame::Hello(Hello {
        wire: GuestWireVersion { major: 2, minor: 0 },
        restore: None,
        reclaim_min_age_ms: None,
        trim_free_lists_secs: None,
        idle_reclaim: None,
    }));
    assert!(matches!(
        other.next(),
        Some(Received::Control(GuestFrame::HelloAck(_)))
    ));
    let Some(Received::Control(GuestFrame::Error(error))) = other.next() else {
        panic!("no refusal");
    };
    assert_eq!(error.error.code, AgentErrorCode::Unsupported);
    assert!(other.closed());
}

#[test]
fn a_resting_guest_is_refused_what_it_is_asked_and_starts_where_nothing_is_asked() {
    let (agent, _client) = ready();
    let ask = IdleReclaim {
        after_secs: 60,
        ..IdleReclaim::OFF
    };
    let mut other = connect(&agent, Port::Agent);
    other.send(&HostFrame::Hello(Hello::fresh().resting(None, Some(ask))));
    assert!(matches!(
        other.next(),
        Some(Received::Control(GuestFrame::HelloAck(_)))
    ));
    let Some(Received::Control(GuestFrame::Error(error))) = other.next() else {
        panic!("no refusal");
    };
    assert_eq!(error.error.code, AgentErrorCode::Unsupported);
    assert!(other.closed());
    // The node's word to every guest, and an ask for nothing.
    for hello in [
        Hello::fresh().resting(Some(10), None),
        Hello::fresh().resting(None, Some(IdleReclaim::OFF)),
    ] {
        let mut client = connect(&agent, Port::Agent);
        let (_, ready) = client.hello_with(hello);
        ready.unwrap();
    }
}

#[test]
fn a_restore_seed_is_named_back() {
    let (agent, _client) = ready();
    let mut client = connect(&agent, Port::Agent);
    let (_, ready) = client.hello_with(Hello::restore(
        RestoreSeed {
            machine_id: "0123456789abcdef0123456789abcdef".to_string(),
            wall_clock_unix_nanos: 5,
        },
        None,
    ));
    assert_eq!(
        ready.unwrap().restored.as_deref(),
        Some("0123456789abcdef0123456789abcdef")
    );
}

#[test]
fn a_bootstrap_sets_the_clock_before_the_network_and_repeats() {
    let agent = agent();
    bootstrap(&agent);
    assert_eq!(
        agent.platform().steps(),
        ["clock 1700000000000000000", "network mtu 1500"]
    );
    // A retry of the same binding answers the same and changes nothing.
    bootstrap(&agent);
    assert_eq!(agent.platform().steps().len(), 2);
    let mut management = connect(&agent, Port::Management);
    management.hello().1.unwrap();
    let other = management.call(
        "other",
        request(json!({
            "operation": "service_bootstrap",
            "payload": {"instance_id": "vm-9", "adopt": false, "sandbox_id": "sbx",
                        "wall_clock_unix_nanos": 1}
        })),
    );
    assert_eq!(other.unwrap_err().code, AgentErrorCode::Conflict);
    let adopt = management.call(
        "adopt",
        request(json!({
            "operation": "service_bootstrap",
            "payload": {"instance_id": "vm-1", "adopt": true, "sandbox_id": "sbx",
                        "wall_clock_unix_nanos": 1}
        })),
    );
    assert!(matches!(adopt, Ok(AgentResponse::ServiceBootstrapped(_))));
    assert_eq!(agent.binding().unwrap().instance_id, "vm-1");
}

#[test]
fn the_agent_port_cannot_bind_and_the_management_port_takes_no_work() {
    let (agent, mut client) = ready();
    let refused = client.call("r", resume("sbx", 1, "r1"));
    assert_eq!(refused.unwrap_err().code, AgentErrorCode::PermissionDenied);
    let mut management = connect(&agent, Port::Management);
    management.hello().1.unwrap();
    let work = management.call(
        "w",
        request(json!({"operation": "execute", "payload": {"argv": ["/bin/true"]}})),
    );
    assert_eq!(work.unwrap_err().code, AgentErrorCode::PermissionDenied);
}

#[test]
fn a_resume_needs_a_changed_counter_and_a_newer_binding() {
    let (agent, mut client) = ready();
    let mut management = connect(&agent, Port::Management);
    management.hello().1.unwrap();
    let unchanged = management.call("r1", resume("sbx", 1, "r1")).unwrap_err();
    assert_eq!(unchanged.code, AgentErrorCode::Conflict);
    assert!(unchanged.retryable);

    *agent.platform().counter.lock() = [2; 16];
    let resumed = management.call("r1", resume("sbx", 1, "r1")).unwrap();
    let AgentResponse::ServiceResumed(resumed) = resumed else {
        panic!("not resumed");
    };
    assert_eq!((resumed.generation, resumed.restore_id.as_str()), (1, "r1"));
    let steps = agent.platform().steps();
    assert_eq!(
        &steps[2..],
        ["clock 1800000000000000000", "network mtu 9000"]
    );
    // The captured connections are retired.
    assert!(client.closed());
    // The same binding under the same counter is a repeat; an older one is stale.
    assert!(management.call("r1", resume("sbx", 1, "r1")).is_ok());
    *agent.platform().counter.lock() = [3; 16];
    let stale = management.call("r0", resume("sbx", 0, "r0")).unwrap_err();
    assert!(!stale.retryable);
}

#[test]
fn a_clone_starts_new_namespaces_and_revokes_the_desktop() {
    let (agent, mut client) = ready();
    let exec = request(json!({"operation": "execute", "payload": {"argv": ["/bin/echo", "one"]}}));
    let Ok(AgentResponse::ExecAccepted(first)) = client.call("run", exec.clone()) else {
        panic!("not started");
    };
    client.until_exit(first.execution_id);
    *agent.platform().desktop.lock() = true;
    *agent.platform().counter.lock() = [9; 16];
    let mut management = connect(&agent, Port::Management);
    management.hello().1.unwrap();
    assert!(management.call("clone", resume("child", 0, "rc")).is_ok());
    assert!(
        agent
            .platform()
            .steps()
            .contains(&"revoke child".to_string())
    );
    assert_eq!(agent.binding().unwrap().sandbox_id, "child");
    // The key that started an execution before the clone starts a new one after it.
    let mut child = connect(&agent, Port::Agent);
    child.hello().1.unwrap();
    let Ok(AgentResponse::ExecAccepted(second)) = child.call("run", exec) else {
        panic!("not started");
    };
    assert!(second.started);
    assert_ne!(second.execution_id, first.execution_id);
}
