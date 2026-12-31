#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::Tenancy;
use agentrun_launch::RefusalCode;
use agentrun_node_store::{NodeState, PreparedRow, WriterUse};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::{DiscardOutcome, FenceOutcome, RestoreStatus};
use crate::subsystems::TemplateHooks;
use crate::testing::{
    FakeNode, TEMPLATE, live_mount, live_mounts, mounted, mutation, networked, sandbox,
};
use crate::{
    ArchivedLease, Clock, EngineError, KillOutcome, PauseRequest, StartOptions, StartSource,
};

const DIGEST: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000001";

/// A sandbox of the node archived: its row ended, its checkpoint a kept copy.
fn archived(node: &FakeNode) -> (agentrun_identity::SandboxId, agentrun_identity::ArtifactId) {
    let id = node.create();
    (id, archive(node, id))
}

/// Archives the running sandbox `id`: its row ends with its checkpoint a kept copy.
fn archive(node: &FakeNode, id: agentrun_identity::SandboxId) -> agentrun_identity::ArtifactId {
    archive_of(node, id, false)
}

/// [`archive`], of the sandbox's disks alone where `filesystem_only`.
fn archive_of(
    node: &FakeNode,
    id: agentrun_identity::SandboxId,
    filesystem_only: bool,
) -> agentrun_identity::ArtifactId {
    let paused = node
        .engine()
        .pause(
            id,
            PauseRequest {
                mutation: mutation(),
                filesystem_only,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: true,
            },
        )
        .unwrap();
    for _ in 0..6 {
        node.clock.advance(1_000);
        node.engine().run_chores();
        node.engine().run_archives();
        for status in node.engine().owed_publications().unwrap() {
            node.engine().turn_publication(status.artifact_id).unwrap();
        }
    }
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
    paused.checkpoint().unwrap()
}

fn lease(node: &FakeNode, tenancy: u64) -> ArchivedLease {
    ArchivedLease {
        tenancy: Tenancy(tenancy),
        lease_until_ms: node.clock.now_ms() + 900_000,
        execution: None,
    }
}

fn restore_request(
    node: &FakeNode,
    id: agentrun_identity::SandboxId,
    artifact: agentrun_identity::ArtifactId,
) -> crate::CreateRequest {
    let mut request = node.boot_request(id);
    request.source = StartSource::Checkpoint {
        artifact_id: artifact,
    };
    request.digest = agentrun_identity::SemanticDigest::of_bytes(b"archived resume");
    request
}

#[test]
fn an_archived_sandbox_is_restored_at_its_tenancy_from_the_kept_copy() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    assert_eq!(
        node.engine().restore_status(id, Tenancy(1)).unwrap(),
        RestoreStatus::Unknown
    );
    let restored = node
        .engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 1),
            None,
            StartOptions::default(),
        )
        .unwrap();
    assert_eq!(restored.sandbox.state(), NodeState::Running);
    assert_eq!(restored.sandbox.entry().record.tenancy, Tenancy(1));
    assert_eq!(
        node.engine().restore_status(id, Tenancy(1)).unwrap(),
        RestoreStatus::Running
    );
    // A fence of the tenancy finds the run restored.
    assert_eq!(
        node.engine().fence_restore(id, Tenancy(1)).unwrap(),
        FenceOutcome::Restored
    );
}

/// The checkpoint of a sandbox holds none of its live mounts: a restore binds those that its
/// specification names, which are the ones its row stated.
#[test]
fn an_archived_sandbox_is_restored_with_the_live_mounts_its_row_stated() {
    let dir = tempfile::tempdir().unwrap();
    let node = FakeNode::with_mounts(TemplateHooks::default(), live_mounts(dir.path(), 4) as _);
    let id = sandbox();
    let mut options = mounted(vec![live_mount("data", "/data", "vol-a")]);
    options.mounts.hold_budget_ms = Some(5_000);
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    let artifact = archive(&node, id);
    let stated = crate::row_live_mounts(node.engine().get(id).unwrap().entry()).unwrap();
    assert_eq!(stated.mounts, vec![live_mount("data", "/data", "vol-a")]);
    assert_eq!(stated.hold_budget_ms, Some(5_000));
    assert_eq!(node.guest.script.lock().mounted.len(), 1);

    let restored = node
        .engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 1),
            None,
            StartOptions {
                mounts: stated.clone(),
                ..StartOptions::default()
            },
        )
        .unwrap();
    assert_eq!(node.guest.script.lock().mounted.len(), 2);
    // The next restore finds them again.
    assert_eq!(
        crate::row_live_mounts(restored.sandbox.entry()),
        Some(stated)
    );
}

/// A start that runs a server, ready at its first probe.
fn server() -> serde_json::Value {
    serde_json::json!({
        "argv": ["server"],
        "readiness": {
            "probe": {"kind": "exec", "argv": ["/bin/true"]},
            "period_ms": 100,
            "timeout_secs": 5,
        },
    })
}

fn variables(entries: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    let owned = |(name, value): &(&str, &str)| ((*name).to_owned(), (*value).to_owned());
    entries.iter().map(owned).collect()
}

