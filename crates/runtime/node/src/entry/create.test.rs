#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_error::Disposition;
use agentrun_launch::{RefusalCode, RefusalSubject};
use agentrun_node_store::NodeState;

use crate::KillOutcome;
use crate::subsystems::TemplateHooks;
use crate::testing::{
    FakeFault, FakeNode, LIVE_PROVIDER, live_mount, live_mounts, mounted, mutation, sandbox,
};

fn node(max: u32) -> FakeNode {
    // Live mounts write no file of the plane's directories.
    let dir = tempfile::tempdir().unwrap();
    FakeNode::with_mounts(TemplateHooks::default(), live_mounts(dir.path(), max))
}

#[test]
fn a_create_sets_up_its_live_mounts_and_the_guest_mounts_them() {
    let node = node(4);
    let id = sandbox();
    let created = node
        .engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    let script = node.guest.script.lock();
    assert_eq!(script.mounted.len(), 1);
    assert_eq!(script.mounted[0].0, id);
    drop(script);
    // The run's live mounts make it a sandbox a pause may detach and reattach.
    assert!(matches!(
        node.engine().kill(id, mutation()).unwrap(),
        KillOutcome::Ended(_)
    ));
}

#[test]
fn a_provider_with_no_room_refuses_the_create_until_a_sandbox_gives_its_room_back() {
    let node = node(1);
    let first = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(first),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap();
    let second = sandbox();
    let options = mounted(vec![live_mount("data", "/data", "vol-b")]);
    let error = node
        .engine()
        .create_with_options(node.boot_request(second), options.clone())
        .unwrap_err();
    let refusal = error.refusal().unwrap();
    assert_eq!(refusal.code(), RefusalCode::CapacityUnavailable);
    assert_eq!(
        refusal.subject(),
        Some(&RefusalSubject::MountProvider(LIVE_PROVIDER.to_owned()))
    );
    assert!(node.engine().get(second).is_err(), "nothing was written");
    node.engine().kill(first, mutation()).unwrap();
    node.engine()
        .create_with_options(node.boot_request(second), options)
        .unwrap();
}

#[test]
fn a_start_that_fails_gives_its_live_mounts_back() {
    let node = node(1);
    node.host
        .inject(FakeFault::CreateFails(Disposition::NotApplied));
    let id = sandbox();
    let options = mounted(vec![live_mount("data", "/data", "vol-a")]);
    assert!(
        node.engine()
            .create_with_options(node.boot_request(id), options.clone())
            .is_err()
    );
    // The room the failed start held is free again.
    let again = sandbox();
    node.engine()
        .create_with_options(node.boot_request(again), options)
        .unwrap();
}

