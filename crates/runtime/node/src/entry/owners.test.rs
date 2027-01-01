#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest, OperationId};
use agentrun_node_store::NodeState;

use super::*;
use crate::entry::custody::{CustodyPhase, CustodyRecord};
use crate::metrics::ReclaimWait;
use crate::testing::{FakeNode, mutation, sandbox};

fn object(n: u8) -> ObjectDigest {
    ObjectDigest::from_bytes([n; 32])
}

fn path(n: u8) -> String {
    object_path(&ObjectName::Content(object(n)))
}

fn put(published: &Path, path: &str) {
    let file = published.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, b"bytes").unwrap();
}

fn owners(node: &FakeNode) -> Owners {
    match node.engine().core.gather_owners(Except::Nothing).unwrap() {
        Gathered::Owners(owners) => owners,
        Gathered::Waits(wait) => panic!("the gathering waits: {}", wait.why),
    }
}

/// A paused sandbox's checkpoint: its artifact and its directory.
fn checkpoint(node: &FakeNode) -> (ArtifactId, std::path::PathBuf) {
    let id = sandbox();
    node.engine().create(node.boot_request(id)).unwrap();
    let paused = node
        .engine()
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
    assert_eq!(paused.state(), NodeState::Paused);
    let artifact = paused.checkpoint().unwrap();
    let record = crate::entry::create::load_checkpoint(&node.engine().core, &artifact).unwrap();
    (artifact, std::path::PathBuf::from(record.directory))
}

#[test]
fn an_import_in_custody_and_an_imports_kept_entry_are_owners_and_the_rest_goes_for_good() {
    let hydration = tempfile::tempdir().unwrap();
    let hydrated = hydration.path().to_path_buf();
    let node = FakeNode::local_with(move |settings| {
        settings.hydration_dirs = vec![hydrated];
    });
    let core = &node.engine().core;
    let published = core.installed_dir();
    for n in 1..=5 {
        put(&published, &path(n));
    }
    // Object 1: linked by an import in custody. Object 2: in an import's kept entry. Object 5:
    // held in the hydration store too.
    core.journal_custody(
        OperationId::new_create(),
        CustodyPhase::Held,
        &CustodyRecord {
            artifact: ArtifactId::new_v7(false, sandbox().tenant()),
            manifest: ContentDigest::from_bytes([9; 32]),
            root: object(7),
            holder: core.import_holder(),
            linked: vec![path(1)],
            settlement: None,
        },
    )
    .unwrap();
    crate::entry::held::keep_entry(
        &crate::entry::held::imports_dir(&node.settings.data_dir).join("m.entry"),
        object(8),
        &[object(2)],
    );
    std::fs::write(
        hydration
            .path()
            .join(ObjectName::Content(object(5)).to_string()),
        b"bytes",
    )
    .unwrap();
    core.held.learn(object(30), [object(3), object(4)], None);
    let owners = owners(&node);
    assert!(owners.names(&path(1)) && owners.names(&path(2)));

    let taken = core.take_unowned(&published, (1..=6).map(path), &owners);
    assert_eq!(taken.removed, vec![path(3), path(4), path(5)]);
    assert_eq!(taken.gone, vec![object(3), object(4)]);
    assert!(published.join(path(1)).is_file() && published.join(path(2)).is_file());
    // The entry left with no object goes from the held index.
    assert!(core.held.manifests().is_empty());
}

#[test]
fn a_served_closure_names_its_grants_and_a_record_that_does_not_read_stops_the_gathering() {
    let node = FakeNode::local();
    let (_, directory) = checkpoint(&node);
    let grant = ObjectName::Content(object(4)).to_string();
    std::fs::write(
        directory.join(crate::subsystems::SERVED_CLOSURE),
        serde_json::to_vec(&serde_json::json!({
            "source": object(9).to_string(),
            "grants": [{ "blob": grant, "copy": "0190f1e2d3c47a5b8c6d7e8f90a1b2c3" }],
        }))
        .unwrap(),
    )
    .unwrap();
    assert!(owners(&node).names(&path(4)));

    std::fs::write(directory.join(crate::subsystems::SERVED_CLOSURE), b"{").unwrap();
    let gathered = node.engine().core.gather_owners(Except::Nothing).unwrap();
    assert!(matches!(gathered, Gathered::Waits(wait) if wait.on == ReclaimWait::Unreadable));
}

#[test]
fn a_gathering_waits_while_a_maintenance_job_runs() {
    let node = FakeNode::local();
    let core = &node.engine().core;
    let charge = core
        .ledger
        .background(&node.settings.data_dir, &crate::ledger::Need::default())
        .unwrap();
    let gathered = core.gather_owners(Except::Nothing).unwrap();
    assert!(matches!(gathered, Gathered::Waits(wait) if wait.on == ReclaimWait::Maintenance));
    drop(charge);
    assert!(matches!(
        core.gather_owners(Except::Nothing).unwrap(),
        Gathered::Owners(_)
    ));
}

#[test]
fn a_path_names_its_content_only_under_the_objects() {
    assert_eq!(content_of(&path(1)), Some(object(1)));
    assert_eq!(content_of(&root_path(&object(1))), None);
    assert_eq!(content_of("objects/layer-x"), None);
}
