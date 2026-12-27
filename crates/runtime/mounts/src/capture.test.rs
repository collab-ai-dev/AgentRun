use agentrun_error::{ErrorExt, HttpStatus, PublicCode, StatusCode};

use super::*;
use crate::test_support::{live, scratch};

const READ: LiveMountFacts = LiveMountFacts {
    access: MountAccess::ReadOnly,
    node_local: false,
};
const EXCLUSIVE: LiveMountFacts = LiveMountFacts {
    access: MountAccess::Exclusive,
    node_local: false,
};
const LOCAL: LiveMountFacts = LiveMountFacts {
    access: MountAccess::ReadOnly,
    node_local: true,
};

use CaptureKind as C;
use LiveFsCapture as P;
use NotCapturableReason as R;

#[test]
fn a_sandbox_without_live_mounts_is_always_captured() {
    for capture in [C::TemplatePublication, C::IdlePause, C::Fork] {
        assert_eq!(verdict(P::NoCapture, &[], capture), Verdict::Allowed);
    }
}

#[test]
fn no_capture_refuses_every_capture() {
    for capture in [C::UserPause, C::Archive, C::Snapshot, C::PausedMove] {
        assert_eq!(
            verdict(P::NoCapture, &[READ], capture),
            Verdict::Refused(R::LiveFsNoCapture)
        );
    }
}

#[test]
fn an_unattended_capture_needs_remount_on_resume() {
    assert_eq!(
        verdict(P::RemountOnResume, &[READ], C::ReplicaRound),
        Verdict::Refused(R::LiveFsUnattended)
    );
    for capture in [C::IdlePause, C::ExpiryPause, C::RunningMove] {
        assert_eq!(
            verdict(P::DetachOnPause, &[READ], capture),
            Verdict::Refused(R::LiveFsUnattended),
            "{capture:?}"
        );
        assert_eq!(
            verdict(P::RemountOnResume, &[READ], capture),
            Verdict::Allowed
        );
    }
}

#[test]
fn the_first_rule_that_matches_decides() {
    assert_eq!(
        verdict(P::RemountOnResume, &[READ], C::TemplatePublication),
        Verdict::Refused(R::LiveFsTemplate)
    );
    assert_eq!(
        verdict(P::DetachOnPause, &[READ, EXCLUSIVE], C::Fork),
        Verdict::Refused(R::LiveFsExclusive)
    );
    assert_eq!(
        verdict(P::DetachOnPause, &[READ], C::Fork),
        Verdict::AllowedOnceUnheld
    );
    assert_eq!(
        verdict(P::RemountOnResume, &[LOCAL], C::PausedMove),
        Verdict::Refused(R::LiveFsNodeLocal)
    );
    assert_eq!(
        verdict(P::RemountOnResume, &[LOCAL], C::RunningMove),
        Verdict::Refused(R::LiveFsNodeLocal)
    );
    // An unattended running move is refused before its node-local mount is looked at.
    assert_eq!(
        verdict(P::DetachOnPause, &[LOCAL], C::RunningMove),
        Verdict::Refused(R::LiveFsUnattended)
    );
    assert_eq!(
        verdict(P::DetachOnPause, &[LOCAL], C::Archive),
        Verdict::Refused(R::LiveFsNodeLocal)
    );
    // What another sandbox starts from holds no live mount, whatever the policy.
    for capture in [C::Snapshot, C::Fork] {
        assert_eq!(
            verdict(P::RemountOnResume, &[READ], capture),
            Verdict::AllowedOnceUnheld
        );
    }
    assert_eq!(
        verdict(P::DetachOnPause, &[READ], C::Archive),
        Verdict::Allowed
    );
    assert_eq!(
        verdict(P::DetachOnPause, &[READ], C::PausedMove),
        Verdict::Allowed
    );
    assert_eq!(
        verdict(P::RemountOnResume, &[READ], C::UserPause),
        Verdict::Allowed
    );
    assert_eq!(
        verdict(P::DetachOnPause, &[READ], C::UserPause),
        Verdict::AllowedOnceUnheld
    );
    assert_eq!(
        verdict(P::DetachOnPause, &[READ], C::Snapshot),
        Verdict::AllowedOnceUnheld
    );
}

