#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_error::{BoxError, Disposition, ErrorExt, HttpStatus, InternalCode, StatusCode};
use agentrun_launch::{RefusalCode, RefusalSubject};
use agentrun_mounts::declaration::{Declaration, ScratchFs, ScratchSpec, Source};
use agentrun_node_store::NodeState;

use crate::subsystems::TemplateHooks;
use crate::testing::{
    FakeFault, FakeLiveProvider, FakeNode, LIVE_PROVIDER, host_failure, live_mount,
    live_mount_with_secret, live_mounts, live_mounts_of, mounted, mutation, sandbox,
};
use crate::{EngineError, KillOutcome};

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

/// A node whose live provider `s3` serves one mount, and the provider.
fn node_of_one_mount() -> (FakeNode, std::sync::Arc<FakeLiveProvider>) {
    let provider = std::sync::Arc::new(FakeLiveProvider::default());
    // Live mounts write no file of the plane's directories.
    let dir = tempfile::tempdir().unwrap();
    let mounts = live_mounts_of(dir.path(), 1, std::sync::Arc::clone(&provider));
    (
        FakeNode::with_mounts(TemplateHooks::default(), mounts),
        provider,
    )
}

/// A create of `options` that failed left nothing: the answer says so, the node runs nothing of
/// it and the next create has its room and its charge.
fn left_nothing(node: &FakeNode, id: agentrun_identity::SandboxId, error: &EngineError) {
    assert_eq!(error.disposition(), Disposition::NotApplied, "{error}");
    assert!(node.host.live_of(id).is_empty(), "no VM of the start runs");
    let again = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(again),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap();
}

/// The store of a mount is down: the create fails at once, as the host's, and another node may
/// start the sandbox.
#[test]
fn a_provider_that_fails_ends_the_create_with_nothing_left() {
    let (node, provider) = node_of_one_mount();
    provider
        .failures
        .lock()
        .push_back(host_failure("connection refused"));
    let id = sandbox();
    let error = node
        .engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::BackingFailed),
        "{error}"
    );
    left_nothing(&node, id, &error);
}

/// What the request names wrong is answered as the request's, and not as a fault of the host.
/// Placement keeps every create of the provider that a refusal names away from the node.
#[test]
fn a_refusal_names_a_provider_only_where_the_node_does_not_serve_it() {
    let node = node(1);
    let refused = |mounts: Vec<Declaration>| {
        let error = node
            .engine()
            .create_with_options(node.boot_request(sandbox()), mounted(mounts))
            .unwrap_err();
        let refusal = error.refusal().unwrap();
        assert_eq!(refusal.code(), RefusalCode::NodeInfeasible, "{error}");
        refusal.subject().cloned()
    };
    let mut elsewhere = live_mount("data", "/data", "vol-a").fields().clone();
    let Source::Provider(live) = &mut elsewhere.source else {
        unreachable!("a live mount")
    };
    live.provider = agentrun_domain::ProviderName::parse("elsewhere").unwrap();
    let good = || live_mount("ours", "/ours", "vol-b");
    assert_eq!(
        refused(vec![good(), Declaration::new(elsewhere).unwrap()]),
        Some(RefusalSubject::MountProvider("elsewhere".to_owned()))
    );
    // The provider is served here; the disk beside its mount is not.
    let mut disk = live_mount("cache", "/cache", "vol-c").fields().clone();
    disk.source = Source::Ephemeral(ScratchSpec {
        keeps_versions: false,
        from_version: None,
        size_bytes: 1 << 50,
        fs: ScratchFs::Ext4,
        owner: None,
        mode: None,
    });
    assert_eq!(refused(vec![good(), Declaration::new(disk).unwrap()]), None);
}

#[test]
fn a_mount_no_node_can_serve_is_the_request_s_fault() {
    let (node, provider) = node_of_one_mount();
    // The provider's store refuses the bucket.
    provider
        .failures
        .lock()
        .push_back(BoxError::new(EngineError::invalid("no such bucket")));
    let refused = sandbox();
    let error = node
        .engine()
        .create_with_options(
            node.boot_request(refused),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::BAD_REQUEST, "{error}");
    assert!(!error.is_retryable());

    // The credential it names is not there.
    let id = sandbox();
    let error = node
        .engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![live_mount_with_secret(
                "data", "/data", "vol-a", "absent",
            )]),
        )
        .unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::BAD_REQUEST, "{error}");
    left_nothing(&node, id, &error);
}

/// The VM ran and was proven ended: the failure of the step is one with nothing left.
#[test]
fn a_step_that_fails_after_the_vm_started_leaves_nothing_once_the_vm_ended() {
    let node = FakeNode::new();
    node.network
        .refuse_hand_over
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let id = sandbox();
    let error = node.engine().create(node.boot_request(id)).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied, "{error}");
    assert!(node.host.live_of(id).is_empty());
    node.network
        .refuse_hand_over
        .store(false, std::sync::atomic::Ordering::SeqCst);
    node.engine().create(node.boot_request(sandbox())).unwrap();
}

/// The VM outlives its kill: whatever ended the start, no other node may start the sandbox.
#[test]
fn a_failed_start_whose_vm_would_not_end_is_ambiguous() {
    let node = FakeNode::new();
    node.host.inject(FakeFault::GuestSilent);
    node.host.inject(FakeFault::KillSurvives);
    let id = sandbox();
    let error = node.engine().create(node.boot_request(id)).unwrap_err();
    assert!(matches!(error, EngineError::Ambiguous { create: true, .. }));
    assert_eq!(error.disposition(), Disposition::Indeterminate);
    assert!(!error.is_retryable());
    let row = node.engine().store().row_any(&id).unwrap().unwrap();
    assert_eq!(row.state, NodeState::Quarantined);
}