/// A toolkit mount whose image the node's fake origin holds.
fn toolkits(node: &FakeNode) -> crate::entry::toolkits::ToolkitStart {
    use sha2::Digest as _;
    let image = b"a toolkit image";
    let digest = format!("sha256:{:x}", sha2::Sha256::digest(image));
    let file = node.dir.path().join("origin-toolkit");
    std::fs::write(&file, image).unwrap();
    node.remote.objects.lock().insert(digest.clone(), file);
    crate::entry::toolkits::ToolkitStart {
        mounts: vec![crate::entry::toolkits::ToolkitMount {
            toolkit: "tk-tools".to_owned(),
            digest,
            size_bytes: image.len() as u64,
            copy: None,
            path: "/opt/tools".to_owned(),
            mode: crate::entry::toolkits::ToolkitMode::Ro,
            index: 0,
        }],
        export_path: None,
        exports: Vec::new(),
    }
}

/// A sandbox of a server with a live mount, a toolkit mount and an environment, archived by its
/// disks alone; its live mounts, which a restore of it states again.
fn archived_disks(
    node: &FakeNode,
) -> (
    agentrun_identity::SandboxId,
    agentrun_identity::ArtifactId,
    crate::StartOptions,
) {
    let id = sandbox();
    let options = StartOptions {
        network: networked(DIGEST).network,
        toolkits: toolkits(node),
        start: Some(server()),
        environment: variables(&[("KEPT", "1"), ("CHANGED", "1")]),
        ..mounted(vec![live_mount("data", "/data", "vol-a")])
    };
    node.engine()
        .create_with_options(node.boot_request(id), options.clone())
        .unwrap();
    let artifact = archive_of(node, id, true);
    let mut script = node.guest.script.lock();
    script.mounted.clear();
    script.toolkits.clear();
    script.launched.clear();
    script.launch_environments.clear();
    script.mounted_at_launch.clear();
    script.toolkits_at_launch.clear();
    drop(script);
    let stated = StartOptions {
        network: options.network,
        mounts: options.mounts,
        environment: variables(&[("CHANGED", "2"), ("ADDED", "2")]),
        ..StartOptions::default()
    };
    (id, artifact, stated)
}

/// A create over a checkpoint of the disks alone boots its guest, which holds no mount and no
/// environment: the application starts once, last, and finds its volumes, its toolkits and the
/// start's own variables over those it was paused under. A restart asked of it is that launch.
#[test]
fn a_restore_of_the_disks_alone_launches_the_application_after_its_mounts_and_environment() {
    for restart_application in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let node = FakeNode::local_with_mounts(live_mounts(dir.path(), 4) as _);
        let (id, artifact, stated) = archived_disks(&node);
        let restored = node
            .engine()
            .restore_archived(
                restore_request(&node, id, artifact),
                lease(&node, 1),
                None,
                StartOptions {
                    restart_application,
                    ..stated
                },
            )
            .unwrap();
        assert_eq!(restored.sandbox.state(), NodeState::Running);
        let expected = variables(&[("KEPT", "1"), ("CHANGED", "2"), ("ADDED", "2")]);
        let script = node.guest.script.lock();
        assert_eq!(script.launched, vec![(id, vec!["server".to_owned()])]);
        assert_eq!(script.mounted_at_launch, vec![(id, 1)]);
        assert_eq!(script.toolkits_at_launch, vec![(id, 1)]);
        assert_eq!(script.launch_environments, vec![(id, expected.clone())]);
        drop(script);
        // The next boot over its disks starts from the same.
        let boot = crate::entry::disk_pause::BootRecord::of(&restored.sandbox.entry().record)
            .unwrap()
            .unwrap();
        assert_eq!(boot.environment, Some(expected));
        assert_eq!(boot.application.unwrap().command.argv, vec!["server"]);
    }
}

/// A guest that cannot have its volume launches nothing, and the sandbox stays archived: the
/// restore of the next tenancy runs it.
#[test]
fn a_restore_of_the_disks_alone_whose_guest_cannot_mount_launches_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let node = FakeNode::local_with_mounts(live_mounts(dir.path(), 4) as _);
    let (id, artifact, stated) = archived_disks(&node);
    node.guest.script.lock().fail_mounts.insert(id, 1);
    let request = restore_request(&node, id, artifact);
    node.engine()
        .restore_archived(request, lease(&node, 1), None, stated.clone())
        .unwrap_err();
    assert!(node.guest.script.lock().launched.is_empty());
    assert!(node.host.live_of(id).is_empty());

    let request = restore_request(&node, id, artifact);
    let restored = node
        .engine()
        .restore_archived(request, lease(&node, 2), None, stated)
        .unwrap();
    assert_eq!(restored.sandbox.state(), NodeState::Running);
    assert_eq!(node.guest.script.lock().launched.len(), 1);
}

/// A restart is asked of an application: a checkpoint of the disks alone whose template declared
/// none refuses it before anything is written.
#[test]
fn a_restore_of_the_disks_alone_with_no_application_refuses_a_restart() {
    let node = FakeNode::local();
    let id = node.create();
    let artifact = archive_of(&node, id, true);
    let options = StartOptions {
        restart_application: true,
        ..StartOptions::default()
    };
    let creates = node.host.calls().len();
    let request = restore_request(&node, id, artifact);
    let error = node
        .engine()
        .restore_archived(request, lease(&node, 1), None, options)
        .unwrap_err();
    assert!(
        matches!(error, EngineError::InvalidRequest { .. }),
        "{error:?}"
    );
    assert_eq!(node.host.calls().len(), creates);
}

