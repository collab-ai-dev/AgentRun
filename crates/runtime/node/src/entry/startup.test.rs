#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_domain::Size;
use agentrun_node_store::NodeState;

use crate::testing::{FakeNode, TEMPLATE, sandbox};
use crate::{EngineError, StartSource};

#[test]
fn a_startup_build_captures_the_template_and_a_start_restores_it() {
    let node = FakeNode::new();
    let engine = node.engine();
    // Until a build ran, a start from the startup checkpoint is not ready.
    assert!(matches!(
        engine.startup_artifact(TEMPLATE),
        Err(EngineError::SnapshotNotReady { .. })
    ));
    let size = Size::new(1, 512).unwrap();
    let built = engine.build_startup(TEMPLATE, size).unwrap();
    assert_eq!((built.vcpus, built.mem_mib), (1, 512));
    assert_eq!(
        engine.startup_artifact(TEMPLATE).unwrap(),
        built.artifact_id
    );
    assert!(engine.holds_artifact(&built.artifact_id));
    // The build settled and shed its guest before the capture.
    {
        let script = node.guest.script.lock();
        assert!(!script.commands.is_empty(), "the settle ran");
        assert!(
            script.reclaims.iter().any(|(_, _, steps)| steps.last()
                == Some(&agentrun_guest_wire::operations::ReclaimStep::StopReclaim)),
            "the shed stopped the guest's reclaim"
        );
    }
    // The build's sandbox is gone; only the checkpoint stays.
    assert!(
        engine
            .store()
            .live_rows()
            .iter()
            .all(|row| row.state != NodeState::Running),
        "the build ended its sandbox"
    );
    let id = sandbox();
    let mut request = node.boot_request(id);
    request.source = StartSource::Startup {
        template: TEMPLATE.to_owned(),
    };
    let created = engine.create(request).unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    assert_eq!(
        created.sandbox.entry().record.start.checkpoint,
        Some(built.artifact_id)
    );
    // A later build replaces the checkpoint and releases the earlier one.
    let again = engine
        .build_startup(TEMPLATE, Size::new(2, 1_024).unwrap())
        .unwrap();
    assert_ne!(again.artifact_id, built.artifact_id);
    assert_eq!(
        engine.startup_artifact(TEMPLATE).unwrap(),
        again.artifact_id
    );
    assert!(!engine.holds_artifact(&built.artifact_id));
}

#[test]
fn a_build_of_an_unknown_template_or_one_that_runs_is_refused() {
    let node = FakeNode::new();
    let engine = node.engine();
    let size = Size::new(1, 512).unwrap();
    assert!(matches!(
        engine.build_startup("absent", size),
        Err(EngineError::TemplateNotFound { .. })
    ));
    engine
        .core
        .startup_builds
        .lock()
        .insert(TEMPLATE.to_owned());
    let busy = engine.build_startup(TEMPLATE, size).unwrap_err();
    assert!(agentrun_error::ErrorExt::is_retryable(&busy), "{busy}");
    engine.core.startup_builds.lock().clear();
    assert!(engine.build_startup(TEMPLATE, size).is_ok());
}

#[test]
fn the_trim_and_the_shed_are_requests_the_agent_wire_takes() {
    use agentrun_guest_wire::operations::validate::validate;
    use agentrun_guest_wire::operations::{AgentRequest, ReclaimStep};

    use super::{StartupBuildSettings, shed_request, trim_request};

    let checked = |request: agentrun_guest_wire::ReclaimGuestRequest| {
        let value = serde_json::to_value(AgentRequest::ReclaimGuest(request)).unwrap();
        validate("AgentRequest", &value).unwrap().unwrap();
    };
    let mut plan = StartupBuildSettings::default();
    let trim = trim_request(4, &plan);
    assert_eq!(
        (trim.steps.as_slice(), trim.step_budget_ms),
        ([ReclaimStep::Fstrim].as_slice(), 1_000)
    );
    checked(trim);
    let shed = shed_request(4, &plan);
    assert_eq!(shed.steps, [ReclaimStep::StopReclaim]);
    assert_eq!(shed.step_budget_ms, 5_000);
    checked(shed);
    plan.reclaim_steps = vec![ReclaimStep::DropCaches];
    plan.reclaim_step_budget = std::time::Duration::from_secs(600);
    let shed = shed_request(4, &plan);
    assert_eq!(
        shed.steps,
        [ReclaimStep::DropCaches, ReclaimStep::StopReclaim]
    );
    assert_eq!(shed.step_budget_ms, 60_000, "the wire's ceiling");
    checked(shed);
}
