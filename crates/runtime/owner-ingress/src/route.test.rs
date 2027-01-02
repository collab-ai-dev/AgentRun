use agentrun_node_channel::net::v1 as wire;

use super::*;
use crate::support::{in_state, run, running, sandbox};

fn wire_route() -> wire::Route {
    running(sandbox(1), run(2, 9)).to_wire()
}

#[test]
fn a_route_survives_the_wire() {
    let mut route = running(sandbox(1), run(2, 9));
    assert_eq!(Route::from_wire(route.to_wire()).unwrap(), route);
    route.auto_resume = None;
    route.desktop = Some(crate::desktop::DesktopPaths {
        framebuffer: "/run/vm/display.fb".into(),
        tablet: "/run/vm/tablet.sock".into(),
    });
    route.desktop_system = DesktopSystem::Macos;
    let wire = route.to_wire();
    assert_eq!(wire.auto_resume, None);
    assert_eq!(
        wire.desktop
            .as_ref()
            .map(|desktop| desktop.tablet.as_slice()),
        Some(&b"/run/vm/tablet.sock"[..])
    );
    assert_eq!(Route::from_wire(wire).unwrap(), route);
}

#[test]
fn a_malformed_route_is_refused() {
    let mut bad = wire_route();
    bad.sandbox_id = "nope".into();
    assert_eq!(Route::from_wire(bad).unwrap_err(), RouteRefusal::SandboxId);
    let mut bad = wire_route();
    bad.execution_id = vec![1, 2, 3];
    assert_eq!(
        Route::from_wire(bad).unwrap_err(),
        RouteRefusal::ExecutionId
    );
    let mut bad = wire_route();
    bad.sdk = Some(wire::SdkRoute {
        port: 70_000,
        epoch: 1,
        credential: None,
    });
    assert_eq!(Route::from_wire(bad).unwrap_err(), RouteRefusal::SdkPort);
}

#[test]
fn a_route_that_cannot_be_read_is_closed_and_not_missing() {
    let mut bad = wire_route();
    bad.execution_id = vec![1, 2, 3];
    let route = Route::stated(bad).unwrap();
    assert_eq!(route.sandbox_id, sandbox(1));
    assert_eq!((route.run, route.vsock.as_ref()), (None, None));
    assert_eq!(route.meets(), Meets::State);
    let mut nameless = wire_route();
    nameless.sandbox_id = "nope".into();
    assert_eq!(Route::stated(nameless), None);
}

#[test]
fn a_credential_that_no_header_carries_closes_the_route() {
    for (text, open) in [
        ("0123456789abcdef", true),
        ("a._~-Z", true),
        ("", false),
        ("a b", false),
        ("a\nb", false),
        ("\u{e4}", false),
        (&"x".repeat(257), false),
    ] {
        let mut stated = wire_route();
        stated.sdk = Some(wire::SdkRoute {
            port: 49_983,
            epoch: 1,
            credential: Some(text.to_owned()),
        });
        let sdk = Route::from_wire(stated).unwrap().sdk.unwrap();
        assert_eq!(!sdk.is_closed(), open, "{text:?}");
    }
}

#[test]
fn an_empty_execution_is_no_run_and_an_unknown_state_takes_no_session() {
    let mut wire = wire_route();
    wire.execution_id.clear();
    wire.state = 99;
    let route = Route::from_wire(wire).unwrap();
    assert_eq!(route.run, None);
    assert_eq!(route.state, Lifecycle::Unspecified);
    assert_eq!(route.meets(), Meets::State);
}

#[test]
fn what_a_session_meets_follows_the_table_of_states() {
    let base = running(sandbox(1), run(1, 1));
    assert_eq!(base.meets(), Meets::Reach);
    for state in [Lifecycle::Snapshotting, Lifecycle::Forking] {
        assert_eq!(in_state(base.clone(), state).meets(), Meets::Reach);
    }
    let mut held = base.clone();
    held.data_plane = DataPlane::Held;
    assert_eq!(held.meets(), Meets::Held);

    let paused = in_state(base.clone(), Lifecycle::PausedLocalReady);
    assert_eq!(paused.meets(), Meets::Wake(run(1, 1)));
    let mut cold = paused.clone();
    cold.resume_mode = Some(ResumeMode::ColdBoot);
    assert_eq!(cold.meets(), Meets::ExplicitResume);
    let mut no_mode = paused.clone();
    no_mode.resume_mode = None;
    assert_eq!(no_mode.meets(), Meets::ExplicitResume);
    let mut no_auto = paused.clone();
    no_auto.auto_resume = Some(false);
    assert_eq!(no_auto.meets(), Meets::ExplicitResume);
    // One whose archive is in flight is woken as a paused one.
    let archiving = in_state(paused.clone(), Lifecycle::Archiving);
    assert_eq!(archiving.meets(), Meets::Wake(run(1, 1)));
    let mut archiving_cold = archiving.clone();
    archiving_cold.resume_mode = Some(ResumeMode::ColdBoot);
    assert_eq!(archiving_cold.meets(), Meets::ExplicitResume);
    // A control process of an earlier minor names no auto resume: the resume mode decides.
    let mut unsaid = paused;
    unsaid.auto_resume = None;
    assert_eq!(unsaid.meets(), Meets::Wake(run(1, 1)));

    for state in [
        Lifecycle::Creating,
        Lifecycle::CreatingFromArtifact,
        Lifecycle::Resuming,
        Lifecycle::RollingBack,
    ] {
        assert!(in_state(base.clone(), state).is_on_its_way(), "{state:?}");
    }
    assert_eq!(
        in_state(base.clone(), Lifecycle::Pausing).meets(),
        Meets::Pausing
    );
    for state in [Lifecycle::Killing, Lifecycle::Quarantined] {
        assert_eq!(
            in_state(base.clone(), state).meets(),
            Meets::State,
            "{state:?}"
        );
    }
    assert_eq!(
        in_state(base, Lifecycle::TerminalLocal).meets(),
        Meets::Ended
    );
}

#[test]
fn the_sdk_credential_never_prints() {
    let sdk = SdkRoute {
        port: 49_983,
        epoch: 2,
        credential: SdkCredential::parse("secret"),
    };
    assert!(!format!("{:?}", sdk.credential).contains("secret"));
    assert!(!format!("{sdk:?}").contains("secret"));
    assert!(!sdk.is_closed());
}
