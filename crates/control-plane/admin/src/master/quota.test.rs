use std::collections::{BTreeMap, BTreeSet};

use agentrun_internal_api::models::{
    QuotaMode, TenantArchivedCount, TenantPolicy, TenantPolicySnapshot,
};

use super::*;
use crate::clock::Clock;
use crate::facts::RosterState;
use crate::testkit::{Rig, node_record, sandbox, sid, view};
use std::sync::Arc;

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
    let approximate = BTreeSet::from(["tenant01", "tenant02"]);
    let out = counts(&approximate, &roster, &archived, &ended, &archived_counts);
    assert_eq!(out["tenant01"], 5);
    assert_eq!(
        out["tenant02"], 0,
        "a tenant that holds nothing counts zero"
    );
    let other = BTreeSet::from(["tenant02"]);
    let out = counts(&other, &roster, &archived, &ended, &archived_counts);
    assert_eq!(out.keys().collect::<Vec<_>>(), ["tenant02"]);
}

#[test]
fn an_entry_reported_for_another_tenant_fails_the_round() {
    let a = sandbox(&sid("tenant01", 1), "tenant02", RosterState::Running, None);
    let roster: BTreeMap<&str, &RosterSandbox> =
        [(a.sandbox_id.as_str(), &a)].into_iter().collect();
    assert!(check_tenants(&roster).is_err());
}

fn policies(tenants: &[(&str, QuotaMode)]) -> Policies {
    let policies = Policies::default();
    policies.set(TenantPolicySnapshot {
        policies: tenants
            .iter()
            .map(|(tenant, mode)| TenantPolicy {
                tenant_id: (*tenant).to_owned(),
                quota_mode: *mode,
                ..TenantPolicy::default()
            })
            .collect(),
        ..TenantPolicySnapshot::default()
    });
    policies
}

#[tokio::test]
async fn nothing_is_written_without_a_live_stream() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let key = rig.quota.key("tenant01");
    rig.quota.acquire("tenant01", 9, 0, 4, 0).await.unwrap();
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let mut stale = view("n1", 1, 0);
    stale.last_frame_ms = Some(0);
    rig.facts.state.lock().views = vec![stale];
    run(
        &rig.ctx,
        &registry,
        &policies(&[("tenant01", QuotaMode::Approx)]),
        &mut QuotaMemory::default(),
        held,
    )
    .await
    .unwrap();
    assert_eq!(rig.backend.quota(&key).unwrap().used, 4);
}

#[tokio::test]
async fn only_approximate_tenants_are_written_under_the_fence() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let mut v = view("n1", 1, now);
    v.roster = Some(Arc::new(vec![
        sandbox(&sid("tenant01", 1), "tenant01", RosterState::Running, None),
        sandbox(&sid("tenant02", 1), "tenant02", RosterState::Running, None),
    ]));
    rig.facts.state.lock().views = vec![v];
    rig.store.state.lock().archived_counts = vec![TenantArchivedCount {
        tenant_id: "tenant01".to_owned(),
        archived: 2,
    }];
    let policies = policies(&[
        ("tenant01", QuotaMode::Approx),
        ("tenant02", QuotaMode::Off),
    ]);
    let mut memory = QuotaMemory::default();
    run(&rig.ctx, &registry, &policies, &mut memory, held)
        .await
        .unwrap();
    let written = rig.backend.quota(&rig.quota.key("tenant01")).unwrap();
    assert_eq!(written.fence, held.fence);
    assert_eq!(written.used, 3);
    assert_eq!(rig.backend.quota(&rig.quota.key("tenant02")), None);
}

/// Every sandbox of the tenant ended between two rounds, so no roster and no memory names it: its
/// counter is what refuses its next create.
#[tokio::test]
async fn a_tenant_whose_sandboxes_all_ended_is_written_zero_by_whoever_holds_the_tenure() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let key = rig.quota.key("tenant01");
    rig.quota.acquire("tenant01", 10, 0, 10, 0).await.unwrap();
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let mut v = view("n1", 1, rig.clock.now_ms());
    v.roster = Some(Arc::default());
    rig.facts.state.lock().views = vec![v];
    let mut memory = QuotaMemory::default();
    // Without the policies nobody knows whom to count.
    run(&rig.ctx, &registry, &Policies::default(), &mut memory, held)
        .await
        .unwrap();
    assert_eq!(rig.backend.quota(&key).unwrap().used, 10);

    let approximate = policies(&[("tenant01", QuotaMode::Approx)]);
    run(&rig.ctx, &registry, &approximate, &mut memory, held)
        .await
        .unwrap();
    assert_eq!(rig.backend.quota(&key).unwrap().used, 0);
    let again = rig.quota.acquire("tenant01", 10, 0, 1, 0).await.unwrap();
    assert_eq!(again, agentrun_cp_derived::Acquire::Granted { used: 1 });
}

