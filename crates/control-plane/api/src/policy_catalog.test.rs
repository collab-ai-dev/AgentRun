use std::sync::Arc;

use agentrun_error::OperationKind;
use agentrun_identity::Uuid;
use serde_json::{Value, json};

use super::*;
use crate::clock::ManualClock;
use crate::testkit::Scripted;

const STORE: &str = "http://store";
const SYNC: &str = "/internal/v1/network-policy-catalog:sync";

struct Rig {
    catalog: Arc<PolicyCatalog>,
    scripted: Arc<Scripted>,
    clock: ManualClock,
}

fn rig() -> Rig {
    let scripted = Arc::new(Scripted::default());
    let clock = ManualClock::new(0);
    let store = StoreClient::new(scripted.clone(), STORE, Arc::from("store-token-0123456789"));
    Rig {
        catalog: Arc::new(PolicyCatalog::new(Arc::new(store), Arc::new(clock.clone()))),
        scripted,
        clock,
    }
}

fn tenant() -> TenantId {
    TenantId::parse("tenant01").unwrap()
}

fn epoch(n: u128) -> Uuid {
    Uuid::from_bytes(u128::to_be_bytes(n))
}

fn named(name: &str) -> NetworkPolicyReference {
    let (policy, version) = name.split_once('@').unwrap();
    NetworkPolicyReference {
        policy_id: policy.to_owned(),
        version: version.to_owned(),
    }
}

/// The metadata of `name`, last changed by change `revision` of the feed `feed`.
fn metadata(name: &str, revision: u64, state: &str, feed: u128) -> Value {
    json!({
        "tenant_id": "tenant01",
        "reference": named(name),
        "content_digest": format!("sha256:{}", "b".repeat(64)),
        "state": state,
        "revision": revision,
        "catalog_epoch": epoch(feed),
    })
}

fn record(metadata: &Value) -> Value {
    json!({"metadata": metadata, "document": {"allow": {"mode": "unrestricted"}, "deny": []}})
}

fn answer(
    cursor: (u128, &str, u64, u64),
    reset: bool,
    changes: &[Value],
    required: &[Value],
) -> Value {
    let (feed, mode, after, watermark) = cursor;
    json!({
        "cursor": {"tenant_id": "tenant01", "epoch": epoch(feed), "mode": mode, "after": after, "watermark": watermark},
        "has_more": false,
        "reset": reset,
        "changes": changes,
        "required": required.iter().map(record).collect::<Vec<_>>(),
    })
}

impl Rig {
    fn once(&self, body: Value) {
        self.scripted.answer_once(STORE, "POST", SYNC, 200, body);
    }

    fn calls(&self) -> usize {
        self.scripted.count(STORE, "POST", SYNC)
    }

    async fn pins(&self, names: &[&str]) -> Result<Vec<NetworkPolicyPin>> {
        let names: Vec<_> = names.iter().map(|name| named(name)).collect();
        self.catalog.pins(tenant(), &names).await
    }

    async fn code(&self, name: &str) -> PublicCode {
        self.pins(&[name])
            .await
            .unwrap_err()
            .public_code(OperationKind::Create)
    }

    /// A rig that knows `web@1` and `web@2`, active, up to change 5.
    async fn started() -> Self {
        let rig = rig();
        rig.clock.advance_ms(1_000);
        rig.once(answer(
            (1, "baseline", 3, 5),
            true,
            &[metadata("old@1", 1, "active", 1)],
            &[
                metadata("web@1", 4, "active", 1),
                metadata("web@2", 5, "active", 1),
            ],
        ));
        rig.pins(&["web@2", "web@1"]).await.unwrap();
        rig
    }
}

#[tokio::test]
async fn every_missing_reference_is_one_call_and_a_known_one_is_none() {
    let rig = Rig::started().await;
    assert_eq!(rig.calls(), 1);
    let asked = rig.scripted.last_body(STORE, "POST", SYNC).unwrap();
    assert_eq!(asked["required"].as_array().unwrap().len(), 2);
    assert!(asked["cursor"].is_null());
    // The pins are in the order they were named, one named twice included.
    let pins = rig.pins(&["web@1", "web@2", "web@1"]).await.unwrap();
    assert_eq!(
        pins.iter()
            .map(|pin| pin.reference.version.as_str())
            .collect::<Vec<_>>(),
        ["1", "2", "1"]
    );
    assert_eq!(rig.calls(), 1);
    // The baseline's other versions are nobody's here: the next call asks for the changes since.
    rig.once(answer(
        (1, "changes", 5, 5),
        false,
        &[],
        &[metadata("new@1", 5, "active", 1)],
    ));
    rig.pins(&["new@1", "web@1"]).await.unwrap();
    let asked = rig.scripted.last_body(STORE, "POST", SYNC).unwrap();
    assert_eq!(asked["cursor"]["mode"], "changes");
    assert_eq!(asked["cursor"]["after"], 5);
    assert_eq!(asked["required"], json!([named("new@1")]));
}

