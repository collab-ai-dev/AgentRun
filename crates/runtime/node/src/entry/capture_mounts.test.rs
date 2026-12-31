//! The guest's unmounts around a capture, against the fake node's guest and mount plane.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::panic::{AssertUnwindSafe, catch_unwind};

use agentrun_error::ErrorExt as _;
use agentrun_node_store::NodeState;

use crate::kp::{Point, hook};
use crate::metrics::{PHASES, PhaseLabel};
use crate::subsystems::TemplateHooks;
use crate::testing::{
    FakeNode, live_mount, live_mounts, mounted, mutation, sandbox, scratch_disk as scratch,
};

fn pause_request() -> crate::PauseRequest {
    crate::PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

#[test]
fn a_pause_has_the_guest_unmount_its_live_mounts_before_the_servers_stop() {
    let acquired = PHASES.phase_count(PhaseLabel::LiveMountAcquire);
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap();
    assert!(PHASES.phase_count(PhaseLabel::LiveMountAcquire) > acquired);
    let paused = node.engine().pause(id, pause_request()).unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    let script = node.guest.script.lock();
    assert_eq!(script.unmounted, vec![(id, vec!["data".to_owned()])]);
    assert!(script.mounted_again.is_empty(), "the guest does not run on");
    drop(script);
    // The capture released the servers.
    assert!(adapter.plane().ledger().attachments().unwrap().is_empty());
}

#[test]
fn a_busy_live_mount_refuses_the_pause_and_the_guest_runs_on_with_its_mounts() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap();
    node.guest.script.lock().busy.push(id);
    let error = node.engine().pause(id, pause_request()).unwrap_err();
    assert!(
        error.to_string().contains("live_fs_busy") && error.to_string().contains("pid 7"),
        "{error}"
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    let script = node.guest.script.lock();
    assert!(script.unmounted.is_empty());
    // Mounted again: once at the refusal, once as the run went on.
    assert!(
        script
            .mounted_again
            .iter()
            .all(|(s, live, _)| *s == id && *live == 1)
    );
    assert!(!script.mounted_again.is_empty());
    drop(script);
    // The servers stayed: the plane still holds the mount.
    assert_eq!(adapter.plane().ledger().attachments().unwrap().len(), 1);
    // Free again, the pause goes through.
    node.guest.script.lock().busy.clear();
    assert_eq!(
        node.engine().pause(id, pause_request()).unwrap().state(),
        NodeState::Paused
    );
}

#[test]
fn a_snapshot_has_the_guest_unmount_and_mount_again_and_keeps_the_servers() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap();
    node.engine()
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap();
    let script = node.guest.script.lock();
    assert_eq!(script.unmounted, vec![(id, vec!["data".to_owned()])]);
    assert_eq!(script.mounted_again, vec![(id, 1, 0)]);
    drop(script);
    assert_eq!(adapter.plane().ledger().attachments().unwrap().len(), 1);
}

#[test]
fn a_snapshot_parks_each_scratch_disk_and_the_guest_mounts_it_again_after() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), mounted(vec![scratch("cache")]))
        .unwrap();
    assert_eq!(
        node.guest.script.lock().blocks,
        vec![(id, "cache".to_owned())]
    );
    // It goes with the sandbox's checkpoint: no restore declares it again.
    let row = node.engine().get(id).unwrap();
    assert_eq!(crate::row_live_mounts(row.entry()), None);
    let timed = || {
        [PhaseLabel::ScratchUnmount, PhaseLabel::ScratchMount]
            .map(|phase| PHASES.phase_count(phase))
    };
    let before = timed();
    node.network.journal.take();
    node.engine()
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap();
    let script = node.guest.script.lock();
    assert_eq!(script.unmounted_blocks, vec![(id, "cache".to_owned())]);
    assert_eq!(script.mounted_again, vec![(id, 0, 1)]);
    let after = timed();
    assert!(after[0] > before[0] && after[1] > before[1], "{after:?}");
    drop(script);
    // Who comes while the guest is without its disk is told to come again, and its egress stays.
    let steps = node.network.journal.take();
    let of_network = steps.iter().filter(|step| step.starts_with("network"));
    assert_eq!(
        of_network.collect::<Vec<_>>(),
        [&"network: hold sessions", &"network: let sessions"]
    );
}