/// The row of an unwound start stays where the store refuses its removal: its effect is open.
#[test]
fn a_start_whose_row_cannot_be_removed_stays_indeterminate() {
    let (node, provider) = node_of_one_mount();
    provider
        .failures
        .lock()
        .push_back(host_failure("connection refused"));
    let id = sandbox();
    agentrun_node_store::testkit::run_beside(
        node.engine().store().shard_for(&id).path(),
        "CREATE TRIGGER keep BEFORE DELETE ON sandboxes BEGIN SELECT RAISE(ABORT, 'kept'); END;",
    )
    .unwrap();
    let error = node
        .engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate, "{error}");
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
fn a_pause_under_remount_on_resume_releases_the_servers_after_its_capture() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    let mut options = mounted(vec![live_mount("data", "/data", "vol-a")]);
    options.mounts.live_fs = Some(agentrun_mounts::LiveFsCapture::RemountOnResume);
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    assert_eq!(adapter.plane().ledger().attachments().unwrap().len(), 1);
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
    // The capture stopped the VM: its mounts' servers uploaded what they held and stopped.
    assert!(adapter.plane().ledger().attachments().unwrap().is_empty());
    assert!(adapter.plane().ledger().sessions().unwrap().is_empty());
    // The sandbox kept its room: its resume here acquires them again.
    node.engine().resume(id, mutation()).unwrap();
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
fn a_cold_boot_takes_its_class_age_and_every_restored_guest_is_told_its_own() {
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
        [(restored[0], 4_000), (restored[1], 20_000)],
        "a guest's memory holds the age of the guest that was captured"
    );
    assert_eq!(node.host.boot_lines().len(), 2, "a restore boots no line");
}

fn ask(after_secs: u32) -> Option<agentrun_domain::IdleReclaimAsk> {
    agentrun_domain::IdleReclaimAsk::checked(after_secs, None, Some(20)).unwrap()
}

/// What the last hello of the guest of `id` said: how often it looks at its free lists, and how
/// long its workload rests before its caches go.
fn said(node: &FakeNode, id: agentrun_identity::SandboxId) -> (Option<u32>, Option<u32>) {
    let script = node.guest.script.lock();
    let (_, settings) = (script.settings.iter().rev())
        .find(|(told, _)| *told == id)
        .unwrap();
    let idle = settings.idle_reclaim.map(|idle| idle.after_secs);
    (settings.trim_free_lists_secs, idle)
}

/// A restored guest's memory holds what the captured guest was told: another sandbox's ask would
/// make its commands slower, and nothing in its record would say why.
#[test]
fn every_start_says_what_its_guest_does_at_rest_and_a_restore_also_that_it_does_not() {
    let mut node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.trim_free_lists_secs = 0;
    });
    let plain = node.create();
    assert_eq!(said(&node, plain), (Some(0), None), "never is said too");
    let asks = sandbox();
    let options = crate::StartOptions {
        idle_reclaim: ask(60),
        ..crate::StartOptions::default()
    };
    let request = node.boot_request(asks);
    (node.engine().create_with_options(request, options.clone())).unwrap();
    assert_eq!(said(&node, asks), (Some(0), Some(60)));
    let snapshot = crate::SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    };
    let artifact_id = node.engine().snapshot(asks, snapshot).unwrap().artifact_id;
    // Another interval of the node leaves its checkpoints as good as they were.
    node.settings.trim_free_lists_secs = 10;
    node.restart();
    for (options, idle) in [(crate::StartOptions::default(), 0), (options, 60)] {
        let id = sandbox();
        let mut request = node.boot_request(id);
        request.source = crate::StartSource::Checkpoint { artifact_id };
        let created = (node.engine())
            .create_with_options(request, options.clone())
            .unwrap();
        assert_eq!(said(&node, id), (Some(10), Some(idle)));
        let record = &created.sandbox.entry().record;
        assert_eq!(record.idle_reclaim, options.idle_reclaim);
    }
}

#[test]
fn a_resume_and_a_rollback_say_what_the_row_asks() {
    let node = FakeNode::new();
    for (asked, idle) in [(None, 0), (ask(60), 60)] {
        let id = sandbox();
        let options = crate::StartOptions {
            idle_reclaim: asked,
            ..crate::StartOptions::default()
        };
        let request = node.boot_request(id);
        node.engine().create_with_options(request, options).unwrap();
        let pause = crate::PauseRequest {
            mutation: mutation(),
            filesystem_only: false,
            drop_page_cache: true,
            hook_timeout_ms: None,
            archived: false,
        };
        node.engine().pause(id, pause).unwrap();
        node.guest.script.lock().settings.clear();
        node.engine().resume(id, mutation()).unwrap();
        assert_eq!(said(&node, id), (Some(10), Some(idle)));
    }
}

#[test]
fn a_guest_that_cannot_is_told_nothing_and_an_ask_of_it_starts_no_vmm() {
    let node = FakeNode::new();
    let mut old = crate::subsystems::StartAssembly::resolve_template(
        &*node.assembly,
        crate::testing::TEMPLATE,
    )
    .unwrap();
    old.spec.tools.agent_wire.minor = 6;
    node.assembly.pulled.lock().push((old, None));
    let options = crate::StartOptions {
        idle_reclaim: ask(60),
        ..crate::StartOptions::default()
    };
    let refused = sandbox();
    let before = node.host.calls();
    let error = node
        .engine()
        .create_with_options(node.boot_request(refused), options.clone())
        .unwrap_err();
    assert!(matches!(error, EngineError::Unsupported { .. }), "{error}");
    assert!(node.engine().get(refused).is_err(), "no row was written");
    assert_eq!(node.host.calls(), before, "the driver was asked nothing");
    let plain = node.create();
    assert_eq!(said(&node, plain), (None, None));
    let snapshot = crate::SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    };
    let artifact_id = (node.engine().snapshot(plain, snapshot))
        .unwrap()
        .artifact_id;
    for (options, starts) in [(options, false), (crate::StartOptions::default(), true)] {
        let id = sandbox();
        let mut request = node.boot_request(id);
        request.source = crate::StartSource::Checkpoint { artifact_id };
        let created = node.engine().create_with_options(request, options);
        assert_eq!(created.is_ok(), starts, "{created:?}");
        if starts {
            assert_eq!(said(&node, id), (None, None));
        }
    }
}

