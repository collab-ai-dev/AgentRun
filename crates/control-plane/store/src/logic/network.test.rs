use std::sync::Arc;

use agentrun_internal_api::boundary;
use serde_json::json;

use super::*;
use crate::backend::sqlite::SqliteDatabase;
use crate::backend::{Access, Database, ManualClock};
use crate::{CallBounds, Store};

const TENANT: &str = "tenant01";

fn setup() -> Store {
    let clock = Arc::new(ManualClock::new(1_000));
    let db = Database::Sqlite(SqliteDatabase::open_in_memory(clock).unwrap());
    let db = Store::new(db, CallBounds::default());
    db.call_blocking(Access::Write, &|tx| {
        tx.insert(&Row::new(
            Table::Tenants,
            vec![
                Value::text(TENANT),
                Value::text("one"),
                Value::Int(1),
                Value::Int(0),
            ],
        )?)
    })
    .unwrap();
    db
}

fn document(cidr: &str) -> NetworkPolicyDocument {
    boundary::from_value(json!({
        "allow": {"mode": "rules", "rules": [{"transport": "any", "cidrs": [cidr]}]},
        "deny": []
    }))
    .unwrap()
}

fn publish_as(
    db: &Store,
    policy: &str,
    version: &str,
    doc: &NetworkPolicyDocument,
) -> Result<NetworkPolicyRecord> {
    db.call_blocking(Access::Write, &|tx| {
        publish(tx, TENANT, policy, version, doc)
    })
}

fn sync_as(
    db: &Store,
    cursor: Option<NetworkPolicyCursor>,
    limit: u64,
    required: Vec<NetworkPolicyReference>,
) -> NetworkPolicySyncResponse {
    let request = NetworkPolicySyncRequest {
        tenant_id: TENANT.to_owned(),
        cursor,
        limit,
        required,
    };
    db.call_blocking(Access::Read, &|tx| sync(tx, &request))
        .unwrap()
}

#[test]
fn equal_documents_have_one_digest() {
    let a: NetworkPolicyDocument = boundary::from_value(json!({
        "allow": {"mode": "rules", "rules": [{"transport": "any", "cidrs": ["10.0.0.0/8", "192.168.0.0/16"]}]},
        "deny": []
    }))
    .unwrap();
    let b: NetworkPolicyDocument = boundary::from_value(json!({
        "allow": {"mode": "rules", "rules": [{"transport": "any", "cidrs": ["192.168.0.0/16", "10.0.0.0/8"]}]},
        "deny": []
    }))
    .unwrap();
    assert_eq!(digest_of(&a).unwrap(), digest_of(&b).unwrap());
    assert_ne!(
        digest_of(&a).unwrap(),
        digest_of(&document("10.0.0.0/8")).unwrap()
    );
    assert!(digest_of(&a).unwrap().starts_with("sha256:"));
}

#[test]
fn a_version_is_immutable_and_its_content_is_retained() {
    let db = setup();
    let doc = document("10.0.0.0/8");
    let first = publish_as(&db, "egress", "v1", &doc).unwrap();
    assert_eq!(first.metadata.state, NetworkPolicyVersionState::Active);
    assert_eq!(first.metadata.revision, 1);
    let again = publish_as(&db, "egress", "v1", &doc).unwrap();
    assert_eq!(again, first, "the same content again answers the version");
    let other = publish_as(&db, "egress", "v1", &document("11.0.0.0/8")).unwrap_err();
    assert_eq!(other.refusal(), Some(Refusal::LifecycleConflict));
    let read_back = db
        .call_blocking(Access::Read, &|tx| read(tx, TENANT, "egress", "v1"))
        .unwrap();
    assert_eq!(read_back, first);
    let content = db
        .call_blocking(Access::Read, &|tx| {
            object(tx, TENANT, &first.metadata.content_digest)
        })
        .unwrap();
    assert_eq!(content, doc);
    let missing = db
        .call_blocking(Access::Read, &|tx| read(tx, TENANT, "egress", "v9"))
        .unwrap_err();
    assert_eq!(missing.refusal(), Some(Refusal::NotFound));
    let stranger = db
        .call_blocking(Access::Write, &|tx| {
            publish(tx, "tenant99", "egress", "v1", &doc)
        })
        .unwrap_err();
    assert_eq!(stranger.refusal(), Some(Refusal::NotFound));
}