#[test]
fn a_snapshot_that_takes_nothing_from_its_guest_refuses_no_session() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine().create(node.boot_request(id)).unwrap();
    node.network.journal.take();
    node.engine().snapshot(id, snapshot_request()).unwrap();
    let steps = node.network.journal.take();
    assert!(!steps.contains(&"network: hold sessions"), "{steps:?}");
}

/// Only the process that asked the guest to unmount knew that it had to mount again.
#[test]
fn a_snapshot_that_a_restart_finds_sealed_leaves_the_guest_its_scratch_disk() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let mut node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), mounted(vec![scratch("cache")]))
        .unwrap();
    // It ends as the capture is written, and the guest never heard of it again.
    node.guest.script.lock().mount_again_fails = 1;
    hook::arm(|point, _| point == Point::Named("S2"));
    let request = crate::SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    };
    let crashed = catch_unwind(AssertUnwindSafe(|| node.engine().snapshot(id, request)));
    hook::disarm();
    assert!(crashed.is_err());
    node.restart();
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    assert!(node.guest.script.lock().mounted_again.is_empty());
    assert_eq!(node.engine().mend_networks(), 1);
    assert_eq!(node.guest.script.lock().mounted_again, [(id, 0, 1)]);
}

#[test]
fn a_busy_scratch_disk_refuses_the_snapshot_and_the_guest_runs_on() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), mounted(vec![scratch("cache")]))
        .unwrap();
    node.guest.script.lock().busy.push(id);
    let error = node
        .engine()
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap_err();
    assert!(error.to_string().contains("pid 9"), "{error}");
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    let steps = node.network.journal.take();
    let last = steps.iter().rfind(|step| step.ends_with("sessions"));
    assert_eq!(last, Some(&"network: let sessions"), "{steps:?}");
}

fn snapshot_request() -> crate::SnapshotRequest {
    crate::SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    }
}

/// The node's calls of the driver, from the first of `first`.
fn calls_from(node: &FakeNode, first: &str) -> Vec<&'static str> {
    let calls = node.host.calls();
    let at = calls
        .iter()
        .position(|call| *call == first)
        .unwrap_or(calls.len());
    calls[at..].to_vec()
}

/// A checkpoint of a VM with a live filesystem: the guest unmounts it strictly, the driver
/// detaches its device, the VMM snapshots, the driver attaches the device again and the guest
/// that runs on mounts it again.
#[test]
fn a_snapshot_detaches_each_live_filesystem_around_its_capture_and_attaches_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = crate::testing::filesystem_mounts(dir.path());
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter as _);
    let id = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![crate::testing::shared_directory(dir.path())]),
        )
        .unwrap();
    node.engine().snapshot(id, snapshot_request()).unwrap();
    assert_eq!(
        calls_from(&node, "detach_fs"),
        vec!["detach_fs", "snapshot", "attach_fs"]
    );
    let script = node.guest.script.lock();
    assert_eq!(script.unmounted_filesystems, vec![(id, "work".to_owned())]);
    assert_eq!(script.remounted_filesystems, vec![(id, "work".to_owned())]);
    drop(script);
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
}

/// A live filesystem a process holds refuses the checkpoint before any device is detached, and
/// the guest runs on with it.
#[test]
fn a_busy_live_filesystem_refuses_the_snapshot_and_the_guest_runs_on() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = crate::testing::filesystem_mounts(dir.path());
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter as _);
    let id = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![crate::testing::shared_directory(dir.path())]),
        )
        .unwrap();
    node.guest.script.lock().filesystems_busy.push(id);
    let error = node.engine().snapshot(id, snapshot_request()).unwrap_err();
    assert!(error.to_string().contains("live_fs_busy"), "{error}");
    assert!(!node.host.calls().contains(&"detach_fs"));
    assert!(!node.host.calls().contains(&"snapshot"));
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
}