#[tokio::test]
async fn the_task_keeps_a_scope_in_use_fresh_and_leaves_an_idle_one() {
    let rig = Rig::started().await;
    rig.catalog.round().await;
    assert_eq!(rig.calls(), 1, "it was synced a moment ago");
    rig.clock.advance_ms(3_000);
    rig.once(answer(
        (1, "changes", 7, 7),
        false,
        &[metadata("web@1", 7, "retired", 1)],
        &[],
    ));
    rig.catalog.round().await;
    assert_eq!(rig.calls(), 2);
    assert_eq!(rig.code("web@1").await, PublicCode::LifecycleConflict);
    rig.pins(&["web@2"]).await.unwrap();
    assert_eq!(rig.calls(), 2);

    // Nobody named a policy of the tenant for a minute: no call until somebody does.
    rig.clock.advance_ms(60_000);
    rig.catalog.round().await;
    assert_eq!(rig.calls(), 2);
    rig.once(answer(
        (1, "changes", 8, 8),
        false,
        &[metadata("web@2", 8, "revoked", 1)],
        &[],
    ));
    assert_eq!(rig.code("web@2").await, PublicCode::LifecycleConflict);
    assert_eq!(rig.calls(), 3);
}

#[tokio::test(start_paused = true)]
async fn while_the_store_is_away_what_is_known_goes_on() {
    let rig = Rig::started().await;
    rig.clock.advance_ms(3_000);
    rig.once(answer(
        (1, "changes", 7, 7),
        false,
        &[metadata("web@1", 7, "retired", 1)],
        &[],
    ));
    rig.catalog.round().await;
    rig.scripted.delay(Duration::from_secs(20));
    rig.clock.advance_ms(600_000);
    let before = rig.calls();
    let began = tokio::time::Instant::now();
    rig.pins(&["web@2"]).await.unwrap();
    assert_eq!(
        began.elapsed(),
        CHANGES_WAIT,
        "one create looks for the store"
    );
    for _ in 0..100 {
        rig.pins(&["web@2"]).await.unwrap();
        assert_eq!(rig.code("web@1").await, PublicCode::LifecycleConflict);
    }
    assert_eq!(began.elapsed(), CHANGES_WAIT, "and the others do not");
    assert_eq!(rig.calls(), before + 1);
    let unknown = rig.pins(&["other@1"]).await.unwrap_err();
    assert!(unknown.public_answer(OperationKind::Create).retryable);
}

#[tokio::test]
async fn a_reference_the_store_does_not_name_is_revoked_or_none() {
    let rig = Rig::started().await;
    let path = |policy: &str| {
        format!("/internal/v1/tenants/tenant01/network-policies/{policy}/versions/1")
    };
    rig.scripted.answer(
        STORE,
        "POST",
        SYNC,
        200,
        answer((1, "changes", 5, 5), false, &[], &[]),
    );
    rig.scripted.answer(
        STORE,
        "GET",
        &path("gone"),
        200,
        record(&metadata("gone@1", 3, "revoked", 1)),
    );
    rig.scripted
        .refuse(STORE, "GET", &path("none"), 404, "not_found", false);
    assert_eq!(rig.code("gone@1").await, PublicCode::LifecycleConflict);
    assert_eq!(rig.code("none@1").await, PublicCode::NotFound);
}

#[tokio::test]
async fn a_feed_that_began_again_replaces_what_was_known() {
    let rig = Rig::started().await;
    rig.clock.advance_ms(3_000);
    rig.once(answer(
        (2, "baseline", 0, 1),
        true,
        &[metadata("web@1", 1, "retired", 2)],
        &[],
    ));
    rig.catalog.round().await;
    // Nothing of the old numbering is used: the version is asked for again.
    rig.once(answer(
        (2, "changes", 1, 1),
        false,
        &[],
        &[metadata("web@2", 1, "active", 2)],
    ));
    rig.pins(&["web@2"]).await.unwrap();
    assert_eq!(rig.calls(), 3);
}

#[tokio::test]
async fn a_version_ended_here_is_refused_at_once() {
    let rig = Rig::started().await;
    let ended = serde_json::from_value(metadata("web@1", 6, "retired", 1)).unwrap();
    rig.catalog.wrote(&ended);
    assert_eq!(rig.code("web@1").await, PublicCode::LifecycleConflict);
    // An answer from before the write does not take it back.
    let older = serde_json::from_value(metadata("web@1", 4, "active", 1)).unwrap();
    rig.catalog.wrote(&older);
    assert_eq!(rig.code("web@1").await, PublicCode::LifecycleConflict);
    assert_eq!(rig.calls(), 1);
}

