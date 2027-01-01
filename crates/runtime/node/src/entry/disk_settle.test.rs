#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use agentrun_chains::names::{image_name, writer_name};
use agentrun_cow::{CowEngine, EngineOptions};
use agentrun_identity::{ArtifactId, SandboxId};

use super::{ClosureWait, DiskSettleReport, DiskSettling, FORGET_EVERY};
use crate::entry::hydration::{DistributionLevel, FlatAsk};
use crate::subsystems::{ServedClosure, chain_documents};
use crate::testing::FakeNode;
use crate::{RemoteCheckpoint, RemoteDisk};

fn sandbox() -> SandboxId {
    crate::testing::sandbox()
}

/// A served node and a published checkpoint whose disk is a chain the node may serve, each of
/// its layers named by a copy of its own where `copies` (as a pushed root names them): the node,
/// the checkpoint, its disk, the disk's first bytes and its drive.
fn served_checkpoint(copies: bool) -> (FakeNode, RemoteCheckpoint, RemoteDisk, Vec<u8>, u32) {
    let node = FakeNode::served();
    let (mut remote, disk, shown, drive) = node.publish_remote_chain(false);
    let document = agentrun_artifact_format::DiskChainDocument::decode(&disk.document).unwrap();
    let grants = document
        .document()
        .lowers
        .iter()
        .filter(|_| copies)
        .map(|layer| agentrun_node_channel::records::backing::Grant {
            blob: layer.name.to_string(),
            copy: agentrun_identity::CopyId::new_v7(),
        })
        .collect();
    remote.served = Some(ServedClosure {
        source: "sha256:0123".to_owned(),
        artifact: None,
        grants,
        memory: None,
        disks: Vec::new(),
        images: Vec::new(),
        image_reads: None,
    });
    (node, remote, disk, shown, drive)
}

/// Puts every layer of `disk` whole in the node's publication store, as a fill would.
fn hold_layers(node: &FakeNode, disk: &RemoteDisk) {
    let document = agentrun_artifact_format::DiskChainDocument::decode(&disk.document).unwrap();
    let store = node.settings.data_dir.join("published").join("objects");
    std::fs::create_dir_all(&store).unwrap();
    for layer in &document.document().lowers {
        let name = layer.name.to_string();
        let origin = node.remote.objects.lock().get(&name).cloned().unwrap();
        std::fs::copy(origin, store.join(&name)).unwrap();
    }
}

fn restore(node: &FakeNode, remote: &RemoteCheckpoint, disk: &RemoteDisk) -> SandboxId {
    let id = sandbox();
    node.engine()
        .create_from_published(
            node.remote_request(id, remote),
            remote.clone(),
            vec![disk.clone()],
        )
        .unwrap();
    id
}

fn closure_dir(node: &FakeNode, artifact: ArtifactId) -> PathBuf {
    PathBuf::from(
        crate::entry::create::load_checkpoint(&node.engine().core, &artifact)
            .unwrap()
            .directory,
    )
}

/// The first `len` bytes of the disk a restored sandbox's writer serves.
fn read_disk(node: &FakeNode, id: SandboxId, drive: u32, len: usize) -> Vec<u8> {
    let view = node.engine().get(id).unwrap();
    let run = node.local.as_ref().unwrap().run_dir(id, view.generation());
    let mut engine =
        CowEngine::open(&run.join(writer_name(drive)), EngineOptions::default()).unwrap();
    let mut bytes = vec![0xffu8; len];
    engine.read(0, &mut bytes).unwrap();
    bytes
}