/// A restore is sent to a node that has the template's memory decoded: the checkpoint has to say
/// which memory lies under its own, wherever the sandbox ran in between.
#[test]
fn a_checkpoint_names_the_startup_checkpoint_under_it_after_every_move() {
    let (first, second) = (FakeNode::new(), FakeNode::new());
    let startup = first
        .engine()
        .build_startup(TEMPLATE, agentrun_domain::Size::new(1, 512).unwrap())
        .unwrap()
        .artifact_id;
    let base = first.engine().checkpoint_record(&startup).unwrap();
    assert_eq!(base.memory_base, Some(startup), "it is its own");

    let id = sandbox();
    let mut request = first.boot_request(id);
    request.source = StartSource::Startup {
        template: TEMPLATE.to_owned(),
    };
    first.engine().create(request).unwrap();
    let artifact = archive(&first, id);
    let named = |node: &FakeNode, artifact| {
        let record = node.engine().checkpoint_record(artifact).unwrap();
        record.memory_base
    };
    assert_eq!(named(&first, &artifact), Some(startup));

    // The other node knows of the checkpoint what its descriptor says.
    let mut remote = second.publish_remote();
    assert_eq!(remote.memory_base, None, "that guest booted");
    remote.memory_base = Some(startup);
    let restored = second
        .engine()
        .restore_archived(
            restore_request(&second, id, remote.artifact_id),
            lease(&second, 1),
            Some((remote, Vec::new())),
            StartOptions::default(),
        )
        .unwrap();
    assert_eq!(restored.sandbox.entry().record.memory_base, Some(startup));
    let again = archive(&second, id);
    assert_eq!(named(&second, &again), Some(startup));
}

/// Who bills or deletes sandboxes by their age reads one time, whatever was done to them.
#[test]
fn a_sandbox_is_as_old_after_a_pause_and_a_restore_as_before() {
    let node = FakeNode::new();
    let id = node.create();
    let created = || node.engine().get(id).unwrap().entry().record.created_at_ms;
    let born = created();
    assert_eq!(born, crate::testing::START_MS);
    let artifact = archive(&node, id);
    assert!(node.clock.now_ms() > born);
    assert_eq!(created(), born);
    let restored = node
        .engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 1),
            None,
            StartOptions {
                created_at_ms: Some(born),
                ..StartOptions::default()
            },
        )
        .unwrap();
    assert_eq!(restored.sandbox.entry().record.created_at_ms, born);
    assert!(restored.sandbox.entry().updated_at_ms > born);
}

#[test]
fn a_fence_refuses_every_restore_at_its_tenancy_or_below() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    assert_eq!(
        node.engine().fence_restore(id, Tenancy(1)).unwrap(),
        FenceOutcome::Fenced
    );
    let error = node
        .engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 1),
            None,
            StartOptions::default(),
        )
        .unwrap_err();
    assert_eq!(
        error.refusal().unwrap().code(),
        RefusalCode::StaleGeneration
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
    // A higher tenancy is not fenced.
    node.engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 2),
            None,
            StartOptions::default(),
        )
        .unwrap();
}

#[test]
fn a_lease_that_ended_or_outlasts_the_longest_is_refused() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    let mut ended = lease(&node, 1);
    ended.lease_until_ms = node.clock.now_ms() - 1;
    assert!(
        node.engine()
            .restore_archived(
                restore_request(&node, id, artifact),
                ended,
                None,
                StartOptions::default()
            )
            .is_err()
    );
    let mut long = lease(&node, 1);
    long.lease_until_ms = node.clock.now_ms() + 3_700_000;
    assert!(matches!(
        node.engine().restore_archived(
            restore_request(&node, id, artifact),
            long,
            None,
            StartOptions::default()
        ),
        Err(crate::EngineError::InvalidRequest { .. })
    ));
}

#[test]
fn a_refusal_outlasts_every_lease_and_two_are_the_higher_tenancy_and_the_later_end() {
    let longest = i64::try_from(super::LONGEST_LEASE.as_millis()).unwrap();
    // A restore at tenancy 2, `after` milliseconds past a fence of 2 and a later one of 1; under
    // the longest lease that the node would take, given just before the first, or a fresh one. A
    // node takes one attempt at a tenancy, so each is made on a node of its own.
    let restored = |after: i64, given_before: bool| {
        let node = FakeNode::new();
        let (id, artifact) = archived(&node);
        let before = ArchivedLease {
            lease_until_ms: node.clock.now_ms() + longest,
            ..lease(&node, 2)
        };
        for (tenancy, passed) in [(2, 60_000), (1, after)] {
            let fenced = node.engine().fence_restore(id, Tenancy(tenancy)).unwrap();
            assert_eq!(fenced, FenceOutcome::Fenced);
            // A fence of a lower tenancy takes nothing back.
            assert_eq!(refusal(&node, id), Some(Tenancy(2)));
            node.clock.advance(passed);
        }
        let lease = if given_before {
            before
        } else {
            lease(&node, 2)
        };
        node.engine()
            .restore_archived(
                restore_request(&node, id, artifact),
                lease,
                None,
                StartOptions::default(),
            )
            .map(|_| ())
            .map_err(|error| error.refusal().map(agentrun_launch::Refusal::code))
    };
    let stale = Err(Some(RefusalCode::StaleGeneration));
    // The last instant of the lease, of the first fence, and of the later one.
    assert_eq!(restored(longest - 60_000 - 1, true), stale);
    assert_eq!(restored(longest - 60_000 + 1, false), stale);
    assert_eq!(restored(longest, false), stale);
    assert_eq!(restored(longest + 1, false), Ok(()));
}

