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
    assert_eq!(error.code, AgentErrorCode::Conflict);
    assert!(!error.retryable, "its run is lost");
}

/// The node's new process does not say again what the guest's network is: it only asks whether
/// this is the guest it left.
#[test]
fn an_adoption_names_no_network() {
    let mut state = BindingState::new();
    state.bootstrapped(&bootstrap("vm-1", false));
    let mut adopt = bootstrap("vm-1", true);
    adopt.network = None;
    assert_eq!(state.bootstrap(&adopt).unwrap(), BootstrapStep::Repeat);
    adopt.instance_id = "vm-2".to_string();
    assert_eq!(
        state.bootstrap(&adopt).unwrap_err().code,
        AgentErrorCode::Conflict
    );
    let mut repeat = bootstrap("vm-1", false);
    repeat.network = None;
    assert!(state.bootstrap(&repeat).is_err(), "no retry of its bind");
}

fn bound() -> BindingState {
    let mut state = BindingState::new();
    state.bootstrapped(&bootstrap("vm-1", false));
    state
}

#[test]
fn a_new_run_applies_only_a_changed_network() {
    let mut state = bound();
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
    assert_eq!(state.restore_id(), Some("r2"));
    assert!(!state.copies(&moved) && state.copies(&resume("child", 1, "c1", 4_000)));
}

/// An agent that started again is not the one whose memory the checkpoint holds: a node that takes
/// its answer for a restored guest's believes in work that is gone.
#[test]
fn a_service_that_holds_no_binding_resumes_nothing() {
    let error = BindingState::new()
        .resume(&resume("sbx", 2, "r1", 2_000))
        .unwrap_err();
    assert_eq!(error.code, AgentErrorCode::Conflict);
    assert!(!error.retryable);
}

#[test]
fn a_resume_cannot_take_the_network_away() {
    let mut without = resume("child", 2, "r1", 2_000);
    without.network = None;
    assert_eq!(
        bound().resume(&without).unwrap_err().code,
        AgentErrorCode::InvalidRequest
    );
    // A guest that never had one stays as it is.
    let mut state = BindingState::new();
    let mut plain = bootstrap("vm-1", false);
    plain.network = None;
    state.bootstrapped(&plain);
    assert!(matches!(
        state.resume(&without),
        Ok(ResumeStep::Run { network: None, .. })
    ));
}

#[test]
fn the_same_run_again_only_moves_the_clock_forward() {
    let mut state = bound();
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
    // The bootstrap of the captured run has no answer any more.
    assert!(state.bootstrap(&bootstrap("vm-2", false)).is_err());
    assert_eq!(
        state.bootstrap(&bootstrap("vm-2", true)).unwrap(),
        BootstrapStep::Repeat
    );
}

/// The clock of a run is its own node's: the captured one may have been another's, and ahead.
#[test]
fn a_repeat_moves_the_clock_past_what_this_run_was_given() {
    let mut state = BindingState::new();
    let mut ahead = bootstrap("vm-1", false);
    ahead.wall_clock_unix_nanos = 9_000;
    state.bootstrapped(&ahead);
    state.resumed(&resume("sbx", 2, "r1", 2_000));
    assert_eq!(
        state.resume(&resume("sbx", 2, "r1", 3_000)).unwrap(),
        ResumeStep::Repeat {
            set_clock: Some(3_000)
        }
    );
}

#[test]
fn a_restore_binds_one_run_only() {
    let mut state = bound();
    let run = resume("sbx", 2, "r1", 2_000);
    state.resumed(&run);
    let changes: [fn(&mut ServiceResume); 5] = [
        |r| r.network = Some(network("169.254.0.26")),
        |r| r.instance_id = "vm-9".to_string(),
        |r| r.sandbox_id = "child".to_string(),
        |r| r.tenancy = 2,
        |r| r.generation = 3,
    ];
    for change in changes {
        let mut other = run.clone();
        change(&mut other);
        assert_eq!(
            state.resume(&other).unwrap_err().code,
            AgentErrorCode::Conflict
        );
    }
}

#[test]
fn a_run_that_does_not_come_after_the_held_one_is_stale_and_a_clone_is_new() {
    let mut state = bound();
    state.resumed(&resume("sbx", 5, "r5", 1));
    for (tenancy, generation) in [(1, 5), (1, 4), (0, 9)] {
        let mut stale = resume("sbx", generation, "r4", 2);
        stale.tenancy = tenancy;
        assert_eq!(
            state.resume(&stale).unwrap_err().code,
            AgentErrorCode::Conflict
        );
    }
    let mut later = resume("sbx", 1, "r6", 3);
    later.tenancy = 2;
    assert!(state.resume(&later).is_ok());
    let clone = resume("child", 1, "c1", 3);
    assert!(matches!(
        state.resume(&clone).unwrap(),
        ResumeStep::Run { .. }
    ));
}
