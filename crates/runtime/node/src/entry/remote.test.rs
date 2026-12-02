#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use agentrun_identity::ArtifactId;
use agentrun_node_store::{NodeState, ServedFrom};

use super::RemoteCheckpoint;
use crate::testing::{FakeNode, sandbox, tenant};
use crate::{EngineError, StartSource};

fn published(node: &FakeNode) -> RemoteCheckpoint {
    node.publish_remote()
}

fn remote_request(
    node: &FakeNode,
    id: agentrun_identity::SandboxId,
    remote: &RemoteCheckpoint,
) -> crate::CreateRequest {
    node.remote_request(id, remote)
}

#[test]
fn a_checkpoint_not_held_is_fetched_then_restored() {
    let node = FakeNode::new();
    let remote = published(&node);
    let engine = node.engine();
    let id = sandbox();
    let created = engine
        .create_from_remote(remote_request(&node, id, &remote), remote.clone())
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    assert_eq!(created.served_from, ServedFrom::Snapshot);
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    let record = crate::entry::create::load_checkpoint(&engine.core, &remote.artifact_id).unwrap();
    assert!(PathBuf::from(&record.directory).exists());

    // The node holds it now: a second restore fetches nothing.
    let again = sandbox();
    engine
        .create_from_remote(remote_request(&node, again, &remote), remote.clone())
        .unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
}

#[test]
fn a_fetch_the_origin_refuses_writes_nothing() {
    let node = FakeNode::new();
    let mut remote = published(&node);
    remote.files[0].digest = "missing".to_owned();
    let id = sandbox();
    let error = node
        .engine()
        .create_from_remote(remote_request(&node, id, &remote), remote.clone())
        .unwrap_err();
    assert!(matches!(error, EngineError::Subsystem { .. }), "{error}");
    assert!(matches!(
        node.engine().get(id),
        Err(EngineError::NotFound { .. })
    ));
    let staged = node
        .settings
        .snapshots_dir()
        .join(format!(".remote-{}.tmp", remote.artifact_id));
    assert!(!staged.exists(), "the staging directory is removed");
}

#[test]
fn a_create_that_names_another_checkpoint_than_its_descriptor_is_refused() {
    let node = FakeNode::new();
    let remote = published(&node);
    let mut request = remote_request(&node, sandbox(), &remote);
    request.source = StartSource::Checkpoint {
        artifact_id: ArtifactId::new_v7(false, tenant()),
    };
    assert!(matches!(
        node.engine().create_from_remote(request, remote),
        Err(EngineError::InvalidRequest { .. })
    ));
}

// ---------------------------------------------------------------- published disk chains

use agentrun_chains::Hold;
use agentrun_chains::names::{image_name, sealed_name, writer_name};
use agentrun_cow::engine::{CowEngine, EngineOptions};
use agentrun_vmm_ir::test_support::linux_spec;
use agentrun_vmm_ir::{DriveRole, VmDescription};

use super::RemoteDisk;

/// The template disk's drive and size.
fn template_drive(node: &FakeNode) -> (u32, u64) {
    let spec = linux_spec(&node.dir.path().display().to_string()).unwrap();
    let description = VmDescription::new(spec).unwrap();
    let slot = description
        .layout()
        .drives()
        .iter()
        .find(|slot| slot.role == DriveRole::TemplateDisk)
        .unwrap()
        .clone();
    (u32::try_from(slot.index).unwrap(), slot.size_bytes)
}

/// A checkpoint published with its template disk stored as a chain, not as a file of the
/// closure.
fn published_chain(node: &FakeNode, base: bool) -> (RemoteCheckpoint, RemoteDisk, Vec<u8>, u32) {
    let mut remote = node.publish_remote();
    let (drive, size) = template_drive(node);
    remote.files.retain(|file| file.name != image_name(drive));
    let (disk, shown) = node.publish_chain(size, drive, base);
    (remote, disk, shown, drive)
}

/// The first `len` bytes of the disk a restored sandbox's writer serves.
fn read_disk(node: &FakeNode, id: agentrun_identity::SandboxId, drive: u32, len: usize) -> Vec<u8> {
    let view = node.engine().get(id).unwrap();
    let run = node.local.as_ref().unwrap().run_dir(id, view.generation());
    let mut engine =
        CowEngine::open(&run.join(writer_name(drive)), EngineOptions::default()).unwrap();
    let mut bytes = vec![0xffu8; len];
    engine.read(0, &mut bytes).unwrap();
    bytes
}

fn hold_of(node: &FakeNode, artifact: ArtifactId) -> Hold {
    Hold::open(
        node.local.as_ref().unwrap().delta_root(),
        &format!("remote-{artifact}"),
    )
    .unwrap()
}

