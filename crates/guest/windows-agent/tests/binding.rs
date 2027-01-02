//! The handshake on each port, the bootstrap and the resume.

#![allow(clippy::unwrap_used, clippy::expect_used)]
// The stand-in platform runs Unix processes.
#![cfg(unix)]

mod support;

use agentrun_guest_wire::operations::{
    AgentResponse, GuestFrame, Hello, HostFrame, IdleReclaim, KillExecutionFrame, RestoreSeed,
    RootfsTransport,
};
use agentrun_guest_wire::{AgentErrorCode, ForwardRefusal, GuestWireVersion};
use agentrun_windows_agent::Port;
use serde_json::json;
use support::{Received, agent, bootstrap, bootstrap_request, connect, ready, request};

/// The restore of number `n`.
fn restore(n: u8) -> String {
    format!("{n:032x}")
}

fn resume(sandbox: &str, generation: u64, n: u8) -> agentrun_guest_wire::AgentRequest {
    request(json!({
        "operation": "service_resume",
        "payload": {
            "instance_id": "vm-2",
            "sandbox_id": sandbox,
            "tenancy": 0,
            "generation": generation,
            "restore_id": restore(n),
            "wall_clock_unix_nanos": 1_800_000_000_000_000_000u64,
            "network": {
                "mtu": 9000,
                "gateway_mac": "02:00:00:00:00:01",
                "ipv4": {"address": "10.0.0.9", "prefix_len": 24, "gateway": "10.0.0.1"}
            },
            "entropy": "0f".repeat(32)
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

/// The node binds a restored guest on the management port. A seed would name a run with neither
/// its sandbox nor its network, so no port takes one.
#[test]
fn a_restore_seed_is_refused() {
    let (agent, _client) = ready();
    for port in [Port::Agent, Port::Management] {
        let mut client = connect(&agent, port);
        let (_, ready) = client.hello_with(Hello::restore(
            RestoreSeed {
                machine_id: "0123456789abcdef0123456789abcdef".to_string(),
                wall_clock_unix_nanos: 5,
            },
            None,
        ));
        let refused = ready.unwrap_err();
        assert_eq!(refused.code, AgentErrorCode::Unsupported);
        assert!(!refused.retryable);
    }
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
    let refused = client.call("r", resume("sbx", 1, 1));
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
    let unchanged = management.call("r1", resume("sbx", 1, 1)).unwrap_err();
    assert_eq!(unchanged.code, AgentErrorCode::Conflict);
    assert!(unchanged.retryable);

    *agent.platform().counter.lock() = Some([2; 16]);
    let resumed = management.call("r1", resume("sbx", 1, 1)).unwrap();
    let AgentResponse::ServiceResumed(resumed) = resumed else {
        panic!("not resumed");
    };
    assert_eq!((resumed.generation, resumed.restore_id), (1, restore(1)));
    let steps = agent.platform().steps();
    assert_eq!(
        &steps[2..],
        ["clock 1800000000000000000", "network mtu 9000"]
    );
    // The captured connections are retired.
    assert!(client.closed());
    let (_, ready) = connect(&agent, Port::Agent).hello();
    assert_eq!(ready.unwrap().restored, Some(restore(1)));
    // The same binding under the same counter is a repeat; an older one is stale.
    assert!(management.call("r1", resume("sbx", 1, 1)).is_ok());
    *agent.platform().counter.lock() = Some([3; 16]);
    let stale = management.call("r0", resume("sbx", 1, 7)).unwrap_err();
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
    *agent.platform().counter.lock() = Some([9; 16]);
    let mut management = connect(&agent, Port::Management);
    management.hello().1.unwrap();
    assert!(management.call("clone", resume("child", 1, 9)).is_ok());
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

/// Without the counter of its first run the service could not tell a restore from that run.
#[test]
fn a_bootstrap_without_the_counter_binds_and_changes_nothing() {
    let agent = agent();
    *agent.platform().counter.lock() = None;
    let mut management = connect(&agent, Port::Management);
    management.hello().1.unwrap();
    let refused = management.call("b", bootstrap_request()).unwrap_err();
    assert_eq!(refused.code, AgentErrorCode::Internal);
    assert!(agent.platform().steps().is_empty());
    assert!(agent.binding().is_none());
    // Forwards wait for the binding too.
    let slot = agent.admit_forward();
    assert_eq!(
        agent.forward_refusal(slot.as_ref()),
        Some(ForwardRefusal::GuestPortUnavailable)
    );
    *agent.platform().counter.lock() = Some([1; 16]);
    management.call("b2", bootstrap_request()).unwrap();
    assert_eq!(agent.forward_refusal(slot.as_ref()), None);
    assert_eq!(
        agent.forward_refusal(None),
        Some(ForwardRefusal::ForwardExhausted)
    );
}

/// A capture in the middle of a desktop's opening puts the helper in the clone, before its record
/// is there: it would open the clone's desktop with the parent's grant.
#[test]
fn a_clone_waits_for_the_desktop_helper_it_captured() {
    let (agent, mut client) = ready();
    let dir = std::env::temp_dir().join(format!("agentrun-helper-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let helper = dir.join("AgentRun-Desktop-Windows.exe");
    let _ = std::fs::remove_file(&helper);
    // A shell runs under any name. Where one program is all of a system's small tools, it knows
    // by its name which one to be, and ends at once under the helper's.
    std::os::unix::fs::symlink("/bin/sh", &helper).unwrap();
    let exec = request(json!({
        "operation": "execute",
        "payload": {"argv": [helper.to_str().unwrap(), "-c", "exec sleep 30"]}
    }));
    let Ok(AgentResponse::ExecAccepted(running)) = client.call("open", exec) else {
        panic!("not started");
    };
    *agent.platform().counter.lock() = Some([9; 16]);
    let mut management = connect(&agent, Port::Management);
    management.hello().1.unwrap();
    let steps = agent.platform().steps();
    let refused = management.call("c", resume("child", 1, 9)).unwrap_err();
    assert!(refused.retryable, "{refused:?}");
    assert_eq!(agent.platform().steps(), steps, "nothing was applied");
    assert_eq!(agent.binding().unwrap().sandbox_id, "sbx");
    client.send(&HostFrame::KillExecution(KillExecutionFrame {
        execution_id: running.execution_id,
        grace_ms: None,
    }));
    client.until_exit(running.execution_id);
    management.call("c2", resume("child", 1, 9)).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}