/// Each way a due round can write nothing is counted by its reason, once a round, and a round
/// that writes is counted as before.
#[tokio::test]
async fn a_round_that_wrote_nothing_is_counted_by_why() {
    let rig = Rig::new();
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let approximate = policies(&[("tenant01", QuotaMode::Approx)]);
    let interval = rig.ctx.settings.quota_reconcile_interval.as_millis() as i64;
    // Its last frame comes just before the next round.
    let live = |tenant: &str| {
        let mut v = view("n1", 1, rig.clock.now_ms() + interval);
        v.roster = Some(Arc::new(vec![sandbox(
            &sid("tenant01", 1),
            tenant,
            RosterState::Running,
            None,
        )]));
        vec![v]
    };
    let failed = |why| rig.ctx.metrics.quota_rounds_failed_total.get(why);
    let step = async |policies: &Policies, memory: &mut QuotaMemory| {
        rig.clock.advance(interval);
        rig.backend.advance(interval);
        let held = rig.hold().await;
        run(&rig.ctx, &registry, policies, memory, held)
            .await
            .unwrap();
    };
    let mut memory = QuotaMemory::default();

    step(&Policies::default(), &mut memory).await;
    assert_eq!(failed(QuotaFailure::Policies), 1);

    step(&approximate, &mut memory).await;
    assert_eq!(failed(QuotaFailure::Facts), 1);

    rig.facts.state.lock().views = live("tenant02");
    step(&approximate, &mut memory).await;
    assert_eq!(failed(QuotaFailure::Roster), 1);

    rig.facts.state.lock().views = live("tenant01");
    rig.store.state.lock().unavailable.insert("archived_counts");
    step(&approximate, &mut memory).await;
    assert_eq!(failed(QuotaFailure::Store), 1);
    rig.store.state.lock().unavailable.clear();

    assert_eq!(memory.failing, Some(QuotaFailure::Store));
    rig.facts.state.lock().views = live("tenant01");
    // The write is tried twice.
    rig.backend.fail_next(2);
    step(&approximate, &mut memory).await;
    assert_eq!(failed(QuotaFailure::Redis), 1);
    assert_eq!(rig.ctx.metrics.quota_reconciles_total.value(), 0);

    rig.facts.state.lock().views = live("tenant01");
    step(&approximate, &mut memory).await;
    assert_eq!(rig.ctx.metrics.quota_reconciles_total.value(), 1);
    assert_eq!(memory.failing, None);
    assert_eq!(failed(QuotaFailure::Redis), 1);
}

/// A row of failed rounds is told once, and once when it ends.
#[test]
fn a_row_of_rounds_that_end_alike_is_told_once() {
    let rig = Rig::new();
    let mut memory = QuotaMemory::default();
    let mut ended = |failure| memory.ended(rig.ctx.metrics, failure);
    assert!(!ended(None), "the first round that writes is the usual one");
    assert!(ended(Some(QuotaFailure::Redis)));
    assert!(!ended(Some(QuotaFailure::Redis)));
    assert!(ended(Some(QuotaFailure::Facts)));
    assert!(ended(None));
    assert!(!ended(None));
}

/// Only a run that moved once, or one on its way out, can be archived or ended behind its roster.
#[tokio::test]
async fn the_store_is_asked_about_the_runs_that_may_have_left_and_no_others() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let mut v = view("n1", 1, rig.clock.now_ms());
    let row = |n, tenancy, state| {
        let mut row = sandbox(&sid("tenant01", n), "tenant01", state, None);
        row.tenancy = tenancy;
        row
    };
    let stays = (0..3_000).map(|n| row(n, 0, RosterState::Running));
    v.roster = Some(Arc::new(stays.collect()));
    rig.facts.state.lock().views = vec![v.clone()];
    let policies = policies(&[("tenant01", QuotaMode::Approx)]);
    let count = async |ended: Vec<String>| {
        rig.store.state.lock().anchor_states.ended = ended;
        let calls = rig.store.state.lock().anchor_calls;
        let mut memory = QuotaMemory::default();
        run(&rig.ctx, &registry, &policies, &mut memory, held)
            .await
            .unwrap();
        let used = rig.backend.quota(&rig.quota.key("tenant01")).unwrap().used;
        (used, rig.store.state.lock().anchor_calls - calls)
    };
    assert_eq!(count(Vec::new()).await, (3_000, 0));
    let some = [
        row(1, 1, RosterState::Running),
        row(2, 0, RosterState::Killing),
    ];
    v.roster = Some(Arc::new(some.to_vec()));
    rig.facts.state.lock().views = vec![v];
    let ended = some.iter().map(|row| row.sandbox_id.clone()).collect();
    assert_eq!(count(ended).await, (0, 1));
}

