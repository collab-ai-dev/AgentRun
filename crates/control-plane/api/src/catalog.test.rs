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

fn checkpoint(n: u8) -> String {
    format!("art1-tenant01-0190f000aaaa7bbb8ccc0000000000{n:02x}")
}

/// A stored version of `tenant01/base`, holding the startup checkpoint `startup`.
fn stored(version: u8, startup: &str) -> serde_json::Value {
    use agentrun_internal_api::models as internal;
    let record = StoreTemplateRecord {
        owner: "tenant01".to_owned(),
        name: "base".to_owned(),
        version: u64::from(version),
        artifact_id: checkpoint(0xa0 + version),
        manifest_digest: format!("sha256:{}", "b".repeat(64)),
        origin: "s3-main".to_owned(),
        virtual_size: 1 << 30,
        startups: vec![internal::TemplateStartup {
            artifact_id: startup.to_owned(),
            vcpus: 2,
            mem_mib: 1_024,
            network: internal::GuestNetworkShape {
                egress_mode: internal::EgressMode::Native,
                adapter_profile_version: 1,
            },
            class: internal::NodeClass {
                restore_format: internal::RestoreFormat {
                    family: "fc".to_owned(),
                    revision: 1,
                    virt: None,
                },
                cpu_template: "t1".to_owned(),
            },
            built_at: 10,
            producer: internal::TemplateStartupProducer::Start,
            ..internal::TemplateStartup::default()
        }],
        ..StoreTemplateRecord::default()
    };
    serde_json::to_value(record).unwrap()
}

#[tokio::test]
async fn a_template_this_replica_wrote_is_read_again_at_once() {
    let (catalog, scripted, _clock) = catalog();
    let tenant = TenantId::parse("tenant01").unwrap();
    let latest = "/internal/v1/templates/tenant01/base?reader=tenant01";
    let other = "/internal/v1/templates/tenant01/other?reader=tenant01";
    scripted.answer(STORE, "GET", latest, 200, stored(1, &checkpoint(1)));
    scripted.answer(STORE, "GET", other, 200, stored(1, &checkpoint(9)));
    let pin = RegisteredPin::parse("tenant01/base").unwrap();
    let unwritten = RegisteredPin::parse("tenant01/other").unwrap();
    assert_eq!(catalog.template(tenant, &pin).await.unwrap().version, 1);
    catalog.template(tenant, &unwritten).await.unwrap();
    // The replica registers the next version: its next create resolves the name to it.
    scripted.answer(STORE, "GET", latest, 200, stored(2, &checkpoint(2)));
    assert_eq!(catalog.template(tenant, &pin).await.unwrap().version, 1);
    catalog.forget_template(pin.name());
    assert_eq!(catalog.template(tenant, &pin).await.unwrap().version, 2);
    assert_eq!(scripted.count(STORE, "GET", latest), 2);
    // Another name's kept read stands.
    catalog.template(tenant, &unwritten).await.unwrap();
    assert_eq!(scripted.count(STORE, "GET", other), 1);
}

#[tokio::test]
async fn a_version_whose_startup_checkpoint_this_replica_deleted_is_read_again() {
    let (catalog, scripted, _clock) = catalog();
    let tenant = TenantId::parse("tenant01").unwrap();
    let pinned = "/internal/v1/templates/tenant01/base?reader=tenant01&version=1";
    scripted.answer(STORE, "GET", pinned, 200, stored(1, &checkpoint(1)));
    let pin = RegisteredPin::parse("tenant01/base@1").unwrap();
    // Each read is counted where it was answered; other tests of the process read too.
    let reads = |source| REPLICA_METRICS.template_reads_total.get(source);
    let store = reads(TemplateReadSource::Store);
    catalog.template(tenant, &pin).await.unwrap();
    assert!(reads(TemplateReadSource::Store) > store);
    catalog.forget_startup(&checkpoint(7));
    let kept = reads(TemplateReadSource::Catalog);
    catalog.template(tenant, &pin).await.unwrap();
    assert!(reads(TemplateReadSource::Catalog) > kept);
    assert_eq!(scripted.count(STORE, "GET", pinned), 1, "another's stands");
    catalog.forget_startup(&checkpoint(1));
    catalog.template(tenant, &pin).await.unwrap();
    assert_eq!(scripted.count(STORE, "GET", pinned), 2);
}
