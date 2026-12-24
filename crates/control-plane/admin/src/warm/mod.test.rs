use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::models::{
    BootStart, TenantPolicy, WarmResolution, WarmSource, WarmStockListed,
};

use super::*;
use crate::clock::Clock;
use crate::testkit::{Rig, view, warm as holding};

fn profile(id: &str, template: &str, count: u32) -> StoreWarmProfile {
    StoreWarmProfile {
        tenant_id: "tenant01".to_owned(),
        id: id.to_owned(),
        source: WarmSource::BootStart(BootStart {
            template: template.to_owned(),
            ..BootStart::default()
        }),
        count,
        ..StoreWarmProfile::default()
    }
}

fn ready(key: &str) -> WarmResolution {
    WarmResolution {
        state: WarmResolutionState::Ready,
        key: Some(key.to_owned()),
        message: String::new(),
    }
}

async fn rig_with(profiles: Vec<StoreWarmProfile>) -> (Rig, WarmController<crate::testkit::Fake>) {
    let rig = Rig::new();
    rig.hold().await;
    rig.store.state.lock().policy.warm_profiles = profiles;
    rig.store.state.lock().policy.revision = 1;
    rig.api
        .state
        .lock()
        .resolutions
        .insert("tpl".to_owned(), ready("k1"));
    let c = WarmController::new(
        Arc::clone(&rig.ctx),
        Arc::new(Policies::default()),
        ProcessEpoch::new_v7(),
    );
    (rig, c)
}

fn stock_on_node(rig: &Rig, key: &str, ready: u64) {
    let now = rig.clock.now_ms();
    let mut v = view("n1", 1, now);
    v.warm = Arc::new(vec![holding("tenant01", key, ready, 0, Some(10))]);
    rig.facts.state.lock().views = vec![v];
}

#[test]
fn operation_ids_come_from_the_fence_the_process_and_a_counter() {
    let epoch = ProcessEpoch::new_v7();
    let op = |fence, counter| create_operation("tenant01", fence, epoch, counter).unwrap();
    assert_eq!(op(3, 1), op(3, 1));
    assert_ne!(op(3, 1), op(3, 2));
    assert_ne!(op(3, 1), op(4, 1));
    assert_ne!(
        op(3, 1),
        create_operation("tenant01", 3, ProcessEpoch::new_v7(), 1).unwrap()
    );
    assert!(create_operation("Not A Tenant", 3, epoch, 1).is_none());
}

#[test]
fn jitter_stays_within_half_the_ttl() {
    let ttl = Duration::from_secs(60);
    assert!(jitter("tenant01", ttl) <= ttl / 2);
    assert_eq!(jitter("tenant01", ttl), jitter("tenant01", ttl));
    assert_eq!(jitter("x", Duration::ZERO), Duration::ZERO);
}

#[tokio::test]
async fn a_shortfall_is_created_on_its_second_round_and_then_counts_as_stock() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    stock_on_node(&rig, "k1", 0);
    assert_eq!(c.round().await.unwrap().created, 0);
    assert_eq!(c.round().await.unwrap().created, 2);
    let creates = rig.api.state.lock().creates.clone();
    assert_ne!(creates[0].operation_id, creates[1].operation_id);
    assert!(
        creates
            .iter()
            .all(|r| r.key == "k1" && r.tenant_id == "tenant01")
    );
    // The creates count as stock until the node reports after them.
    assert_eq!(c.round().await.unwrap().created, 0);
}

#[tokio::test]
async fn a_surplus_is_trimmed_by_id_from_a_fresh_listing() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 3);
    rig.api.state.lock().listed.insert(
        "k1".to_owned(),
        (0..3)
            .map(|i| WarmStockListed {
                sandbox_id: format!("w{i}"),
                node: "n1".to_owned(),
                ready_age_secs: i,
                held_for_offer: false,
            })
            .collect(),
    );
    let report = c.round().await.unwrap();
    assert_eq!(report.killed, 2);
    let kills = rig.api.state.lock().kills.clone();
    assert_eq!(
        kills[0].sandbox_ids,
        vec!["w2".to_owned(), "w1".to_owned()],
        "the oldest first"
    );
}