/// A stream counts while its node is admitted, its roster is here, and its last frame is at most
/// three beats old. A sandbox whose anchor names a node that is out of view counts again once the
/// node is back.
#[tokio::test]
async fn a_node_counts_while_it_is_admitted_complete_and_heard_within_three_beats() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    let registry = Registry::from_records(vec![
        node_record("n1", 1, true),
        node_record("n2", 2, true),
        node_record("n3", 3, false),
    ]);
    let holds = |n: u128, heard_ago: i64| {
        let mut v = view(&format!("n{n}"), n, now - heard_ago);
        let id = sid("tenant01", n);
        let row = sandbox(&id, "tenant01", RosterState::Running, None);
        v.roster = Some(Arc::new(vec![row]));
        v
    };
    let used = async |views: Vec<crate::facts::NodeView>| {
        rig.facts.state.lock().views = views;
        let policies = policies(&[("tenant01", QuotaMode::Approx)]);
        let mut memory = QuotaMemory::default();
        run(&rig.ctx, &registry, &policies, &mut memory, held)
            .await
            .unwrap();
        rig.backend.quota(&rig.quota.key("tenant01")).unwrap().used
    };
    let mut without_roster = holds(2, 0);
    without_roster.roster = None;
    let speaks = holds(1, 0);
    assert_eq!(
        used(vec![speaks.clone(), without_roster, holds(3, 0)]).await,
        1
    );
    assert_eq!(used(vec![speaks.clone(), holds(2, 15_000)]).await, 2);
    assert_eq!(used(vec![speaks, holds(2, 15_001)]).await, 1);
}

/// Idle stock holds a slot and its memory like any other sandbox of its tenant, so the take that
/// hands it over adds nothing.
#[tokio::test]
async fn idle_warm_stock_counts_for_its_tenant() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let policies = policies(&[("tenant01", QuotaMode::Approx)]);
    for idle in [RosterState::Warm, RosterState::Running] {
        let mut v = view("n1", 1, rig.clock.now_ms());
        let row = |n, state| sandbox(&sid("tenant01", n), "tenant01", state, None);
        v.roster = Some(Arc::new(vec![row(1, RosterState::Running), row(2, idle)]));
        rig.facts.state.lock().views = vec![v];
        let mut memory = QuotaMemory::default();
        run(&rig.ctx, &registry, &policies, &mut memory, held)
            .await
            .unwrap();
        let written = rig.backend.quota(&rig.quota.key("tenant01")).unwrap();
        assert_eq!(written.used, 2, "{idle:?}");
    }
}

/// The rosters go on while the store answers: a sandbox that started meanwhile has its charge in the
/// counter, which the write replaces, and one that ended has given its own back.
#[tokio::test]
async fn what_is_written_is_what_the_nodes_say_when_the_store_has_answered() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let policies = policies(&[("tenant01", QuotaMode::Approx)]);
    let holds = |sandboxes: std::ops::Range<u128>| {
        let mut v = view("n1", 1, rig.clock.now_ms());
        let row = |n| sandbox(&sid("tenant01", n), "tenant01", RosterState::Running, None);
        v.roster = Some(Arc::new(sandboxes.map(row).collect()));
        vec![v]
    };
    for (before, after, written) in [(0..3, 0..5, 5), (0..5, 4..5, 1)] {
        rig.facts.state.lock().views = holds(before);
        rig.store.state.lock().archived_counts_take = Duration::from_millis(50);
        let mut memory = QuotaMemory::default();
        let round = run(&rig.ctx, &registry, &policies, &mut memory, held);
        let meanwhile = async {
            tokio::time::sleep(Duration::from_millis(10)).await;
            rig.facts.state.lock().views = holds(after);
        };
        let (ran, ()) = tokio::join!(round, meanwhile);
        ran.unwrap();
        let counter = rig.backend.quota(&rig.quota.key("tenant01")).unwrap();
        assert_eq!(counter.used, written);
    }
}