/// Each start that somebody waits for is one, for its whole length and however it ends: the
/// driver's pool and the network's stock hear of the same ones. A build of stock is none.
#[test]
fn every_start_but_a_build_of_stock_is_told_to_both_refills_until_it_ends() {
    const STOCK: &str = "boot:t0a1b2c3:none:2x2048:none.1:latency_sensitive:unlimited";
    let node = FakeNode::new();
    let id = sandbox();
    let mut begun = 0;
    let mut told = |what: &str, starts: u64| {
        begun += starts;
        assert_eq!(node.host.hot_work(), (begun, begun, begun.min(1)), "{what}");
        assert_eq!(*node.network.starts.lock(), (begun, begun), "{what}");
        node.host.starts_hot().last().copied()
    };
    node.engine().create(node.boot_request(id)).unwrap();
    assert_eq!(told("a create", 1), Some(true));
    let pause = || {
        let request = crate::PauseRequest {
            mutation: mutation(),
            filesystem_only: false,
            drop_page_cache: false,
            hook_timeout_ms: None,
            archived: false,
        };
        node.engine().pause(id, request).unwrap();
    };
    pause();
    let failure = FakeFault::RestoreFails(Disposition::NotApplied);
    node.host.inject(failure);
    node.engine().resume(id, mutation()).unwrap_err();
    assert_eq!(told("a resume that fails", 1), Some(true));
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(told("a resume", 1), Some(true));

    let snapshot = crate::SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    };
    let snapshot = node.engine().snapshot(id, snapshot).unwrap();
    assert_eq!(told("a snapshot starts no VM", 0), Some(true));
    let rollback = crate::RollbackRequest {
        mutation: mutation(),
        artifact_id: snapshot.artifact_id,
    };
    node.engine().rollback(id, rollback).unwrap();
    assert_eq!(told("a rollback", 1), Some(true));

    let stock = || crate::entry::warm::warm_request(node.boot_request(sandbox()), STOCK);
    node.engine().build_warm(stock()).unwrap();
    assert_eq!(told("a build of stock", 0), Some(false));
    let take = || crate::TakeRequest {
        operation_id: agentrun_identity::OperationId::new_create(),
        target_instance: None,
        tenant: crate::testing::tenant(),
        key: STOCK.to_owned(),
        offered: None,
        budget: std::time::Duration::from_secs(5),
        lifecycle: crate::LifecyclePolicy::default(),
        labels: Default::default(),
        metadata: Default::default(),
        restart_application: false,
    };
    node.engine().take(take()).unwrap();
    assert_eq!(told("a take of running stock", 0), Some(false));
    node.engine().build_frozen(stock()).unwrap();
    assert_eq!(told("a build of frozen stock", 0), Some(false));
    node.engine().run_chores();
    node.engine().take(take()).unwrap();
    assert_eq!(told("a take of frozen stock", 1), Some(true));
}

#[test]
fn a_boot_logs_its_phases_in_order() {
    let node = FakeNode::new();
    let line = crate::testing::perf_line("template_create", || {
        node.engine().create(node.boot_request(sandbox())).unwrap();
    });
    assert_eq!(
        crate::testing::perf_parts(&line),
        [
            "preflight",
            "creating_commit",
            "mount",
            "network",
            "vmm_process",
            "rootfs_device_order",
            "boot",
            "create_network_activate",
            "create_resume",
            "readiness",
            "create_guest_setup",
            "running_commit",
        ]
    );
    assert!(
        crate::testing::perf_field(&line, "total_us").is_some(),
        "{line}"
    );
}

#[test]
fn a_restore_logs_its_phases_in_order_and_a_failed_one_its_operation() {
    let node = FakeNode::new();
    let source = sandbox();
    node.engine().create(node.boot_request(source)).unwrap();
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
    let restore = |id| {
        let mut request = node.boot_request(id);
        request.source = crate::StartSource::Checkpoint {
            artifact_id: artifact,
        };
        request
    };
    let line = crate::testing::perf_line("checkpoint_create", || {
        node.engine().create(restore(sandbox())).unwrap();
    });
    let parts = crate::testing::perf_parts(&line);
    let expected = [
        "preflight",
        "creating_commit",
        "mount",
        "validate",
        "network",
        "vmm_process",
        "rootfs_device_order",
        "memory_serving_start",
        "restore",
        "create_io_reconnect",
        "create_guest_resume",
        "create_network_activate",
        "create_resume",
        "readiness",
        "create_guest_setup",
        "running_commit",
    ];
    // The driver's steps are nested in its lap, where a driver times any.
    let laps: Vec<&String> = parts
        .iter()
        .filter(|part| !part.starts_with("vmm_") || part.as_str() == "vmm_process")
        .collect();
    assert_eq!(laps, expected, "{line}");

    // A restore the driver refuses still reports its operation.
    node.host
        .inject(FakeFault::RestoreFails(Disposition::NotApplied));
    let failed = crate::testing::perf_line("checkpoint_create", || {
        let _ = node.engine().create(restore(sandbox()));
    });
    assert!(
        crate::testing::perf_field(&failed, "total_us").is_some(),
        "{failed}"
    );
}

#[test]
fn a_kill_logs_its_phases_in_order() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine().create(node.boot_request(id)).unwrap();
    let line = crate::testing::perf_line("kill", || {
        let _ = node.engine().kill(id, mutation());
    });
    assert_eq!(
        crate::testing::perf_parts(&line),
        [
            "kill_journal",
            "kill_vmm",
            "network_release",
            "ended_commit"
        ]
    );
}

fn rate(bytes: Option<u64>, ops: Option<u64>, burst: u32) -> agentrun_domain::TokenRate {
    agentrun_domain::TokenRate::new(bytes, ops, burst).unwrap()
}