#[test]
fn a_node_that_holds_no_copy_restores_from_the_publication() {
    let node = FakeNode::new();
    let remote = node.publish_remote();
    let id = sandbox();
    let restored = node
        .engine()
        .restore_archived(
            restore_request(&node, id, remote.artifact_id),
            lease(&node, 3),
            Some((remote, Vec::new())),
            StartOptions::default(),
        )
        .unwrap();
    assert_eq!(restored.sandbox.entry().record.tenancy, Tenancy(3));
    assert_eq!(
        node.remote
            .fetches
            .load(std::sync::atomic::Ordering::SeqCst),
        1
    );
}

#[test]
fn a_kept_copy_that_goes_after_its_check_restores_from_the_publication() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    let mut remote = node.publish_remote();
    remote.artifact_id = artifact;
    let fetched = || {
        node.remote
            .fetches
            .load(std::sync::atomic::Ordering::SeqCst)
    };
    let before = fetched();
    // A relief takes the kept copy just after the restore found it held, before its attempt
    // holds the sandbox.
    node.host
        .inject(crate::testing::FakeFault::FilesGoAfterDescribe);
    let restored = node
        .engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 2),
            Some((remote, Vec::new())),
            StartOptions::default(),
        )
        .unwrap();
    assert_eq!(restored.sandbox.state(), NodeState::Running);
    assert_eq!(restored.sandbox.entry().record.tenancy, Tenancy(2));
    assert_eq!(fetched(), before + 1, "the publication was fetched");
    let record = crate::entry::create::load_checkpoint(&node.engine().core, &artifact).unwrap();
    assert!(crate::entry::remote::is_fetched_closure(
        std::path::Path::new(&record.directory)
    ));
}

#[test]
fn a_live_row_is_a_conflict() {
    let node = FakeNode::new();
    let id = node.create();
    let artifact = agentrun_identity::ArtifactId::new_v7(false, crate::testing::tenant());
    assert!(
        node.engine()
            .restore_archived(
                restore_request(&node, id, artifact),
                lease(&node, 1),
                None,
                StartOptions::default(),
            )
            .is_err()
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
}

#[test]
fn a_discard_ends_exactly_the_superseded_run_and_refuses_its_tenancy() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    let restored = node
        .engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 1),
            None,
            StartOptions::default(),
        )
        .unwrap();
    let execution = restored.sandbox.execution_id().unwrap();
    // Another run's discard is stale and ends nothing.
    assert_eq!(
        node.engine()
            .discard_superseded_run(id, Tenancy(1), agentrun_identity::ExecutionId::new_v7())
            .unwrap(),
        crate::DiscardOutcome::Stale
    );
    assert_eq!(
        node.engine()
            .discard_superseded_run(id, Tenancy(2), execution)
            .unwrap(),
        crate::DiscardOutcome::Stale
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    // The exact run is ended, and its tenancy refused.
    assert_eq!(
        node.engine()
            .discard_superseded_run(id, Tenancy(1), execution)
            .unwrap(),
        crate::DiscardOutcome::Discarded
    );
    // Its row does not say that the sandbox is over: it runs elsewhere.
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Ended);
    assert_eq!(row.entry().record.ended_here, Some(false));
    assert_eq!(row.end_reason(), Some("superseded"));
    let killed = node.engine().kill(id, mutation()).unwrap_err();
    assert!(matches!(killed, EngineError::NotHeld { .. }), "{killed}");
    assert!(node.host.live().is_empty());
    // A repeat answers as the first did.
    assert_eq!(
        node.engine()
            .discard_superseded_run(id, Tenancy(1), execution)
            .unwrap(),
        crate::DiscardOutcome::Discarded
    );
    let error = node
        .engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 1),
            None,
            StartOptions::default(),
        )
        .unwrap_err();
    assert_eq!(
        error.refusal().unwrap().code(),
        RefusalCode::StaleGeneration
    );
}

#[test]
fn a_discard_of_a_sandbox_the_node_does_not_run_has_ended_already() {
    let node = FakeNode::new();
    let (id, _) = archived(&node);
    assert_eq!(
        node.engine()
            .discard_superseded_run(id, Tenancy(1), agentrun_identity::ExecutionId::new_v7())
            .unwrap(),
        crate::DiscardOutcome::AlreadyEnded
    );
    assert_eq!(
        node.engine()
            .discard_superseded_run(
                sandbox(),
                Tenancy(1),
                agentrun_identity::ExecutionId::new_v7()
            )
            .unwrap(),
        crate::DiscardOutcome::AlreadyEnded
    );
}

/// The discard cancels the restore and then reads its row, which the restore may have ended by
/// then: that end is the discard's own, and one that nobody cancelled is not.
#[test]
fn a_restore_that_ends_as_soon_as_a_discard_cancels_it_was_discarded() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    node.host.inject(crate::testing::FakeFault::GuestSilent);
    let engine = node.engine();
    let run = std::thread::scope(|scope| {
        let restore = scope.spawn(|| {
            engine.restore_archived(
                restore_request(&node, id, artifact),
                lease(&node, 1),
                None,
                StartOptions::default(),
            )
        });
        wait_until("the VM starts", || !node.host.live().is_empty());
        let run = engine.get(id).unwrap().execution_id().unwrap();
        assert!(engine.core.attempts.cancel(&id, crate::Cancels::All));
        assert!(restore.join().unwrap().is_err());
        run
    });
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Ended);
    let end = |cancelled| {
        engine
            .end_superseded(id, Tenancy(1), run, cancelled)
            .unwrap()
    };
    assert_eq!(end(false), DiscardOutcome::AlreadyEnded);
    assert_eq!(refusal(&node, id), None);
    assert_eq!(end(true), DiscardOutcome::Discarded);
    assert_eq!(refusal(&node, id), Some(Tenancy(1)));
    assert!(node.host.live().is_empty());
}