#[test]
fn retire_and_revoke_move_forward_only() {
    let db = setup();
    publish_as(&db, "egress", "v1", &document("10.0.0.0/8")).unwrap();
    let retired = db
        .call_blocking(Access::Write, &|tx| retire(tx, TENANT, "egress", "v1"))
        .unwrap();
    assert_eq!(retired.metadata.state, NetworkPolicyVersionState::Retired);
    assert_eq!(retired.metadata.revision, 2);
    let again = db
        .call_blocking(Access::Write, &|tx| retire(tx, TENANT, "egress", "v1"))
        .unwrap();
    assert_eq!(again.metadata.revision, 2);
    let revoked = db
        .call_blocking(Access::Write, &|tx| revoke(tx, TENANT, "egress", "v1"))
        .unwrap();
    assert_eq!(revoked.metadata.state, NetworkPolicyVersionState::Revoked);
    let back = db
        .call_blocking(Access::Write, &|tx| retire(tx, TENANT, "egress", "v1"))
        .unwrap();
    assert_eq!(back.metadata.state, NetworkPolicyVersionState::Revoked);
}

#[test]
fn a_sync_pages_a_baseline_then_follows_the_changes() {
    let db = setup();
    for i in 0..5 {
        publish_as(
            &db,
            "egress",
            &format!("v{i}"),
            &document(&format!("10.{i}.0.0/16")),
        )
        .unwrap();
    }
    let first = sync_as(&db, None, 2, Vec::new());
    assert!(first.reset);
    assert!(first.has_more);
    assert_eq!(first.cursor.mode, NetworkPolicySyncMode::Baseline);
    assert_eq!(first.cursor.watermark, 5);
    assert_eq!(first.changes.len(), 2);
    // A publication during the baseline lies beyond its watermark.
    publish_as(&db, "egress", "late", &document("10.9.0.0/16")).unwrap();
    let second = sync_as(&db, Some(first.cursor.clone()), 2, Vec::new());
    assert!(!second.reset);
    assert!(second.has_more);
    let third = sync_as(&db, Some(second.cursor.clone()), 2, Vec::new());
    assert!(!third.has_more);
    assert_eq!(third.changes.len(), 1);
    assert_eq!(third.cursor.mode, NetworkPolicySyncMode::Changes);
    assert_eq!(third.cursor.after, 5);
    let changes = sync_as(&db, Some(third.cursor.clone()), 10, Vec::new());
    assert_eq!(changes.changes.len(), 1);
    assert_eq!(changes.changes[0].reference.version, "late");
    assert_eq!(changes.cursor.after, 6);
    let idle = sync_as(&db, Some(changes.cursor.clone()), 10, Vec::new());
    assert!(idle.changes.is_empty());
    assert!(!idle.has_more);
}

#[test]
fn a_cursor_of_another_scope_restarts_the_baseline_and_required_versions_are_answered() {
    let db = setup();
    publish_as(&db, "egress", "v1", &document("10.0.0.0/8")).unwrap();
    publish_as(&db, "egress", "v2", &document("11.0.0.0/8")).unwrap();
    db.call_blocking(Access::Write, &|tx| revoke(tx, TENANT, "egress", "v2"))
        .unwrap();
    let cursor = NetworkPolicyCursor {
        tenant_id: TENANT.to_owned(),
        epoch: agentrun_identity::Uuid::default(),
        mode: NetworkPolicySyncMode::Changes,
        after: 1,
        watermark: 1,
    };
    let reference = |v: &str| NetworkPolicyReference {
        policy_id: "egress".to_owned(),
        version: v.to_owned(),
    };
    let answer = sync_as(
        &db,
        Some(cursor),
        10,
        vec![reference("v1"), reference("v2"), reference("v3")],
    );
    assert!(answer.reset);
    assert_eq!(
        answer.required.len(),
        1,
        "a revoked or absent version is not served"
    );
    assert_eq!(answer.required[0].metadata.reference.version, "v1");
    let why = |version: &str, reason| NetworkPolicyMissing {
        reference: reference(version),
        reason,
    };
    assert_eq!(
        answer.missing,
        [
            why("v2", NetworkPolicyMissingReason::Revoked),
            why("v3", NetworkPolicyMissingReason::Unknown),
        ]
    );
}

