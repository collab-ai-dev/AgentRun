use agentrun_guest_wire::operations::GuestAddress;

use super::*;

fn network(address: &str) -> GuestNativeNetwork {
    GuestNativeNetwork {
        mtu: 1500,
        gateway_mac: "02:00:00:00:00:01".to_string(),
        ipv4: Some(GuestAddress {
            address: address.to_string(),
            prefix_len: 24,
            gateway: "10.0.0.1".to_string(),
        }),
        ipv6: None,
        dns: None,
    }
}

fn bootstrap(instance: &str, sandbox: &str, adopt: bool) -> ServiceBootstrap {
    ServiceBootstrap {
        instance_id: instance.to_string(),
        network: Some(network("10.0.0.2")),
        adopt,
        sandbox_id: sandbox.to_string(),
        wall_clock_unix_nanos: 1_700_000_000_000_000_000,
    }
}

fn resume(sandbox: &str, tenancy: u64, generation: u64, restore: &str) -> ServiceResume {
    ServiceResume {
        instance_id: "vm-2".to_string(),
        sandbox_id: sandbox.to_string(),
        tenancy,
        generation,
        restore_id: restore.to_string(),
        wall_clock_unix_nanos: 1_800_000_000_000_000_000,
        network: Some(network("10.0.0.9")),
        entropy: "ab".repeat(32),
    }
}

const FIRST: Generation = [1; 16];
const SECOND: Generation = [2; 16];

fn bound() -> BindingState {
    let mut state = BindingState::default();
    state.bind(&bootstrap("vm-1", "sbx", false), FIRST);
    state
}

#[test]
fn the_first_bootstrap_binds_and_a_retry_repeats() {
    let mut state = BindingState::default();
    let request = bootstrap("vm-1", "sbx", false);
    assert_eq!(
        state.plan_bootstrap(&request),
        Ok(BootstrapPlan::Bind {
            clock_unix_nanos: request.wall_clock_unix_nanos,
            network: request.network.clone(),
        })
    );
    state.bind(&request, FIRST);
    assert_eq!(state.plan_bootstrap(&request), Ok(BootstrapPlan::Repeat));
    assert_eq!(
        state.bootstrapped().map(|answer| answer.sandbox_id),
        Some("sbx".to_string())
    );

    let mut other_network = request.clone();
    other_network.network = Some(network("10.0.0.3"));
    assert!(state.plan_bootstrap(&other_network).is_err());
    assert!(
        state
            .plan_bootstrap(&bootstrap("vm-9", "sbx", false))
            .is_err()
    );
}

#[test]
fn adoption_needs_the_identity_the_service_holds() {
    let adopt = bootstrap("vm-1", "sbx", true);
    let restarted = BindingState::default();
    assert_eq!(
        restarted.plan_bootstrap(&adopt).unwrap_err().code,
        AgentErrorCode::Conflict
    );
    assert_eq!(bound().plan_bootstrap(&adopt), Ok(BootstrapPlan::Repeat));
    assert!(
        bound()
            .plan_bootstrap(&bootstrap("vm-2", "sbx", true))
            .is_err()
    );
}

#[test]
fn a_new_counter_starts_a_newer_run() {
    let state = bound();
    let request = resume("sbx", 0, 1, "r1");
    assert_eq!(
        state.plan_resume(SECOND, &request),
        Ok(ResumePlan::NewRun {
            clock_unix_nanos: request.wall_clock_unix_nanos,
            network: request.network.clone(),
            clone: false,
        })
    );
    let clone = resume("child", 0, 0, "r2");
    assert!(matches!(
        state.plan_resume(SECOND, &clone),
        Ok(ResumePlan::NewRun { clone: true, .. })
    ));
}