#[test]
fn a_ceiling_fills_only_the_rates_a_create_leaves_out() {
    let ceiling = agentrun_node_config::ClassLimits {
        disk_mib_per_sec: Some(10),
        disk_iops: Some(100),
        egress_mbit_per_sec: Some(8),
        egress_packets_per_sec: None,
        burst_secs: 5,
        ..agentrun_node_config::ClassLimits::DEFAULT
    };
    let asked = agentrun_domain::SandboxLimits::new(Some(rate(Some(1 << 20), None, 30)), None);
    let limits = super::capped_limits(&ceiling, 2, &asked).unwrap();
    let disk = limits.disk().unwrap();
    assert_eq!(
        (
            disk.bytes_per_sec(),
            disk.operations_per_sec(),
            disk.burst_secs()
        ),
        (Some(1 << 20), Some(200), 30)
    );
    let egress = limits.egress().unwrap();
    assert_eq!(
        (
            egress.bytes_per_sec(),
            egress.operations_per_sec(),
            egress.burst_secs()
        ),
        (Some(2_000_000), None, 5)
    );
    let eleven = agentrun_domain::SandboxLimits::new(Some(rate(Some(11 << 20), None, 30)), None);
    assert!(super::capped_limits(&ceiling, 1, &eleven).is_err());
    assert!(super::capped_limits(&ceiling, 2, &eleven).is_ok());
    // A product past 64 bits is an error, never "no limit".
    let huge = agentrun_node_config::ClassLimits {
        disk_iops: Some(u64::MAX / 2),
        ..ceiling
    };
    let none = agentrun_domain::SandboxLimits::UNLIMITED;
    assert!(super::capped_limits(&huge, 4, &none).is_err());
}

#[test]
fn a_class_s_ceilings_limit_a_create_per_vcpu_and_refuse_a_rate_above_them() {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.classes.best_effort.limits = agentrun_node_config::ClassLimits {
            disk_mib_per_sec: Some(20),
            burst_secs: 1,
            ..agentrun_node_config::ClassLimits::DEFAULT
        };
    });
    let id = sandbox();
    let mut request = node.boot_request(id);
    request.class = agentrun_domain::SandboxClass::BestEffort;
    let created = node.engine().create(request.clone()).unwrap();
    let vcpus = created.sandbox.size().vcpus();
    let disk = created.sandbox.entry().record.limits().disk().unwrap();
    assert_eq!(
        disk.bytes_per_sec(),
        Some(20 * (1 << 20) * u64::from(vcpus))
    );
    assert_eq!(disk.burst_secs(), 1);
    let backend = created.sandbox.backend_id().unwrap();
    assert_eq!(
        node.host.description(backend).unwrap().spec().limits.disk(),
        Some(disk)
    );
    // A rate above the ceiling is refused.
    let mut above = node.boot_request(sandbox());
    above.class = agentrun_domain::SandboxClass::BestEffort;
    above.limits = agentrun_domain::SandboxLimits::new(
        Some(rate(Some((20 * u64::from(vcpus) + 1) << 20), None, 30)),
        None,
    );
    assert!(node.engine().create(above).is_err());
    // A latency-sensitive create, whose class sets no ceiling, keeps its own.
    let free = node.engine().create(node.boot_request(sandbox())).unwrap();
    assert_eq!(free.sandbox.entry().record.limits().disk(), None);
}

fn flows(new_per_sec: u32, open: u32) -> agentrun_domain::SandboxLimits {
    let flows = agentrun_domain::FlowLimits::new(Some(new_per_sec), Some(open)).unwrap();
    agentrun_domain::SandboxLimits::UNLIMITED.with_flows(Some(flows))
}

#[test]
fn a_create_s_limits_of_flows_are_kept_as_asked_or_refused() {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.open_flows_max = 1_000;
        let class = &mut settings.classes.best_effort.limits;
        class.new_flows_per_sec = Some(20);
        class.open_flows = Some(1_500);
        class.disk_iops = Some(100);
    });
    use agentrun_domain::SandboxClass::{BestEffort, LatencySensitive};
    for (class, limits, refused) in [
        (LatencySensitive, flows(512, 1_000), None),
        (
            LatencySensitive,
            flows(512, 1_001),
            Some("limits.flows.open 1001 is above 1000"),
        ),
        (
            LatencySensitive,
            flows(513, 1),
            Some("limits.flows.new_per_sec 513 is above 512"),
        ),
        (BestEffort, flows(20, 1_500), None),
        (
            BestEffort,
            flows(21, 1),
            Some("limits.flows.new_per_sec 21 is above 20"),
        ),
    ] {
        let mut request = node.boot_request(sandbox());
        request.class = class;
        request.limits = limits;
        match (node.engine().create(request), refused) {
            // The rates a class fills beside them take nothing away.
            (Ok(created), None) => {
                let kept = created.sandbox.entry().record.limits();
                assert_eq!(kept.flows(), limits.flows());
                assert_eq!(kept.disk().is_some(), class == BestEffort);
            }
            (Err(error), Some(said)) => assert!(error.to_string().contains(said), "{error}"),
            (done, _) => panic!("{limits:?}: {:?}", done.map(|_| ())),
        }
    }
}

#[test]
fn a_create_and_a_resize_outside_the_node_s_sizes_are_refused() {
    let node = FakeNode::with(crate::subsystems::TemplateHooks::default(), |settings| {
        settings.sizes = crate::SizeBounds {
            vcpus: (1, 4),
            mem_mib: (128, 4_096),
        };
    });
    let refused = |size: (u32, u64), most: Option<u32>| {
        let mut request = node.boot_request(sandbox());
        request.size = Some(agentrun_domain::Size::new(size.0, size.1).unwrap());
        request.vcpus_resize = most.map(|most| agentrun_domain::VcpusResize::new(most).unwrap());
        node.engine().create(request).unwrap_err().to_string()
    };
    for (size, most, why) in [
        ((5, 512), None, "the guest has 5 vCPUs"),
        ((1, 64), None, "the guest has 64 MiB of memory"),
        ((2, 512), Some(8), "the most the guest grows to has 8 vCPUs"),
    ] {
        let error = refused(size, most);
        assert!(error.contains(why), "{error}");
    }
    assert_eq!(node.engine().core.store.live_rows().len(), 0);
    let id = sandbox();
    let mut request = node.boot_request(id);
    request.size = Some(agentrun_domain::Size::new(2, 512).unwrap());
    node.engine().create(request).unwrap();
    let resize = crate::ResizeRequest {
        mutation: mutation(),
        vcpus: None,
        mem_mib: Some(8_192),
        limits: None,
        budget: None,
    };
    let error = node.engine().resize(id, resize).unwrap_err().to_string();
    assert!(
        error.contains("the resize's target has 8192 MiB"),
        "{error}"
    );
}