#[test]
fn a_node_with_no_mount_plane_refuses_live_mounts_as_infeasible() {
    let node = FakeNode::new();
    let error = node
        .engine()
        .create_with_options(
            node.boot_request(sandbox()),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap_err();
    assert_eq!(
        error.refusal().unwrap().code(),
        RefusalCode::NodeInfeasible,
        "{error}"
    );
}

#[test]
fn a_restore_binds_live_mounts_too() {
    let node = node(4);
    let source = node.create();
    let artifact = node
        .engine()
        .snapshot(
            source,
            crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let id = sandbox();
    let mut request = node.boot_request(id);
    request.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    node.engine()
        .create_with_options(request, mounted(vec![live_mount("data", "/data", "vol-a")]))
        .unwrap();
    assert_eq!(node.guest.script.lock().mounted.len(), 1);
}

/// A node over a fresh adapter of `adapter`'s plane: what a restarted process holds before it
/// reads anything back.
fn restarted(node: &mut FakeNode, adapter: &std::sync::Arc<crate::subsystems::PlaneMounts>) {
    let fresh = std::sync::Arc::new(crate::subsystems::PlaneMounts::new(std::sync::Arc::clone(
        adapter.plane(),
    )));
    // The daemon reads the ledger back before inventory.
    fresh.recover().unwrap();
    node.mounts = Some(std::sync::Arc::clone(&fresh) as _);
    node.restart();
}

#[test]
fn a_paused_sandbox_s_live_mounts_and_their_policy_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    let mut node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap();
    node.engine()
        .pause(
            id,
            crate::PauseRequest {
                mutation: mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            },
        )
        .unwrap();
    // The pause released the servers: the ledger holds nothing of the sandbox now.
    assert!(adapter.plane().ledger().attachments().unwrap().is_empty());
    let before = node.guest.script.lock().mounted.len();
    restarted(&mut node, &adapter);
    // The resume acquires the live mounts again from the row, and the guest mounts them.
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(node.guest.script.lock().mounted.len(), before + 1);
    assert_eq!(adapter.plane().ledger().attachments().unwrap().len(), 1);
}

#[test]
fn a_running_sandbox_s_capture_policy_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    let mut node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    let mut options = mounted(vec![live_mount("data", "/data", "vol-a")]);
    options.mounts.live_fs = Some(agentrun_mounts::LiveFsCapture::RemountOnResume);
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    let fresh = std::sync::Arc::new(crate::subsystems::PlaneMounts::new(std::sync::Arc::clone(
        adapter.plane(),
    )));
    fresh.recover().unwrap();
    // The ledger keeps no policy: read back alone, the sandbox takes the default.
    assert_eq!(
        fresh.policy_of(&id),
        Some(agentrun_mounts::LiveFsCapture::DetachOnPause)
    );
    node.mounts = Some(std::sync::Arc::clone(&fresh) as _);
    node.restart();
    assert_eq!(
        fresh.policy_of(&id),
        Some(agentrun_mounts::LiveFsCapture::RemountOnResume),
        "the row restores the policy its start named"
    );
}

#[test]
fn the_mounts_of_a_sandbox_whose_row_went_are_torn_down_at_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 1);
    let mut node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap();
    // The row goes while nothing tears its mounts down (a crash between the two).
    node.engine()
        .store()
        .shard_for(&id)
        .write(agentrun_node_store::WriterUse::Step, |txn| {
            txn.delete_row(&id)
        })
        .unwrap();
    assert_eq!(adapter.plane().ledger().attachments().unwrap().len(), 1);
    restarted(&mut node, &adapter);
    assert!(adapter.plane().ledger().attachments().unwrap().is_empty());
}

#[test]
fn a_cold_boot_takes_its_class_age_and_only_a_restored_best_effort_guest_is_told_its_own() {
    use agentrun_domain::SandboxClass;
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.classes.best_effort.reclaim_min_age_ms = 4_000;
        settings.classes.latency_sensitive.reclaim_min_age_ms = 20_000;
    });
    let source = node.create();
    let mut best_effort = node.boot_request(sandbox());
    best_effort.class = SandboxClass::BestEffort;
    node.engine().create(best_effort).unwrap();
    let ages: Vec<u64> = node
        .host
        .boot_lines()
        .iter()
        .map(|line| line.reclaim_min_age_ms)
        .collect();
    assert_eq!(
        ages,
        [20_000, 4_000],
        "each cold boot carries its class's age"
    );
    let artifact = node
        .engine()
        .snapshot(
            source,
            crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let mut restored = Vec::new();
    for class in [SandboxClass::BestEffort, SandboxClass::LatencySensitive] {
        let id = sandbox();
        let mut request = node.boot_request(id);
        request.class = class;
        request.source = crate::StartSource::Checkpoint {
            artifact_id: artifact,
        };
        node.engine().create(request).unwrap();
        restored.push(id);
    }
    assert_eq!(
        node.guest.script.lock().reclaim_ages,
        [(restored[0], Some(4_000)), (restored[1], None)],
        "a latency-sensitive guest keeps the age its line booted with"
    );
    assert_eq!(node.host.boot_lines().len(), 2, "a restore boots no line");
}