#[test]
fn a_served_disk_is_laid_out_once_its_layers_are_held_and_the_next_restore_opens_it() {
    let (node, remote, disk, shown, drive) = served_checkpoint(false);
    let engine = node.engine();
    restore(&node, &remote, &disk);
    assert_eq!(
        node.backings.roots.lock().len(),
        1,
        "the first restore is served"
    );
    let directory = closure_dir(&node, remote.artifact_id);
    assert_eq!(
        ServedClosure::read(&directory)
            .unwrap()
            .unwrap()
            .disks
            .len(),
        1
    );

    // Its layers are not held yet: nothing is laid out.
    let report = engine.settle_disks(&|| false);
    assert_eq!(report.candidates, 1);
    assert_eq!(report.waiting, 1);
    assert_eq!(report.laid, 0);

    hold_layers(&node, &disk);
    let report = engine.settle_disks(&|| false);
    assert_eq!(report.laid, 1, "{report:?}");
    assert_eq!(report.fetched, 0);
    // The record serves nothing any more, and the closure names the disk's image.
    assert!(ServedClosure::read(&directory).unwrap().is_none());
    assert!(directory.join(image_name(drive)).is_file());

    // The next restore opens no device and reads the chain from the laid-out disk.
    let again = restore(&node, &remote, &disk);
    assert_eq!(node.backings.roots.lock().len(), 1);
    assert!(read_disk(&node, again, drive, shown.len()) == shown);
    // Nothing is left to settle.
    assert_eq!(engine.settle_disks(&|| false), DiskSettleReport::default());
}

#[test]
fn a_closure_whose_layers_a_restore_read_by_their_copies_is_laid_out_too() {
    let (node, remote, disk, _, _) = served_checkpoint(true);
    restore(&node, &remote, &disk);
    hold_layers(&node, &disk);
    let report = node.engine().settle_disks(&|| false);
    assert_eq!(report.laid, 1, "{report:?}");
}

#[test]
fn a_stopped_pass_settles_nothing() {
    let (node, remote, disk, _, _) = served_checkpoint(false);
    restore(&node, &remote, &disk);
    hold_layers(&node, &disk);
    assert_eq!(
        node.engine().settle_disks(&|| true),
        DiskSettleReport::default()
    );
}

#[test]
fn a_pushed_checkpoint_asking_a_flat_disk_is_fetched_laid_out_and_then_ready() {
    let (node, remote, disk, shown, drive) = served_checkpoint(true);
    let engine = node.engine();
    let artifact = remote.artifact_id;
    let mut startup = engine
        .lay_out_startup(
            artifact,
            DistributionLevel::Disk,
            remote.served.as_ref(),
            std::slice::from_ref(&disk),
        )
        .unwrap()
        .with_closure(remote.clone(), vec![disk.clone()]);
    startup.flat = FlatAsk {
        disk: true,
        memory: false,
    };
    engine.hold_startups(vec![startup]);
    assert!(engine.ready_startups().is_empty());
    let flat_disk = || {
        engine
            .startup_holdings()
            .into_iter()
            .find(|(held, _)| *held == artifact)
            .unwrap()
            .1
            .flat_disk
    };
    assert!(!flat_disk());

    // Its layers are not held: its closure is not fetched.
    let report = engine.settle_disks(&|| false);
    assert_eq!(report.waiting, 1);
    assert!(!engine.holds_artifact(&artifact));

    hold_layers(&node, &disk);
    let report = engine.settle_disks(&|| false);
    assert_eq!((report.fetched, report.laid), (1, 1), "{report:?}");
    assert!(engine.holds_artifact(&artifact));
    // A fetched closure is not one the node built.
    assert!(!engine.built_artifact(&artifact));
    assert_eq!(engine.ready_startups(), vec![artifact]);
    assert!(flat_disk());

    // A start of the checkpoint opens no device.
    let id = restore(&node, &remote, &disk);
    assert!(node.backings.roots.lock().is_empty());
    assert!(read_disk(&node, id, drive, shown.len()) == shown);
}