/// A pause detaches the live filesystem before the VMM writes the checkpoint, whose VM then
/// holds none of its device: the resume attaches it to the restored VM and the guest mounts it.
#[test]
fn a_resume_attaches_the_live_filesystems_its_pause_detached() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = crate::testing::filesystem_mounts(dir.path());
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter as _);
    let id = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![crate::testing::shared_directory(dir.path())]),
        )
        .unwrap();
    let paused = node.engine().pause(id, pause_request()).unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    let calls = calls_from(&node, "detach_fs");
    assert_eq!(calls.first(), Some(&"detach_fs"));
    assert!(
        !calls.contains(&"attach_fs"),
        "the paused VM ended: {calls:?}"
    );
    assert!(node.guest.script.lock().remounted_filesystems.is_empty());

    node.engine().resume(id, mutation()).unwrap();
    let calls = calls_from(&node, "restore");
    assert!(calls.contains(&"attach_fs"), "{calls:?}");
    assert_eq!(
        node.guest.script.lock().remounted_filesystems,
        vec![(id, "work".to_owned())]
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
}

/// A restore of the run's own checkpoint has the guest mount each scratch disk from the
/// restored VM's drive, with its fresh root, before its live mounts: a disk the capture dropped
/// (fresh over its base) takes the parked path again; one it kept the agent answers as mounted.
#[test]
fn a_resume_mounts_each_scratch_disk_from_the_restored_drive() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), mounted(vec![scratch("cache")]))
        .unwrap();
    assert_eq!(
        node.engine().pause(id, pause_request()).unwrap().state(),
        NodeState::Paused
    );
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    assert_eq!(
        node.guest.script.lock().blocks,
        vec![(id, "cache".to_owned()), (id, "cache".to_owned())],
        "mounted at the boot, and again after the restore"
    );
}

/// A pause request of an archived pause.
fn archived_pause() -> crate::PauseRequest {
    crate::PauseRequest {
        archived: true,
        ..pause_request()
    }
}

/// A sandbox of `node` started with `mounts`, archived: its row ended, its checkpoint a kept
/// copy.
fn archived_with(
    node: &FakeNode,
    mounts: Vec<agentrun_mounts::Declaration>,
) -> (agentrun_identity::SandboxId, agentrun_identity::ArtifactId) {
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), mounted(mounts))
        .unwrap();
    let paused = node.engine().pause(id, archived_pause()).unwrap();
    for _ in 0..6 {
        node.clock.advance(1_000);
        node.engine().run_chores();
        node.engine().run_archives();
        for status in node.engine().owed_publications().unwrap() {
            node.engine().turn_publication(status.artifact_id).unwrap();
        }
    }
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
    (id, paused.checkpoint().unwrap())
}

/// The archived resume of `id` from `artifact`, under a lease at tenancy 1.
fn restore_archived(
    node: &FakeNode,
    id: agentrun_identity::SandboxId,
    artifact: agentrun_identity::ArtifactId,
    mounts: Vec<agentrun_mounts::Declaration>,
) -> crate::Result<crate::CreateOutcome> {
    use crate::Clock as _;
    let mut request = node.boot_request(id);
    request.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    request.digest = agentrun_identity::SemanticDigest::of_bytes(b"archived resume");
    node.engine().restore_archived(
        request,
        crate::ArchivedLease {
            tenancy: agentrun_identity::Tenancy(1),
            lease_until_ms: node.clock.now_ms() + 900_000,
            execution: None,
        },
        None,
        mounted(mounts),
    )
}

