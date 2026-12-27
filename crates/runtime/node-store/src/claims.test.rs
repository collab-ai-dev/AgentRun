use agentrun_identity::{ArtifactId, InstanceId, TenantId, Uuid};

use super::ClaimsFile;
use crate::body::BodyCodec;
use crate::config::{StoreConfig, StoreIdentity};
use crate::ledger::RowCountBook;
use crate::metrics::WriterUse;
use crate::record::{ArtifactRow, ClaimTable, KeptCopyRow, PublicationIntentRow};
use crate::store::NodeStore;

fn store(dir: &std::path::Path) -> NodeStore {
    NodeStore::open(
        StoreConfig::new(dir),
        StoreIdentity {
            instance: InstanceId::from_uuid(Uuid::now_v7()),
            boot_id: "boot-1".to_owned(),
        },
        Box::new(RowCountBook::default()),
    )
    .unwrap()
}

fn artifact(id: ArtifactId, directory: &str) -> ArtifactRow {
    ArtifactRow {
        artifact_id: id,
        kind: "checkpoint".to_owned(),
        created_at_ms: 1,
        body: BodyCodec::json("artifacts", &serde_json::json!({ "directory": directory })).unwrap(),
    }
}

fn job(id: ArtifactId, phase: &str) -> PublicationIntentRow {
    PublicationIntentRow {
        artifact_id: id,
        phase: phase.to_owned(),
        updated_at_ms: 1,
        ended_at_ms: None,
        body: BodyCodec::json("publication_intents", &serde_json::json!({})).unwrap(),
    }
}

#[test]
fn a_claim_is_read_and_deleted_beside_the_running_store() {
    let dir = tempfile::tempdir().unwrap();
    let node = store(dir.path());
    let ids = [
        ArtifactId::new_v7(false, TenantId::parse("t0a1b2c3").unwrap()),
        ArtifactId::new_v7(false, TenantId::parse("t0a1b2c3").unwrap()),
        ArtifactId::new_v7(false, TenantId::parse("t0a1b2c3").unwrap()),
    ];
    node.node()
        .write(WriterUse::StepRecords, |txn| {
            txn.put_artifact(&artifact(ids[0], "/a"))?;
            txn.put_kept_copy(&KeptCopyRow {
                artifact_id: ids[0],
                kept_at_ms: 1,
                ask_at_ms: None,
                body: BodyCodec::json("kept_copies", &serde_json::json!({}))?,
            })?;
            txn.insert_publication_intent(&job(ids[1], "sending"))?;
            txn.insert_publication_intent(&job(ids[2], "ready"))
        })
        .unwrap();

    let file = ClaimsFile::open(dir.path()).unwrap();
    let claims = file.read(&["ready"]).unwrap();
    let seen: Vec<_> = claims
        .iter()
        .map(|claim| (claim.table, claim.key.clone(), claim.state.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            (ClaimTable::Artifacts, ids[0].to_string(), "checkpoint"),
            (
                ClaimTable::PublicationIntents,
                ids[1].to_string(),
                "sending"
            ),
        ]
    );
    let view = node.node().read(|view| view.claims(&["ready"])).unwrap();
    assert_eq!(view, claims);

    // A row that changed since it was read stays.
    node.node()
        .write(WriterUse::StepRecords, |txn| {
            txn.put_artifact(&artifact(ids[0], "/b"))
        })
        .unwrap();
    assert!(!file.delete(&claims[0]).unwrap());
    let claims = file.read(&["ready"]).unwrap();
    assert!(file.delete(&claims[0]).unwrap());
    // Its kept copy goes with it, as in the store's own deletion.
    let left = node
        .node()
        .read(|view| Ok((view.artifact(&ids[0])?, view.kept_copy(&ids[0])?)))
        .unwrap();
    assert_eq!(left, (None, None));
}

#[test]
fn a_directory_with_no_store_is_refused_and_left_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    assert!(ClaimsFile::open(dir.path()).is_err());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn each_table_is_found_by_its_name() {
    for table in ClaimTable::ALL {
        assert_eq!(ClaimTable::parse(table.as_str()), Some(table));
    }
    assert_eq!(ClaimTable::parse("templates"), None);
}
