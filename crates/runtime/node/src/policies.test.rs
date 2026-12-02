#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{TenantId, Uuid};
use agentrun_internal_api::models as internal;
use serde_json::json;

use super::*;

fn tenant() -> TenantId {
    TenantId::parse("t0a1b2c3").unwrap()
}

fn document(cidr: &str) -> internal::NetworkPolicyDocument {
    serde_json::from_value(json!({
        "allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": [cidr]}]},
        "deny": []
    }))
    .unwrap()
}

fn digest(document: &internal::NetworkPolicyDocument) -> String {
    let bytes = serde_json::to_vec(document).unwrap();
    CanonicalPolicy::from_json(&bytes)
        .unwrap()
        .digest()
        .to_string()
}

fn reference(policy: &str, version: &str) -> internal::NetworkPolicyReference {
    internal::NetworkPolicyReference {
        policy_id: policy.into(),
        version: version.into(),
    }
}

fn metadata(
    policy: &str,
    version: &str,
    digest: &str,
    state: internal::NetworkPolicyVersionState,
    revision: u64,
) -> internal::NetworkPolicyMetadata {
    internal::NetworkPolicyMetadata {
        tenant_id: tenant().to_string(),
        reference: reference(policy, version),
        content_digest: digest.into(),
        state,
        revision,
        catalog_epoch: Uuid::default(),
    }
}

fn cursor(mode: internal::NetworkPolicySyncMode, after: u64) -> internal::NetworkPolicyCursor {
    internal::NetworkPolicyCursor {
        tenant_id: tenant().to_string(),
        epoch: Uuid::default(),
        mode,
        after,
        watermark: after,
    }
}

fn answer(
    changes: Vec<internal::NetworkPolicyMetadata>,
    required: Vec<internal::NetworkPolicyRecord>,
    reset: bool,
    has_more: bool,
) -> internal::NodeNetworkPolicySyncResponse {
    internal::NodeNetworkPolicySyncResponse {
        catalog: internal::NetworkPolicySyncResponse {
            cursor: cursor(internal::NetworkPolicySyncMode::Changes, 2),
            has_more,
            reset,
            changes,
            required,
        },
        mandatory_epoch: 3,
        revoked: false,
        ceiling: None,
    }
}

#[test]
fn a_sync_names_versions_and_a_required_document_becomes_content() {
    let catalog = PolicyCatalog::in_memory();
    let egress = document("10.0.0.0/8");
    let egress_digest = digest(&egress);
    let other = document("192.168.0.0/16");
    let other_digest = digest(&other);
    let request = catalog.sync_request(&tenant(), &[reference("egress", "v1")]);
    assert!(request.cursor.is_none(), "a first sync starts a baseline");
    assert_eq!(request.limit, SYNC_LIMIT);
    let applied = catalog
        .apply_sync(
            &tenant(),
            &answer(
                vec![metadata(
                    "other",
                    "v1",
                    &other_digest,
                    internal::NetworkPolicyVersionState::Active,
                    1,
                )],
                vec![internal::NetworkPolicyRecord {
                    metadata: metadata(
                        "egress",
                        "v1",
                        &egress_digest,
                        internal::NetworkPolicyVersionState::Active,
                        2,
                    ),
                    document: egress.clone(),
                }],
                true,
                false,
            ),
        )
        .unwrap();
    assert!(applied.reset && !applied.has_more);
    let scope = catalog.scope(&tenant()).unwrap();
    assert_eq!(scope.versions, 2);
    assert_eq!(scope.mandatory_epoch, 3);
    assert!(scope.synchronized);
    assert!(
        catalog
            .pinned(&tenant(), &reference("egress", "v1"))
            .is_some()
    );
    assert!(
        catalog
            .pinned(&tenant(), &reference("other", "v1"))
            .is_none(),
        "a version known without its content is not prepared"
    );
    assert_eq!(
        catalog.missing_contents(&tenant(), 16),
        vec![other_digest.clone()]
    );
    catalog.insert_document(&other_digest, &other).unwrap();
    assert!(catalog.missing_contents(&tenant(), 16).is_empty());
    assert_eq!(
        catalog
            .resolve(
                &tenant(),
                &[reference("egress", "v1"), reference("other", "v1")]
            )
            .unwrap()
            .len(),
        2
    );
    let next = catalog.sync_request(&tenant(), &[]);
    assert_eq!(
        next.cursor.unwrap().mode,
        internal::NetworkPolicySyncMode::Changes,
        "the next sync continues from the cursor"
    );
    // A document sent under another digest is refused.
    assert!(catalog.insert_document(&other_digest, &egress).is_err());
}