/// A restore of an archived sandbox (as on another node, or a move's target) carries the
/// record's scratch disks: the checkpoint's drive lays each fresh over its base, the guest
/// mounts it with its declared root again, and the run's own captures drop it as the boot's
/// did. No base is built here and no row is written: the checkpoint carries the disk.
#[test]
fn an_archived_resume_mounts_each_scratch_disk_fresh_from_the_checkpoint_s_drive() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let (id, artifact) = archived_with(&node, vec![scratch("cache")]);
    assert_eq!(
        node.guest.script.lock().unmounted_blocks,
        vec![(id, "cache".to_owned())],
        "the archived pause dropped the disk"
    );
    let restored = restore_archived(&node, id, artifact, vec![scratch("cache")]).unwrap();
    assert_eq!(restored.sandbox.state(), NodeState::Running);
    assert_eq!(
        node.guest.script.lock().blocks,
        vec![(id, "cache".to_owned()), (id, "cache".to_owned())],
        "mounted at the boot, and fresh after the restore"
    );
    let rows = adapter.plane().ledger().attachments().unwrap();
    assert!(rows.is_empty(), "{rows:?}");
    node.engine().snapshot(id, snapshot_request()).unwrap();
    assert_eq!(
        node.guest.script.lock().unmounted_blocks,
        vec![(id, "cache".to_owned()), (id, "cache".to_owned())],
        "the restored run's snapshot drops it too"
    );
}

/// A record whose scratch disks the checkpoint's drives do not hold fails the compatibility
/// check before any side effect.
#[test]
fn a_restore_refuses_a_scratch_disk_its_checkpoint_does_not_hold() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter as _);
    let (id, artifact) = archived_with(&node, Vec::new());
    let error = restore_archived(&node, id, artifact, vec![scratch("cache")]).unwrap_err();
    assert!(error.to_string().contains("scratch"), "{error}");
    assert!(node.guest.script.lock().blocks.is_empty());
    assert!(node.host.live().is_empty());
}

/// A checkpoint fetched from its publication says where its guest mounts each scratch disk: a
/// start on another node names none, and finds the disk in its place. One that does not say it is
/// refused with no VM started, since its guest would find an empty read-only directory there.
#[test]
fn a_fetched_checkpoint_brings_its_scratch_disks_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter as _);
    let engine = node.engine();
    let source = sandbox();
    engine
        .create_with_options(node.boot_request(source), mounted(vec![scratch("cache")]))
        .unwrap();
    let remote = node.publish_remote_of(source);
    let named = crate::entry::carried_scratch::SCRATCH_DISKS;
    assert!(remote.files.iter().any(|file| file.name == named));
    let mut silent = remote.clone();
    silent.artifact_id = agentrun_identity::ArtifactId::new_v7(false, crate::testing::tenant());
    silent.files.retain(|file| file.name != named);

    let id = sandbox();
    engine
        .create_from_remote(node.remote_request(id, &remote), remote)
        .unwrap();
    let mounted = (id, "cache".to_owned());
    assert!(node.guest.script.lock().blocks.contains(&mounted));

    let live = node.host.live().len();
    let id = sandbox();
    let error = engine
        .create_from_remote(node.remote_request(id, &silent), silent)
        .unwrap_err();
    assert!(error.to_string().contains("scratch"), "{error}");
    assert_eq!(node.host.live().len(), live);
}

/// A fork's child restores the source's checkpoint, which dropped the scratch disks: its
/// guest mounts each fresh from the checkpoint's drive.
#[test]
fn a_fork_child_mounts_its_parent_s_scratch_disks_fresh() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter as _);
    let parent = sandbox();
    node.engine()
        .create_with_options(node.boot_request(parent), mounted(vec![scratch("cache")]))
        .unwrap();
    let forked = node
        .engine()
        .fork(
            parent,
            crate::entry::fork::ForkRequest {
                mutation: mutation(),
                count: 1,
                hook_timeout_ms: None,
                child: node.boot_request(sandbox()),
            },
        )
        .unwrap();
    assert!(forked.failure.is_none(), "{:?}", forked.failure);
    let child = forked.children[0].sandbox_id();
    assert_eq!(forked.children[0].state(), NodeState::Running);
    assert!(
        node.guest
            .script
            .lock()
            .blocks
            .contains(&(child, "cache".to_owned())),
        "the child mounts the disk"
    );
}

