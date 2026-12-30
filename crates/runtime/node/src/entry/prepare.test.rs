#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use agentrun_guest_wire::operations::{ReclaimResult, ReclaimStep};
use agentrun_identity::{ArtifactId, ArtifactPurpose, OperationId, Uuid};
use agentrun_node_store::NodeState;

use super::{BUILD_GRACE, build_lifecycle, build_work};
use agentrun_vmm_driver::Disposition;

use agentrun_error::ErrorExt as _;

use crate::EngineError;
use crate::entry::StartupBuildSettings;
use crate::envd::CommandAnswer;
use crate::subsystems::{CommandEnd, HookPoint, TemplateHooks};
use crate::testing::{FakeFault, FakeNode, sandbox};

fn running(node: &FakeNode) -> agentrun_identity::SandboxId {
    let id = sandbox();
    node.engine().create(node.boot_request(id)).unwrap();
    id
}

fn gone(node: &FakeNode, id: agentrun_identity::SandboxId) -> bool {
    node.engine()
        .store()
        .live_rows()
        .iter()
        .all(|row| row.sandbox_id != id || row.state != NodeState::Running)
}

#[test]
fn a_build_settles_trims_sheds_stops_and_captures_as_its_artifact() {
    let node = FakeNode::new();
    let id = running(&node);
    let operation = OperationId::from_uuid(Uuid::now_v7());
    let artifact = ArtifactId::of_operation(
        false,
        id.tenant(),
        operation,
        ArtifactPurpose::StartupCheckpoint,
    );
    let captured = node
        .engine()
        .capture_startup(id, operation, Some(artifact), None)
        .unwrap();
    assert_eq!(captured, artifact);
    assert!(node.engine().holds_artifact(&artifact));
    assert!(gone(&node, id), "the build sandbox ended");
    let script = node.guest.script.lock();
    assert_eq!(
        script.commands,
        [(id, vec!["ls".to_owned(), "-al".to_owned(), "/".to_owned()])]
    );
    let steps: Vec<_> = script
        .reclaims
        .iter()
        .filter(|(sandbox, ..)| *sandbox == id)
        .map(|(_, _, steps)| steps.clone())
        .collect();
    assert_eq!(
        steps,
        [vec![ReclaimStep::Fstrim], vec![ReclaimStep::StopReclaim]],
        "the trim, then the shed with the stop last"
    );
    // The template's guest holds no hook, so none was asked.
    assert!(script.hooks.iter().all(|(sandbox, ..)| *sandbox != id));
}

fn hooked() -> FakeNode {
    let hooks = TemplateHooks {
        before_checkpoint: true,
        after_restore: false,
    };
    FakeNode::with(hooks, |settings| {
        settings.startup_build.reclaim_steps = vec![ReclaimStep::Sync];
    })
}

#[test]
fn a_build_runs_the_template_s_hook_before_it_sheds_and_captures() {
    let node = hooked();
    let id = running(&node);
    let operation = OperationId::from_uuid(Uuid::now_v7());
    node.host.journal.take();
    node.engine()
        .capture_startup(id, operation, None, None)
        .unwrap();
    let asked: Vec<_> = (node.guest.script.lock().hooks.iter())
        .filter(|(sandbox, ..)| *sandbox == id)
        .map(|(_, point, key)| (*point, key.clone()))
        .collect();
    assert_eq!(
        asked,
        [(
            HookPoint::BeforeCheckpoint,
            format!("{operation}:before_checkpoint")
        )],
        "once, and nobody is told of a resume"
    );
    let steps = node.host.journal.take();
    let at = |name: &str| steps.iter().position(|step| *step == name);
    let (hook, shed) = (at("guest: before_checkpoint"), at("shed"));
    assert!(hook.is_some() && hook < shed, "{steps:?}");
}

#[test]
fn a_hook_that_aborts_fails_the_build_and_ends_its_sandbox() {
    let node = hooked();
    let id = running(&node);
    node.guest.script.lock().abort_before_checkpoint.push(id);
    let error = node
        .engine()
        .capture_startup(id, OperationId::from_uuid(Uuid::now_v7()), None, None)
        .unwrap_err();
    assert!(matches!(error, EngineError::HookAborted { .. }), "{error}");
    assert_eq!(sheds(&node), 0, "nothing of the capture began");
    assert!(gone(&node, id));
}

#[test]
fn the_shed_carries_the_configured_steps_before_the_stop() {
    let node = FakeNode::local_with(|settings| {
        settings.startup_build.reclaim_steps = vec![ReclaimStep::Sync, ReclaimStep::DropCaches];
        settings.startup_build.settle_commands = Vec::new();
    });
    let id = running(&node);
    let operation = OperationId::from_uuid(Uuid::now_v7());
    node.engine()
        .capture_startup(id, operation, None, None)
        .unwrap();
    let script = node.guest.script.lock();
    assert!(script.commands.is_empty());
    let (_, key, steps) = script.reclaims.last().unwrap();
    assert_eq!(
        steps,
        &[
            ReclaimStep::Sync,
            ReclaimStep::DropCaches,
            ReclaimStep::StopReclaim
        ]
    );
    assert_eq!(key, &format!("{operation}:shed"));
}

