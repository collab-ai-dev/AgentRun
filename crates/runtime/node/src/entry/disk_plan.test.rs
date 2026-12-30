#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use agentrun_artifact_format::{
    Architecture, Boot, DiskChainDocument, FilesystemProfile, Firmware, Os, Platform, RootRole,
    Runtime, SectorGeometry,
};
use agentrun_identity::{ArtifactId, OperationId};
use agentrun_node_store::NodeState;
use agentrun_publication::{DiskBase, DiskPlan};

use super::{Disks, plan};
use crate::entry::pause::tests::guest_writes;
use crate::entry::publish::tests::{local_node_over, order};
use crate::error::EngineError;
use crate::subsystems::{HeldChains, chain_documents};
use crate::testing::{FakeNode, image_chain, mutation};
use crate::{CheckpointRecord, JobPhase, SnapshotRequest};

/// A checkpoint of a sandbox whose guest wrote to its disk where `writes` says so.
fn checkpoint(node: &FakeNode, writes: bool) -> ArtifactId {
    let sandbox = node.create();
    if writes {
        guest_writes(node, sandbox, 1 << 20, 7);
    }
    node.engine()
        .snapshot(
            sandbox,
            SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id
}

fn record(node: &FakeNode, artifact: ArtifactId) -> CheckpointRecord {
    crate::entry::create::load_checkpoint(&node.engine().core, &artifact).unwrap()
}

fn planned(node: &FakeNode, record: &CheckpointRecord) -> Result<Disks, EngineError> {
    let core = &node.engine().core;
    let row = crate::entry::publish::closure_row(core, record).unwrap();
    plan(core, record, &row, None)
}

/// The first sealed delta that the hold of `record` keeps of its disk.
fn a_delta(node: &FakeNode, record: &CheckpointRecord) -> PathBuf {
    let held: HeldChains = serde_json::from_value(record.disk_chain.clone().unwrap()).unwrap();
    let hold = node.engine().core.hold_root(&held.hold).holds();
    hold.join(&held.hold).join(&held.drives[0].head)
}

/// Its publication fails for good, with nothing encoded or sent; answers the reason. A later ask
/// finds the same job.
fn assert_not_published(node: &FakeNode, artifact: ArtifactId) -> String {
    let engine = node.engine();
    let status = engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    assert_eq!(status.phase, JobPhase::Failed);
    assert_eq!(
        engine.turn_publication(artifact).unwrap().phase,
        JobPhase::Failed
    );
    let again = engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    assert_eq!(again.operation_id, status.operation_id);
    assert!(node.publisher.state.lock().steps.is_empty());
    status.reason.unwrap()
}

#[test]
fn a_disk_of_no_known_filesystem_with_writes_is_refused_and_not_sent_as_its_base() {
    let node = local_node_over(None);
    let artifact = checkpoint(&node, true);
    let reason = assert_not_published(&node, artifact);
    assert!(reason.contains("no ext4 filesystem"), "{reason}");
    // The checkpoint is as good as before on this node.
    assert!(a_delta(&node, &record(&node, artifact)).exists());
    // One that nobody wrote to is its base.
    let unwritten = record(&node, checkpoint(&node, false));
    assert_eq!(planned(&node, &unwritten).unwrap(), Disks::default());
}

#[test]
fn a_hold_that_lost_a_delta_or_does_not_read_is_refused() {
    let node = local_node_over(None);
    let artifact = checkpoint(&node, true);
    let whole = record(&node, artifact);
    std::fs::remove_file(a_delta(&node, &whole)).unwrap();
    let reason = assert_not_published(&node, artifact);
    assert!(reason.contains("the held chain of drive"), "{reason}");
    let mut damaged = whole;
    damaged.disk_chain = Some(serde_json::json!({ "hold": 7 }));
    let refused = planned(&node, &damaged).unwrap_err();
    assert!(
        matches!(refused, EngineError::ArtifactUnavailable { .. }),
        "{refused:?}"
    );
    // A checkpoint that never held a chain has whole disks as its files.
    damaged.disk_chain = None;
    assert_eq!(planned(&node, &damaged).unwrap(), Disks::default());
}

/// The document of a chain whose disk belongs to the guest whole: no filesystem is stated.
fn whole_disk_document() -> DiskChainDocument {
    let text = image_chain(b"whole disk");
    let mut document = DiskChainDocument::decode(text.as_bytes())
        .unwrap()
        .into_parts()
        .0;
    document.root = RootRole::WholeDisk {
        runtime: Runtime {
            platform: Platform {
                os: Os::Windows,
                architecture: Architecture::X86_64,
            },
            boot: Boot::Uefi {
                firmware: Firmware {
                    sha256: agentrun_identity::ObjectDigest::of_bytes(b"firmware"),
                    size_bytes: 4 << 20,
                },
                disk: SectorGeometry {
                    logical_sector_bytes: 512,
                    physical_sector_bytes: 512,
                },
                vm_shape: None,
            },
        },
    };
    document.filesystem = FilesystemProfile::WholeDisk {
        logical_sector_bytes: 512,
        physical_sector_bytes: 512,
    };
    document
}

#[test]
fn a_disk_over_a_registered_image_keeps_what_its_document_says_and_is_not_probed() {
    let node = local_node_over(None);
    let data_dir = node.settings.data_dir.clone();
    let document = whole_disk_document().freeze().unwrap();
    let assembly = *document.assembly_digest().as_bytes();
    let image = chain_documents::decoded_image(&data_dir, &assembly);
    std::fs::create_dir_all(image.parent().unwrap()).unwrap();
    std::fs::File::create(&image)
        .unwrap()
        .set_len(document.virtual_size)
        .unwrap();
    let local = node.local.as_ref().unwrap();
    let mut template = (*local.template(crate::testing::TEMPLATE).unwrap()).clone();
    template.disk_base = Some(image);
    local.install_template(template).unwrap();
    let artifact = checkpoint(&node, true);
    let checkpoint = record(&node, artifact);

    // The node was not told the image's chain: nothing says what the disk is.
    assert_not_published(&node, artifact);
    chain_documents::record(&data_dir, document.bytes()).unwrap();
    let disks = planned(&node, &checkpoint).unwrap();
    assert_eq!(disks.written.len(), 1);
    let Some(DiskPlan::Local(disk)) = disks.plan else {
        panic!("no local plan");
    };
    assert!(matches!(&disk.base, DiskBase::Image(base) if base.starts_with(&checkpoint.directory)));
    assert_eq!(
        disk.derived_from.as_deref(),
        Some(chain_documents::entry_path(&data_dir, &assembly).as_path())
    );
    // A fresh attempt is planned anew: it does not run the order that was refused.
    let engine = node.engine();
    let operation = OperationId::new_create();
    assert!(!engine.restart_publication(artifact, operation).unwrap());
    let status = engine
        .ensure_publication(order(artifact, operation))
        .unwrap();
    assert_eq!((status.phase, status.reason), (JobPhase::Encoding, None));
}

#[test]
fn writes_on_two_drives_are_refused_by_their_names() {
    let node = local_node_over(None);
    let mut checkpoint = record(&node, checkpoint(&node, true));
    let mut held: HeldChains =
        serde_json::from_value(checkpoint.disk_chain.clone().unwrap()).unwrap();
    let mut second = held.drives[0].clone();
    second.drive += 1;
    let names = format!("{:?}", [held.drives[0].drive, second.drive]);
    held.drives.push(second);
    checkpoint.disk_chain = Some(serde_json::to_value(&held).unwrap());
    let refused = planned(&node, &checkpoint).unwrap_err();
    assert!(
        matches!(refused, EngineError::Unsupported { .. }),
        "{refused:?}"
    );
    assert!(refused.to_string().contains(&names), "{refused}");
}

#[test]
fn a_checkpoint_that_keeps_a_scratch_disk_is_not_published_whatever_was_written() {
    let node = local_node_over(None);
    let mut checkpoint = record(&node, checkpoint(&node, false));
    let mut held: HeldChains =
        serde_json::from_value(checkpoint.disk_chain.clone().unwrap()).unwrap();
    assert!(!held.keeps_scratch());
    held.drives[0].scratch = true;
    checkpoint.disk_chain = Some(serde_json::to_value(&held).unwrap());
    let refused = planned(&node, &checkpoint).unwrap_err();
    assert!(refused.to_string().contains("scratch disks"), "{refused}");
}

#[test]
fn a_resume_whose_hold_lost_a_disk_is_refused_and_does_not_run_over_the_base() {
    let node = local_node_over(None);
    let sandbox = node.create();
    guest_writes(&node, sandbox, 1 << 20, 7);
    let engine = node.engine();
    let request = crate::PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    let paused = engine.pause(sandbox, request).unwrap();
    let delta = a_delta(&node, &record(&node, paused.checkpoint().unwrap()));
    let away = delta.with_extension("away");
    std::fs::rename(&delta, &away).unwrap();
    let refused = engine.resume(sandbox, mutation()).unwrap_err();
    assert!(refused.to_string().contains("keeps no chain"), "{refused}");
    assert_eq!(engine.get(sandbox).unwrap().state(), NodeState::Paused);
    assert!(node.host.live_of(sandbox).is_empty());
    // It is as it was: with its delta back it resumes with what the guest wrote.
    std::fs::rename(&away, &delta).unwrap();
    engine.resume(sandbox, mutation()).unwrap();
    crate::entry::pause::tests::assert_reads(&node, sandbox, 1 << 20, 7, "after the resume");
}

#[test]
fn an_archive_of_a_disk_that_cannot_be_published_ends_at_once_and_the_sandbox_resumes() {
    let node = local_node_over(None);
    let sandbox = node.create();
    guest_writes(&node, sandbox, 1 << 20, 7);
    let engine = node.engine();
    let request = crate::PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: true,
    };
    engine.pause(sandbox, request).unwrap();
    let report = engine.run_archives();
    assert_eq!((report.started, report.retried), (0, 0));
    assert_eq!(node.archives.failures.lock().len(), 1);
    assert_eq!(engine.get(sandbox).unwrap().state(), NodeState::Paused);
    assert!(node.publisher.state.lock().steps.is_empty());
    engine.resume(sandbox, mutation()).unwrap();
    crate::entry::pause::tests::assert_reads(&node, sandbox, 1 << 20, 7, "after the resume");
}

#[test]
fn a_record_a_seal_kept_reads_as_its_byte_extents_and_a_record_of_nothing_as_none() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(crate::subsystems::drive_reads_name(0));
    assert_eq!(super::kept_disk_reads(&path), None);
    let record = agentrun_node_channel::records::backing::DiskReadRecord {
        version: Default::default(),
        reads: 3,
        full: false,
        block_bytes: 4096,
        runs: vec![[2, 1], [0, 2]],
    };
    std::fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
    assert_eq!(
        super::kept_disk_reads(&path),
        Some(vec![[8192, 4096], [0, 8192]])
    );
    let empty = agentrun_node_channel::records::backing::DiskReadRecord {
        runs: Vec::new(),
        ..record
    };
    std::fs::write(&path, serde_json::to_vec(&empty).unwrap()).unwrap();
    assert_eq!(super::kept_disk_reads(&path), None);
    std::fs::write(&path, b"not a record").unwrap();
    assert_eq!(super::kept_disk_reads(&path), None);
}