/// The row of `id` as it stands, in `state` at `tenancy`.
fn put_state(node: &FakeNode, id: agentrun_identity::SandboxId, state: NodeState, tenancy: u64) {
    let store = &node.engine().core.store;
    let mut draft = store.row_any(&id).unwrap().unwrap().to_draft();
    draft.state = state;
    draft.record.tenancy = Tenancy(tenancy);
    draft.record.ended_here = (state == NodeState::Ended).then_some(true);
    let row = PreparedRow::new(draft).unwrap();
    store
        .shard_for(&id)
        .write(WriterUse::Step, |txn| txn.put_row(row))
        .unwrap();
}

fn refusal(node: &FakeNode, id: agentrun_identity::SandboxId) -> Option<Tenancy> {
    let shard = node.engine().core.store.shard_for(&id);
    shard
        .read(|view| view.restore_refusal(&id))
        .unwrap()
        .map(|refusal| refusal.tenancy)
}

fn wait_until(what: &str, mut holds: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !holds() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn status_and_fence_say_what_each_state_of_the_run_means() {
    for state in NodeState::ALL.iter().copied() {
        let node = FakeNode::new();
        let id = node.create();
        put_state(&node, id, state, 4);
        let (status, fence) = match state {
            NodeState::Running
            | NodeState::Paused
            | NodeState::Pausing
            | NodeState::Snapshotting
            | NodeState::Forking
            | NodeState::RollingBack
            | NodeState::Archiving => (RestoreStatus::Running, FenceOutcome::Restored),
            NodeState::Creating
            | NodeState::Restoring
            | NodeState::Resuming
            | NodeState::Killing
            | NodeState::Quarantined
            | NodeState::Warm => (RestoreStatus::Restoring, FenceOutcome::Restoring),
            NodeState::Ended => (RestoreStatus::Failed, FenceOutcome::Failed),
        };
        let engine = node.engine();
        assert_eq!(engine.restore_status(id, Tenancy(4)).unwrap(), status);
        assert_eq!(engine.fence_restore(id, Tenancy(4)).unwrap(), fence);
        // Nothing is refused where a run of the tenancy may live.
        let refused = (state == NodeState::Ended).then_some(Tenancy(4));
        assert_eq!(refusal(&node, id), refused, "{state}");
        // A run of another tenancy says nothing about this one.
        assert_eq!(
            engine.restore_status(id, Tenancy(5)).unwrap(),
            RestoreStatus::Unknown
        );
        assert_eq!(
            engine.fence_restore(id, Tenancy(5)).unwrap(),
            FenceOutcome::Fenced
        );
        assert_eq!(refusal(&node, id), Some(Tenancy(5)));
        assert_eq!(
            engine.restore_status(id, Tenancy(5)).unwrap(),
            RestoreStatus::Failed,
            "a fenced restore never runs"
        );
    }
}

#[test]
fn a_restore_is_restoring_while_its_checkpoint_is_resolved() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    let engine = node.engine();
    let restored = engine
        .restore_archived_from(
            restore_request(&node, id, artifact),
            lease(&node, 1),
            StartOptions::default(),
            |_| {
                assert_eq!(
                    engine.restore_status(id, Tenancy(1))?,
                    RestoreStatus::Restoring
                );
                assert_eq!(
                    engine.fence_restore(id, Tenancy(1))?,
                    FenceOutcome::Restoring
                );
                assert_eq!(refusal(&node, id), None);
                Ok::<_, EngineError>(None)
            },
        )
        .unwrap();
    assert_eq!(restored.sandbox.state(), NodeState::Running);
    assert_eq!(
        engine.fence_restore(id, Tenancy(1)).unwrap(),
        FenceOutcome::Restored
    );
}

#[test]
fn a_fence_that_arrives_first_starts_no_fetch() {
    let node = FakeNode::new();
    let remote = node.publish_remote();
    let id = sandbox();
    let engine = node.engine();
    assert_eq!(
        engine.fence_restore(id, Tenancy(2)).unwrap(),
        FenceOutcome::Fenced
    );
    let refused = engine
        .restore_archived_from(
            restore_request(&node, id, remote.artifact_id),
            lease(&node, 2),
            StartOptions::default(),
            |_| -> crate::Result<_> { panic!("a fenced restore resolves nothing") },
        )
        .unwrap_err();
    assert_eq!(
        refused.refusal().unwrap().code(),
        RefusalCode::StaleGeneration
    );
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 0);
    assert_eq!(
        engine.restore_status(id, Tenancy(2)).unwrap(),
        RestoreStatus::Failed
    );
}

