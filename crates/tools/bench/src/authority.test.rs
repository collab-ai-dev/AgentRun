use super::{Authority, Conditions, decide};

fn quiet_attested_linux() -> Conditions {
    Conditions {
        debug_build: false,
        linux: true,
        nested_guest: Some(false),
        simulated_vmm: false,
        attested_exclusive: true,
        pressure_readable: true,
        stall_within_baseline: Some(true),
        other_runs_seen: false,
    }
}

#[test]
fn an_attested_quiet_linux_host_within_its_baseline_is_exclusive() {
    let decision = decide(&quiet_attested_linux());
    assert_eq!(decision.authority, Authority::Exclusive);
    assert!(decision.reasons.is_empty());
    assert!(decision.authority.is_authoritative());
}

#[test]
fn each_build_or_host_fault_makes_a_run_not_authoritative() {
    let base = quiet_attested_linux();
    for conditions in [
        Conditions {
            debug_build: true,
            ..base
        },
        Conditions {
            linux: false,
            ..base
        },
        Conditions {
            nested_guest: Some(true),
            ..base
        },
        Conditions {
            nested_guest: None,
            ..base
        },
        Conditions {
            simulated_vmm: true,
            ..base
        },
    ] {
        let decision = decide(&conditions);
        assert_eq!(decision.authority, Authority::NotAuthoritative);
        assert_eq!(decision.reasons.len(), 1, "{conditions:?}");
    }
}

#[test]
fn each_unproven_quiet_makes_a_run_shared() {
    let base = quiet_attested_linux();
    for conditions in [
        Conditions {
            attested_exclusive: false,
            ..base
        },
        Conditions {
            pressure_readable: false,
            ..base
        },
        Conditions {
            stall_within_baseline: Some(false),
            ..base
        },
        Conditions {
            other_runs_seen: true,
            ..base
        },
    ] {
        let decision = decide(&conditions);
        assert_eq!(decision.authority, Authority::Shared, "{conditions:?}");
        assert!(!decision.authority.is_authoritative());
        assert_eq!(decision.reasons.len(), 1, "{conditions:?}");
    }
}

#[test]
fn a_host_no_baseline_bounds_yet_can_be_exclusive() {
    // A baseline is built from exclusive runs, so the first runs of a host must be able to be
    // exclusive before any baseline holds its stall.
    let decision = decide(&Conditions {
        stall_within_baseline: None,
        ..quiet_attested_linux()
    });
    assert_eq!(decision.authority, Authority::Exclusive);
    assert!(decision.reasons.is_empty());
}

#[test]
fn a_debug_macos_run_lists_every_reason() {
    let decision = decide(&Conditions {
        debug_build: true,
        linux: false,
        nested_guest: None,
        simulated_vmm: false,
        attested_exclusive: true,
        pressure_readable: false,
        stall_within_baseline: None,
        other_runs_seen: false,
    });
    assert_eq!(decision.authority, Authority::NotAuthoritative);
    assert_eq!(
        decision.reasons,
        vec![
            "a debug build",
            "the host is not Linux",
            "whether the host is a guest of a hypervisor is unknown",
        ]
    );
    assert_eq!(decision.authority.as_str(), "not_authoritative");
}

#[test]
fn the_names_in_a_report() {
    assert_eq!(
        serde_json::to_string(&Authority::NotAuthoritative).unwrap(),
        "\"not_authoritative\""
    );
    assert_eq!(
        serde_json::to_string(&Authority::Shared).unwrap(),
        "\"shared\""
    );
    assert_eq!(
        serde_json::to_string(&Authority::Exclusive).unwrap(),
        "\"exclusive\""
    );
    assert_eq!(Authority::Shared.as_str(), "shared");
    assert_eq!(Authority::Exclusive.as_str(), "exclusive");
}
