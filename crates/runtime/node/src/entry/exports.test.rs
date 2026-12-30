#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use agentrun_error::{ErrorExt, InternalCode, StatusCode};
use agentrun_guest_wire::operations::ToolkitGuestMountMode;
use agentrun_identity::SandboxId;
use sha2::{Digest, Sha256};

use super::ExportRequest;
use crate::entry::admit::standing;
use crate::entry::toolkits::{ToolkitMode, ToolkitMount, ToolkitStart};
use crate::error::EngineError;
use crate::kp::{Crash, Point, hook};
use crate::subsystems::ExportTree;
use crate::testing::{FakeNode, networked, sandbox, tenant};

const DIGEST: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000001";
const OTHER: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000002";

/// Publishes an image of `bytes` in the node's fake origin; answers its digest and size.
fn publish(node: &FakeNode, bytes: &[u8]) -> (String, u64) {
    let digest = format!("sha256:{:x}", Sha256::digest(bytes));
    let file = node.dir.path().join(format!("origin-{}", &digest[7..15]));
    std::fs::write(&file, bytes).unwrap();
    node.remote.objects.lock().insert(digest.clone(), file);
    (digest, bytes.len() as u64)
}

fn toolkit_start(node: &FakeNode) -> ToolkitStart {
    let (first, first_size) = publish(node, b"the first toolkit image");
    let (second, second_size) = publish(node, b"the second toolkit image");
    ToolkitStart {
        mounts: vec![
            ToolkitMount {
                toolkit: "tk-tools".to_owned(),
                digest: first,
                size_bytes: first_size,
                copy: None,
                path: "/opt/tools".to_owned(),
                mode: ToolkitMode::Ro,
                index: 0,
            },
            ToolkitMount {
                toolkit: "tk-sdk".to_owned(),
                digest: second,
                size_bytes: second_size,
                copy: None,
                path: "/opt/sdk".to_owned(),
                mode: ToolkitMode::Rw,
                index: 1,
            },
        ],
        export_path: Some("/exports".to_owned()),
        exports: Vec::new(),
    }
}

/// A running sandbox that mounts one toolkit, and the image of that toolkit.
pub(crate) fn mounted_image(node: &FakeNode) -> (SandboxId, String) {
    let mut start = toolkit_start(node);
    start.mounts.truncate(1);
    let image = start.mounts[0].digest.clone();
    (create(node, start).unwrap(), image)
}

/// Dates the last use of each toolkit image the node holds two hours back.
pub(crate) fn unused_for_long(node: &FakeNode) {
    let at = std::time::SystemTime::now() - Duration::from_secs(7_200);
    for image in std::fs::read_dir(node.engine().toolkits_dir()).unwrap() {
        let image = std::fs::File::open(image.unwrap().path()).unwrap();
        image.set_modified(at).unwrap();
    }
}

fn create(node: &FakeNode, start: ToolkitStart) -> Result<SandboxId, EngineError> {
    let id = sandbox();
    let mut options = networked(DIGEST);
    options.toolkits = start;
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .map(|_| id)
}

pub(crate) fn export(node: &FakeNode, toolkit: &str, name: &str) -> ExportRequest {
    let (digest, size_bytes) = publish(node, format!("the image of {toolkit}").as_bytes());
    ExportRequest {
        tenant: tenant(),
        toolkit: toolkit.to_owned(),
        name: name.to_owned(),
        digest,
        size_bytes,
        copy: None,
        budget: Duration::from_secs(5),
    }
}