#[test]
fn a_closure_s_lock_is_taken_once_and_waited_for_until_its_deadline() {
    let node = FakeNode::new();
    let settling = &node.engine().core.disk_settling;
    let artifact = ArtifactId::new_v7(false, sandbox().tenant());
    let held = settling.try_lock(artifact).unwrap();
    assert!(settling.try_lock(artifact).is_none());
    let began = Instant::now();
    assert!(matches!(
        settling.wait(artifact, began + Duration::from_millis(50)),
        ClosureWait::Late
    ));
    assert!(began.elapsed() >= Duration::from_millis(50));
    // Another closure's lock is free.
    let other = ArtifactId::new_v7(false, sandbox().tenant());
    assert!(settling.try_lock(other).is_some());
    drop(held);
    assert!(matches!(
        settling.wait(artifact, Instant::now()),
        ClosureWait::Locked(_)
    ));
}

#[test]
fn a_restore_waits_for_a_settle_s_fetch_and_not_for_its_lay_out() {
    let (node, remote, disk, _, _) = served_checkpoint(false);
    let engine = node.engine();
    let settling = &engine.core.disk_settling;
    let artifact = remote.artifact_id;
    // A settle fetches the closure, then lays its disks out, all under its lock.
    let fetching = settling.try_lock(artifact).unwrap();
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| {
            let deadline = Instant::now() + Duration::from_secs(20);
            matches!(settling.wait(artifact, deadline), ClosureWait::Held)
        });
        std::thread::sleep(Duration::from_millis(30));
        assert!(!waiting.is_finished(), "the closure is not here yet");
        fetching.is_held();
        assert!(waiting.join().unwrap());
    });
    drop(fetching);
    restore(&node, &remote, &disk);
    // Another restore of it, while its disks are laid out.
    let laying = settling.try_lock(artifact).unwrap();
    laying.is_held();
    restore(&node, &remote, &disk);
    drop(laying);
}

/// A reading of a filesystem 90% full, with 15,000 bytes over `capacity.disk.evict_to`.
fn pressed() -> Option<crate::flat::DiskReading> {
    Some(crate::flat::DiskReading {
        size: 100_000,
        available: 10_000,
    })
}

#[test]
fn a_laid_out_disk_is_taken_back_under_pressure_and_laid_out_again_once_there_is_room() {
    let (node, remote, disk, shown, drive) = served_checkpoint(false);
    let engine = node.engine();
    restore(&node, &remote, &disk);
    hold_layers(&node, &disk);
    assert_eq!(engine.settle_disks(&|| false).laid, 1);
    let directory = closure_dir(&node, remote.artifact_id);
    // Below the watermark nothing is taken back.
    assert_eq!(engine.guard_disk().laid_evicted, 0);

    *node.disk.0.lock() = pressed();
    let report = engine.guard_disk();
    assert_eq!(report.laid_evicted, 1, "{report:?}");
    assert!(report.laid_evicted_bytes > 0, "{report:?}");
    // The closure serves its disk again, over a hole of the chain's size.
    let served = ServedClosure::read(&directory).unwrap().unwrap();
    assert_eq!(served.disks.len(), 1);
    assert_eq!(served.source, "sha256:0123");
    let document = agentrun_artifact_format::DiskChainDocument::decode(&disk.document).unwrap();
    let hole = std::fs::metadata(directory.join(image_name(drive))).unwrap();
    assert_eq!(hole.len(), document.document().virtual_size);
    let served_restore = restore(&node, &remote, &disk);
    assert_eq!(
        node.backings.roots.lock().len(),
        2,
        "the next restore is served"
    );
    let _ = served_restore;
    // While the filesystem is pressed no settle has room to lay it out again.
    let report = engine.settle_disks(&|| false);
    assert_eq!((report.laid, report.failed), (0, 1), "{report:?}");

    *node.disk.0.lock() = None;
    assert_eq!(engine.settle_disks(&|| false).laid, 1);
    let again = restore(&node, &remote, &disk);
    assert_eq!(node.backings.roots.lock().len(), 2);
    assert!(read_disk(&node, again, drive, shown.len()) == shown);
}