#[test]
fn a_published_disk_chain_is_laid_out_over_holes_and_restored() {
    let node = FakeNode::local();
    let (remote, disk, shown, drive) = published_chain(&node, false);
    let id = sandbox();
    let created = node
        .engine()
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
        )
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    assert!(
        read_disk(&node, id, drive, shown.len()) == shown,
        "the restored disk reads as the published chain"
    );
    // The layers above the image are one sealed delta of the closure's hold; the closure
    // names the image; the fetched layers are gone.
    let hold = hold_of(&node, remote.artifact_id);
    let head = sealed_name(&format!("remote-{}", remote.artifact_id), drive, None);
    assert_eq!(hold.chain(&head).unwrap().sealed().len(), 1);
    let record =
        crate::entry::create::load_checkpoint(&node.engine().core, &remote.artifact_id).unwrap();
    let closure = PathBuf::from(&record.directory);
    assert!(closure.join(image_name(drive)).is_file());
    let leftovers: Vec<_> = std::fs::read_dir(node.settings.snapshots_dir())
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 2);

    // The node holds the closure laid out: a second restore fetches nothing and reads the same.
    let again = sandbox();
    node.engine()
        .create_from_published(
            remote_request(&node, again, &remote),
            remote.clone(),
            Vec::new(),
        )
        .unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 2);
    assert!(read_disk(&node, again, drive, shown.len()) == shown);
}

#[test]
fn a_base_image_stands_for_the_lowest_layers_and_stays_decoded() {
    let node = FakeNode::local();
    let (remote, disk, shown, drive) = published_chain(&node, true);
    let image = disk.base.clone().unwrap().1;
    let id = sandbox();
    node.engine()
        .create_from_published(remote_request(&node, id, &remote), remote, vec![disk])
        .unwrap();
    assert!(read_disk(&node, id, drive, shown.len()) == shown);
    let decoded: Vec<_> = std::fs::read_dir(node.dir.path().join("decoded"))
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("sha256"))
        .filter(|entry| entry.metadata().unwrap().len() == image.size)
        .collect();
    assert_eq!(decoded.len(), 1, "the image is kept in the decoded store");
}

#[test]
fn layers_the_publication_store_holds_are_read_in_place() {
    let node = FakeNode::local();
    let (remote, disk, shown, drive) = published_chain(&node, false);
    let objects = node.dir.path().join("published").join("objects");
    std::fs::create_dir_all(&objects).unwrap();
    for (digest, path) in node.remote.objects.lock().iter() {
        if digest.starts_with("sha256:") {
            std::fs::copy(path, objects.join(digest)).unwrap();
        }
    }
    let id = sandbox();
    node.engine()
        .create_from_published(remote_request(&node, id, &remote), remote, vec![disk])
        .unwrap();
    assert_eq!(
        node.remote.fetches.load(Ordering::SeqCst),
        1,
        "only the closure is fetched"
    );
    assert!(read_disk(&node, id, drive, shown.len()) == shown);
}

#[test]
fn a_chain_document_that_does_not_decode_is_refused_before_any_fetch() {
    let node = FakeNode::local();
    let (remote, mut disk, _, _) = published_chain(&node, false);
    disk.document = b"{}".to_vec();
    let id = sandbox();
    let error = node
        .engine()
        .create_from_published(remote_request(&node, id, &remote), remote, vec![disk])
        .unwrap_err();
    assert!(
        matches!(error, EngineError::ArtifactUnavailable { .. }),
        "{error}"
    );
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 0);
    assert!(node.engine().get(id).is_err());
}

#[test]
fn a_layer_the_origin_lacks_removes_the_placed_closure() {
    let node = FakeNode::local();
    let (remote, disk, _, _) = published_chain(&node, false);
    node.remote
        .objects
        .lock()
        .retain(|digest, _| !digest.starts_with("sha256:"));
    let id = sandbox();
    let error = node
        .engine()
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
        )
        .unwrap_err();
    assert!(matches!(error, EngineError::Subsystem { .. }), "{error}");
    let closure = node
        .settings
        .snapshots_dir()
        .join(format!("remote-{}", remote.artifact_id));
    assert!(!closure.exists(), "the placed closure is removed");
    assert!(node.engine().get(id).is_err());
}

#[test]
fn a_published_manifest_names_the_placed_directory_again() {
    let mut value = serde_json::json!({
        "state_path": "vm.state",
        "spec": {"root": "$ARTIFACT/drive-0.img", "dir": "$ARTIFACT", "other": "$ARTIFACTS/x"},
        "list": ["$ARTIFACT/a", 3, null],
    });
    assert!(super::localize(&mut value, "/data/snapshots/remote-x"));
    assert_eq!(
        value["spec"]["root"],
        "/data/snapshots/remote-x/drive-0.img"
    );
    assert_eq!(value["spec"]["dir"], "/data/snapshots/remote-x");
    // A name that only starts like the placeholder is not one.
    assert_eq!(value["spec"]["other"], "$ARTIFACTS/x");
    assert_eq!(value["list"][0], "/data/snapshots/remote-x/a");
    assert_eq!(value["state_path"], "vm.state");
    let mut plain = serde_json::json!({"a": "b"});
    assert!(!super::localize(&mut plain, "/d"));
}