#[test]
fn a_start_holds_its_images_admits_their_table_and_has_the_guest_mount_them() {
    let node = FakeNode::new();
    let start = toolkit_start(&node);
    let id = create(&node, start.clone()).unwrap();

    // Each image is held whole under the toolkits directory before the admission.
    for mount in &start.mounts {
        let held = node
            .engine()
            .toolkits_dir()
            .join(mount.digest.strip_prefix("sha256:").unwrap());
        assert!(held.is_file(), "{}", mount.digest);
    }
    // The admission carries the table: mount i at index i, named by it.
    let (_, admission) = standing(&node.engine().core, &id).unwrap().unwrap();
    let table = admission.exports.unwrap();
    assert_eq!(table.len(), 2);
    assert_eq!(
        (table[1].index, table[1].tree, table[1].name.as_str()),
        (1, ExportTree::Mounts, "1")
    );
    // The guest mounted both from its gateway's export port, then placed the export path's
    // placeholder.
    let script = node.guest.script.lock();
    let mounted: Vec<_> = script
        .toolkits
        .iter()
        .filter(|(sandbox, ..)| *sandbox == id)
        .collect();
    assert_eq!(mounted.len(), 2);
    assert_eq!(mounted[0].2, 2048);
    assert_eq!(mounted[0].1, std::net::IpAddr::from([169, 254, 0, 1]));
    assert_eq!(mounted[1].3.mode, ToolkitGuestMountMode::Rw);
    assert!(script.placeholders.contains(&(id, "/exports".to_owned())));
    drop(script);
    // The row keeps them.
    let view = node.engine().exports(id).unwrap();
    assert_eq!(view.export_path.as_deref(), Some("/exports"));
    assert!(view.exports.is_empty());
}

#[test]
fn a_boot_holds_a_placeholder_at_each_path_its_version_s_slots_fix() {
    let node = FakeNode::new();
    let slots: agentrun_domain::MountSlots = serde_json::from_value(serde_json::json!([
        {"name": "data", "provider": "nas", "access": "read_only", "guest_path": "/data",
            "required": false},
        {"name": "cache", "provider": "nas", "access": "read_only", "required": false},
    ]))
    .unwrap();
    let id = sandbox();
    let mut options = networked(DIGEST);
    options.slots = slots.clone();
    let booted = node
        .engine()
        .create_with_options(node.boot_request(id), options);
    booted.unwrap();
    let held: Vec<_> = {
        let script = node.guest.script.lock();
        let of = script.placeholders.iter().filter(|(owner, _)| *owner == id);
        of.map(|(_, path)| path.clone()).collect()
    };
    assert_eq!(held, ["/data"]);
    // A toolkit has no place where a slot has one.
    let id = sandbox();
    let mut options = networked(DIGEST);
    options.toolkits = toolkit_start(&node);
    options.toolkits.mounts[0].path = "/data/tools".to_owned();
    options.slots = slots;
    let error = node
        .engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap_err();
    assert_eq!(
        status(&error),
        StatusCode::Internal(InternalCode::InvalidRequest),
        "{error}"
    );
}

#[test]
fn a_start_with_toolkits_is_refused_before_any_side_effect_where_it_cannot_serve_them() {
    let node = FakeNode::new();
    let mut start = toolkit_start(&node);
    // No native network.
    let id = sandbox();
    let options = crate::StartOptions {
        toolkits: start.clone(),
        ..crate::StartOptions::default()
    };
    assert!(
        node.engine()
            .create_with_options(node.boot_request(id), options)
            .is_err()
    );
    assert!(node.engine().core.row(&id).is_none());
    // Nested paths.
    start.mounts[1].path = "/opt/tools/sdk".to_owned();
    assert!(create(&node, start.clone()).is_err());
    // An index out of its place.
    start.mounts[1].path = "/opt/sdk".to_owned();
    start.mounts[1].index = 5;
    assert!(create(&node, start.clone()).is_err());
    // An image the origin does not hold.
    start.mounts[1].index = 1;
    start.mounts[1].digest =
        "sha256:00000000000000000000000000000000000000000000000000000000000000ff".to_owned();
    assert!(create(&node, start).is_err());
}

