#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use agentrun_error::ErrorExt as _;
use agentrun_vmm_ir::GuestOs;

use super::*;
use crate::testing::{FakeNode, TEMPLATE, mutation};
use crate::{ForkRequest, PauseRequest};

/// A node whose guests run `os`.
fn node_of(os: GuestOs) -> FakeNode {
    FakeNode::local_tuned(|settings| settings.guest_base = Some(crate::testing::guest_base(os)))
}

fn exited(exit_code: i64, stderr: &str) -> CommandEnd {
    CommandEnd::Exited {
        exit_code,
        stderr: stderr.to_owned(),
    }
}

/// The keys of the checks the node ran, each a check of a whole window or of what is left of it.
fn checks(node: &FakeNode) -> Vec<String> {
    let script = node.guest.script.lock();
    let checks = (script.execs.iter())
        .filter(|(_, _, exec)| exec.argv[0] == AGENT_PATH && exec.argv[1] != "--android-serving");
    checks
        .map(|(_, key, exec)| {
            assert_eq!(exec.argv[1..3], ["--android-ready", "--for-ms"]);
            let window: u128 = exec.argv[3].parse().unwrap();
            assert!((1..=CHECK_WINDOW.as_millis()).contains(&window), "{window}");
            key.clone()
        })
        .collect()
}

#[test]
fn a_boot_is_over_once_android_is_ready_and_each_check_has_its_own_key() {
    let node = node_of(GuestOs::Android);
    node.guest.script.lock().android_checks =
        [exited(1, ""), CommandEnd::TimedOut, exited(0, "")].into();
    node.create();
    let keys = checks(&node);
    assert_eq!(keys.len(), 3);
    assert_eq!(keys.iter().collect::<BTreeSet<_>>().len(), 3);
    // A Linux guest is ready when its agent answers.
    let node = node_of(GuestOs::Linux);
    node.create();
    assert!(checks(&node).is_empty());
}

#[test]
fn a_boot_that_cannot_complete_fails_at_its_first_check_and_says_why() {
    let refused = |reason: &str| reason.to_owned();
    for (end, told) in [
        (exited(2, ""), "Android's init is not running in the guest"),
        (exited(3, "x\u{1b}[2J\n"), "exit code 3: x\\u{1b}[2J"),
        (
            CommandEnd::Refused {
                reason: refused("no such mode"),
            },
            "refused the check of Android: no such mode",
        ),
        (
            CommandEnd::Unseen {
                reason: refused("the stream closed"),
            },
            "was not seen: the stream closed",
        ),
    ] {
        let node = node_of(GuestOs::Android);
        node.guest.script.lock().android_checks = [end].into();
        let request = node.boot_request(crate::testing::sandbox());
        let error = node.engine().create(request).unwrap_err();
        assert!(
            matches!(error, EngineError::GuestNotReady { .. }),
            "{error:?}"
        );
        assert!(error.to_string().contains(told), "{error}");
        assert_eq!(checks(&node).len(), 1);
        assert!(node.host.live().is_empty(), "the guest ended");
    }
}

#[test]
fn an_android_that_never_boots_ends_with_its_start() {
    let node = node_of(GuestOs::Android);
    node.guest.script.lock().android_checks = vec![exited(1, ""); 100].into();
    let mut request = node.boot_request(crate::testing::sandbox());
    request.budget = Duration::from_millis(700);
    let error = node.engine().create(request).unwrap_err();
    assert!(
        matches!(error, EngineError::BudgetExhausted { .. }),
        "{error:?}"
    );
    // Checks that answer at once are not asked faster than four times a second.
    assert!(
        (2..=4).contains(&checks(&node).len()),
        "{:?}",
        checks(&node)
    );
}

#[test]
fn a_guest_that_holds_a_booted_android_is_not_waited_for() {
    let node = node_of(GuestOs::Android);
    let engine = node.engine();
    let size = agentrun_domain::Size::new(1, 512).unwrap();
    // The startup build boots: what it captures has booted.
    engine.build_startup(TEMPLATE, size).unwrap();
    let at_build = node.guest.script.lock();
    let first = |wanted: &dyn Fn(&[String]) -> bool| {
        at_build
            .commands
            .iter()
            .position(|(_, argv)| wanted(argv))
            .unwrap()
    };
    let ready = first(&|argv| argv[0] == AGENT_PATH);
    let settle = first(&|argv| argv[0] != AGENT_PATH);
    assert!(
        ready < settle,
        "Android has booted before the guest settles"
    );
    drop(at_build);
    assert_eq!(checks(&node).len(), 1);
    // This create boots as well.
    let id = node.create();
    assert_eq!(checks(&node).len(), 2);
    engine
        .pause(
            id,
            PauseRequest {
                mutation: mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            },
        )
        .unwrap();
    engine.resume(id, mutation()).unwrap();
    let fork = ForkRequest {
        mutation: mutation(),
        count: 1,
        hook_timeout_ms: None,
        child: node.boot_request(crate::testing::sandbox()),
    };
    assert!(engine.fork(id, fork).unwrap().failure.is_none());
    assert_eq!(checks(&node).len(), 2);
}

#[test]
fn a_startup_build_looks_at_android_once_more_after_its_wait_and_before_its_trim() {
    let node = node_of(GuestOs::Android);
    let size = agentrun_domain::Size::new(1, 512).unwrap();
    node.engine().build_startup(TEMPLATE, size).unwrap();
    let script = node.guest.script.lock();
    let looks = |argv: &[String]| argv == [AGENT_PATH, "--android-serving"];
    let (last, before) = script.commands.split_last().unwrap();
    assert!(looks(&last.1), "the last command before the trim: {last:?}");
    assert!(!before.iter().any(|(_, argv)| looks(argv)), "one look");
    assert!(!script.reclaims.is_empty(), "the trim followed");
}

#[test]
fn an_android_that_lost_a_service_after_its_boot_is_not_captured() {
    let size = agentrun_domain::Size::new(1, 512).unwrap();
    for (end, told) in [
        (
            exited(1, "the service SurfaceFlinger is not registered\n"),
            "exit code 1: the service SurfaceFlinger is not registered",
        ),
        (exited(2, ""), "exit code 2"),
        (CommandEnd::TimedOut, "longer than 15 s"),
        (
            CommandEnd::Refused {
                reason: "no such mode".to_owned(),
            },
            "refused the look for Android's services: no such mode",
        ),
        (
            CommandEnd::Unseen {
                reason: "the stream closed".to_owned(),
            },
            "was not seen: the stream closed",
        ),
    ] {
        let node = node_of(GuestOs::Android);
        node.guest.script.lock().android_looks = [end].into();
        let engine = node.engine();
        let error = engine.build_startup(TEMPLATE, size).unwrap_err();
        assert!(
            matches!(error, EngineError::BuildSpoiled { .. }),
            "{error:?}"
        );
        assert!(error.is_retryable());
        let detail = error.public_detail().unwrap();
        assert!(detail.contains(told), "{detail}");
        // No create finds anything of it, and its guest is gone.
        assert!(engine.startup_artifact(TEMPLATE).is_err());
        assert!(node.guest.script.lock().reclaims.is_empty());
        assert!(node.host.live().is_empty());
        // The next build boots another guest.
        engine.build_startup(TEMPLATE, size).unwrap();
        assert!(engine.startup_artifact(TEMPLATE).is_ok());
    }
}

#[test]
fn a_create_of_an_android_node_waits_for_android_beside_its_minute() {
    let node = node_of(GuestOs::Android);
    assert_eq!(node.settings.create_wait(), Duration::from_secs(240));
}