/// A running build sandbox whose template runs the SDK daemon.
fn running_sdk(node: &FakeNode) -> agentrun_identity::SandboxId {
    let id = sandbox();
    let options = crate::StartOptions {
        start: Some(serde_json::json!({"envd": true, "user": "app"})),
        ..crate::StartOptions::default()
    };
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    id
}

#[test]
fn a_build_with_the_sdk_daemon_runs_one_command_through_it_before_it_settles() {
    let node = FakeNode::new();
    let id = running_sdk(&node);
    let operation = OperationId::from_uuid(Uuid::now_v7());
    node.engine()
        .capture_startup(id, operation, None, None)
        .unwrap();
    let script = node.guest.script.lock();
    let [(sandbox, port, credential, argv), compared @ ..] = script.sdk_commands.as_slice() else {
        panic!("no command of the SDK");
    };
    assert_eq!((*sandbox, *port), (id, crate::envd::SDK_PORT));
    assert_eq!(credential.len(), 64);
    assert_eq!(argv, &["/bin/bash", "-l", "-c", "true"]);
    // What the login profile costs: the same command five times with it and five times without.
    let (login, plain) = compared.split_at(compared.len() / 2);
    assert_eq!((login.len(), plain.len()), (5, 5));
    assert!(login.iter().all(|(.., again)| again == argv));
    assert!(
        plain
            .iter()
            .all(|(.., plain)| plain == &["/bin/bash", "-c", "true"])
    );
    // The settle's command alone ran as root: nothing was looked for.
    assert_eq!(script.commands.len(), 1);
}

#[test]
fn a_build_whose_image_runs_no_sdk_command_fails_and_names_what_is_missing() {
    let missing = |code: i64| {
        Some(CommandEnd::Exited {
            exit_code: code,
            stderr: String::new(),
        })
    };
    let refused = CommandAnswer::Refused("invalid default user: 'app'".to_owned());
    for (end, look, said) in [
        (CommandAnswer::Exited(127), missing(2), "no /bin/bash"),
        (CommandAnswer::Exited(127), missing(3), "no /usr/bin/ionice"),
        // Nothing is missing, or the look says nothing: the daemon's word stands.
        (refused.clone(), missing(0), "invalid default user: 'app'"),
        (refused, missing(127), "invalid default user: 'app'"),
        (CommandAnswer::Exited(1), None, "ended with 1"),
    ] {
        let node = FakeNode::new();
        let id = running_sdk(&node);
        {
            let mut script = node.guest.script.lock();
            script.sdk_command_end = Some(end);
            script.command_end = look;
        }
        let error = node
            .engine()
            .capture_startup(id, OperationId::from_uuid(Uuid::now_v7()), None, None)
            .unwrap_err();
        assert!(matches!(error, EngineError::SdkCommand { .. }), "{error}");
        assert!(error.to_string().contains(said), "{said}: {error}");
        assert!(error.public_detail().unwrap().contains(said));
        assert!(!error.is_retryable(), "the same image fails again");
        assert!(gone(&node, id));
        assert!(node.guest.script.lock().reclaims.is_empty());
    }
}

fn with_steps() -> FakeNode {
    FakeNode::local_with(|settings| {
        settings.startup_build.reclaim_steps = vec![ReclaimStep::Sync];
        settings.startup_build.settle_commands = Vec::new();
    })
}

/// The sheds the driver was asked.
fn sheds(node: &FakeNode) -> usize {
    node.host
        .calls()
        .iter()
        .filter(|call| **call == "shed")
        .count()
}

#[test]
fn the_backend_sheds_after_the_agent_s_steps_only_where_the_plan_names_steps() {
    let node = FakeNode::new();
    let id = running(&node);
    node.engine()
        .capture_startup(id, OperationId::from_uuid(Uuid::now_v7()), None, None)
        .unwrap();
    assert_eq!(sheds(&node), 0, "a stop alone sheds nothing");

    let node = with_steps();
    let id = running(&node);
    node.engine()
        .capture_startup(id, OperationId::from_uuid(Uuid::now_v7()), None, None)
        .unwrap();
    let calls = node.host.calls();
    let shed = calls.iter().position(|call| *call == "shed").unwrap();
    assert!(
        calls[shed..].iter().any(|call| call.contains("snapshot")),
        "the capture follows the shed: {calls:?}"
    );
    assert_eq!(sheds(&node), 1);
}

#[test]
fn a_shed_that_ends_short_goes_on_and_one_in_doubt_fails_the_build() {
    let node = with_steps();
    node.host
        .inject(FakeFault::ShedFails(Disposition::NotApplied));
    let id = running(&node);
    assert!(
        node.engine()
            .capture_startup(id, OperationId::from_uuid(Uuid::now_v7()), None, None)
            .is_ok(),
        "a shed stopped at its bound costs the checkpoint only its size"
    );

    node.host
        .inject(FakeFault::ShedFails(Disposition::Indeterminate));
    let id = running(&node);
    let error = node
        .engine()
        .capture_startup(id, OperationId::from_uuid(Uuid::now_v7()), None, None)
        .unwrap_err();
    assert!(matches!(error, EngineError::Driver { .. }), "{error}");
    assert!(gone(&node, id), "a failed build ends its sandbox");
}