#[test]
fn a_run_is_admitted_under_its_sandbox_s_limits_of_flows_and_no_resize_changes_them() {
    let node = FakeNode::new();
    let id = sandbox();
    let mut request = node.boot_request(id);
    request.limits = flows(5, 64);
    let own = request.limits.flows();
    let network = || crate::StartOptions {
        network: Some(crate::NetworkBinding {
            policy_digest: "sha256:aa".to_owned(),
            stated: None,
        }),
        ..crate::StartOptions::default()
    };
    node.engine()
        .create_with_options(request, network())
        .unwrap();
    let plain = node.boot_request(sandbox());
    node.engine().create_with_options(plain, network()).unwrap();
    let admitted = || -> Vec<_> {
        node.network
            .admitted
            .lock()
            .iter()
            .map(|a| a.flows)
            .collect()
    };
    assert_eq!(admitted(), [own, None]);
    // Its row states them, whatever starts it again.
    let pause = crate::PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    node.engine().pause(id, pause).unwrap();
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(admitted(), [own, None, own]);
    let standing = crate::standing_bindings(&node.engine().core.store);
    let rate = standing.iter().find(|run| run.sandbox == id).unwrap();
    assert_eq!(rate.new_flows_per_sec, Some(5));

    let resize = |limits| crate::ResizeRequest {
        mutation: mutation(),
        vcpus: None,
        mem_mib: None,
        limits: Some(limits),
        budget: None,
    };
    for changed in [flows(6, 64), agentrun_domain::SandboxLimits::UNLIMITED] {
        let error = node.engine().resize(id, resize(changed)).unwrap_err();
        assert!(error.to_string().contains("no limit of flows"), "{error}");
    }
    node.engine().resize(id, resize(flows(5, 64))).unwrap();
}

#[test]
fn a_restore_and_its_resume_run_at_the_sandbox_s_class_and_limits_not_the_checkpoint_s() {
    let node = FakeNode::new();
    let source = sandbox();
    node.engine().create(node.boot_request(source)).unwrap();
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
    request.class = agentrun_domain::SandboxClass::BestEffort;
    let asked = agentrun_domain::SandboxLimits::new(Some(rate(Some(4 << 20), None, 30)), None);
    request.limits = asked;
    let restored = node.engine().create(request).unwrap();
    let spec = |backend| node.host.description(backend).unwrap().spec().clone();
    let first = spec(restored.sandbox.backend_id().unwrap());
    // Its row names the tools image it runs, as a boot's does: what the pool keeps for it.
    let tools_of = |id| {
        node.engine()
            .get(id)
            .unwrap()
            .entry()
            .record
            .tools_image
            .clone()
    };
    let tools = first.tools.image.digest.to_string();
    assert_eq!(tools_of(id), Some(tools));
    assert_eq!(tools_of(id), tools_of(source));
    assert_eq!(first.priority, agentrun_domain::SandboxClass::BestEffort);
    assert_eq!(first.limits, asked);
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
    let resumed = node.engine().resume(id, mutation()).unwrap();
    let again = spec(resumed.backend_id().unwrap());
    assert_eq!(again.priority, agentrun_domain::SandboxClass::BestEffort);
    assert_eq!(again.limits, asked);
    // An unlimited restore of the same checkpoint runs unlimited.
    let mut unlimited = node.boot_request(sandbox());
    unlimited.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    let free = node.engine().create(unlimited).unwrap();
    assert_eq!(
        spec(free.sandbox.backend_id().unwrap()).limits,
        agentrun_domain::SandboxLimits::UNLIMITED
    );
}

#[test]
fn the_guest_setup_times_its_hook_mounts_and_environment_within_it() {
    let dir = tempfile::tempdir().unwrap();
    let node = FakeNode::with_mounts(
        TemplateHooks {
            after_restore: true,
            ..TemplateHooks::default()
        },
        live_mounts(dir.path(), 4),
    );
    // A boot with a live mount and an environment: the mounts, then the environment, both
    // within the guest's setup.
    let line = crate::testing::perf_line("template_create", || {
        let mut options = mounted(vec![live_mount("data", "/data", "vol-a")]);
        options.environment.insert("A".to_owned(), "1".to_owned());
        node.engine()
            .create_with_options(node.boot_request(sandbox()), options)
            .unwrap();
    });
    let parts = crate::testing::perf_parts(&line);
    let at = |part: &str| {
        parts
            .iter()
            .position(|name| name == part)
            .unwrap_or_else(|| panic!("{part} is not in {parts:?}"))
    };
    assert!(at("readiness") < at("create_live_mounts"), "{parts:?}");
    assert!(
        at("create_live_mounts") < at("create_environment"),
        "{parts:?}"
    );
    assert!(
        at("create_environment") < at("create_guest_setup"),
        "{parts:?}"
    );
    assert!(
        !parts.iter().any(|name| name == "create_scratch_mount"),
        "no scratch disk"
    );
    assert_eq!(
        parts
            .iter()
            .filter(|name| *name == "create_live_mounts")
            .count(),
        1,
        "the live mounts are recorded once"
    );

    // A restore runs the template's `after_restore` hook within its setup.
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
    let line = crate::testing::perf_line("checkpoint_create", || {
        let mut request = node.boot_request(sandbox());
        request.source = crate::StartSource::Checkpoint {
            artifact_id: artifact,
        };
        node.engine().create(request).unwrap();
    });
    let parts = crate::testing::perf_parts(&line);
    let hook = parts.iter().position(|name| name == "create_after_restore");
    let setup = parts.iter().position(|name| name == "create_guest_setup");
    assert!(hook.is_some() && hook < setup, "{parts:?}");
}