/// A pause whose capture a crash interrupted is sealed again by recovery as its capture chose:
/// an archived pause drops its scratch disks, so its checkpoint names them as dropped.
#[test]
fn a_pause_sealed_again_after_a_crash_drops_the_scratch_disks_as_its_capture_did() {
    use crate::kp::{Crash, Point, hook};
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let mut node = FakeNode::with_mounts(TemplateHooks::default(), adapter as _);
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), mounted(vec![scratch("cache")]))
        .unwrap();
    hook::arm(|point, _| point == Point::Named("P3"));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        node.engine().pause(id, archived_pause())
    }));
    hook::disarm();
    assert!(
        outcome
            .expect_err("the pause crashed")
            .downcast_ref::<Crash>()
            .is_some()
    );
    node.restart();
    let row = node.engine().get(id).unwrap();
    let artifact = row.checkpoint().expect("recovery sealed the pause");
    let record = crate::entry::create::load_checkpoint(&node.engine().core, &artifact).unwrap();
    let dropped: Vec<String> = record
        .scratch
        .unwrap_or_default()
        .iter()
        .map(|declaration| declaration.name().to_string())
        .collect();
    assert_eq!(dropped, vec!["cache".to_owned()]);
}

/// A live filesystem's detach that fails and whose rollback fails too leaves the guest
/// without a filesystem it had: the outcome is indeterminate, and the sandbox is quarantined.
#[test]
fn a_detach_whose_rollback_fails_quarantines_the_sandbox() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = crate::testing::filesystem_mounts(dir.path());
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter as _);
    let id = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![crate::testing::shared_directory(dir.path())]),
        )
        .unwrap();
    node.host.inject(crate::testing::FakeFault::DetachFsFails);
    node.guest.script.lock().filesystems_unmountable.push(id);
    node.engine().snapshot(id, snapshot_request()).unwrap_err();
    assert!(!node.host.calls().contains(&"snapshot"));
    assert_eq!(
        node.engine().get(id).unwrap().state(),
        NodeState::Quarantined
    );
}

/// The same at a pause: the sandbox is quarantined, not run on.
#[test]
fn a_pause_whose_detach_rollback_fails_quarantines_the_sandbox() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = crate::testing::filesystem_mounts(dir.path());
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter as _);
    let id = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![crate::testing::shared_directory(dir.path())]),
        )
        .unwrap();
    node.host.inject(crate::testing::FakeFault::DetachFsFails);
    node.guest.script.lock().filesystems_unmountable.push(id);
    node.engine().pause(id, pause_request()).unwrap_err();
    assert!(!node.host.calls().contains(&"checkpoint"));
    assert_eq!(
        node.engine().get(id).unwrap().state(),
        NodeState::Quarantined
    );
}

/// A node with one sandbox that keeps the live mount `/data` through its captures.
fn keeping(
    dir: &std::path::Path,
    provider: &std::sync::Arc<crate::testing::FakeLiveProvider>,
) -> (FakeNode, agentrun_identity::SandboxId) {
    let adapter = crate::testing::live_mounts_of(dir, 4, std::sync::Arc::clone(provider));
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter as _);
    let id = sandbox();
    let mut options = mounted(vec![live_mount("data", "/data", "vol-a")]);
    options.mounts.live_fs = Some(agentrun_mounts::LiveFsCapture::RemountOnResume);
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    (node, id)
}