/// The table is the row's at every statement: an export added after the admission opened is in
/// the admission a policy update opens, in the one a further update opens, and in what a
/// restarted node states.
#[test]
fn an_export_added_later_is_in_every_later_admission() {
    let mut node = FakeNode::new();
    node.network
        .transfers
        .store(true, std::sync::atomic::Ordering::Release);
    let id = create(&node, toolkit_start(&node)).unwrap();
    node.engine()
        .export(id, export(&node, "tk-data", "data"))
        .unwrap();
    // What the network plane was told of the admission that stands.
    let names = |node: &FakeNode| -> Vec<String> {
        let (_, admission) = standing(&node.engine().core, &id).unwrap().unwrap();
        let open = node.network.open.lock();
        let told = &open[&(admission.epoch, admission.mark)];
        assert_eq!(told, &admission);
        let table = admission.exports.unwrap();
        table.into_iter().map(|entry| entry.name).collect()
    };
    let expected = ["0", "1", "data"];
    for (revision, digest) in [(1, OTHER), (2, DIGEST)] {
        node.engine()
            .update_network_policy(
                id,
                crate::PolicyUpdate {
                    mutation: crate::testing::mutation(),
                    expected_revision: revision,
                    binding: crate::NetworkBinding {
                        policy_digest: digest.to_owned(),
                        stated: None,
                    },
                    budget: Duration::from_secs(5),
                },
            )
            .unwrap();
        assert_eq!(names(&node), expected, "revision {revision}");
    }
    node.crash();
    node.network.open.lock().clear();
    node.restart();
    assert_eq!(names(&node), expected);
}

/// A kernel that booted over a checkpoint's disks holds no mount: a resume from a pause of the
/// disks alone has the guest mount its toolkits and every export it had again, once its network
/// is served. One from memory holds them, and is asked for none.
#[test]
fn a_resume_that_boots_mounts_the_toolkits_again_and_one_from_memory_does_not() {
    for (filesystem_only, asked) in [(true, 2), (false, 0)] {
        let node = FakeNode::local();
        let id = create(&node, toolkit_start(&node)).unwrap();
        for (toolkit, name) in [("tk-data", "data"), ("tk-more", "more")] {
            node.engine()
                .export(id, export(&node, toolkit, name))
                .unwrap();
        }
        let pause = crate::PauseRequest {
            mutation: crate::testing::mutation(),
            filesystem_only,
            drop_page_cache: false,
            hook_timeout_ms: None,
            archived: false,
        };
        node.engine().pause(id, pause).unwrap();
        {
            let mut script = node.guest.script.lock();
            script.toolkits.clear();
            script.placeholders.clear();
            script.exported.clear();
        }
        node.engine()
            .resume(id, crate::testing::mutation())
            .unwrap();
        let script = node.guest.script.lock();
        assert_eq!(script.toolkits.len(), asked, "{filesystem_only}");
        let looked_up: Vec<_> = script.exported.iter().map(|(_, _, n)| n.as_str()).collect();
        let had: &[&str] = if filesystem_only {
            &["data", "more"]
        } else {
            &[]
        };
        assert_eq!(looked_up, had);
        assert!(script.placeholders.is_empty(), "the exports' tree is there");
    }
}

fn status(error: &EngineError) -> StatusCode {
    error.status_code()
}

#[test]
fn an_export_lands_once_under_the_export_path_and_the_same_again_answers_the_same() {
    let node = FakeNode::new();
    let id = create(&node, toolkit_start(&node)).unwrap();
    let first = export(&node, "tk-data", "data");
    let view = node.engine().export(id, first.clone()).unwrap();
    assert_eq!(view.exports.len(), 1);
    assert_eq!(view.exports[0].index, 2, "after the two toolkit mounts");
    let added = node.network.exports_added.lock().clone();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].1[0].tree, ExportTree::Exports);
    assert_eq!(added[0].1[0].name, "data");
    assert_eq!(
        node.guest.script.lock().exported,
        vec![(id, "/exports".to_owned(), "data".to_owned())]
    );

    // The same again: the exports as they are, the table and the guest brought to them again.
    let again = node.engine().export(id, first).unwrap();
    assert_eq!(again, view);
    assert_eq!(node.engine().exports(id).unwrap(), view);

    // The toolkit under another name, or the name for another toolkit: a conflict.
    let renamed = ExportRequest {
        name: "other".to_owned(),
        ..export(&node, "tk-data", "x")
    };
    assert!(matches!(
        node.engine().export(id, renamed),
        Err(EngineError::Conflict { .. })
    ));
    let taken = export(&node, "tk-more", "data");
    assert!(matches!(
        node.engine().export(id, taken),
        Err(EngineError::Conflict { .. })
    ));
    // A second export takes the next index.
    let second = node
        .engine()
        .export(id, export(&node, "tk-more", "more"))
        .unwrap();
    assert_eq!(second.exports[1].index, 3);
}