/// The overlay images of the JSON value of a saved VM, wherever its shape nests them.
fn overlay_images(value: &mut serde_json::Value) -> Option<&mut Vec<serde_json::Value>> {
    match value {
        serde_json::Value::Object(map) => {
            if map.get("overlay").is_some_and(serde_json::Value::is_object) {
                return map
                    .get_mut("overlay")
                    .and_then(|overlay| overlay.get_mut("images"))
                    .and_then(serde_json::Value::as_array_mut);
            }
            map.values_mut().find_map(overlay_images)
        }
        _ => None,
    }
}

#[test]
fn a_restore_of_an_image_in_another_node_s_decoded_store_is_refused_before_the_vmm_is_asked() {
    let node = FakeNode::new();
    let source = sandbox();
    node.engine().create(node.boot_request(source)).unwrap();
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
    // The checkpoint names an image where another node decoded it, and this node holds none.
    let record = crate::entry::create::load_checkpoint(&node.engine().core, &artifact).unwrap();
    let file = std::path::Path::new(&record.directory).join(crate::testing::CHECKPOINT_FILE);
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    overlay_images(&mut saved).unwrap()[0]["path"] =
        serde_json::json!("/var/lib/other-node/system/decoded/sha256-ab.img");
    std::fs::write(&file, serde_json::to_vec(&saved).unwrap()).unwrap();

    let asked = node.host.calls().len();
    let mut request = node.boot_request(sandbox());
    request.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    let error = node.engine().create(request).unwrap_err();
    assert_eq!(
        agentrun_error::ErrorExt::status_code(&error),
        agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::ArtifactUnavailable),
        "{error}"
    );
    assert!(
        !node.host.calls()[asked..].contains(&"restore"),
        "the VMM is never asked"
    );
    // The checkpoint stays, and restores once this node holds the image.
    assert!(crate::entry::create::load_checkpoint(&node.engine().core, &artifact).is_ok());
}

// ---- a handoff's held capture taken after rounds, restored on its source

/// A sandbox of the node archived: its row ended, its checkpoint a kept copy.
fn archived(node: &FakeNode) -> (agentrun_identity::SandboxId, agentrun_identity::ArtifactId) {
    let id = node.create();
    let paused = node
        .engine()
        .pause(
            id,
            crate::PauseRequest {
                mutation: mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: true,
            },
        )
        .unwrap();
    archive_all(node);
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
    (id, paused.checkpoint().unwrap())
}

/// Runs the archives to their commits.
fn archive_all(node: &FakeNode) {
    for _ in 0..6 {
        node.clock.advance(1_000);
        node.engine().run_chores();
        node.engine().run_archives();
        for status in node.engine().owed_publications().unwrap() {
            node.engine().turn_publication(status.artifact_id).unwrap();
        }
    }
}

/// Names `chain` as the memory chain of the checkpoint `artifact`.
fn name_chain(
    node: &FakeNode,
    artifact: agentrun_identity::ArtifactId,
    chain: agentrun_identity::ChainIdentity,
) {
    node.engine()
        .core
        .store
        .node()
        .write(agentrun_node_store::WriterUse::StepRecords, |txn| {
            let mut row = txn.artifact(&artifact)?.unwrap();
            let mut record: crate::engine::CheckpointRecord = row.body.decode("artifacts")?;
            record.memory_chain = Some(serde_json::json!({ "document": chain.to_string() }));
            row.body = agentrun_node_store::BodyCodec::json("artifacts", &record)?;
            txn.put_artifact(&row)
        })
        .unwrap();
}

/// The archived restore of `artifact` the cell asks of the node that kept it.
fn restore_archived(
    node: &FakeNode,
    id: agentrun_identity::SandboxId,
    artifact: agentrun_identity::ArtifactId,
) -> crate::Result<crate::CreateOutcome> {
    restore_archived_at(node, id, artifact, 1)
}

fn restore_archived_at(
    node: &FakeNode,
    id: agentrun_identity::SandboxId,
    artifact: agentrun_identity::ArtifactId,
    tenancy: u64,
) -> crate::Result<crate::CreateOutcome> {
    restore_archived_with(node, id, artifact, tenancy, crate::StartOptions::default())
}

fn restore_archived_with(
    node: &FakeNode,
    id: agentrun_identity::SandboxId,
    artifact: agentrun_identity::ArtifactId,
    tenancy: u64,
    options: crate::StartOptions,
) -> crate::Result<crate::CreateOutcome> {
    let mut request = node.boot_request(id);
    request.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    request.digest = agentrun_identity::SemanticDigest::of_bytes(b"archived resume");
    node.engine().restore_archived(
        request,
        crate::ArchivedLease {
            tenancy: agentrun_identity::Tenancy(tenancy),
            lease_until_ms: crate::Clock::now_ms(&node.clock) + 900_000,
            execution: None,
        },
        None,
        options,
    )
}