#[test]
fn an_unchanged_counter_repeats_the_same_binding_and_refuses_another() {
    let mut state = bound();
    let request = resume("sbx", 0, 1, "r1");
    state.resume(&request, SECOND);
    assert_eq!(
        state.plan_resume(SECOND, &request),
        Ok(ResumePlan::Repeat {
            clock_unix_nanos: request.wall_clock_unix_nanos,
        })
    );
    let error = state
        .plan_resume(SECOND, &resume("sbx", 0, 2, "r2"))
        .unwrap_err();
    assert_eq!(error.code, AgentErrorCode::Conflict);
    assert!(error.retryable);
}

#[test]
fn a_binding_that_is_not_newer_is_stale() {
    let mut state = bound();
    state.resume(&resume("sbx", 3, 5, "r1"), SECOND);
    for (tenancy, generation) in [(3, 5), (3, 4), (2, 9)] {
        let error = state
            .plan_resume([3; 16], &resume("sbx", tenancy, generation, "r2"))
            .unwrap_err();
        assert_eq!(error.code, AgentErrorCode::Conflict);
        assert!(!error.retryable);
    }
    assert!(
        state
            .plan_resume([3; 16], &resume("sbx", 4, 0, "r2"))
            .is_ok()
    );
}

#[test]
fn an_unchanged_network_is_not_applied_again() {
    let mut state = bound();
    let mut request = resume("sbx", 0, 1, "r1");
    request.network = Some(network("10.0.0.2"));
    assert!(matches!(
        state.plan_resume(SECOND, &request),
        Ok(ResumePlan::NewRun { network: None, .. })
    ));
    state.resume(&request, SECOND);
    assert_eq!(
        state.binding.as_ref().and_then(|b| b.network.clone()),
        Some(network("10.0.0.2"))
    );
    assert_eq!(resumed(&request).restore_id, "r1");
}

#[test]
fn a_service_that_holds_no_binding_resumes_nothing() {
    let error = BindingState::default()
        .plan_resume(SECOND, &resume("sbx", 0, 1, "r"))
        .unwrap_err();
    assert_eq!(error.code, AgentErrorCode::Conflict);
    assert!(!error.retryable);
}

#[test]
fn a_resume_cannot_take_the_network_away() {
    let mut without = resume("child", 0, 1, "r1");
    without.network = None;
    let error = bound().plan_resume(SECOND, &without).unwrap_err();
    assert_eq!(error.code, AgentErrorCode::InvalidRequest);
    let mut plain = bootstrap("vm-1", "sbx", false);
    plain.network = None;
    let mut state = BindingState::default();
    state.bind(&plain, FIRST);
    assert!(matches!(
        state.plan_resume(SECOND, &without),
        Ok(ResumePlan::NewRun { network: None, .. })
    ));
}

/// The node takes the restore's name in the answer for the proof that this very restore is bound.
#[test]
fn a_restore_binds_one_run_only() {
    let mut state = bound();
    state.resume(&resume("sbx", 0, 1, "r1"), SECOND);
    for other in [resume("sbx", 0, 2, "r1"), resume("child", 0, 1, "r1")] {
        let error = state.plan_resume([3; 16], &other).unwrap_err();
        assert_eq!(error.code, AgentErrorCode::Conflict);
        assert!(!error.retryable);
    }
    // Under the counter of its own run it is a repeat only with the same network.
    let mut moved = resume("sbx", 0, 1, "r1");
    moved.network = Some(network("10.0.0.7"));
    assert!(state.plan_resume(SECOND, &moved).is_err());
}

#[test]
fn a_bootstrap_after_a_resume_is_no_retry() {
    let mut state = bound();
    let run = resume("sbx", 0, 1, "r1");
    state.resume(&run, SECOND);
    let mut retry = bootstrap("vm-2", "sbx", false);
    retry.network.clone_from(&run.network);
    assert!(state.plan_bootstrap(&retry).is_err());
    retry.adopt = true;
    assert_eq!(state.plan_bootstrap(&retry), Ok(BootstrapPlan::Repeat));
}