#[test]
fn a_revoked_version_or_tenant_binds_nothing_and_the_epoch_never_moves_back() {
    let catalog = PolicyCatalog::in_memory();
    let egress = document("10.0.0.0/8");
    let egress_digest = digest(&egress);
    let mut first = answer(
        Vec::new(),
        vec![internal::NetworkPolicyRecord {
            metadata: metadata(
                "egress",
                "v1",
                &egress_digest,
                internal::NetworkPolicyVersionState::Active,
                1,
            ),
            document: egress.clone(),
        }],
        true,
        false,
    );
    first.mandatory_epoch = 7;
    catalog.apply_sync(&tenant(), &first).unwrap();
    let mut revoked = answer(
        vec![metadata(
            "egress",
            "v1",
            &egress_digest,
            internal::NetworkPolicyVersionState::Revoked,
            4,
        )],
        Vec::new(),
        false,
        false,
    );
    revoked.mandatory_epoch = 2;
    catalog.apply_sync(&tenant(), &revoked).unwrap();
    assert_eq!(catalog.scope(&tenant()).unwrap().mandatory_epoch, 7);
    assert!(
        catalog
            .pinned(&tenant(), &reference("egress", "v1"))
            .is_none()
    );
    // An older revision of a version held changes nothing.
    catalog
        .apply_sync(
            &tenant(),
            &answer(
                vec![metadata(
                    "egress",
                    "v1",
                    &egress_digest,
                    internal::NetworkPolicyVersionState::Active,
                    3,
                )],
                Vec::new(),
                false,
                false,
            ),
        )
        .unwrap();
    assert!(
        !catalog
            .version(&tenant(), "egress", "v1")
            .unwrap()
            .keeps_bindings()
    );
    let mut whole = answer(Vec::new(), Vec::new(), false, false);
    whole.revoked = true;
    catalog.apply_sync(&tenant(), &whole).unwrap();
    assert!(catalog.resolve(&tenant(), &[]).is_err());
}

#[test]
fn an_answer_of_another_tenant_is_refused() {
    let catalog = PolicyCatalog::in_memory();
    let mut wrong = answer(Vec::new(), Vec::new(), true, false);
    wrong.catalog.cursor.tenant_id = "t9z9z9z9".into();
    assert!(catalog.apply_sync(&tenant(), &wrong).is_err());
    assert!(catalog.scope(&tenant()).is_none());
}

#[test]
fn a_newer_hint_replaces_an_older_and_a_failed_one_is_queued_again() {
    let catalog = PolicyCatalog::in_memory();
    catalog.hint(tenant(), vec![reference("a", "v1")]).unwrap();
    catalog.hint(tenant(), vec![reference("a", "v2")]).unwrap();
    assert_eq!(catalog.queued_hints(), 1);
    let mut taken = catalog.take_hints(HINTS_PER_PASS);
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].required, vec![reference("a", "v2")]);
    let failed = taken.remove(0);
    catalog.requeue(failed.clone());
    assert_eq!(catalog.queued_hints(), 1, "a failed hint waits again");
    let again = catalog.take_hints(HINTS_PER_PASS).remove(0);
    catalog.hint(tenant(), vec![reference("a", "v3")]).unwrap();
    catalog.requeue(again);
    let newest = catalog.take_hints(HINTS_PER_PASS);
    assert_eq!(
        newest[0].required,
        vec![reference("a", "v3")],
        "a newer hint wins over a failed older one"
    );
}