#[test]
fn a_fence_and_an_acceptance_exclude_each_other() {
    let node = FakeNode::new();
    let id = sandbox();
    let engine = node.engine();
    let artifact = agentrun_identity::ArtifactId::new_v7(false, crate::testing::tenant());
    let (mut fenced_first, mut accepted_first) = (0, 0);
    for tenancy in 1..=1_000 {
        let start = std::sync::Barrier::new(2);
        let lease = lease(&node, tenancy);
        let request = restore_request(&node, id, artifact);
        let (accepted, fence) = std::thread::scope(|scope| {
            let accept = scope.spawn(|| {
                start.wait();
                engine.accept_restore(&request, lease).is_ok()
            });
            start.wait();
            let fence = engine.fence_restore(id, Tenancy(tenancy)).unwrap();
            (accept.join().unwrap(), fence)
        });
        match fence {
            FenceOutcome::Restoring => {
                assert!(accepted);
                accepted_first += 1;
            }
            // `failed` where the refused acceptance recorded its end before the fence read it.
            FenceOutcome::Fenced | FenceOutcome::Failed => {
                assert!(!accepted, "tenancy {tenancy} was fenced and taken on");
                fenced_first += 1;
            }
            FenceOutcome::Restored => panic!("nothing ran"),
        }
    }
    assert_eq!(fenced_first + accepted_first, 1_000);
}

#[test]
fn a_restore_delivered_again_and_again_while_it_fetches_is_one_attempt() {
    let node = FakeNode::new();
    let remote = node.publish_remote();
    *node.remote.delay.lock() = Duration::from_millis(200);
    let id = sandbox();
    let deliver = |after: u64| {
        std::thread::sleep(Duration::from_millis(10 * after));
        if after > 0 {
            let status = node.engine().restore_status(id, Tenancy(3)).unwrap();
            assert_ne!(status, RestoreStatus::Failed);
        }
        node.engine()
            .restore_archived(
                restore_request(&node, id, remote.artifact_id),
                lease(&node, 3),
                Some((remote.clone(), Vec::new())),
                StartOptions::default(),
            )
            .unwrap()
    };
    let ends = std::thread::scope(|scope| {
        let running: Vec<_> = (0..12)
            .map(|after| scope.spawn(move || deliver(after)))
            .collect();
        running
            .into_iter()
            .map(|delivery| delivery.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    let run = ends[0].sandbox.execution_id();
    assert!(ends.iter().all(|end| end.sandbox.execution_id() == run));
    assert_eq!(ends.iter().filter(|end| !end.replayed).count(), 1);
}

#[test]
fn a_restart_during_the_fetch_fails_the_restore() {
    let mut node = FakeNode::new();
    let id = sandbox();
    let artifact = agentrun_identity::ArtifactId::new_v7(false, crate::testing::tenant());
    let request = restore_request(&node, id, artifact);
    let lease_of = lease(&node, 2);
    assert!(node.engine().accept_restore(&request, lease_of).unwrap());
    node.restart();
    node.engine().start().unwrap();
    let engine = node.engine();
    assert_eq!(
        engine.restore_status(id, Tenancy(2)).unwrap(),
        RestoreStatus::Failed
    );
    // A late delivery of the same restore hears the same end; the next tenancy is welcome.
    let late = engine.accept_restore(&request, lease_of).unwrap_err();
    assert!(late.to_string().contains("restarted"), "{late}");
    assert!(engine.accept_restore(&request, lease(&node, 3)).unwrap());
}

#[test]
fn a_kill_during_the_fetch_stops_it_and_starts_nothing() {
    let node = FakeNode::new();
    // The node the sandbox left: the ended row of its earlier run is still here.
    let (id, artifact) = archived(&node);
    let mut remote = node.publish_remote();
    remote.artifact_id = artifact;
    let record = crate::entry::create::load_checkpoint(&node.engine().core, &artifact).unwrap();
    std::fs::remove_dir_all(&record.directory).unwrap();
    *node.remote.delay.lock() = Duration::from_secs(60);
    let engine = node.engine();
    let before = node.host.live().len();
    let asked = Instant::now();
    std::thread::scope(|scope| {
        let restore = scope.spawn(|| {
            engine.restore_archived(
                restore_request(&node, id, artifact),
                lease(&node, 1),
                Some((remote.clone(), Vec::new())),
                StartOptions::default(),
            )
        });
        wait_until("the fetch began", || {
            node.remote.fetches.load(Ordering::SeqCst) > 0
        });
        // The answer is about the restore, not the record of the run before it.
        let killed = engine.kill(id, mutation()).unwrap_err();
        assert!(matches!(killed, EngineError::NotHeld { .. }), "{killed}");
        let ended = restore.join().unwrap().unwrap_err();
        assert!(matches!(ended, EngineError::Cancelled { .. }), "{ended}");
    });
    assert!(asked.elapsed() < Duration::from_secs(20));
    assert_eq!(node.remote.given_up.load(Ordering::SeqCst), 1);
    assert_eq!(node.host.live().len(), before);
    assert_eq!(
        engine.restore_status(id, Tenancy(1)).unwrap(),
        RestoreStatus::Failed
    );
    assert_eq!(
        engine.fence_restore(id, Tenancy(1)).unwrap(),
        FenceOutcome::Failed
    );
}

#[test]
fn a_kill_of_a_start_answers_the_record_of_that_start() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    node.host.inject(crate::testing::FakeFault::GuestSilent);
    let engine = node.engine();
    std::thread::scope(|scope| {
        let restore = scope.spawn(|| {
            engine.restore_archived(
                restore_request(&node, id, artifact),
                lease(&node, 1),
                None,
                StartOptions::default(),
            )
        });
        wait_until("the VM starts", || !node.host.live().is_empty());
        assert_eq!(
            engine.fence_restore(id, Tenancy(1)).unwrap(),
            FenceOutcome::Restoring
        );
        let KillOutcome::Ended(view) = engine.kill(id, mutation()).unwrap() else {
            panic!("the kill is recorded");
        };
        assert_eq!(view.entry().record.tenancy, Tenancy(1));
        assert!(restore.join().unwrap().is_err());
    });
    assert!(node.host.live().is_empty());
}

#[test]
fn a_discard_during_the_fetch_ends_the_restore() {
    let node = FakeNode::new();
    let remote = node.publish_remote();
    *node.remote.delay.lock() = Duration::from_secs(60);
    let id = sandbox();
    let engine = node.engine();
    let before = node.host.live().len();
    std::thread::scope(|scope| {
        let restore = scope.spawn(|| {
            engine.restore_archived(
                restore_request(&node, id, remote.artifact_id),
                lease(&node, 2),
                Some((remote.clone(), Vec::new())),
                StartOptions::default(),
            )
        });
        wait_until("the fetch began", || {
            node.remote.fetches.load(Ordering::SeqCst) > 0
        });
        let any = agentrun_identity::ExecutionId::new_v7();
        assert_eq!(
            engine.discard_superseded_run(id, Tenancy(2), any).unwrap(),
            DiscardOutcome::Discarded
        );
        assert!(restore.join().unwrap().is_err());
    });
    assert_eq!(node.host.live().len(), before);
}

#[test]
fn a_restore_over_a_superseded_run_is_refused_for_good() {
    let node = FakeNode::new();
    let id = node.create();
    let artifact = agentrun_identity::ArtifactId::new_v7(false, crate::testing::tenant());
    let engine = node.engine();
    let refused = engine
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 2),
            None,
            StartOptions::default(),
        )
        .unwrap_err();
    assert!(!agentrun_error::ErrorExt::is_retryable(&refused));
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
    assert_eq!(
        engine.restore_status(id, Tenancy(2)).unwrap(),
        RestoreStatus::Failed
    );
    assert_eq!(
        engine.restore_status(id, Tenancy(0)).unwrap(),
        RestoreStatus::Running
    );
}