#[test]
fn a_tenant_with_no_catalog_syncs_empty() {
    let db = setup();
    let answer = sync_as(&db, None, 10, Vec::new());
    assert!(answer.reset);
    assert!(answer.changes.is_empty());
    assert_eq!(answer.cursor.mode, NetworkPolicySyncMode::Changes);
    assert!(answer.missing.is_empty());

    // Nor is that the answer to a version it was thought to have, or to a tenant nobody knows.
    let asked = sync_as(&db, None, 10, vec![reference("v1")]);
    assert_eq!(asked.missing.len(), 1);
    assert_eq!(asked.missing[0].reason, NetworkPolicyMissingReason::Unknown);
    let stranger = NetworkPolicySyncRequest {
        tenant_id: "tenant99".to_owned(),
        cursor: None,
        limit: 10,
        required: Vec::new(),
    };
    let refused = db.call_blocking(Access::Read, &|tx| sync(tx, &stranger));
    assert_eq!(refused.unwrap_err().refusal(), Some(Refusal::NotFound));
}

/// The caller holds a cursor from before; the version it needs is revoked between two pages.
#[test]
fn a_version_that_is_revoked_during_a_sync_is_said_to_be() {
    let db = setup();
    for (version, cidr) in [("v1", "10.0.0.0/8"), ("v2", "11.0.0.0/8")] {
        publish_as(&db, "egress", version, &document(cidr)).unwrap();
    }
    let first = sync_as(&db, None, 1, vec![reference("v2")]);
    assert!(first.has_more && first.missing.is_empty());
    assert_eq!(first.required.len(), 1);
    db.call_blocking(Access::Write, &|tx| revoke(tx, TENANT, "egress", "v2"))
        .unwrap();
    let second = sync_as(&db, Some(first.cursor), 1, vec![reference("v2")]);
    assert!(second.required.is_empty());
    assert_eq!(
        second.missing[0].reason,
        NetworkPolicyMissingReason::Revoked
    );
    // The change itself still comes: the cursor did not go past it.
    let third = sync_as(&db, Some(second.cursor), 1, Vec::new());
    assert_eq!(
        versions(&third.changes),
        [("v2", NetworkPolicyVersionState::Revoked)]
    );
}

fn reference(version: &str) -> NetworkPolicyReference {
    NetworkPolicyReference {
        policy_id: "egress".to_owned(),
        version: version.to_owned(),
    }
}

fn retire_as(db: &Store, version: &str) -> NetworkPolicyRecord {
    db.call_blocking(Access::Write, &|tx| retire(tx, TENANT, "egress", version))
        .unwrap()
}

/// The versions of an answer, in its order.
fn versions(changes: &[NetworkPolicyMetadata]) -> Vec<(&str, NetworkPolicyVersionState)> {
    let of = |m: &'_ NetworkPolicyMetadata| m.state;
    changes
        .iter()
        .map(|m| (m.reference.version.as_str(), of(m)))
        .collect()
}