#[test]
fn an_export_is_refused_without_an_export_path_or_for_another_tenant() {
    let node = FakeNode::new();
    let mut start = toolkit_start(&node);
    start.export_path = None;
    let id = create(&node, start).unwrap();
    assert!(matches!(
        node.engine().export(id, export(&node, "tk-data", "data")),
        Err(EngineError::Conflict { .. })
    ));
    let other = ExportRequest {
        tenant: agentrun_identity::TenantId::parse("zzzzzzzz").unwrap(),
        ..export(&node, "tk-data", "data")
    };
    assert!(matches!(
        node.engine().export(id, other),
        Err(EngineError::NotFound { .. })
    ));
    // A worker that refuses the entry fails the call retryably; the row keeps the export, and
    // a retry finishes it.
    let id = create(&node, toolkit_start(&node)).unwrap();
    node.network
        .refuse_exports
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let request = export(&node, "tk-data", "data");
    let refused = node.engine().export(id, request.clone()).unwrap_err();
    assert_eq!(
        status(&refused),
        StatusCode::Internal(InternalCode::NetworkUnavailable)
    );
    assert!(refused.is_retryable());
    node.network
        .refuse_exports
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let view = node.engine().export(id, request).unwrap();
    assert_eq!(view.exports.len(), 1);
}

#[test]
fn a_crash_after_the_row_commit_is_finished_by_the_retry_and_restated_at_a_restart() {
    let node = FakeNode::new();
    let id = create(&node, toolkit_start(&node)).unwrap();
    let request = export(&node, "tk-data", "data");
    hook::arm(|point, _| point == Point::Named("X1"));
    let crashed = catch_unwind(AssertUnwindSafe(|| {
        node.engine().export(id, request.clone())
    }));
    hook::disarm();
    let payload = crashed.unwrap_err();
    assert!(payload.downcast_ref::<Crash>().is_some());
    assert!(node.network.exports_added.lock().is_empty());
    // The row holds the export: a restart restates the admission with it.
    let mut node = node;
    node.network.admitted.lock().clear();
    node.restart();
    node.engine().run_chores();
    let restated = node.network.admitted.lock().clone();
    let table = restated
        .iter()
        .rev()
        .find(|admission| admission.sandbox == id)
        .and_then(|admission| admission.exports.clone())
        .expect("the admission restated with its table");
    assert_eq!(table.len(), 3);
    assert_eq!(table[2].name, "data");
    // The retry answers the export and brings the worker and the guest to it.
    let view = node.engine().export(id, request).unwrap();
    assert_eq!(view.exports.len(), 1);
    assert_eq!(node.network.exports_added.lock().len(), 1);
    assert_eq!(node.guest.script.lock().exported.len(), 1);
}