/// A layout that stopped between the hold's delta and its index, its name still the file of holes
/// that stands for the served disk, is no layout: the next settle lays the disk out anew over
/// what it left, and a restore reads the chain, not zeros.
#[test]
fn a_settle_that_stopped_short_is_laid_out_anew_and_never_reads_as_holes() {
    let (node, remote, disk, shown, drive) = served_checkpoint(false);
    let engine = node.engine();
    restore(&node, &remote, &disk);
    hold_layers(&node, &disk);
    assert_eq!(engine.settle_disks(&|| false).laid, 1);
    let directory = closure_dir(&node, remote.artifact_id);
    let name = directory
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let hold = engine.core.hold_root(&name).holds().join(&name);
    let head = hold.join(agentrun_chains::names::sealed_name(&name, drive, None));
    let kept = node.dir.path().join("kept-delta");
    std::fs::hard_link(&head, &kept).unwrap();
    // Taken back under pressure, the closure serves its disk again over holes.
    *node.disk.0.lock() = pressed();
    assert_eq!(engine.guard_disk().laid_evicted, 1);
    *node.disk.0.lock() = None;
    // The stop: the delta is in the hold again, with no index, and the name is the holes.
    std::fs::hard_link(&kept, &head).unwrap();
    let index = hold.join(agentrun_chains::names::index_name(
        &agentrun_chains::names::sealed_name(&name, drive, None),
    ));
    assert!(std::fs::symlink_metadata(&index).is_err());
    assert_eq!(engine.settle_disks(&|| false).laid, 1);
    assert!(std::fs::symlink_metadata(&index).is_ok());
    let again = restore(&node, &remote, &disk);
    assert!(read_disk(&node, again, drive, shown.len()) == shown);
}

#[test]
fn the_disks_a_distribution_asked_are_taken_back_after_those_restores_noted() {
    let (node, noted, noted_disk, _, _) = served_checkpoint(true);
    let engine = node.engine();
    restore(&node, &noted, &noted_disk);
    hold_layers(&node, &noted_disk);
    // A second checkpoint, pushed with a flat disk asked.
    let (mut pushed, pushed_disk, _, _) = node.publish_remote_chain(false);
    pushed.served = noted.served.clone();
    if let Some(served) = pushed.served.as_mut() {
        let document =
            agentrun_artifact_format::DiskChainDocument::decode(&pushed_disk.document).unwrap();
        served
            .grants
            .extend(document.document().lowers.iter().map(|layer| {
                agentrun_node_channel::records::backing::Grant {
                    blob: layer.name.to_string(),
                    copy: agentrun_identity::CopyId::new_v7(),
                }
            }));
    }
    let mut startup = engine
        .lay_out_startup(
            pushed.artifact_id,
            DistributionLevel::Full,
            pushed.served.as_ref(),
            std::slice::from_ref(&pushed_disk),
        )
        .unwrap()
        .with_closure(pushed.clone(), vec![pushed_disk.clone()]);
    startup.flat = FlatAsk {
        disk: true,
        memory: false,
    };
    engine.hold_startups(vec![startup]);
    hold_layers(&node, &pushed_disk);
    let report = engine.settle_disks(&|| false);
    assert_eq!(report.laid, 2, "{report:?}");
    assert_eq!(engine.ready_startups(), vec![pushed.artifact_id]);

    // The pressure is less than either disk frees: the noted closure goes, the asked one stays.
    *node.disk.0.lock() = pressed();
    assert_eq!(engine.guard_disk().laid_evicted, 1);
    let noted_dir = closure_dir(&node, noted.artifact_id);
    let pushed_dir = closure_dir(&node, pushed.artifact_id);
    assert_eq!(
        ServedClosure::read(&noted_dir)
            .unwrap()
            .unwrap()
            .disks
            .len(),
        1
    );
    assert!(
        ServedClosure::read(&pushed_dir)
            .unwrap()
            .is_none_or(|served| served.disks.is_empty())
    );
    assert_eq!(engine.ready_startups(), vec![pushed.artifact_id]);
    // Then the asked one, which is no longer ready.
    assert_eq!(engine.guard_disk().laid_evicted, 1);
    assert_eq!(
        ServedClosure::read(&pushed_dir)
            .unwrap()
            .unwrap()
            .disks
            .len(),
        1
    );
    assert!(engine.ready_startups().is_empty());
}