/// Pages a process stored through a shared mapping reach the mount's server only while the
/// network reaches it: the workload stops and writes them back before the network closes.
#[test]
fn a_pause_that_keeps_live_mounts_holds_the_workload_while_the_servers_are_reached() {
    let dir = tempfile::tempdir().unwrap();
    let provider = std::sync::Arc::default();
    let (node, id) = keeping(dir.path(), &provider);
    node.engine().pause(id, pause_request()).unwrap();
    let script = node.guest.script.lock();
    let budget = node.engine().core.settings.workload_hold_budget;
    assert_eq!(
        script.holds,
        vec![(id, vec!["/data".to_owned()], budget, true)]
    );
    assert!(script.held.contains(&id), "it is captured as it stands");
    assert_eq!(script.sheds.len(), 1, "the shed is a step of its own");
    drop(script);
    node.engine().resume(id, mutation()).unwrap();
    let script = node.guest.script.lock();
    assert!(script.held.is_empty(), "it runs again, on its new mounts");
}

#[test]
fn a_guest_with_no_live_mount_to_write_back_is_not_held() {
    let dir = tempfile::tempdir().unwrap();
    let node = FakeNode::with_mounts(TemplateHooks::default(), live_mounts(dir.path(), 4) as _);
    // One has none, one unmounts it before the capture.
    let detaches = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(detaches),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap();
    for id in [node.create(), detaches] {
        node.engine().pause(id, pause_request()).unwrap();
    }
    assert!(node.guest.script.lock().holds.is_empty());
}

#[test]
fn a_guest_that_does_not_write_back_in_time_is_not_captured_and_runs_on() {
    let dir = tempfile::tempdir().unwrap();
    let provider = std::sync::Arc::default();
    let (node, id) = keeping(dir.path(), &provider);
    {
        let mut script = node.guest.script.lock();
        script.refuses_hold.push(id);
        // The first answers of the release are lost too.
        script.lost_releases = 2;
    }
    let error = node.engine().pause(id, pause_request()).unwrap_err();
    assert!(
        error.to_string().contains("live_fs_not_written_back"),
        "{error}"
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    assert!(!node.host.calls().contains(&"checkpoint"));
    let mut script = node.guest.script.lock();
    assert!(script.held.is_empty(), "its workload runs again");
    script.refuses_hold.clear();
    drop(script);
    assert_eq!(
        node.engine().pause(id, pause_request()).unwrap().state(),
        NodeState::Paused
    );
}

/// A capture that fails after the hold gives back a guest whose workload runs.
#[test]
fn a_capture_that_fails_lets_the_held_workload_run() {
    let dir = tempfile::tempdir().unwrap();
    let provider = std::sync::Arc::default();
    let (node, id) = keeping(dir.path(), &provider);
    node.host.inject(crate::testing::FakeFault::CaptureFails(
        agentrun_error::Disposition::NotApplied,
    ));
    node.engine().pause(id, pause_request()).unwrap_err();
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    let script = node.guest.script.lock();
    assert_eq!(script.holds.len(), 1);
    assert!(script.held.is_empty());
}

/// The next run of an archive starts on any node, whose servers read the store alone.
#[test]
fn a_capture_that_may_leave_the_node_waits_until_the_stores_hold_everything() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let provider: std::sync::Arc<crate::testing::FakeLiveProvider> = std::sync::Arc::default();
    let (node, id) = keeping(dir.path(), &provider);
    provider.owed.store(3, Ordering::SeqCst);
    let error = node.engine().pause(id, archived_pause()).unwrap_err();
    assert!(
        error.to_string().contains("live_fs_not_stored") && error.to_string().contains("3 changes"),
        "{error}"
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    assert!(node.guest.script.lock().held.is_empty());
    // A pause that stays here keeps what is owed on this node's disk.
    let asked = provider.flushes.load(Ordering::SeqCst);
    node.engine().pause(id, pause_request()).unwrap();
    assert_eq!(provider.flushes.load(Ordering::SeqCst), asked);
    node.engine().resume(id, mutation()).unwrap();
    provider.owed.store(0, Ordering::SeqCst);
    node.engine().pause(id, archived_pause()).unwrap();
    assert_eq!(
        provider.flushes.load(Ordering::SeqCst),
        asked + 2,
        "once while the guest runs, once when it stands still"
    );
}

/// A pause that stays here does not wait for the stores. What leaves later does.
#[test]
fn a_paused_sandbox_does_not_leave_before_the_stores_hold_everything() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let provider: std::sync::Arc<crate::testing::FakeLiveProvider> = std::sync::Arc::default();
    let adapter = crate::testing::live_mounts_of(dir.path(), 4, std::sync::Arc::clone(&provider));
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    let mut options = mounted(vec![live_mount("data", "/data", "vol-a")]);
    options.mounts.live_fs = Some(agentrun_mounts::LiveFsCapture::RemountOnResume);
    let engine = node.engine();
    engine
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    provider.kept_from_ending.store(true, Ordering::SeqCst);
    engine.pause(id, pause_request()).unwrap();

    let moves = || {
        let plan = crate::HandoffRecord {
            plan: serde_json::json!({}),
            migration: agentrun_identity::Uuid::now_v7(),
            running: false,
            stop_timeout_secs: 20,
            stopped_at_ms: 0,
            running_deadline_ms: None,
        };
        engine.handoff_pause(id, mutation(), plan)
    };
    let error = moves().unwrap_err();
    assert!(error.to_string().contains("lack 1 changes"), "{error}");
    assert!(error.is_retryable());
    // An archive is taken, and publishes nothing yet.
    engine.pause(id, archived_pause()).unwrap();
    for _ in 0..3 {
        assert_eq!(engine.run_archives().started, 0);
        node.clock.advance(60_000);
    }
    assert!(engine.owed_publications().unwrap().is_empty());
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Paused);

    provider.kept_from_ending.store(false, Ordering::SeqCst);
    adapter.plane().finish_releases().unwrap();
    assert_eq!(engine.run_archives().started, 1);
}

