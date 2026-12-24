//! A tenant's policy across the API servers that push it: an older file never takes a later
//! decision back, and a push that says nothing new writes nothing.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_store::error::Refusal;
use agentrun_cp_store::logic::tenants;
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::TenantPolicy;
use serde_json::{Value, json};
use support::*;

const POLICIES: &str = "/internal/v1/tenants/policies";

fn at_epoch(tenant: &str, epoch: u64, revoked: bool) -> Value {
    let mut policy = tenant_policy(tenant, "grants");
    policy["auth_epoch"] = json!(epoch);
    policy["revoked"] = json!(revoked);
    policy
}

/// The snapshot's revision and the stored policy of its one tenant.
async fn stored(h: &Harness) -> (u64, Value) {
    let snapshot = h
        .get("/internal/v1/tenants/policies/snapshot", API)
        .await
        .expect(200)
        .clone();
    (
        snapshot["revision"].as_u64().unwrap(),
        snapshot["policies"][0].clone(),
    )
}

#[tokio::test]
async fn an_epoch_never_goes_back_and_takes_no_revocation_with_it() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    h.post(POLICIES, API, at_epoch(&t, 2, true))
        .await
        .expect(200);
    let before = stored(&h).await;
    // A server that missed the rollout starts with its older file.
    h.post(POLICIES, API, at_epoch(&t, 1, false))
        .await
        .refused(409, "auth_epoch_conflict");
    // The same epoch does not carry the opposite decision either.
    h.post(POLICIES, API, at_epoch(&t, 2, false))
        .await
        .refused(409, "auth_epoch_conflict");
    assert_eq!(stored(&h).await, before);
    h.post(POLICIES, API, at_epoch(&t, 3, false))
        .await
        .expect(200);
    let (revision, policy) = stored(&h).await;
    assert!(revision > before.0);
    assert_eq!(policy["auth_epoch"], 3);
    assert_eq!(policy["revoked"], false);
}

#[tokio::test]
async fn servers_that_push_one_file_in_turn_move_no_revision() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    h.post(POLICIES, API, at_epoch(&t, 1, false))
        .await
        .expect(200);
    let before = stored(&h).await;
    for later in 1..=10 {
        h.clock.set(START_MS + later);
        let answer = h.post(POLICIES, API, at_epoch(&t, 1, false)).await;
        assert_eq!(answer.expect(200)["updated_at"], START_MS);
    }
    assert_eq!(stored(&h).await, before);
}

#[tokio::test]
async fn racing_epochs_end_at_the_highest() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let policies: Vec<TenantPolicy> = (1..=16)
        .map(|epoch| boundary::from_value(at_epoch(&t, epoch, epoch % 2 == 0)).unwrap())
        .collect();
    for result in h.race(policies.len(), |i, tx| {
        tenants::put_policy(tx, &policies[i])
    }) {
        if let Err(e) = result {
            assert_eq!(e.refusal(), Some(Refusal::AuthEpochConflict), "{e:?}");
        }
    }
    let (_, policy) = stored(&h).await;
    assert_eq!(policy["auth_epoch"], 16);
    assert_eq!(policy["revoked"], true);
}

#[tokio::test]
async fn a_ceiling_names_an_active_version() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let version =
        |v: &str| format!("/internal/v1/tenants/{t}/network-policies/egress/versions/{v}");
    let capped = |epoch: u64, v: &str| {
        let mut policy = at_epoch(&t, epoch, false);
        policy["network_ceiling"] = json!({"policy_id": "egress", "version": v});
        policy
    };
    let refused = h.post(POLICIES, API, capped(1, "1")).await;
    refused.refused(400, "invalid_request");
    assert!(
        refused.body["message"]
            .as_str()
            .unwrap()
            .contains("egress@1"),
        "{:#}",
        refused.body
    );
    h.put(&version("1"), API, policy_document("10.0.0.0/8"))
        .await
        .expect(200);
    h.post(POLICIES, API, capped(1, "1")).await.expect(200);
    h.delete(&version("1"), API).await.expect(200);
    // The ceiling the tenant has already does not hold its revocation back.
    let mut revoked = capped(2, "1");
    revoked["revoked"] = json!(true);
    h.post(POLICIES, API, revoked).await.expect(200);
    // Another ceiling that is retired is refused.
    h.put(&version("2"), API, policy_document("11.0.0.0/8"))
        .await
        .expect(200);
    h.delete(&version("2"), API).await.expect(200);
    h.post(POLICIES, API, capped(3, "2"))
        .await
        .refused(400, "invalid_request");
}

#[tokio::test]
async fn a_warm_profile_keeps_the_network_it_names() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let path = format!("/internal/v1/tenants/{t}/warm-profiles/p");
    let set = async |network: Option<Value>| {
        let mut body = json!({
            "source": {"kind": "boot", "template": format!("{t}/a")}, "count": 1, "budget": 9
        });
        if let Some(network) = network {
            body["network"] = network;
        }
        let stored = h.put(&path, API, body).await.expect(200)["network"].clone();
        let snapshot = h.get("/internal/v1/tenants/policies/snapshot", API).await;
        let snapshot = snapshot.expect(200);
        assert_eq!(snapshot["warm_profiles"][0]["network"], stored);
        (stored, snapshot["revision"].as_u64().unwrap())
    };
    let named = |server: &str| {
        json!({
            "egress_mode": "native", "adapter_profile_version": 1, "inspection": "packet",
            "policy": {"restrictions": []}, "dns": {"servers": [{"address": server}]}
        })
    };
    let (stored, first) = set(Some(named("192.0.2.1"))).await;
    assert_eq!(stored["dns"]["servers"][0]["address"], "192.0.2.1");
    assert_eq!(set(Some(named("192.0.2.1"))).await, (stored, first));
    let (stored, second) = set(Some(named("192.0.2.2"))).await;
    assert_eq!(stored["dns"]["servers"][0]["address"], "192.0.2.2");
    let (stored, third) = set(None).await;
    assert_eq!(stored, Value::Null);
    assert!(first < second && second < third);
}