#[test]
fn a_version_read_before_a_later_change_was_skipped_is_checked_again() {
    let parsed = |body: Value| serde_json::from_value::<NetworkPolicySyncResponse>(body).unwrap();
    let mut scope = Versions::default();
    scope.apply(&parsed(answer((1, "baseline", 0, 10), true, &[], &[])));
    // The changes up to 15 retire web@1, which the scope does not hold yet.
    scope.apply(&parsed(answer(
        (1, "changes", 15, 15),
        false,
        &[metadata("web@1", 14, "retired", 1)],
        &[],
    )));
    // The answer that brings web@1 left the store at 12.
    scope.apply(&parsed(answer(
        (1, "changes", 12, 12),
        false,
        &[],
        &[metadata("web@1", 5, "active", 1)],
    )));
    assert_eq!(
        scope.cursor(tenant()).unwrap().after,
        12,
        "the changes since are read again"
    );
}

#[tokio::test]
async fn the_scope_used_longest_ago_goes_first() {
    let rig = rig();
    for n in 0..SCOPES_MAX {
        rig.clock.advance_ms(1);
        rig.catalog
            .scope(TenantId::parse(&format!("t{n:07}")).unwrap());
    }
    let first = TenantId::parse("t0000000").unwrap();
    rig.clock.advance_ms(1);
    rig.catalog.scope(first);
    rig.catalog.scope(tenant());
    assert_eq!(rig.catalog.scopes(), SCOPES_MAX);
    let scopes = rig.catalog.scopes.lock();
    assert!(scopes.contains_key(&first) && scopes.contains_key(&tenant()));
    assert!(!scopes.contains_key(&TenantId::parse("t0000001").unwrap()));
}

/// Policies of `revision` that name `ceiling` for the tenant.
fn policies(revision: u64, ceiling: Option<&str>) -> Arc<PolicyView> {
    let mut policy = crate::testkit::policy("tenant01", 1, false);
    policy.network_ceiling = ceiling.map(named);
    let holder = PolicyHolder::new();
    holder.install(crate::testkit::snapshot(revision, vec![policy]));
    holder.view().unwrap()
}

/// What the store says of `top@1`, first asked for.
fn first(state: &str) -> Value {
    let top = metadata("top@1", 2, state, 1);
    answer((1, "baseline", 0, 5), true, &[], &[top])
}

#[tokio::test(start_paused = true)]
async fn a_ceiling_is_known_before_its_first_start_and_while_the_store_is_away() {
    let rig = rig();
    rig.clock.advance_ms(1_000);
    let view = policies(1, Some("top@1"));
    rig.once(first("active"));
    rig.catalog.read_ceilings(&view).await;
    rig.catalog.read_ceilings(&view).await;
    assert_eq!(rig.calls(), 1);
    assert_eq!(rig.catalog.scopes(), 0, "nobody has used it");
    let (kept, _) = rig.catalog.ceilings();
    assert_eq!(kept.len(), 1);

    // Its first start, an hour later: the store does not answer.
    rig.clock.advance_ms(3_600_000);
    let pin = rig.pins(&["top@1"]).await.unwrap().remove(0);
    assert_eq!(pin.content_digest, kept[0].content_digest);
    // It was asked for by its name: no number says which changes the replica has seen.
    let asked = rig.scripted.last_body(STORE, "POST", SYNC).unwrap();
    assert_eq!(asked["required"], json!([named("top@1")]));

    // And a replica that started from what this one kept.
    let other = self::rig();
    other.catalog.restore(&view, &kept);
    other.pins(&["top@1"]).await.unwrap();
}

#[tokio::test]
async fn an_ended_ceiling_is_refused_at_its_first_start_after_the_change() {
    let rig = rig();
    rig.clock.advance_ms(1_000);
    let view = policies(1, Some("top@1"));
    rig.once(first("active"));
    rig.catalog.read_ceilings(&view).await;
    rig.clock.advance_ms(60_000);
    let ended = metadata("top@1", 6, "retired", 1);
    rig.once(answer((1, "baseline", 0, 6), true, &[], &[ended]));
    assert_eq!(rig.code("top@1").await, PublicCode::LifecycleConflict);
    // What the store last said is what is kept.
    let (kept, _) = rig.catalog.ceilings();
    assert_eq!(kept[0].state, NetworkPolicyVersionState::Retired);
}

#[tokio::test]
async fn only_the_ceilings_the_policies_name_now_are_kept() {
    let rig = rig();
    rig.clock.advance_ms(1_000);
    rig.once(first("active"));
    rig.catalog.read_ceilings(&policies(1, Some("top@1"))).await;
    let (_, before) = rig.catalog.ceilings();
    // One the store does not name is asked for again after a while and not each round.
    rig.once(answer((1, "changes", 5, 5), false, &[], &[]));
    let next = policies(2, Some("top@2"));
    rig.catalog.read_ceilings(&next).await;
    rig.catalog.read_ceilings(&next).await;
    assert_eq!(rig.calls(), 2);
    let (kept, after) = rig.catalog.ceilings();
    assert!(kept.is_empty() && after > before);
    rig.clock.advance_ms(30_000);
    rig.catalog.read_ceilings(&next).await;
    assert_eq!(rig.calls(), 3);
    rig.catalog.read_ceilings(&policies(3, None)).await;
    assert_eq!(rig.calls(), 3);
}