#[test]
fn a_create_that_asks_a_longer_hold_than_the_node_gives_is_sent_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let node = FakeNode::with_mounts(TemplateHooks::default(), live_mounts(dir.path(), 4) as _);
    let id = sandbox();
    let options = |ms: u32| {
        let mut options = mounted(vec![live_mount("data", "/data", "vol-a")]);
        options.mounts.live_fs = Some(agentrun_mounts::LiveFsCapture::RemountOnResume);
        options.mounts.hold_budget_ms = Some(ms);
        options
    };
    let error = node
        .engine()
        .create_with_options(node.boot_request(id), options(60_001))
        .unwrap_err();
    let refusal = error.refusal().unwrap();
    assert_eq!(refusal.code(), agentrun_launch::RefusalCode::NodeInfeasible);
    assert_eq!(refusal.subject(), None, "other creates still come here");
    node.engine()
        .create_with_options(node.boot_request(id), options(60_000))
        .unwrap();
}

/// Another sandbox may start from it, which the servers of this one do not answer: whatever the
/// policy keeps through a pause, a snapshot and a fork's source hold no live mount.
#[test]
fn what_another_sandbox_starts_from_holds_no_live_mount() {
    let dir = tempfile::tempdir().unwrap();
    let (node, id) = keeping(dir.path(), &std::sync::Arc::default());
    let unmounted = || std::mem::take(&mut node.guest.script.lock().unmounted);
    node.engine().snapshot(id, snapshot_request()).unwrap();
    assert_eq!(unmounted(), [(id, vec!["data".to_owned()])]);
    assert_eq!(node.guest.script.lock().mounted_again, [(id, 1, 0)]);
    let request = crate::entry::fork::ForkRequest {
        mutation: mutation(),
        count: 1,
        hook_timeout_ms: None,
        child: node.boot_request(sandbox()),
    };
    let forked = node.engine().fork(id, request.clone()).unwrap();
    assert!(forked.failure.is_none(), "{:?}", forked.failure);
    assert_eq!(unmounted(), [(id, vec!["data".to_owned()])]);

    // A process holds it: nothing is captured, and the guest keeps its mount and runs on.
    node.guest.script.lock().busy.push(id);
    let request = crate::entry::fork::ForkRequest {
        mutation: mutation(),
        ..request
    };
    let error = node.engine().fork(id, request).unwrap_err();
    assert!(error.to_string().contains("live_fs_busy"), "{error}");
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    // Its pause keeps the mount, which nobody has to let go.
    node.engine().pause(id, pause_request()).unwrap();
}

