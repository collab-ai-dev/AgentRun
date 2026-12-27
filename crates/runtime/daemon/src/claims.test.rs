use agentrun_identity::{ArtifactId, InstanceId, TenantId, Uuid};
use agentrun_node_store::{
    ArtifactRow, BodyCodec, NodeStore, RowCountBook, StoreConfig, StoreIdentity, WriterUse,
};

use super::{delete, unreadable};

#[test]
fn the_operator_sees_and_deletes_only_the_rows_that_do_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let store = NodeStore::open(
        StoreConfig::new(dir.path()),
        StoreIdentity {
            instance: InstanceId::from_uuid(Uuid::now_v7()),
            boot_id: "boot-1".to_owned(),
        },
        Box::new(RowCountBook::default()),
    )
    .unwrap();
    let [good, broken] = [
        ArtifactId::new_v7(false, TenantId::parse("t0a1b2c3").unwrap()),
        ArtifactId::new_v7(false, TenantId::parse("t0a1b2c3").unwrap()),
    ];
    let row = |id, body| ArtifactRow {
        artifact_id: id,
        kind: "checkpoint".to_owned(),
        created_at_ms: 1,
        body: BodyCodec::json("artifacts", &body).unwrap(),
    };
    store
        .node()
        .write(WriterUse::StepRecords, |txn| {
            txn.put_artifact(&row(good, serde_json::json!({"directory": "/d"})))?;
            txn.put_artifact(&row(broken, serde_json::json!({"dir": "/e"})))
        })
        .unwrap();

    let found = unreadable(dir.path()).unwrap();
    assert_eq!(found.len(), 1);
    let name = format!("artifacts/{broken}");
    assert_eq!(found[0].name(), name);
    let shown = found[0].to_string();
    assert!(shown.contains("directory"), "{shown}");
    assert!(shown.contains(r#"\"/e\""#), "{shown}");

    // A row that reads claims its checkpoint: it is not deleted here.
    let refused = delete(dir.path(), &format!("artifacts/{good}")).unwrap_err();
    assert!(refused.to_string().contains("no row"), "{refused}");
    assert_eq!(delete(dir.path(), &name).unwrap(), found[0]);
    assert!(unreadable(dir.path()).unwrap().is_empty());
    assert!(
        store
            .node()
            .read(|view| view.artifact(&good))
            .unwrap()
            .is_some()
    );
}