#[test]
fn a_stop_answered_unsupported_passes_and_a_failed_step_fails_the_build() {
    let node = FakeNode::new();
    node.guest
        .script
        .lock()
        .reclaim_answers
        .insert(ReclaimStep::StopReclaim, ReclaimResult::Unsupported);
    let id = running(&node);
    let operation = OperationId::from_uuid(Uuid::now_v7());
    assert!(
        node.engine()
            .capture_startup(id, operation, None, None)
            .is_ok()
    );

    for answer in [ReclaimResult::Failed, ReclaimResult::TimedOut] {
        node.guest
            .script
            .lock()
            .reclaim_answers
            .insert(ReclaimStep::StopReclaim, answer);
        let id = running(&node);
        let error = node
            .engine()
            .capture_startup(id, OperationId::from_uuid(Uuid::now_v7()), None, None)
            .unwrap_err();
        assert!(
            matches!(error, EngineError::StartFailed { .. }),
            "{answer}: {error}"
        );
        assert!(!agentrun_error::ErrorExt::is_retryable(&error));
        assert!(gone(&node, id), "a failed build ends its sandbox");
    }
}

#[test]
fn a_failed_trim_is_logged_and_the_build_goes_on() {
    let node = FakeNode::new();
    node.guest
        .script
        .lock()
        .reclaim_answers
        .insert(ReclaimStep::Fstrim, ReclaimResult::Failed);
    let id = running(&node);
    assert!(
        node.engine()
            .capture_startup(id, OperationId::from_uuid(Uuid::now_v7()), None, None)
            .is_ok()
    );
}

#[test]
fn a_settle_command_whose_end_is_unseen_fails_the_build_and_others_pass() {
    let node = FakeNode::new();
    for end in [
        CommandEnd::Exited {
            exit_code: 2,
            stderr: String::new(),
        },
        CommandEnd::Refused {
            reason: "no root in this tenant".to_owned(),
        },
        CommandEnd::TimedOut,
    ] {
        node.guest.script.lock().command_end = Some(end.clone());
        let id = running(&node);
        assert!(
            node.engine()
                .capture_startup(id, OperationId::from_uuid(Uuid::now_v7()), None, None)
                .is_ok(),
            "{end:?} goes on"
        );
    }
    node.guest.script.lock().command_end = Some(CommandEnd::Unseen {
        reason: "the stream closed".to_owned(),
    });
    let id = running(&node);
    let error = node
        .engine()
        .capture_startup(id, OperationId::from_uuid(Uuid::now_v7()), None, None)
        .unwrap_err();
    assert!(matches!(error, EngineError::StartFailed { .. }), "{error}");
    assert!(gone(&node, id));
}

#[test]
fn a_build_sandbox_lives_its_budget_plus_the_grace() {
    let policy = build_lifecycle(Duration::from_millis(60_500));
    assert_eq!(policy.ttl_secs, Some(61 + BUILD_GRACE.as_secs()));
    assert_eq!(policy.on_expiry, agentrun_node_store::ExpiryAction::Kill);
    assert!(!policy.auto_resume);
    assert_eq!(policy.idle_timeout_secs, Some(0));
}

#[test]
fn a_build_s_work_is_its_commands_and_its_hook_for_their_whole_time() {
    assert_eq!(build_work(None, None), Duration::ZERO);
    let start = serde_json::json!({
        "prime": [{"argv": ["/bin/a"], "timeout_ms": 20_000}],
        "hooks": {"before_checkpoint": {"timeout_ms": 40_000}},
    });
    let prime = crate::StartupPrime::of(&start).unwrap();
    assert_eq!(
        build_work(Some(&start), prime.as_ref()),
        Duration::from_secs(60)
    );
}

#[test]
fn the_build_settings_come_from_the_node_file() {
    let mut template = agentrun_node_config::TemplateSettings::default();
    let reclaim = agentrun_node_config::ReclaimSettings::default();
    let settings = StartupBuildSettings::from_config(&template, &reclaim).unwrap();
    assert_eq!(settings, StartupBuildSettings::default());
    template.startup_reclaim.steps = vec!["sync".to_owned(), "compact_memory".to_owned()];
    template.startup_settle.wait_ms = 0;
    let settings = StartupBuildSettings::from_config(&template, &reclaim).unwrap();
    assert_eq!(
        settings.reclaim_steps,
        [ReclaimStep::Sync, ReclaimStep::CompactMemory]
    );
    assert_eq!(settings.settle_wait, Duration::ZERO);
    for refused in ["stop_reclaim", "fstrim", "nap"] {
        template.startup_reclaim.steps = vec![refused.to_owned()];
        assert!(
            StartupBuildSettings::from_config(&template, &reclaim).is_err(),
            "{refused}"
        );
    }
}
