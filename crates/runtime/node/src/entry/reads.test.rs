#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::TenantId;

use super::BindingPhase;
use crate::testing::{FakeNode, mutation};
use crate::{EngineError, PauseRequest};

#[test]
fn a_running_sandbox_reads_its_binding_usage_and_exports() {
    let node = FakeNode::new();
    let id = node.create();
    let engine = node.engine();
    let binding = engine.network_binding(id).unwrap();
    let run = engine.get(id).unwrap().execution_id().unwrap();
    assert_eq!(binding.run_id, run);
    assert_eq!(binding.phase, BindingPhase::Applied);
    assert_eq!(
        (
            binding.desired_revision,
            binding.active_revision,
            binding.last_applied_revision,
            binding.recorded_revision
        ),
        (1, Some(1), 1, 1)
    );
    let usage = engine.usage(id).unwrap();
    assert_eq!(usage.execution_id, run);
    assert!(usage.memory_bytes > 0);
    assert_eq!(usage.guest.unwrap().process_count, 1);
    let exports = engine.exports(id).unwrap();
    assert!(exports.export_path.is_none() && exports.exports.is_empty());
}

#[test]
fn a_silent_guest_leaves_its_part_of_usage_out() {
    let node = FakeNode::new();
    let id = node.create();
    let backend = node.engine().get(id).unwrap().backend_id().unwrap();
    node.host.set_silent(backend, true);
    let usage = node.engine().usage(id).unwrap();
    assert!(usage.guest.is_none());
    assert!(usage.cpu_usec > 0);
}

#[test]
fn a_paused_sandbox_has_no_run_to_read() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine()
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
    assert!(matches!(
        node.engine().network_binding(id),
        Err(EngineError::Conflict { .. })
    ));
    assert!(matches!(
        node.engine().usage(id),
        Err(EngineError::Conflict { .. })
    ));
    // The exports are the row's, paused or not.
    assert!(node.engine().exports(id).unwrap().exports.is_empty());
}

#[test]
fn a_tenant_reads_its_own_snapshots_only() {
    let node = FakeNode::new();
    let artifact = crate::entry::publish::tests::snapshot(&node);
    let tenant = artifact.tenant();
    let listed = node.engine().snapshots(tenant).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].artifact_id, artifact);
    assert!(listed[0].disk_mib > 0);
    let one = node
        .engine()
        .snapshot_of(tenant, artifact)
        .unwrap()
        .unwrap();
    assert_eq!(one, listed[0]);
    let other = TenantId::parse("zzzzzzzz").unwrap();
    assert!(node.engine().snapshots(other).unwrap().is_empty());
    assert!(
        node.engine()
            .snapshot_of(other, artifact)
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_running_sandbox_answers_its_sentries_dumps() {
    let node = FakeNode::new();
    let id = node.create();
    let all = node.engine().sentry_dumps(id, None).unwrap();
    assert_eq!(all.len(), 1);
    assert!(all[0].container.is_none());
    let some = node
        .engine()
        .sentry_dumps(id, Some(vec!["web".into(), "db".into()]))
        .unwrap();
    assert_eq!(some.len(), 2);
    let backend = node.engine().get(id).unwrap().backend_id().unwrap();
    node.host.set_silent(backend, true);
    assert!(matches!(
        node.engine().sentry_dumps(id, None),
        Err(EngineError::GuestNotReady { .. })
    ));
}
