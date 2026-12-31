#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_domain::Size;
use agentrun_error::Disposition;
use agentrun_node_store::{NodeState, SandboxRole};

use crate::entry::StartOptions;
use crate::metrics::StartupShort;
use crate::subsystems::TemplateHooks;
use crate::testing::{FakeFault, FakeNode, TEMPLATE, sandbox};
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
fn a_start_from_the_checkpoint_keeps_the_template_s_variables_beneath_its_own() {
    let node = FakeNode::new();
    let engine = node.engine();
    engine
        .build_startup(TEMPLATE, Size::new(1, 512).unwrap())
        .unwrap();
    let map = |entries: &[(&str, &str)]| -> std::collections::BTreeMap<String, String> {
        (entries.iter())
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    };
    node.guest.script.lock().checkpoint_environment = map(&[("PORT", "8080"), ("MODE", "built")]);
    let id = sandbox();
    let mut request = node.boot_request(id);
    request.source = StartSource::Startup {
        template: TEMPLATE.to_owned(),
    };
    let options = StartOptions {
        environment: map(&[("MODE", "mine"), ("TOKEN", "t")]),
        ..StartOptions::default()
    };
    let created = engine.create_with_options(request, options).unwrap();
    let whole = map(&[("MODE", "mine"), ("PORT", "8080"), ("TOKEN", "t")]);
    assert_eq!(node.guest.script.lock().environments[&id].2, whole);
    // The row names them all, and a boot over the disks delivers them all again.
    let entry = created.sandbox.entry();
    let view = crate::entry::environment::environment_of(entry)
        .unwrap()
        .unwrap();
    assert_eq!(view.names, whole.keys().cloned().collect::<Vec<_>>());
    let boot = crate::entry::disk_pause::BootRecord::of(&entry.record)
        .unwrap()
        .unwrap();
    assert_eq!(boot.environment, Some(whole));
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

#[test]
fn a_build_whose_guest_does_less_than_asked_is_counted_and_kept() {
    use agentrun_guest_wire::operations::{ReclaimResult, ReclaimStep};
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.startup_build.reclaim_steps = vec![ReclaimStep::DropCaches];
    });
    let counted = |short| crate::METRICS.startup_builds_short_total.get(short);
    let before = [StartupShort::NoReclaim, StartupShort::PagesKept].map(counted);
    (node.guest.script.lock())
        .reclaim_answers
        .insert(ReclaimStep::StopReclaim, ReclaimResult::Unsupported);
    node.host
        .inject(FakeFault::ShedFails(Disposition::NotApplied));
    let engine = node.engine();
    let built = engine
        .build_startup(TEMPLATE, Size::new(1, 512).unwrap())
        .unwrap();
    assert!(engine.holds_artifact(&built.artifact_id));
    assert!(counted(StartupShort::NoReclaim) > before[0]);
    assert!(counted(StartupShort::PagesKept) > before[1]);
}

fn role_of(node: &FakeNode, id: agentrun_identity::SandboxId) -> Option<Option<SandboxRole>> {
    node.engine()
        .store()
        .live_rows()
        .iter()
        .find(|row| row.sandbox_id == id)
        .map(|row| row.record.role)
}

#[test]
fn a_restart_ends_every_build_sandbox_before_the_node_serves() {
    let mut node = FakeNode::new();
    let build = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(build),
            StartOptions {
                role: Some(SandboxRole::Build),
                ..StartOptions::default()
            },
        )
        .unwrap();
    assert_eq!(role_of(&node, build), Some(Some(SandboxRole::Build)));
    let tenant = sandbox();
    node.engine().create(node.boot_request(tenant)).unwrap();
    assert_eq!(role_of(&node, tenant), Some(None));

    node.restart();
    assert!(node.host.live_of(build).is_empty(), "the build's VMM ended");
    assert_eq!(role_of(&node, build), None, "the build's row went");
    // A tenant's sandbox is recovered as it was.
    assert_eq!(
        node.engine().get(tenant).unwrap().state(),
        NodeState::Running
    );
    assert_eq!(node.host.live_of(tenant).len(), 1);
}

#[test]
fn a_build_sandbox_a_failed_end_left_carries_its_role_to_the_restart() {
    let mut node = FakeNode::new();
    // The build's end of its sandbox fails: its row stays, with its role.
    node.host.inject(FakeFault::KillSurvives);
    node.engine()
        .build_startup(TEMPLATE, Size::new(1, 512).unwrap())
        .unwrap();
    let left: Vec<_> = node
        .engine()
        .store()
        .live_rows()
        .iter()
        .filter(|row| row.record.role == Some(SandboxRole::Build))
        .map(|row| row.sandbox_id)
        .collect();
    assert_eq!(left.len(), 1, "the build sandbox's row stays");
    assert!(!node.host.live_of(left[0]).is_empty());

    node.restart();
    assert!(
        node.host.live_of(left[0]).is_empty(),
        "the restart ended it"
    );
    assert_eq!(role_of(&node, left[0]), None);
    // The checkpoint the build sealed stays.
    assert!(node.engine().startup_artifact(TEMPLATE).is_ok());
}

#[test]
fn a_build_that_would_fill_its_images_refuses_hydrate_false() {
    use super::{BuildImages, ImageFacts};

    let facts = |pmem, every_image_decoded, pmem_over_served_device| ImageFacts {
        pmem,
        every_image_decoded,
        pmem_over_served_device,
    };
    for hydrate in [true, false] {
        assert_eq!(
            facts(false, false, false).build_images(hydrate).unwrap(),
            BuildImages::Drives
        );
        assert_eq!(
            facts(true, true, false).build_images(hydrate).unwrap(),
            BuildImages::Decoded
        );
        assert_eq!(
            facts(true, false, true).build_images(hydrate).unwrap(),
            BuildImages::ServedDevices
        );
    }
    assert_eq!(
        facts(true, false, false).build_images(true).unwrap(),
        BuildImages::Filled
    );
    let refused = facts(true, false, false).build_images(false).unwrap_err();
    assert!(
        matches!(refused, EngineError::Unsupported { .. }),
        "{refused}"
    );
    assert!(!agentrun_error::ErrorExt::is_retryable(&refused));
}

#[test]
fn this_node_maps_a_build_s_images_as_drives_and_refuses_no_hydrate() {
    let node = FakeNode::new();
    let facts = node.engine().startup_image_facts();
    assert!(!facts.pmem, "the node lays images out as drives");
    assert!(facts.every_image_decoded, "its pull decodes every image");
    assert_eq!(
        facts.build_images(false).unwrap(),
        super::BuildImages::Drives
    );
}