#[test]
fn a_restore_an_archive_ended_does_not_start_again_at_its_tenancy() {
    let node = FakeNode::new();
    let id = node.create();
    let artifact = agentrun_identity::ArtifactId::new_v7(false, crate::testing::tenant());
    put_state(&node, id, NodeState::Ended, 3);
    let late = node
        .engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 3),
            None,
            StartOptions::default(),
        )
        .unwrap_err();
    assert_eq!(late.refusal().unwrap().code(), RefusalCode::StaleGeneration);
}

/// The anchor of a sandbox that two nodes serve, as the cell holds it.
#[derive(Clone, Copy, Debug)]
enum Anchor {
    Archived,
    Pending(usize, ArchivedLease),
    Owned(usize, Tenancy),
}

/// One sandbox under an archived resume whose calls, answers and confirms are late, doubled or
/// lost: the cell acts on what the nodes answer, and on nothing else.
struct Cell {
    sandbox: agentrun_identity::SandboxId,
    anchor: Anchor,
    tenancy: Tenancy,
    /// The restores the cell took back from a node.
    reverted: Vec<(usize, Tenancy)>,
    /// The restores sent and not delivered yet; one may be here twice.
    sent: Vec<(usize, ArchivedLease)>,
    /// Where a verb of the sandbox stands half done.
    in_a_verb: bool,
    draws: u64,
}

type Pair = [FakeNode; 2];

impl Cell {
    fn draw(&mut self, below: u64) -> u64 {
        self.draws = self.draws.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut x = self.draws;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (x ^ (x >> 31)) % below
    }

    /// The runs of the sandbox that live on the nodes.
    fn runs(&self, nodes: &Pair) -> Vec<(usize, Tenancy)> {
        let row = |n: usize| nodes[n].engine().core.store.row_any(&self.sandbox).unwrap();
        (0..2)
            .filter_map(|n| Some((n, row(n)?)))
            .filter(|(_, row)| row.state != NodeState::Ended)
            .map(|(n, row)| (n, row.record.tenancy))
            .collect()
    }

    fn check(&self, nodes: &Pair) {
        let runs = self.runs(nodes);
        assert!(
            runs.iter().all(|run| !self.reverted.contains(run)),
            "{runs:?} run, and the cell took {:?} back",
            self.reverted
        );
        assert!(runs.len() < 2, "two owners: {runs:?}");
    }

    fn revert(&mut self, node: usize, tenancy: Tenancy) {
        self.reverted.push((node, tenancy));
        self.anchor = Anchor::Archived;
    }

    /// One round of the settler over a pending anchor.
    fn settle(&mut self, nodes: &Pair) {
        let Anchor::Pending(node, lease) = self.anchor else {
            return;
        };
        let (engine, tenancy) = (nodes[node].engine(), lease.tenancy);
        let lapsed = nodes[node].clock.now_ms() > lease.lease_until_ms;
        match engine.restore_status(self.sandbox, tenancy).unwrap() {
            RestoreStatus::Running => self.anchor = Anchor::Owned(node, tenancy),
            RestoreStatus::Failed => self.revert(node, tenancy),
            RestoreStatus::Unknown if lapsed => {
                match engine.fence_restore(self.sandbox, tenancy).unwrap() {
                    FenceOutcome::Restored => self.anchor = Anchor::Owned(node, tenancy),
                    FenceOutcome::Fenced | FenceOutcome::Failed => self.revert(node, tenancy),
                    FenceOutcome::Restoring => {}
                }
            }
            RestoreStatus::Unknown | RestoreStatus::Restoring => {}
        }
    }