#[tokio::test]
async fn stock_under_a_key_no_resolution_names_is_retired_after_two_rounds() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 0)]).await;
    stock_on_node(&rig, "old-key", 2);
    rig.api.state.lock().listed.insert(
        "old-key".to_owned(),
        vec![WarmStockListed {
            sandbox_id: "o1".to_owned(),
            node: "n1".to_owned(),
            ready_age_secs: 5,
            held_for_offer: false,
        }],
    );
    c.round().await.unwrap();
    assert!(rig.api.state.lock().kills.is_empty());
    c.round().await.unwrap();
    assert_eq!(
        rig.api.state.lock().kills[0].sandbox_ids,
        vec!["o1".to_owned()]
    );
}

#[tokio::test]
async fn the_stock_of_the_last_profile_a_tenant_removed_is_retired() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 1);
    rig.api.state.lock().listed.insert(
        "k1".to_owned(),
        vec![WarmStockListed {
            sandbox_id: "o1".to_owned(),
            node: "n1".to_owned(),
            ready_age_secs: 5,
            held_for_offer: false,
        }],
    );
    c.round().await.unwrap();
    c.round().await.unwrap();
    assert!(
        rig.api.state.lock().kills.is_empty(),
        "its profile names it"
    );
    // The tenant removes its only profile.
    let policies = Policies::default();
    rig.store.state.lock().policy.warm_profiles = Vec::new();
    let c = WarmController::new(
        Arc::clone(&rig.ctx),
        Arc::new(policies),
        ProcessEpoch::new_v7(),
    );
    c.round().await.unwrap();
    assert!(
        rig.api.state.lock().kills.is_empty(),
        "one round is no proof"
    );
    c.round().await.unwrap();
    let kills = rig.api.state.lock().kills.clone();
    assert_eq!(kills.len(), 1);
    assert_eq!(kills[0].tenant_id, "tenant01");
    assert_eq!(kills[0].sandbox_ids, vec!["o1".to_owned()]);
}

#[tokio::test]
async fn the_stock_of_a_revoked_tenant_is_retired_and_none_is_built() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    rig.store.state.lock().policy.policies = vec![TenantPolicy {
        tenant_id: "tenant01".to_owned(),
        revoked: true,
        ..TenantPolicy::default()
    }];
    stock_on_node(&rig, "k1", 1);
    rig.api.state.lock().listed.insert(
        "k1".to_owned(),
        vec![WarmStockListed {
            sandbox_id: "o1".to_owned(),
            node: "n1".to_owned(),
            ready_age_secs: 5,
            held_for_offer: false,
        }],
    );
    for _ in 0..3 {
        c.round().await.unwrap();
    }
    let state = rig.api.state.lock();
    assert!(state.creates.is_empty(), "the profile is one short");
    assert_eq!(state.kills[0].sandbox_ids, vec!["o1".to_owned()]);
}

#[tokio::test]
async fn a_failing_create_is_recorded_and_backed_off() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 0);
    rig.api.state.lock().create_error = Some((InternalErrorCode::QuotaExceeded, 429));
    c.round().await.unwrap();
    let report = c.round().await.unwrap();
    assert_eq!(report.failures, 1);
    let failures = rig.store.state.lock().warm_failures.clone();
    let f = failures.last().unwrap().2.failure.clone().unwrap();
    assert_eq!(f.reason, warm_failure::Reason::QuotaExhausted);
    // Inside the backoff window nothing more is sent.
    let before = rig.api.state.lock().creates.len();
    c.round().await.unwrap();
    assert_eq!(rig.api.state.lock().creates.len(), before);
}

#[tokio::test]
async fn an_unresolvable_source_records_its_failure_and_builds_nothing() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    rig.api.state.lock().resolutions.insert(
        "tpl".to_owned(),
        WarmResolution {
            state: WarmResolutionState::SnapshotNotReady,
            key: None,
            message: "not yet".to_owned(),
        },
    );
    c.round().await.unwrap();
    c.round().await.unwrap();
    assert!(rig.api.state.lock().creates.is_empty());
    let failures = rig.store.state.lock().warm_failures.clone();
    assert_eq!(
        failures[0].2.failure.as_ref().unwrap().reason,
        warm_failure::Reason::SnapshotNotReady
    );
}