#[test]
fn a_full_node_that_holds_the_room_takes_the_guest() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    let engine = node.engine();
    let needs = crate::InboundNeeds {
        sandbox: id,
        size: agentrun_launch::SandboxDemand {
            vcpus: 1,
            memory_mib: 256,
            disk_mib: 1_024,
            scratch_mib: 0,
            native_network: false,
        },
        mounts: Vec::new(),
        toolkits: Vec::new(),
    };
    let hold = |n: u128| {
        let migration = agentrun_identity::Uuid::from_bytes(n.to_be_bytes());
        let ceiling = std::time::Duration::from_secs(600);
        let held = engine.hold_inbound(migration, &needs, ceiling);
        held.map(|_| migration)
    };
    let migration = hold(1).unwrap();
    // The others take what is left, to the last guest that fits.
    let others = (2..100_000).take_while(|n| hold(*n).is_ok()).count();
    assert!(others < 90_000, "the node was never full");
    let error = restore_archived(&node, id, artifact).unwrap_err();
    let refusal = error.refusal().unwrap();
    assert_eq!(refusal.code(), RefusalCode::CapacityUnavailable);
    still_archived(&node, id);
    assert!(engine.holds_inbound(migration), "a refusal takes nothing");

    let held = crate::StartOptions {
        inbound_hold: Some(migration),
        ..crate::StartOptions::default()
    };
    // The attempt that was refused stays refused: the anchor gives the next one a tenancy more.
    let restored = restore_archived_with(&node, id, artifact, 2, held).unwrap();
    assert_eq!(restored.sandbox.state(), NodeState::Running);
    assert!(!engine.holds_inbound(migration), "the guest has the room");
    assert!(!engine.release_inbound(migration));
    assert_eq!(engine.inbound_holds(), others);
    // Its room came once: nobody else fits, now as before.
    assert!(hold(200_000).is_err());
}

/// The SDK daemon of a sandbox that comes back from its archive is one its checkpoint does not
/// name: the restore says what it ran, and the daemon takes a credential of the new run.
#[test]
fn an_archived_restore_runs_the_daemon_that_its_sandbox_ran() {
    let ran = crate::EnvdDefaults {
        user: Some("user".to_owned()),
        workdir: Some("/home/user".to_owned()),
    };
    let envd_of = |node: &FakeNode, envd| {
        let (id, artifact) = archived(node);
        let options = crate::StartOptions {
            envd,
            ..crate::StartOptions::default()
        };
        let restored = restore_archived_with(node, id, artifact, 1, options).unwrap();
        crate::EnvdRun::of(&restored.sandbox.entry().record)
    };
    let node = FakeNode::new();
    let run = envd_of(&node, Some(ran.clone())).unwrap();
    assert!(run.is_ready());
    assert_eq!(run.defaults(), ran);
    let (_, body) = node.guest.script.lock().envd_inits.last().unwrap().clone();
    let body: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["accessToken"], run.credential.text());
    assert_eq!(body["defaultWorkdir"], "/home/user");
    // A sandbox that ran none gets none.
    assert_eq!(envd_of(&node, None), None);
}

/// Whoever asks again for a child hears what became of it, and waits for none that is over.
#[test]
fn a_child_asked_for_again_says_whether_it_ran_or_ended() {
    let node = FakeNode::new();
    let source = node.create();
    let snapshot = crate::SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    };
    let artifact_id = node
        .engine()
        .snapshot(source, snapshot)
        .unwrap()
        .artifact_id;
    let child = || {
        let mut request = node.boot_request(sandbox());
        request.source = crate::StartSource::Checkpoint { artifact_id };
        request
    };
    let ask = |request: &crate::CreateRequest| {
        let options = crate::StartOptions {
            fork_child: true,
            ..crate::StartOptions::default()
        };
        node.engine().create_with_options(request.clone(), options)
    };
    let pause = |id, archived| {
        let request = crate::PauseRequest {
            mutation: mutation(),
            filesystem_only: false,
            drop_page_cache: false,
            hook_timeout_ms: None,
            archived,
        };
        node.engine().pause(id, request).unwrap();
    };

    let kept = child();
    assert!(!ask(&kept).unwrap().replayed);
    pause(kept.sandbox_id, false);
    let again = ask(&kept).unwrap();
    assert!(again.replayed);
    assert_eq!(again.sandbox.state(), NodeState::Paused);

    let killed = child();
    ask(&killed).unwrap();
    node.engine().kill(killed.sandbox_id, mutation()).unwrap();
    let over = ask(&killed).unwrap_err();
    assert!(matches!(over, crate::EngineError::Ended { .. }), "{over}");

    // It lives on in its archive.
    let left = child();
    ask(&left).unwrap();
    pause(left.sandbox_id, true);
    archive_all(&node);
    let row = node.engine().get(left.sandbox_id).unwrap();
    assert_eq!(row.state(), NodeState::Ended);
    assert!(ask(&left).unwrap().replayed);
    // Another create of the ID is none of its deliveries.
    let mut other = left;
    other.digest = agentrun_identity::SemanticDigest::of_bytes(b"other");
    let refused = ask(&other).unwrap_err();
    assert!(matches!(
        refused,
        crate::EngineError::IdempotencyConflict { .. }
    ));
}

#[test]
fn a_restore_has_the_place_of_its_mount_that_its_hold_took() {
    let dir = tempfile::tempdir().unwrap();
    let mounts = live_mounts(dir.path(), 1);
    let node = FakeNode::with_mounts(TemplateHooks::default(), mounts.clone() as _);
    let (id, artifact) = archived(&node);
    let provider = agentrun_domain::ProviderName::parse(LIVE_PROVIDER).unwrap();
    let needs = crate::InboundNeeds {
        sandbox: id,
        size: agentrun_launch::SandboxDemand {
            vcpus: 1,
            memory_mib: 256,
            disk_mib: 1_024,
            scratch_mib: 0,
            native_network: false,
        },
        mounts: vec![provider.clone()],
        toolkits: Vec::new(),
    };
    let migration = agentrun_identity::Uuid::from_bytes(1_u128.to_be_bytes());
    let minute = std::time::Duration::from_secs(60);
    node.engine()
        .hold_inbound(migration, &needs, minute)
        .unwrap();
    let volume = |name| mounted(vec![live_mount("data", "/data", name)]);
    let request = node.boot_request(sandbox());
    let refused = node.engine().create_with_options(request, volume("vol-b"));
    assert_eq!(
        refused.unwrap_err().refusal().unwrap().code(),
        RefusalCode::CapacityUnavailable
    );
    let held = crate::StartOptions {
        inbound_hold: Some(migration),
        ..volume("vol-a")
    };
    restore_archived_with(&node, id, artifact, 1, held).unwrap();
    assert!(!node.engine().release_inbound(migration));
    assert_eq!(mounts.plane().room().held(&provider), 1);
}