#[test]
fn a_template_is_not_published_from_a_sandbox_with_a_live_mount() {
    let dir = tempfile::tempdir().unwrap();
    let (node, id) = keeping(dir.path(), &std::sync::Arc::default());
    let artifact = agentrun_identity::ArtifactId::of_operation(
        false,
        id.tenant(),
        mutation().operation_id,
        agentrun_identity::ArtifactPurpose::ForkSource,
    );
    let error = (node.engine())
        .snapshot_source(
            id,
            snapshot_request(),
            artifact,
            agentrun_identity::ArtifactId::new_v7(false, id.tenant()),
            std::time::Instant::now() + std::time::Duration::from_secs(60),
        )
        .unwrap_err();
    assert!(error.to_string().contains("live_fs_template"), "{error}");
}

/// A create names all of it: the refusal costs nothing, and a pause nobody could take back is
/// not found out at the deadline.
#[test]
fn a_lifecycle_whose_captures_the_mounts_forbid_is_refused_at_the_create_and_at_a_change() {
    use agentrun_mounts::LiveFsCapture;
    use agentrun_node_store::ExpiryAction;
    let dir = tempfile::tempdir().unwrap();
    let node = FakeNode::with_mounts(TemplateHooks::default(), live_mounts(dir.path(), 9) as _);
    let options = |policy| {
        let mut options = mounted(vec![live_mount("data", "/data", "vol-a")]);
        options.mounts.live_fs = Some(policy);
        options
    };
    let refused = |request: crate::CreateRequest, options: crate::StartOptions, why: &str| {
        let id = request.sandbox_id;
        let error = (node.engine())
            .create_with_options(request, options)
            .unwrap_err();
        assert!(
            matches!(&error, crate::EngineError::NotCapturable { reason, .. } if reason == why),
            "{error}"
        );
        assert!(node.engine().core.row_any(&id).unwrap().is_none(), "no row");
    };
    let mut pauses = node.boot_request(sandbox());
    pauses.lifecycle.on_expiry = ExpiryAction::Pause;
    let (none, detach) = (LiveFsCapture::NoCapture, LiveFsCapture::DetachOnPause);
    refused(pauses.clone(), options(none), "live_fs_no_capture");
    refused(pauses.clone(), options(detach), "live_fs_unattended");
    let mut idles = node.boot_request(sandbox());
    idles.lifecycle.idle_timeout_secs = Some(60);
    refused(idles, options(detach), "live_fs_unattended");
    let mut replicated = options(LiveFsCapture::RemountOnResume);
    replicated.replica_period_secs = Some(60);
    let request = node.boot_request(sandbox());
    refused(request, replicated, "live_fs_unattended");
    let kept = options(LiveFsCapture::RemountOnResume);
    node.engine().create_with_options(pauses, kept).unwrap();

    // One that asked nothing of the kind is not changed to.
    let id = sandbox();
    let request = node.boot_request(id);
    (node.engine())
        .create_with_options(request, options(detach))
        .unwrap();
    let patch = crate::PatchRequest {
        mutation: mutation(),
        labels: None,
        lifecycle: Some(crate::LifecyclePatch {
            on_expiry: Some(ExpiryAction::Pause),
            ..crate::LifecyclePatch::default()
        }),
    };
    let error = node.engine().patch(id, patch).unwrap_err();
    assert!(error.to_string().contains("live_fs_unattended"), "{error}");
}
