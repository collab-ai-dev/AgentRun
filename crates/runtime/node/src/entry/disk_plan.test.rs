#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use agentrun_artifact_format::{
    Architecture, Boot, DiskChainDocument, FilesystemProfile, Firmware, Os, Platform, RootRole,
    Runtime, SectorGeometry,
};
use agentrun_identity::{ArtifactId, OperationId};
use agentrun_node_store::NodeState;
use agentrun_publication::{DiskBase, DiskPlan, LocalDisk};

use super::{Disks, plan};
use crate::entry::handoff::tests::rounds_record;
use crate::entry::pause::tests::guest_writes;
use crate::entry::publish::tests::{local_node_over, order};
use crate::error::EngineError;
use crate::metrics::{METRICS, PublishedBase};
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

/// A node whose template's disk stands on a decoded image that is a registered template's, which
/// reads the origin `origin`: the node and the template's chain.
fn node_over_a_template(
    origin: Option<&str>,
) -> (
    FakeNode,
    agentrun_artifact_format::Frozen<DiskChainDocument>,
) {
    let node = FakeNode::local_with(|settings| {
        settings.durable_origin = origin.map(str::to_owned);
    });
    let document = DiskChainDocument::decode(image_chain(b"template").as_bytes()).unwrap();
    let image = chain_documents::decoded_image(
        &node.settings.data_dir,
        document.assembly_digest().as_bytes(),
    );
    std::fs::create_dir_all(image.parent().unwrap()).unwrap();
    std::fs::File::create(&image)
        .unwrap()
        .set_len(document.virtual_size)
        .unwrap();
    let local = node.local.as_ref().unwrap();
    let mut template = (*local.template(crate::testing::TEMPLATE).unwrap()).clone();
    template.disk_base = Some(image);
    local.install_template(template).unwrap();
    (node, document)
}

/// The base of the one disk that `record` is published with, and how many publications of bases of
/// the kind `how` its plan counted.
fn base_of(node: &FakeNode, record: &CheckpointRecord, how: PublishedBase) -> (DiskBase, u64) {
    let counted = || METRICS.publication_bases_total.get(how);
    let before = counted();
    let Some(DiskPlan::Local(disk)) = planned(node, record).unwrap().plan else {
        panic!("no local plan");
    };
    (disk.base, counted() - before)
}

#[test]
fn a_disk_over_a_registered_image_names_its_layers_where_their_copies_are_known() {
    let (node, document) = node_over_a_template(Some("o1"));
    let data_dir = node.settings.data_dir.clone();
    let checkpoint = record(&node, checkpoint(&node, true));
    let copy = agentrun_identity::CopyId::new_v7();
    let layer = document.lowers[0].name;
    let copies = std::collections::BTreeMap::from([(layer.to_string(), copy.to_string())]);
    let tell = |origin: &str| {
        let held = chain_documents::HeldAt {
            origin,
            copies: &copies,
        };
        chain_documents::tell(&data_dir, document.bytes(), held).unwrap()
    };

    // The template is of another origin than the one the publication goes to.
    let assembly = tell("o2");
    let (base, counted) = base_of(&node, &checkpoint, PublishedBase::OtherOrigin);
    assert!(matches!(base, DiskBase::Image(_)), "{base:?}");
    assert!(counted > 0);
    tell("o1");
    let (base, counted) = base_of(&node, &checkpoint, PublishedBase::Referenced);
    assert!(counted > 0);
    let DiskBase::Registered(registered) = base else {
        panic!("{base:?}");
    };
    assert_eq!(
        registered.document,
        chain_documents::entry_path(&data_dir, &assembly)
    );
    assert_eq!(registered.copies.len(), 1);
    assert_eq!(registered.copies[0].name, layer);
    assert_eq!(registered.copies[0].copy, copy);
    // The root names them as what the checkpoints of the template's guests share.
    let Some(DiskPlan::Local(local)) = planned(&node, &checkpoint).unwrap().plan else {
        panic!("no local plan");
    };
    let shared = agentrun_publication::ChainBase::of(document.document(), 1);
    assert_eq!(local.shared, shared);
    // What it falls back to is the image that the checkpoint keeps.
    let image = registered.image.as_ref().unwrap();
    assert!(image.starts_with(&checkpoint.directory), "{image:?}");

    // A node with no origin names no copy.
    let (node, document) = node_over_a_template(None);
    let checkpoint = record(&node, self::checkpoint(&node, true));
    let held = chain_documents::HeldAt {
        origin: "o1",
        copies: &copies,
    };
    chain_documents::tell(&node.settings.data_dir, document.bytes(), held).unwrap();
    let (base, _) = base_of(&node, &checkpoint, PublishedBase::OtherOrigin);
    assert!(matches!(base, DiskBase::Image(_)), "{base:?}");
}