#[test]
fn a_refusal_is_a_409_that_names_its_reason() {
    let error = check_capture(P::NoCapture, &[READ], C::UserPause).unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::CONFLICT);
    assert!(matches!(
        error.status_code(),
        StatusCode::Public(answer) if answer.code == PublicCode::NotCapturable
    ));
    assert_eq!(error.not_capturable().unwrap().reason(), R::LiveFsNoCapture);
    assert_eq!(R::LiveFsNodeLocal.to_string(), "live_fs_node_local");
}

#[test]
fn a_busy_refusal_names_at_most_eight_holders() {
    let refusal = NotCapturable::busy((0..12).map(|pid| format!("pid {pid}")));
    assert_eq!(refusal.holders().len(), MAX_NAMED_HOLDERS);
    assert!(refusal.reason().is_busy());
    assert!(
        refusal
            .to_string()
            .starts_with("live_fs_busy (held by pid 0")
    );
}

fn set_with(access: MountAccess) -> MountSet {
    MountSet::new(vec![
        live("data", "/data", "v", access),
        scratch("tmp", "/tmp2", 1),
    ])
    .unwrap()
}

fn not_local(_: &agentrun_domain::ProviderName) -> bool {
    false
}

#[test]
fn a_live_mount_and_a_policy_go_together() {
    let set = set_with(MountAccess::ReadOnly);
    let error = check_create(&set, None, &not_local, Unattended::default()).unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::BAD_REQUEST);
    let none = MountSet::new(vec![scratch("tmp", "/tmp2", 1)]).unwrap();
    let error = check_create(
        &none,
        Some(P::DetachOnPause),
        &not_local,
        Unattended::default(),
    )
    .unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::BAD_REQUEST);
    let all = Unattended {
        expiry_pause: true,
        idle_pause: true,
        replicas: true,
    };
    assert!(check_create(&none, None, &not_local, all).is_ok());
    assert!(
        check_create(
            &set,
            Some(P::DetachOnPause),
            &not_local,
            Unattended::default()
        )
        .is_ok()
    );
}

#[test]
fn a_create_refuses_a_lifecycle_its_policy_cannot_capture() {
    let set = set_with(MountAccess::ReadOnly);
    let reason = |policy, unattended| {
        check_create(&set, Some(policy), &not_local, unattended)
            .err()
            .map(|e| e.not_capturable().unwrap().reason())
    };
    let expiry = Unattended {
        expiry_pause: true,
        ..Unattended::default()
    };
    let idle = Unattended {
        idle_pause: true,
        ..Unattended::default()
    };
    let replicas = Unattended {
        replicas: true,
        ..Unattended::default()
    };
    for asked in [expiry, idle, replicas] {
        assert_eq!(reason(P::DetachOnPause, asked), Some(R::LiveFsUnattended));
        assert_eq!(reason(P::NoCapture, asked), Some(R::LiveFsNoCapture));
    }
    assert_eq!(reason(P::RemountOnResume, expiry), None);
    assert_eq!(reason(P::RemountOnResume, idle), None);
    assert_eq!(
        reason(P::RemountOnResume, replicas),
        Some(R::LiveFsUnattended),
        "no policy has a replica round capture a live mount"
    );
}

#[test]
fn the_facts_read_each_providers_locality() {
    let set = set_with(MountAccess::Exclusive);
    let facts = live_facts(&set, &|name| name.as_str() == "s3");
    assert_eq!(
        facts,
        vec![LiveMountFacts {
            access: MountAccess::Exclusive,
            node_local: true
        }]
    );
}