#[tokio::test]
async fn nothing_runs_without_the_tenure() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    rig.clock.advance(16_000);
    assert_eq!(c.round().await.unwrap(), WarmReport::default());
    assert_eq!(rig.api.state.lock().resolves, 0);
}

#[tokio::test]
async fn a_fresh_resolution_is_not_asked_again() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 1);
    c.round().await.unwrap();
    c.round().await.unwrap();
    assert_eq!(rig.api.state.lock().resolves, 1);
}

#[tokio::test]
async fn a_create_in_doubt_is_asked_about_for_the_replay_window_from_its_first_send() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    rig.api.state.lock().create_unknown = true;
    stock_on_node(&rig, "k1", 0);
    c.round().await.unwrap();
    c.round().await.unwrap();
    let first = rig.api.state.lock().creates[0].operation_id;
    let asked = |rig: &Rig| {
        rig.api
            .state
            .lock()
            .creates
            .iter()
            .filter(|r| r.operation_id == first)
            .count()
    };
    assert_eq!(asked(&rig), 1);
    let warm = rig.ctx.settings.warm;
    let interval = i64::try_from(warm.interval.as_millis()).unwrap();
    let window = i64::try_from(warm.replay_window.as_millis()).unwrap();
    let round = |rig: &Rig| {
        rig.clock.advance(interval);
        stock_on_node(rig, "k1", 0);
    };
    // Each round inside the window asks the same operation again, and an unknown answer does
    // not restart its window.
    let mut elapsed = 0;
    while elapsed + interval < window {
        round(&rig);
        rig.hold().await;
        c.round().await.unwrap();
        elapsed += interval;
    }
    let within = asked(&rig);
    assert_eq!(within, usize::try_from(window / interval).unwrap());
    for _ in 0..3 {
        round(&rig);
        rig.hold().await;
        c.round().await.unwrap();
    }
    assert_eq!(asked(&rig), within, "not asked once its window passed");
}

#[tokio::test]
async fn a_profile_keeps_its_frozen_count_under_the_frozen_key() {
    let mut frozen = profile("p1", "tpl", 3);
    frozen.frozen_count = Some(2);
    let (rig, c) = rig_with(vec![frozen]).await;
    stock_on_node(&rig, "k1", 0);
    assert_eq!(c.round().await.unwrap().created, 0);
    assert_eq!(c.round().await.unwrap().created, 3);
    let creates = rig.api.state.lock().creates.clone();
    let frozen_key = frozen_key("k1");
    assert_eq!(frozen_key, "k1:frozen", "a key that is not a domain key");
    assert_eq!(creates.iter().filter(|r| r.key == "k1").count(), 1);
    assert_eq!(creates.iter().filter(|r| r.key == frozen_key).count(), 2);
    // Frozen stock is not an orphan: nothing under the frozen key is retired.
    let now = rig.clock.now_ms();
    let mut v = view("n1", 1, now);
    v.warm = Arc::new(vec![
        holding("tenant01", "k1", 1, 0, Some(10)),
        holding("tenant01", &frozen_key, 2, 0, Some(10)),
    ]);
    rig.facts.state.lock().views = vec![v];
    for _ in 0..3 {
        let report = c.round().await.unwrap();
        assert_eq!((report.created, report.killed), (0, 0));
    }
}

#[test]
fn the_frozen_key_of_a_domain_key_is_its_digest_form() {
    let text = format!(
        "boot:{}:none:1x512:native.1:latency_sensitive:l0123456789abcdef",
        agentrun_identity::ArtifactId::new_v7(false, TenantId::parse("tenant01").unwrap())
    );
    let running = agentrun_domain::WarmKey::parse(&text).unwrap();
    assert_eq!(
        frozen_key(running.as_str()),
        running.frozen().unwrap().as_str()
    );
    assert!(frozen_key(running.as_str()).starts_with("frozen:"));
    // A frozen count above the count keeps no running stock.
    let mut over = profile("p1", "tpl", 1);
    over.frozen_count = Some(5);
    assert_eq!(
        tiers(&over, "k1"),
        [("k1".to_owned(), 0), ("k1:frozen".to_owned(), 1)]
    );
}