#[test]
fn a_start_that_read_the_served_record_before_a_settle_opens_the_device_bare() {
    let (node, remote, disk, _, drive) = served_checkpoint(false);
    let engine = node.engine();
    restore(&node, &remote, &disk);
    let directory = closure_dir(&node, remote.artifact_id);
    let before = ServedClosure::read(&directory).unwrap().unwrap();
    hold_layers(&node, &disk);
    assert_eq!(engine.settle_disks(&|| false).laid, 1);
    // The record as a start read it before the settle: it still names the disk, while the hold
    // keeps the chain the settle laid out over the image.
    super::rewrite_served(&directory, &before).unwrap();
    let served = restore(&node, &remote, &disk);
    assert_eq!(node.backings.roots.lock().len(), 2, "the start is served");
    // Its writer stands on the served device itself, not on the chain the settle laid out. (The
    // fake's device is a plain file, which no writer reads through as a block device.)
    let writer = std::fs::read(node.run_dir_of(served).join(writer_name(drive))).unwrap();
    let header = agentrun_cow::DeltaHeader::decode(&writer[..4096]).unwrap();
    assert_eq!(
        header.parent_kind,
        agentrun_cow::delta::ParentKind::DeviceDescriptor
    );
}

#[test]
fn a_restarted_node_takes_back_what_a_settle_laid_out_and_knows_the_closure_again_on_restore() {
    let (node, remote, disk, _, drive) = served_checkpoint(false);
    let engine = node.engine();
    restore(&node, &remote, &disk);
    hold_layers(&node, &disk);
    assert_eq!(engine.settle_disks(&|| false).laid, 1);
    let directory = closure_dir(&node, remote.artifact_id);
    let settled = super::read_settled(&directory).unwrap().unwrap();
    assert_eq!(
        settled
            .disks
            .iter()
            .map(|disk| disk.drive)
            .collect::<Vec<_>>(),
        vec![drive]
    );
    // What a restart forgets.
    engine.core.disk_settling.laid.lock().clear();
    engine.core.disk_settling.noted.lock().clear();

    *node.disk.0.lock() = pressed();
    assert_eq!(engine.guard_disk().laid_evicted, 1);
    assert!(super::read_settled(&directory).unwrap().is_none());
    assert_eq!(
        ServedClosure::read(&directory)
            .unwrap()
            .unwrap()
            .disks
            .len(),
        1
    );
    // A second pass finds nothing more to take back.
    assert_eq!(engine.guard_disk().laid_evicted, 0);

    // The next restore of the held closure notes it again; a settle lays it out once there is
    // room.
    *node.disk.0.lock() = None;
    assert_eq!(engine.settle_disks(&|| false).candidates, 0);
    restore(&node, &remote, &disk);
    assert_eq!(engine.settle_disks(&|| false).laid, 1);
}