#[test]
fn the_hint_queue_refuses_a_new_tenant_past_its_bound() {
    let catalog = PolicyCatalog::in_memory();
    for value in 0..MAX_QUEUED_TENANTS {
        let tenant = TenantId::from_value(u64::try_from(value).unwrap() + 1).unwrap();
        catalog.hint(tenant, Vec::new()).unwrap();
    }
    let first = TenantId::from_value(1).unwrap();
    assert!(catalog.hint(first, vec![reference("a", "v1")]).is_ok());
    let past = TenantId::from_value(1_000_000).unwrap();
    assert_eq!(catalog.hint(past, Vec::new()), Err(HintQueueFull));
}

#[test]
fn the_sync_gate_lets_one_sync_per_tenant_and_a_bounded_number_at_once() {
    let catalog = PolicyCatalog::in_memory();
    let place = catalog.begin_sync(tenant()).unwrap();
    assert!(catalog.begin_sync(tenant()).is_none());
    drop(place);
    let places: Vec<SyncPlace> = (1..=MAX_SYNCS)
        .map(|value| {
            catalog
                .begin_sync(TenantId::from_value(u64::try_from(value).unwrap()).unwrap())
                .unwrap()
        })
        .collect();
    assert!(catalog.begin_sync(tenant()).is_none());
    drop(places);
    assert!(catalog.begin_sync(tenant()).is_some());
}

fn all_tenants() -> Vec<TenantId> {
    let mut tenants: Vec<TenantId> = (1..=6u64)
        .map(|value| TenantId::from_value(value).unwrap())
        .collect();
    tenants.sort();
    tenants
}

#[test]
fn the_visits_go_round_the_tenants() {
    let catalog = PolicyCatalog::in_memory();
    assert!(catalog.next_visits(TENANTS_PER_PASS).is_empty());
    for value in 1..=6u64 {
        let tenant = TenantId::from_value(value).unwrap();
        let mut sync = answer(Vec::new(), Vec::new(), true, false);
        sync.catalog.cursor.tenant_id = tenant.to_string();
        catalog.apply_sync(&tenant, &sync).unwrap();
    }
    let first = catalog.next_visits(TENANTS_PER_PASS);
    let second = catalog.next_visits(TENANTS_PER_PASS);
    assert_eq!(first.len(), 4);
    assert_eq!(second.len(), 4);
    assert_eq!(
        second[0],
        all_tenants()[4],
        "the next pass starts where the last ended"
    );
    let all: std::collections::BTreeSet<TenantId> =
        first.iter().chain(second.iter()).copied().collect();
    assert_eq!(all.len(), 6, "two passes visit every tenant");
}

#[test]
fn what_the_catalog_keeps_is_loaded_back_and_a_damaged_content_is_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, skipped) = PolicyCatalog::open(dir.path()).unwrap();
    assert_eq!(skipped, 0);
    let egress = document("10.0.0.0/8");
    let egress_digest = digest(&egress);
    catalog
        .apply_sync(
            &tenant(),
            &answer(
                Vec::new(),
                vec![internal::NetworkPolicyRecord {
                    metadata: metadata(
                        "egress",
                        "v1",
                        &egress_digest,
                        internal::NetworkPolicyVersionState::Active,
                        1,
                    ),
                    document: egress,
                }],
                true,
                false,
            ),
        )
        .unwrap();
    assert!(!catalog.is_persisted());
    assert_eq!(catalog.persist(PERSIST_PER_PASS), 2);
    assert!(catalog.is_persisted());
    std::fs::write(dir.path().join("contents").join("00"), b"junk").unwrap();
    let (again, skipped) = PolicyCatalog::open(dir.path()).unwrap();
    assert_eq!(skipped, 1);
    assert!(
        again
            .pinned(&tenant(), &reference("egress", "v1"))
            .is_some()
    );
    assert_eq!(again.content_count(), 1);
}