#[test]
fn a_boots_scratch_disks_mount_from_the_drives_after_the_templates_data_disks() {
    use agentrun_guest_wire::operations::BlockFilesystem;
    use agentrun_mounts::declaration::{ScratchFs, ScratchMode, ScratchOwner};

    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.img");
    std::fs::write(&base, b"").unwrap();
    let mut spec = agentrun_vmm_ir::test_support::linux_spec(dir.path().to_str().unwrap()).unwrap();
    let template_disks = spec.data_disks.len();
    spec.data_disks.push(agentrun_vmm_ir::DataDisk {
        path: agentrun_vmm_ir::HostPath::from_path(&base).unwrap(),
        size_bytes: 1 << 30,
        read_only: false,
        scratch: true,
        keeps_versions: false,
        block_size: agentrun_vmm_ir::BlockSize::B4096,
    });
    let laid = agentrun_vmm_ir::VmDescription::new(spec).unwrap();
    let scratch = [agentrun_mounts::GuestScratch {
        name: agentrun_mounts::MountName::parse("cache").unwrap(),
        guest_path: agentrun_domain::GuestPath::parse("/cache").unwrap(),
        data_disk: 0,
        fs: ScratchFs::Ext4,
        owner: Some(ScratchOwner::parse("user").unwrap()),
        mode: Some(ScratchMode::new(0o1777).unwrap()),
    }];
    let blocks = crate::entry::create::scratch_mounts(&laid, template_disks, &scratch, 7);
    assert_eq!(blocks.len(), 1);
    let drive = laid
        .layout()
        .drives()
        .iter()
        .find(|slot| {
            slot.role
                == agentrun_vmm_ir::DriveRole::DataDisk {
                    position: template_disks,
                }
        })
        .unwrap()
        .guest_path();
    assert_eq!(blocks[0].device, drive);
    assert_eq!(blocks[0].fs, BlockFilesystem::Ext4);
    assert_eq!(blocks[0].generation, 7);
    let root = blocks[0].root.as_ref().unwrap();
    assert_eq!(root.owner.as_deref(), Some("user"));
    assert_eq!(root.mode, Some(0o1777));
}

#[test]
fn a_take_of_warm_stock_serves_toolkit_mounts_and_an_export_path() {
    let node = FakeNode::new();
    let key = "boot:t0a1b2c3:none:2x2048:none.1:latency_sensitive:unlimited";
    let stock = sandbox();
    node.engine()
        .build_warm(crate::entry::warm::warm_request(
            node.boot_request(stock),
            key,
        ))
        .unwrap();
    let mut options = networked(DIGEST);
    options.toolkits = toolkit_start(&node);
    let taken = node
        .engine()
        .take_with(
            crate::entry::warm::TakeRequest {
                operation_id: agentrun_identity::OperationId::new_create(),
                target_instance: None,
                tenant: tenant(),
                key: key.to_owned(),
                offered: None,
                budget: Duration::from_secs(5),
                lifecycle: crate::LifecyclePolicy::default(),
                labels: std::collections::BTreeMap::new(),
                metadata: std::collections::BTreeMap::new(),
                restart_application: false,
            },
            options,
        )
        .unwrap();
    let id = taken.sandbox.sandbox_id();
    assert_eq!(id, stock);
    let (_, admission) = standing(&node.engine().core, &id).unwrap().unwrap();
    assert_eq!(admission.exports.unwrap().len(), 2);
    let script = node.guest.script.lock();
    assert_eq!(script.toolkits.iter().filter(|(s, ..)| *s == id).count(), 2);
    assert!(script.placeholders.contains(&(id, "/exports".to_owned())));
    drop(script);
    assert_eq!(
        node.engine().exports(id).unwrap().export_path.as_deref(),
        Some("/exports")
    );
    // An export lands on the taken sandbox.
    let view = node
        .engine()
        .export(id, export(&node, "tk-data", "data"))
        .unwrap();
    assert_eq!(view.exports[0].index, 2);
}