    /// The live run enters a verb, or ends the one it is in.
    fn verb(&mut self, nodes: &Pair) {
        const MIDDLES: [NodeState; 6] = [
            NodeState::Pausing,
            NodeState::Resuming,
            NodeState::Snapshotting,
            NodeState::Forking,
            NodeState::RollingBack,
            NodeState::Archiving,
        ];
        let Some(&(node, tenancy)) = self.runs(nodes).first() else {
            return;
        };
        let state = if self.in_a_verb {
            NodeState::Running
        } else {
            let middle = usize::try_from(self.draw(MIDDLES.len() as u64)).unwrap();
            MIDDLES[middle]
        };
        self.in_a_verb = !self.in_a_verb;
        put_state(&nodes[node], self.sandbox, state, tenancy.0);
    }

    fn finish_verb(&mut self, nodes: &Pair) {
        if self.in_a_verb {
            self.verb(nodes);
        }
    }

    /// What may happen at any moment, in the middle of a fetch too.
    fn meanwhile(&mut self, nodes: &Pair, fetching: bool) {
        match self.draw(4) {
            0 => {
                let passed = i64::try_from(1 + self.draw(40_000)).unwrap();
                nodes.iter().for_each(|node| node.clock.advance(passed));
            }
            1 if !fetching => self.verb(nodes),
            _ => self.settle(nodes),
        }
        self.check(nodes);
    }

    fn resume(&mut self, nodes: &Pair) {
        if !matches!(self.anchor, Anchor::Archived) {
            return;
        }
        let node = usize::try_from(self.draw(2)).unwrap();
        self.tenancy = Tenancy(self.tenancy.0 + 1);
        let until = i64::try_from(1 + self.draw(60_000)).unwrap();
        let lease = ArchivedLease {
            tenancy: self.tenancy,
            lease_until_ms: nodes[node].clock.now_ms() + until,
            execution: None,
        };
        self.anchor = Anchor::Pending(node, lease);
        for _ in 0..self.draw(3) {
            self.sent.push((node, lease));
        }
    }

    /// A restore sent some time ago reaches its node.
    fn deliver(&mut self, nodes: &mut Pair, remotes: &[crate::RemoteCheckpoint; 2]) {
        if self.sent.is_empty() {
            return;
        }
        let at = usize::try_from(self.draw(self.sent.len() as u64)).unwrap();
        let (node, lease) = self.sent.swap_remove(at);
        let remote = &remotes[node];
        let request = restore_request(&nodes[node], self.sandbox, remote.artifact_id);
        let dies = self.draw(20) == 0;
        if dies {
            self.finish_verb(nodes);
            let _ = nodes[node].engine().accept_restore(&request, lease);
            nodes[node].restart();
            return;
        }
        let turns = self.draw(6);
        let restored = nodes[node].engine().restore_archived_from(
            request,
            lease,
            StartOptions::default(),
            |_| {
                (0..turns).for_each(|_| self.meanwhile(nodes, true));
                Ok::<_, EngineError>(Some((remote.clone(), Vec::new())))
            },
        );
        // The answer, and with it the confirm, may be lost.
        if restored.is_ok() && self.draw(2) == 0 {
            self.settle(nodes);
        }
    }
}

/// The seeds a run of the search takes where the environment names no other number.
const SEEDS: u64 = 60;

#[test]
fn no_run_starts_or_lives_where_the_cell_took_its_restore_back() {
    let seeds = std::env::var("AGENTRUN_TEST_SEEDS").map_or(SEEDS, |text| text.parse().unwrap());
    let mut nodes = [FakeNode::new(), FakeNode::new()];
    let remotes = [nodes[0].publish_remote(), nodes[1].publish_remote()];
    let (mut owned, mut reverted) = (0, 0);
    for seed in 0..seeds {
        let mut cell = Cell {
            sandbox: sandbox(),
            anchor: Anchor::Archived,
            tenancy: Tenancy::BIRTH,
            reverted: Vec::new(),
            sent: Vec::new(),
            in_a_verb: false,
            draws: seed,
        };
        for _ in 0..24 {
            match cell.draw(6) {
                0 => cell.resume(&nodes),
                1 | 2 => cell.deliver(&mut nodes, &remotes),
                _ => cell.meanwhile(&nodes, false),
            }
            cell.check(&nodes);
        }
        // What was sent arrives, and the settler decides.
        while !cell.sent.is_empty() {
            cell.deliver(&mut nodes, &remotes);
            cell.check(&nodes);
        }
        cell.finish_verb(&nodes);
        nodes.iter().for_each(|node| node.clock.advance(120_000));
        cell.settle(&nodes);
        cell.check(&nodes);
        match cell.anchor {
            Anchor::Owned(node, tenancy) => {
                owned += 1;
                assert_eq!(cell.runs(&nodes), [(node, tenancy)], "seed {seed}");
                nodes[node].engine().kill(cell.sandbox, mutation()).unwrap();
            }
            Anchor::Archived => assert!(cell.runs(&nodes).is_empty(), "seed {seed}"),
            Anchor::Pending(..) => panic!("seed {seed}: {:?} is not decided", cell.anchor),
        }
        reverted += cell.reverted.len();
    }
    assert!(
        owned > 0 && reverted > 0,
        "{owned} owned, {reverted} reverted"
    );
}
