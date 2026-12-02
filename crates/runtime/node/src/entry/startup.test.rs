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