/// A restore elsewhere (an archived resume, a move) takes the checkpoint's toolkit mounts and
/// exports from the restore's specification: it holds every image, admits the whole table at
/// the same indexes, keeps the exports in its row and has the restored guest mount its toolkits.
#[test]
fn a_restore_serves_the_toolkit_mounts_and_exports_its_specification_names() {
    let node = FakeNode::new();
    let source = node.create();
    let artifact = node
        .engine()
        .snapshot(
            source,
            crate::SnapshotRequest {
                mutation: crate::testing::mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let mut start = toolkit_start(&node);
    let (digest, size_bytes) = publish(&node, b"an exported dataset");
    start.exports = vec![crate::entry::reads::ExportEntry {
        toolkit: "tk-data".to_owned(),
        name: "data".to_owned(),
        digest: digest.clone(),
        size_bytes,
        copy: None,
        index: 2,
    }];
    let id = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v9-n9x8y7w6").unwrap();
    let mut request = node.boot_request(id);
    request.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    let mut options = networked(DIGEST);
    options.toolkits = start.clone();
    node.engine().create_with_options(request, options).unwrap();
    // Every image, the export's too, is held before the admission.
    for image in start.images() {
        assert!(
            crate::entry::toolkits::toolkit_path(&node.engine().toolkits_dir(), &image.digest)
                .unwrap()
                .exists()
        );
    }
    let (_, admission) = standing(&node.engine().core, &id).unwrap().unwrap();
    let table = admission.exports.unwrap();
    assert_eq!(table.len(), 3);
    assert_eq!(table[2].tree, ExportTree::Exports);
    assert_eq!((table[2].index, table[2].name.as_str()), (2, "data"));
    let entry = node.engine().get(id).unwrap();
    let exports = crate::entry::toolkits::exports_of(entry.entry());
    assert_eq!(exports.exports.len(), 1);
    assert_eq!(exports.exports[0].digest, digest);
    assert!(
        node.guest
            .script
            .lock()
            .toolkits
            .iter()
            .any(|(sandbox, ..)| *sandbox == id)
    );
}

#[test]
fn a_start_s_exports_are_checked_against_their_indexes_and_path() {
    let node = FakeNode::new();
    let mut start = toolkit_start(&node);
    let export = crate::entry::reads::ExportEntry {
        toolkit: "tk-data".to_owned(),
        name: "data".to_owned(),
        digest: DIGEST.to_owned(),
        size_bytes: 1,
        copy: None,
        index: 2,
    };
    start.exports = vec![export.clone()];
    assert!(start.check(std::iter::empty()).is_ok());
    start.exports[0].index = 3;
    assert!(
        start.check(std::iter::empty()).is_err(),
        "an export takes the count before it"
    );
    start.exports = vec![export.clone(), export];
    start.exports[1].index = 3;
    assert!(start.check(std::iter::empty()).is_err(), "a name twice");
    start.exports.truncate(1);
    start.export_path = None;
    assert!(start.check(std::iter::empty()).is_err(), "no export path");
}

/// A capture keeps the toolkit mounts, export path and exports in its checkpoint: a create from
/// the snapshot, whose start names none, takes them at their indexes (every image held, the whole
/// table admitted, the guest mounting its toolkits), and the snapshot's publication carries them
/// for a restore on another node.
#[test]
fn a_snapshot_keeps_its_toolkits_for_a_create_from_it_and_for_its_publication() {
    let node = FakeNode::new();
    let mut start = toolkit_start(&node);
    // The build of the first stored its image at a copy of the durable origin.
    let copy = agentrun_identity::CopyId::new_v7();
    let image = start.mounts[0].digest.clone();
    start.mounts[0].copy = Some(copy.to_string());
    let held = node.remote.objects.lock().get(&image).cloned().unwrap();
    let key = format!("objects/{image}.{copy}");
    node.remote.objects.lock().insert(key, held);
    let source = create(&node, start.clone()).unwrap();
    node.engine()
        .export(source, export(&node, "tk-data", "data"))
        .unwrap();
    let artifact = node
        .engine()
        .snapshot(
            source,
            crate::SnapshotRequest {
                mutation: crate::testing::mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;

    let id = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v9-n9x8y7w6").unwrap();
    let mut request = node.boot_request(id);
    request.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    node.engine()
        .create_with_options(request, networked(DIGEST))
        .unwrap();
    let entry = node.engine().get(id).unwrap();
    assert_eq!(
        crate::entry::toolkits::toolkits_of(entry.entry()),
        start.mounts
    );
    let exports = crate::entry::toolkits::exports_of(entry.entry());
    assert_eq!(exports.export_path.as_deref(), Some("/exports"));
    assert_eq!(exports.exports.len(), 1);
    assert_eq!(
        (exports.exports[0].name.as_str(), exports.exports[0].index),
        ("data", 2)
    );
    let (_, admission) = standing(&node.engine().core, &id).unwrap().unwrap();
    assert_eq!(admission.exports.unwrap().len(), 3);
    assert!(
        node.guest
            .script
            .lock()
            .toolkits
            .iter()
            .any(|(sandbox, ..)| *sandbox == id)
    );

    let operation = agentrun_identity::OperationId::new_create();
    node.engine()
        .ensure_publication(crate::PublicationOrder {
            artifact_id: artifact,
            operation_id: operation,
            kind: crate::PublicationKind::Snapshot,
            encode: agentrun_publication::EncodeOrder {
                artifact_id: artifact,
                operation_id: operation,
                artifact: None,
                memory: None,
                disk: None,
                written_drives: Vec::new(),
                tools: None,
                class: agentrun_publication::StepClass::Background,
            },
        })
        .unwrap();
    node.engine().turn_publication(artifact).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    let carried = steps
        .iter()
        .find_map(toolkits_in)
        .expect("the encode's row carries the toolkits");
    let carried: ToolkitStart = serde_json::from_str(&carried).unwrap();
    assert_eq!(carried.mounts, start.mounts);
    assert_eq!(carried.exports.len(), 1);

    // What commits its root reaches the image too, beside what the publication sent: it outlives
    // its toolkit. An image no origin holds has no copy to name.
    let status = || node.engine().publication_status(artifact).unwrap().unwrap();
    for _ in 0..4 {
        if status().location.is_none() {
            assert!(
                status().toolkits.is_empty(),
                "nothing is bound before the root"
            );
            node.engine().turn_publication(artifact).unwrap();
        }
    }
    let status = status();
    let bound: Vec<_> = status.toolkits.iter().collect();
    assert_eq!(bound.len(), 1);
    assert_eq!(
        (bound[0].name.to_string(), bound[0].copy, bound[0].new),
        (image, copy, false)
    );
    assert_eq!(status.bound_copies().count(), status.copies.len() + 1);
    let encoded = status.content.as_ref().unwrap().objects;
    assert_eq!(status.object_count(), Some(encoded + 1));
}

/// The text of the first `toolkits` member of a step, anywhere in it.
fn toolkits_in(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Object(map) => map
            .get("toolkits")
            .and_then(|found| found.as_str().map(str::to_owned))
            .or_else(|| map.values().find_map(toolkits_in)),
        serde_json::Value::Array(items) => items.iter().find_map(toolkits_in),
        _ => None,
    }
}

/// A restore of a published checkpoint the node does not hold takes the toolkits its root
/// carries: the fetched closure's record keeps them, and the start serves them.
#[test]
fn a_restore_of_a_published_checkpoint_takes_the_toolkits_its_root_carries() {
    let node = FakeNode::new();
    let start = toolkit_start(&node);
    let mut remote = node.publish_remote();
    remote.toolkits = Some(start.clone());
    let id = sandbox();
    let request = node.remote_request(id, &remote);
    node.engine()
        .create_from_published_with(request, remote.clone(), Vec::new(), networked(DIGEST))
        .unwrap();
    let entry = node.engine().get(id).unwrap();
    assert_eq!(
        crate::entry::toolkits::toolkits_of(entry.entry()),
        start.mounts
    );
    let record =
        crate::entry::create::load_checkpoint(&node.engine().core, &remote.artifact_id).unwrap();
    assert_eq!(record.toolkits, Some(start));
}

fn pause() -> crate::PauseRequest {
    crate::PauseRequest {
        mutation: crate::testing::mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

/// Removes the image `digest` from the node, and from its origin too where `everywhere`.
fn lose(node: &FakeNode, digest: &str, everywhere: bool) {
    let path = crate::toolkits::toolkit_path(&node.engine().toolkits_dir(), digest).unwrap();
    std::fs::remove_file(path).unwrap();
    if everywhere {
        node.remote.objects.lock().remove(digest);
    }
}

/// A resume holds what its guest reads before it runs: an image the node lost comes back from the
/// origin, and without it the sandbox stays paused.
#[test]
fn a_resume_brings_back_an_image_the_node_lost_or_leaves_the_sandbox_paused() {
    use agentrun_node_store::NodeState;
    let node = FakeNode::local();
    let (id, image) = mounted_image(&node);
    node.engine().pause(id, pause()).unwrap();
    lose(&node, &image, false);
    let resumed = node.engine().resume(id, crate::testing::mutation());
    assert_eq!(resumed.unwrap().state(), NodeState::Running);
    let held = node.engine().held_toolkits();
    assert!(held.iter().any(|held| held.digest == image));

    node.engine().pause(id, pause()).unwrap();
    lose(&node, &image, true);
    let error = node
        .engine()
        .resume(id, crate::testing::mutation())
        .unwrap_err();
    assert_eq!(
        status(&error),
        StatusCode::Internal(InternalCode::ArtifactUnavailable),
        "{error}"
    );
    let row = node.engine().core.row(&id).unwrap();
    assert_eq!(row.state, NodeState::Paused);
}

/// The rounds of a running move hold the sandbox's lock for as long as they take: an export is
/// told to ask again before it waits for them, and the node the sandbox moves to takes it.
#[test]
fn an_export_of_a_sandbox_on_the_move_is_asked_again_at_once() {
    let node = FakeNode::new();
    let id = create(&node, toolkit_start(&node)).unwrap();
    let core = &node.engine().core;
    let leaving = core.mobility.leave(id);
    let _lock = core.lock(id, crate::engine::Access::Mutate).unwrap();
    let asked = std::time::Instant::now();
    let error = node
        .engine()
        .export(id, export(&node, "tk-data", "data"))
        .unwrap_err();
    assert!(asked.elapsed() < Duration::from_secs(2));
    assert_eq!(
        status(&error),
        StatusCode::Internal(InternalCode::ArchiveSettling)
    );
    assert!(error.is_retryable());
    // One that waits for another operation gives up at its budget.
    drop(leaving);
    let mut patient = export(&node, "tk-data", "data");
    patient.budget = Duration::from_millis(50);
    let error = node.engine().export(id, patient).unwrap_err();
    assert_eq!(
        status(&error),
        StatusCode::Internal(InternalCode::NetworkUnavailable)
    );
    assert!(error.is_retryable());
}

/// The image of an export is fetched before the sandbox is locked, so a kill does not wait for a
/// slow origin; the export then finds no sandbox.
#[test]
fn a_kill_does_not_wait_for_the_fetch_of_an_export() {
    let node = FakeNode::new();
    let id = create(&node, toolkit_start(&node)).unwrap();
    *node.remote.delay.lock() = Duration::from_millis(1_500);
    let request = export(&node, "tk-data", "data");
    let engine = node.engine().clone();
    let before = node
        .remote
        .fetches
        .load(std::sync::atomic::Ordering::SeqCst);
    let exporting = std::thread::spawn(move || engine.export(id, request));
    while node
        .remote
        .fetches
        .load(std::sync::atomic::Ordering::SeqCst)
        == before
    {
        std::thread::sleep(Duration::from_millis(1));
    }
    let asked = std::time::Instant::now();
    node.engine().kill(id, crate::testing::mutation()).unwrap();
    assert!(asked.elapsed() < Duration::from_millis(1_000));
    let error = exporting.join().unwrap().unwrap_err();
    assert!(matches!(error, EngineError::NotFound { .. }), "{error}");
    assert!(node.network.exports_added.lock().is_empty());
}