#[test]
fn a_retired_version_stays_retired_when_it_is_published_again() {
    let db = setup();
    let named = |domain: &str| -> NetworkPolicyDocument {
        boundary::from_value(json!({
            "allow": {"mode": "rules", "rules": [{"transport": "tcp", "domains": [domain]}]},
            "deny": []
        }))
        .unwrap()
    };
    let first = publish_as(&db, "egress", "v1", &named("API.Example.com.")).unwrap();
    let same = publish_as(&db, "egress", "v1", &named("api.example.com")).unwrap();
    assert_eq!(same, first, "a domain has one normal form");
    let other = publish_as(&db, "egress", "v1", &named("www.example.com")).unwrap_err();
    assert_eq!(other.refusal(), Some(Refusal::LifecycleConflict));
    let retired = retire_as(&db, "v1");
    assert!(retired.metadata.revision > first.metadata.revision);
    let again = publish_as(&db, "egress", "v1", &named("api.example.com")).unwrap();
    assert_eq!(again, retired);
    assert_eq!(retire_as(&db, "v1"), retired);
    let stranger = db.call_blocking(Access::Read, &|tx| read(tx, "tenant99", "egress", "v1"));
    assert_eq!(stranger.unwrap_err().refusal(), Some(Refusal::NotFound));
}

/// A node applies the versions its sandboxes need from the answer it has, not from the one that
/// ends its baseline.
#[test]
fn a_baseline_stands_still_while_the_versions_that_are_required_do_not() {
    use NetworkPolicyVersionState::{Active, Retired};
    let db = setup();
    for (version, cidr) in [("v1", "10.0.0.0/8"), ("v2", "11.0.0.0/8")] {
        publish_as(&db, "egress", version, &document(cidr)).unwrap();
    }
    let first = sync_as(&db, None, 1, Vec::new());
    assert_eq!(versions(&first.changes), [("v1", Active)]);
    assert_eq!((first.cursor.watermark, first.has_more), (2, true));
    publish_as(&db, "egress", "v3", &document("12.0.0.0/8")).unwrap();
    retire_as(&db, "v1");

    let required = vec![reference("v1"), reference("v3")];
    let second = sync_as(&db, Some(first.cursor), 1, required);
    assert_eq!(versions(&second.changes), [("v2", Active)]);
    assert!(!second.reset && !second.has_more);
    assert_eq!(second.cursor.mode, NetworkPolicySyncMode::Changes);
    assert_eq!(second.cursor.after, 2);
    let now: Vec<_> = (second.required.iter())
        .map(|r| r.metadata.clone())
        .collect();
    assert_eq!(versions(&now), [("v1", Retired), ("v3", Active)]);

    let rest = sync_as(&db, Some(second.cursor), 10, Vec::new());
    assert_eq!(versions(&rest.changes), [("v3", Active), ("v1", Retired)]);
    assert!(!rest.reset);
}

#[test]
fn a_cursor_that_the_log_cannot_follow_starts_a_new_baseline() {
    let db = setup();
    for i in 0..4 {
        let doc = document(&format!("10.{i}.0.0/16"));
        publish_as(&db, "egress", &format!("v{i}"), &doc).unwrap();
    }
    let good = sync_as(&db, None, 10, Vec::new()).cursor;
    assert!(!sync_as(&db, Some(good.clone()), 2, Vec::new()).reset);
    // The log forgets its oldest changes.
    db.call_blocking(Access::Write, &|tx| {
        let (_, mut row) = catalog_for_write(tx, TENANT)?;
        row.set("floor", 3)?;
        tx.update(&row)
    })
    .unwrap();
    let with = |change: fn(&mut NetworkPolicyCursor)| {
        let mut cursor = good.clone();
        change(&mut cursor);
        cursor
    };
    for (what, cursor) in [
        (
            "of another tenant",
            with(|c| c.tenant_id = "tenant02".to_owned()),
        ),
        (
            "of another epoch",
            with(|c| c.epoch = agentrun_identity::Uuid::default()),
        ),
        ("of the future", with(|c| c.after = 99)),
        ("of a past that is gone", with(|c| c.after = 1)),
    ] {
        let answer = sync_as(&db, Some(cursor), 2, Vec::new());
        assert!(answer.reset, "{what}");
        assert_eq!(answer.changes.len(), 2, "{what}");
        assert!(answer.has_more, "{what}");
        assert_eq!(answer.cursor.tenant_id, TENANT, "{what}");
        assert_eq!(answer.cursor.epoch, good.epoch, "{what}");
        assert_eq!(
            answer.cursor.mode,
            NetworkPolicySyncMode::Baseline,
            "{what}"
        );
    }
}
