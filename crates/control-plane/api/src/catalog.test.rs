use std::sync::Arc;

use agentrun_domain::RegisteredPin;
use agentrun_error::{OperationKind, PublicCode};
use agentrun_identity::TenantId;
use serde_json::json;

use super::*;
use crate::clock::ManualClock;
use crate::store::StoreClient;
use crate::testkit::{Scripted, error_body};

const STORE: &str = "http://store";

fn catalog() -> (Catalog, Arc<Scripted>, ManualClock) {
    let scripted = Arc::new(Scripted::default());
    let clock = ManualClock::new(0);
    let store = Arc::new(StoreClient::new(
        scripted.clone(),
        STORE,
        Arc::from("store-token-0123456789"),
    ));
    (
        Catalog::new(store, Arc::new(clock.clone())),
        scripted,
        clock,
    )
}

#[tokio::test]
async fn a_policy_version_is_kept_for_five_seconds() {
    let (catalog, scripted, clock) = catalog();
    let path = "/internal/v1/tenants/tenant01/network-policies/web/versions/v1";
    let record = json!({
        "metadata": {
            "tenant_id": "tenant01",
            "reference": {"policy_id": "web", "version": "v1"},
            "content_digest": format!("sha256:{}", "b".repeat(64)),
            "state": "active",
            "revision": 1,
            "catalog_epoch": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        },
        "document": {"allow": {"mode": "unrestricted"}, "deny": []},
    });
    scripted.answer(STORE, "GET", path, 200, record);
    let tenant = TenantId::parse("tenant01").unwrap();
    let first = catalog.policy_version(tenant, "web", "v1").await.unwrap();
    assert_eq!(
        first.state,
        agentrun_internal_api::models::NetworkPolicyVersionState::Active
    );
    catalog.policy_version(tenant, "web", "v1").await.unwrap();
    assert_eq!(scripted.count(STORE, "GET", path), 1);
    clock.advance_ms(5_000);
    catalog.policy_version(tenant, "web", "v1").await.unwrap();
    assert_eq!(scripted.count(STORE, "GET", path), 2);
}

#[tokio::test]
async fn an_unreadable_template_is_not_found() {
    let (catalog, scripted, _clock) = catalog();
    let path = "/internal/v1/templates/tenant02/base?reader=tenant01&version=3";
    scripted.answer(STORE, "GET", path, 404, error_body("not_found"));
    let pin = RegisteredPin::parse("tenant02/base@3").unwrap();
    let refused = catalog
        .template(TenantId::parse("tenant01").unwrap(), &pin)
        .await
        .unwrap_err();
    assert_eq!(
        refused.public_code(OperationKind::Other),
        PublicCode::NotFound
    );
}

#[tokio::test]
async fn a_store_that_does_not_answer_is_a_retryable_failure() {
    let (catalog, _scripted, _clock) = catalog();
    let refused = catalog
        .policy_version(TenantId::parse("tenant01").unwrap(), "web", "v1")
        .await
        .unwrap_err();
    assert!(refused.public_answer(OperationKind::Other).retryable);
}
