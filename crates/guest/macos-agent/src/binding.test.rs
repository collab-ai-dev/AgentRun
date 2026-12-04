use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::operations::GuestAddress;

use super::*;

pub(crate) fn network(address: &str) -> GuestNativeNetwork {
    GuestNativeNetwork {
        mtu: 1500,
        gateway_mac: "02:00:00:00:00:01".to_string(),
        ipv4: Some(GuestAddress {
            address: address.to_string(),
            prefix_len: 30,
            gateway: "169.254.0.21".to_string(),
        }),
        ipv6: None,
        dns: Some("169.254.0.21".to_string()),
    }
}

pub(crate) fn bootstrap(instance: &str, adopt: bool) -> ServiceBootstrap {
    ServiceBootstrap {
        instance_id: instance.to_string(),
        network: Some(network("169.254.0.22")),
        adopt,
        sandbox_id: "sbx".to_string(),
        wall_clock_unix_nanos: 1_000,
    }
}

pub(crate) fn resume(sandbox: &str, generation: u64, restore: &str, clock: u64) -> ServiceResume {
    ServiceResume {
        instance_id: format!("vm-{generation}"),
        sandbox_id: sandbox.to_string(),
        tenancy: 1,
        generation,
        restore_id: restore.to_string(),
        wall_clock_unix_nanos: clock,
        network: Some(network("169.254.0.22")),
        entropy: "ab".repeat(32),
    }
}

#[test]
fn the_first_bootstrap_binds_and_a_repeat_answers_the_same() {
    let mut state = BindingState::new();
    let first = bootstrap("vm-1", false);
    assert_eq!(state.bootstrap(&first).unwrap(), BootstrapStep::Bind);
    state.bootstrapped(&first);
    assert_eq!(state.applied(), first.network.as_ref());
    assert_eq!(state.bootstrap(&first).unwrap(), BootstrapStep::Repeat);
    assert_eq!(
        state.bootstrap(&bootstrap("vm-1", true)).unwrap(),
        BootstrapStep::Repeat
    );
}

#[test]
fn another_binding_or_another_network_is_a_conflict() {
    let mut state = BindingState::new();
    state.bootstrapped(&bootstrap("vm-1", false));
    let other = bootstrap("vm-2", false);
    assert_eq!(
        state.bootstrap(&other).unwrap_err().code,
        AgentErrorCode::Conflict
    );
    let mut moved = bootstrap("vm-1", false);
    moved.network = Some(network("169.254.0.26"));
    assert_eq!(
        state.bootstrap(&moved).unwrap_err().code,
        AgentErrorCode::Conflict
    );
}

#[test]
fn an_adoption_needs_the_binding_the_agent_holds() {
    let state = BindingState::new();
    let error = state.bootstrap(&bootstrap("vm-1", true)).unwrap_err();
    assert_eq!(error.code, AgentErrorCode::NotFound);
}

#[test]
fn a_new_run_applies_only_a_changed_network() {
    let mut state = BindingState::new();
    state.bootstrapped(&bootstrap("vm-1", false));
    let same = resume("sbx", 2, "r1", 2_000);
    assert_eq!(
        state.resume(&same).unwrap(),
        ResumeStep::Run {
            network: None,
            previous: None
        }
    );
    state.resumed(&same);
    let mut moved = resume("sbx", 3, "r2", 3_000);
    moved.network = Some(network("169.254.0.26"));
    assert_eq!(
        state.resume(&moved).unwrap(),
        ResumeStep::Run {
            network: Some(network("169.254.0.26")),
            previous: Some(network("169.254.0.22")),
        }
    );
    state.resumed(&moved);
    assert_eq!(state.applied(), Some(&network("169.254.0.26")));
    let binding = state.binding().unwrap();
    assert_eq!(binding.instance_id, "vm-3");
    assert_eq!(binding.run.as_ref().unwrap().restore_id, "r2");
}

#[test]
fn the_same_run_again_only_moves_the_clock_forward() {
    let mut state = BindingState::new();
    let run = resume("sbx", 2, "r1", 2_000);
    state.resumed(&run);
    assert_eq!(
        state.resume(&run).unwrap(),
        ResumeStep::Repeat { set_clock: None }
    );
    let later = resume("sbx", 2, "r1", 5_000);
    assert_eq!(
        state.resume(&later).unwrap(),
        ResumeStep::Repeat {
            set_clock: Some(5_000)
        }
    );
    state.clock_moved(5_000);
    assert_eq!(
        state.resume(&later).unwrap(),
        ResumeStep::Repeat { set_clock: None }
    );
}

#[test]
fn an_older_run_of_the_same_sandbox_is_stale_and_a_clone_is_new() {
    let mut state = BindingState::new();
    state.resumed(&resume("sbx", 5, "r5", 1));
    let stale = resume("sbx", 4, "r4", 2);
    assert_eq!(
        state.resume(&stale).unwrap_err().code,
        AgentErrorCode::Conflict
    );
    let clone = resume("child", 1, "c1", 3);
    assert!(matches!(
        state.resume(&clone).unwrap(),
        ResumeStep::Run { .. }
    ));
}