#[test]
fn a_closure_the_node_built_is_never_laid_out_or_taken_back() {
    let (node, remote, disk, _, _) = served_checkpoint(false);
    let engine = node.engine();
    let built = engine
        .snapshot(
            node.create(),
            crate::SnapshotRequest {
                mutation: crate::testing::mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let directory = closure_dir(&node, built);
    // It serves a disk, as a capture of a run over a served disk would.
    restore(&node, &remote, &disk);
    std::fs::copy(
        closure_dir(&node, remote.artifact_id).join(crate::subsystems::SERVED_CLOSURE),
        directory.join(crate::subsystems::SERVED_CLOSURE),
    )
    .unwrap();
    let served = ServedClosure::read(&directory).unwrap().unwrap();
    assert_eq!(served.disks.len(), 1);
    // Only the built closure is looked at.
    engine.core.disk_settling.noted.lock().clear();
    let before: Vec<_> = std::fs::read_dir(&directory)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    hold_layers(&node, &disk);
    // Named as if a restore took it with a served disk.
    let named = RemoteCheckpoint {
        artifact_id: built,
        ..remote
    };
    engine.core.disk_settling.recall(&named, &[disk]);
    let report = engine.settle_disks(&|| false);
    assert_eq!((report.laid, report.failed), (0, 0), "{report:?}");
    *node.disk.0.lock() = pressed();
    assert_eq!(engine.guard_disk().laid_evicted, 0);
    let after: Vec<_> = std::fs::read_dir(&directory)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(before, after);
    assert_eq!(ServedClosure::read(&directory).unwrap().unwrap(), served);
}

/// The files of the disk that a settle laid out in the closure of `remote`: the held delta and the
/// disk's name.
fn laid_files(node: &FakeNode, remote: &RemoteCheckpoint, drive: u32) -> (PathBuf, PathBuf) {
    let directory = closure_dir(node, remote.artifact_id);
    let name = directory
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let hold = node.engine().core.hold_root(&name).holds().join(&name);
    (
        hold.join(agentrun_chains::names::sealed_name(&name, drive, None)),
        directory.join(image_name(drive)),
    )
}

#[test]
fn a_served_disk_over_a_held_template_waits_for_no_layer_of_the_template() {
    let (node, remote, _, _, _) = served_checkpoint(false);
    let (_, size) = node.template_drive();
    let (mut disk, shown) = node.publish_chain(size, node.template_drive().0, true);
    let drive = disk.drive;
    let image = node.hold_template_of(&mut disk);
    let engine = node.engine();
    restore(&node, &remote, &disk);
    assert_eq!(engine.settle_disks(&|| false).waiting, 1);
    // Only the layer above the template comes.
    hold_layers(&node, &disk);
    let document = agentrun_artifact_format::DiskChainDocument::decode(&disk.document).unwrap();
    let store = node.settings.data_dir.join("published").join("objects");
    let lowest = store.join(document.document().lowers[0].name.to_string());
    let away = node.dir.path().join("template-layer");
    std::fs::rename(&lowest, &away).unwrap();
    assert_eq!(engine.settle_disks(&|| false).laid, 1);
    let id = restore(&node, &remote, &disk);
    assert!(read_disk(&node, id, drive, shown.len()) == shown);

    // A settle that stopped before it gave the disk its name leaves a delta over the template
    // beside the file of holes. The template's image goes meanwhile: the next settle lays the disk
    // out of all its layers, and never takes the delta for a whole one.
    let (delta, named) = laid_files(&node, &remote, drive);
    let kept = node.dir.path().join("kept-delta");
    std::fs::hard_link(&delta, &kept).unwrap();
    let index = delta.with_file_name(agentrun_chains::names::index_name(
        &delta.file_name().unwrap().to_string_lossy(),
    ));
    let kept_index = node.dir.path().join("kept-index");
    std::fs::hard_link(&index, &kept_index).unwrap();
    *node.disk.0.lock() = pressed();
    assert_eq!(engine.guard_disk().laid_evicted, 1);
    *node.disk.0.lock() = None;
    std::fs::hard_link(&kept, &delta).unwrap();
    std::fs::hard_link(&kept_index, &index).unwrap();
    assert_eq!(std::fs::metadata(&named).unwrap().len(), size);
    std::fs::remove_file(&image).unwrap();
    std::fs::rename(&away, &lowest).unwrap();
    assert_eq!(engine.settle_disks(&|| false).laid, 1);
    let id = restore(&node, &remote, &disk);
    assert!(read_disk(&node, id, drive, shown.len()) == shown);
}

/// No image of the template stands here: the first settle decodes it, for the ones after too.
#[test]
fn a_served_disk_whose_root_names_its_template_is_settled_over_the_templates_image() {
    let (node, remote, _, _, _) = served_checkpoint(false);
    let (drive, size) = node.template_drive();
    let (disk, shown) = node.publish_chain(size, drive, true);
    let engine = node.engine();
    let other = RemoteCheckpoint {
        artifact_id: ArtifactId::new_v7(false, remote.artifact_id.tenant()),
        ..remote.clone()
    };
    restore(&node, &remote, &disk);
    restore(&node, &other, &disk);
    hold_layers(&node, &disk);
    assert_eq!(engine.settle_disks(&|| false).laid, 2);
    let image = chain_documents::decoded_image(
        &node.settings.data_dir,
        disk.base.unwrap().image.as_bytes(),
    );
    assert_eq!(std::fs::metadata(&image).unwrap().len(), size);
    for remote in [&remote, &other] {
        // The closure's own file is the template's image, by another name.
        let (_, named) = laid_files(&node, remote, drive);
        assert!(same_file(&named, &image), "{named:?}");
        let id = restore(&node, remote, &disk);
        assert!(read_disk(&node, id, drive, shown.len()) == shown);
    }
}

fn same_file(one: &std::path::Path, other: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let of = |path| std::fs::metadata(path).map(|meta| (meta.dev(), meta.ino()));
    of(one).unwrap() == of(other).unwrap()
}

/// A closure that names its template's images still serves those a start does not find decoded: a
/// settle of its disks leaves the record with them, and the last of what it serves takes it away.
#[test]
fn a_record_that_names_only_its_template_s_images_stays() {
    let dir = tempfile::tempdir().unwrap();
    let mut served = ServedClosure {
        source: "sha256:source".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: None,
        disks: Vec::new(),
        images: vec![crate::subsystems::ServedImage {
            manifest: "{}".to_owned(),
            grants: Vec::new(),
        }],
        image_reads: None,
    };
    super::rewrite_served(dir.path(), &served).unwrap();
    let read = ServedClosure::read(dir.path()).unwrap();
    assert_eq!(read.as_ref(), Some(&served));
    served.images.clear();
    super::rewrite_served(dir.path(), &served).unwrap();
    assert!(ServedClosure::read(dir.path()).unwrap().is_none());
}

#[test]
fn a_closure_that_left_the_node_is_forgotten_and_one_that_is_here_stays_noted() {
    let (node, here, disk, ..) = served_checkpoint(false);
    let (_, gone, ..) = served_checkpoint(false);
    let settling = DiskSettling::default();
    let snapshots = node.dir.path().join("snapshots");
    let name = |artifact| format!("{}{artifact}", crate::entry::remote::FETCHED_CLOSURE);
    std::fs::create_dir_all(snapshots.join(name(here.artifact_id))).unwrap();
    for remote in [&here, &gone, &here] {
        settling.note(remote, std::slice::from_ref(&disk));
        settling.laid.lock().insert(remote.artifact_id);
    }
    let noted = |artifact| {
        let noted = settling.noted.lock();
        assert_eq!(noted.order.len(), noted.places.len());
        (noted.contains(artifact), settling.laid(artifact))
    };
    let start = Instant::now();
    settling.forget_gone(&[node.dir.path().join("none")], start);
    assert_eq!(noted(gone.artifact_id), (true, true), "nothing was listed");
    settling.forget_gone(std::slice::from_ref(&snapshots), start + FORGET_EVERY / 2);
    assert_eq!(noted(gone.artifact_id), (true, true), "not yet");
    settling.forget_gone(std::slice::from_ref(&snapshots), start + FORGET_EVERY);
    assert_eq!(noted(gone.artifact_id), (false, false));
    assert_eq!(noted(here.artifact_id), (true, true));
}