#[test]
fn a_hold_that_is_over_leaves_the_restore_to_the_room_there_is() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    let gone = agentrun_identity::Uuid::from_bytes(9_u128.to_be_bytes());
    let held = crate::StartOptions {
        inbound_hold: Some(gone),
        ..crate::StartOptions::default()
    };
    let restored = restore_archived_with(&node, id, artifact, 1, held).unwrap();
    assert_eq!(restored.sandbox.state(), NodeState::Running);
}

fn restores(node: &FakeNode) -> usize {
    node.host
        .calls()
        .iter()
        .filter(|call| **call == "restore")
        .count()
}

fn is_unavailable(error: &crate::EngineError) -> bool {
    agentrun_error::ErrorExt::status_code(error)
        == agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::ArtifactUnavailable)
}

/// The row of `id` reads archived: ended, and not here.
fn still_archived(node: &FakeNode, id: agentrun_identity::SandboxId) {
    let view = node.engine().get(id).unwrap();
    assert_eq!(view.state(), NodeState::Ended);
    assert_eq!(view.entry().record.ended_here, Some(false));
}

#[test]
fn a_source_fallback_of_a_held_diff_restores_over_its_rounds_chain() {
    let node = FakeNode::new();
    node.remote
        .serves_flattens
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let (id, artifact) = archived(&node);
    // The rounds' chain, and the chain sealed over it with the capture's diff as its newest
    // generation.
    let rounds = crate::testing::memory_chain(&node, true, &[3]);
    let chain = crate::testing::memory_chain(&node, true, &[3, 5]);
    node.owe_over_rounds(id, artifact, rounds);
    name_chain(&node, artifact, chain);

    // No image of the chain yet: refused before a VMM is taken, the chain wanted by the build.
    let error = restore_archived(&node, id, artifact).unwrap_err();
    assert!(is_unavailable(&error), "{error}");
    assert_eq!(restores(&node), 0, "the capture's own file is never mapped");
    let engine = node.engine();
    assert!(
        engine
            .core
            .flat_builds
            .due(std::time::Instant::now())
            .iter()
            .any(|wanted| wanted.chain == chain),
        "the refused restore wants an image of the rounds' chain"
    );
    still_archived(&node, id);

    // Once the image is built, the restore maps it: the chain whole, never the diff alone.
    let built = engine.build_flat(&|| false);
    assert_eq!((built.built, built.failed), (1, 0));
    let restored = restore_archived(&node, id, artifact).unwrap();
    assert_eq!(restored.sandbox.state(), NodeState::Running);
    assert_eq!(restores(&node), 1);
    let images: Vec<_> = engine
        .core
        .flat
        .view()
        .into_iter()
        .filter(|image| image.chain == Some(chain))
        .collect();
    assert_eq!(images.len(), 1);
    assert_eq!(
        images[0].leases, 1,
        "the restored run maps the chain's image"
    );
}

#[test]
fn a_restore_of_a_diff_nobody_encoded_encodes_it_and_is_refused_until_its_image_is_there() {
    let node = FakeNode::new();
    node.remote
        .serves_flattens
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let (id, artifact) = archived(&node);
    let rounds = crate::testing::memory_chain(&node, true, &[3]);
    node.owe_over_rounds(id, artifact, rounds);

    // Nobody encoded it: the restore asks for its chain itself, and is refused while that fails.
    node.publisher.state.lock().stop_encode_fails = 1;
    let asked = node.host.calls().len();
    let error = restore_archived(&node, id, artifact).unwrap_err();
    assert!(error.to_string().contains("an injected failure"), "{error}");
    assert!(is_unavailable(&error), "{error}");
    assert!(agentrun_error::ErrorExt::is_retryable(&error), "{error}");
    assert!(
        !node.host.calls()[asked..].contains(&"restore"),
        "the VMM is never asked"
    );
    // The sandbox stays archived on the checkpoint, which stays held.
    still_archived(&node, id);
    assert_eq!(
        node.engine().get(id).unwrap().end_reason(),
        Some("archived")
    );
    assert!(crate::entry::create::load_checkpoint(&node.engine().core, &artifact).is_ok());
    let engine = node.engine();
    assert_eq!(engine.pending_parent(artifact).unwrap(), Some(rounds));

    // The next one encodes it, and wants an image of the chain: the one after it runs over that.
    let error = restore_archived(&node, id, artifact).unwrap_err();
    assert!(error.to_string().contains("holds no image yet"), "{error}");
    let chain = node.publisher.state.lock().stop_chains[0];
    assert_eq!(
        engine.installed_memory_chain(artifact).unwrap(),
        Some(chain)
    );
    // The restore held the sandbox, so the node's own pass ends the row.
    engine.settle_owed_encodes(&|| false);
    assert_eq!(engine.pending_parent(artifact).unwrap(), None);
    assert_eq!(engine.build_flat(&|| false).built, 1);
    let restored = restore_archived(&node, id, artifact).unwrap();
    assert_eq!(restored.sandbox.state(), NodeState::Running);
}

#[test]
fn a_failed_archived_restore_leaves_the_sandbox_archived() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    node.host
        .inject(FakeFault::RestoreFails(Disposition::NotApplied));
    assert!(restore_archived(&node, id, artifact).is_err());
    // The run never ran here: the row does not say the sandbox ended here. Its tenancy is over,
    // since its caller was told so and gives the sandbox to the next; the next restore of the
    // kept checkpoint runs.
    still_archived(&node, id);
    let again = restore_archived(&node, id, artifact).unwrap_err();
    assert!(again.to_string().contains("vmm_failed"), "{again}");
    let restored = restore_archived_at(&node, id, artifact, 2).unwrap();
    assert_eq!(restored.sandbox.state(), NodeState::Running);
}
