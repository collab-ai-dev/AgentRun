//! The guest's unmounts around a capture, against the fake node's guest and mount plane.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_node_store::NodeState;

use crate::subsystems::TemplateHooks;
use crate::testing::{FakeNode, live_mount, live_mounts, mounted, mutation, sandbox};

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

fn scratch(name: &str) -> agentrun_mounts::Declaration {
    use agentrun_mounts::declaration::{ScratchFs, ScratchSpec, SnapshotPolicy};
    agentrun_mounts::Declaration::new(agentrun_mounts::DeclarationFields {
        name: agentrun_mounts::MountName::parse(name).unwrap(),
        guest_path: agentrun_domain::GuestPath::parse(&format!("/{name}")).unwrap(),
        source: agentrun_mounts::Source::Ephemeral(ScratchSpec {
            size_bytes: 1 << 30,
            fs: ScratchFs::Ext4,
            owner: None,
            mode: None,
        }),
        snapshot_policy: SnapshotPolicy::Excluded,
        device_profile: None,
        cache: None,
    })
    .unwrap()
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
