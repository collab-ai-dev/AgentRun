use std::collections::{BTreeMap, BTreeSet};

use agentrun_internal_api::models::{
    QuotaMode, TenantArchivedCount, TenantPolicy, TenantPolicySnapshot,
};

use super::*;
use crate::clock::Clock;
use crate::facts::RosterState;
use crate::testkit::{Rig, node_record, sandbox, sid, view};

#[test]
fn counts_are_unique_live_sandboxes_plus_archived_less_ended() {
    let a = sandbox(&sid("tenant01", 1), "tenant01", RosterState::Running, None);
    let b = sandbox(&sid("tenant01", 2), "tenant01", RosterState::Paused, None);
    let c = sandbox(&sid("tenant01", 3), "tenant01", RosterState::Running, None);
    let roster: BTreeMap<&str, &RosterSandbox> = [
        (a.sandbox_id.as_str(), &a),
        (b.sandbox_id.as_str(), &b),
        (c.sandbox_id.as_str(), &c),
    ]
    .into_iter()
    .collect();
    let archived: BTreeSet<String> = [b.sandbox_id.clone()].into_iter().collect();
    let ended: BTreeSet<String> = [c.sandbox_id.clone()].into_iter().collect();
    let archived_counts: BTreeMap<String, u64> = [("tenant01".to_owned(), 4)].into_iter().collect();
    let before: BTreeSet<String> = ["tenant02".to_owned()].into_iter().collect();
    let out = counts(&roster, &archived, &ended, &archived_counts, &before);
    assert_eq!(out["tenant01"], 5);
    assert_eq!(
        out["tenant02"], 0,
        "a tenant written before and absent now is released"
    );
}

#[test]
fn an_entry_reported_for_another_tenant_fails_the_round() {
    let a = sandbox(&sid("tenant01", 1), "tenant02", RosterState::Running, None);
    let roster: BTreeMap<&str, &RosterSandbox> =
        [(a.sandbox_id.as_str(), &a)].into_iter().collect();
    assert!(check_tenants(&roster).is_err());
}

#[tokio::test]
async fn nothing_is_written_without_a_live_stream() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let mut stale = view("n1", 1, 0);
    stale.last_frame_ms = Some(0);
    rig.facts.state.lock().views = vec![stale];
    run(
        &rig.ctx,
        &registry,
        &Policies::default(),
        &mut QuotaMemory::default(),
        held,
    )
    .await
    .unwrap();
    assert_eq!(rig.backend.quota(&rig.quota.key("tenant01")), None);
}

#[tokio::test]
async fn only_approximate_tenants_are_written_under_the_fence() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let mut v = view("n1", 1, now);
    v.roster = Some(vec![
        sandbox(&sid("tenant01", 1), "tenant01", RosterState::Running, None),
        sandbox(&sid("tenant02", 1), "tenant02", RosterState::Running, None),
    ]);
    rig.facts.state.lock().views = vec![v];
    rig.store.state.lock().archived_counts = vec![TenantArchivedCount {
        tenant_id: "tenant01".to_owned(),
        archived: 2,
    }];
    let policies = Policies::default();
    policies.set(TenantPolicySnapshot {
        policies: vec![
            TenantPolicy {
                tenant_id: "tenant01".to_owned(),
                quota_mode: QuotaMode::Approx,
                ..TenantPolicy::default()
            },
            TenantPolicy {
                tenant_id: "tenant02".to_owned(),
                quota_mode: QuotaMode::Off,
                ..TenantPolicy::default()
            },
        ],
        ..TenantPolicySnapshot::default()
    });
    let mut memory = QuotaMemory::default();
    run(&rig.ctx, &registry, &policies, &mut memory, held)
        .await
        .unwrap();
    let written = rig.backend.quota(&rig.quota.key("tenant01")).unwrap();
    assert_eq!(written.fence, held.fence);
    assert_eq!(written.used, 3);
    assert_eq!(rig.backend.quota(&rig.quota.key("tenant02")), None);
}