/// The rounds of a move send the disk over the same base as the stop does, under the same names,
/// and the files that they sent are the stop's: it has only what was written since to encode.
#[test]
fn the_rounds_of_a_move_send_the_disk_as_its_stop_does() {
    let (node, document) = node_over_a_template(Some("o1"));
    let copy = agentrun_identity::CopyId::new_v7();
    let layer = document.lowers[0].name;
    let copies = std::collections::BTreeMap::from([(layer.to_string(), copy.to_string())]);
    let held = chain_documents::HeldAt {
        origin: "o1",
        copies: &copies,
    };
    chain_documents::tell(&node.settings.data_dir, document.bytes(), held).unwrap();
    node.publisher.state.lock().encodes_rounds = true;
    (node.archives.peers).store(true, std::sync::atomic::Ordering::SeqCst);
    node.host.take_rounds(&[4096, 20]);
    let sandbox = node.create();
    guest_writes(&node, sandbox, 1 << 20, 7);
    let paused = node
        .engine()
        .handoff_pause(sandbox, mutation(), rounds_record(8, "abort"))
        .unwrap();
    let artifact = paused.checkpoint().unwrap();
    let roots = node.publisher.state.lock().round_roots.clone();
    assert_eq!(roots.len(), 2);
    let Some(DiskPlan::Local(stop)) = planned(&node, &record(&node, artifact)).unwrap().plan else {
        panic!("no local plan");
    };
    let sealed = |disk: &LocalDisk| -> Vec<u64> {
        use std::os::unix::fs::MetadataExt as _;
        (disk.deltas.iter())
            .map(|delta| std::fs::metadata(delta).map_or(0, |meta| meta.ino()))
            .collect()
    };
    let registered = |disk: &LocalDisk| match &disk.base {
        DiskBase::Registered(base) => (base.document.clone(), base.copies.clone()),
        other => panic!("{other:?}"),
    };
    for root in roots {
        let root = root.expect("the root was cut");
        assert_eq!(registered(&root), registered(&stop));
        assert_eq!(
            (&root.file, root.content_names, root.compression),
            (&stop.file, stop.content_names, stop.compression)
        );
        assert_eq!(root.derived_from, stop.derived_from);
        assert!(root.deltas.len() < stop.deltas.len());
        // The cut files are still named where the run was, or its hold has them.
        assert!(sealed(&stop).ends_with(&sealed(&root)) || sealed(&root).contains(&0));
    }
}

/// The origin lost a layer that the publication named: the job encodes again, with the image.
#[test]
fn a_job_whose_registered_layer_the_origin_lost_is_encoded_again_with_its_base() {
    let (node, document) = node_over_a_template(Some("o1"));
    let artifact = checkpoint(&node, true);
    let copy = agentrun_identity::CopyId::new_v7();
    let layer = document.lowers[0].name;
    let copies = std::collections::BTreeMap::from([(layer.to_string(), copy.to_string())]);
    let held = chain_documents::HeldAt {
        origin: "o1",
        copies: &copies,
    };
    chain_documents::tell(&node.settings.data_dir, document.bytes(), held).unwrap();
    let encoded = || agentrun_publication::PublicationOutcome::Encoded {
        content: agentrun_publication::EncodedContent {
            manifest_digest: agentrun_identity::ContentDigest::of_bytes(b"m"),
            manifest: "{}".to_owned(),
            memory_chain: None,
            rootfs_chain: None,
            objects: 1,
            bytes: 1,
        },
    };
    let sent = agentrun_publication::PublicationOutcome::Sent {
        location: "origin://o1/roots/x".to_owned(),
        objects: vec![agentrun_publication::SentCopy {
            name: layer,
            copy,
            size: 1,
            new: false,
        }],
        sent_bytes: 0,
        present_bytes: 1,
    };
    node.publisher.state.lock().outcomes = vec![
        encoded(),
        agentrun_publication::PublicationOutcome::Unreferenced { names: vec![layer] },
        encoded(),
        sent.clone(),
    ];
    let engine = node.engine();
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    let done = engine.turn_publication(artifact).unwrap();
    assert_eq!(done.phase, JobPhase::Published, "{done:?}");
    let bases: Vec<bool> = (node.publisher.state.lock().steps.iter())
        .filter(|step| step["step"] == "encode")
        .map(|step| step["disk"]["local"]["base"].clone())
        .map(|base| base.get("registered").is_some())
        .collect();
    assert_eq!(bases, [true, false], "the second encode carries the image");

    // A layer that only the origin has is not said to be held here.
    let second = checkpoint(&node, true);
    node.publisher.state.lock().outcomes = vec![encoded(), sent];
    engine
        .ensure_publication(order(second, OperationId::new_create()))
        .unwrap();
    engine.turn_publication(second).unwrap();
    let job = crate::entry::publish::tests::held_objects(&node, second);
    assert_eq!(job, Some(Vec::new()));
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
