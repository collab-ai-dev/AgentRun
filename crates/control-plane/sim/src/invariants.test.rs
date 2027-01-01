use std::time::Duration;

use super::*;
use agentrun_cp_store::backend::Access;
use agentrun_cp_store::schema::Table;

use crate::exec::poll_once;
use crate::quota::Reconcile;
use crate::store::Tombstone;
use crate::workload::{Faults, SimConfig, Workload};

fn sim() -> Simulation {
    let config = SimConfig {
        load: Duration::from_secs(1),
        settle: Duration::from_secs(1),
        nodes: 2,
        ..SimConfig::of(Workload::Scheduling, 1)
    };
    Simulation::new(config).unwrap()
}

#[test]
fn a_node_is_up_within_a_window_unless_its_history_says_otherwise() {
    let mut s = sim();
    let t0 = s.start.0;
    // A node whose life never changed ran the whole run.
    assert!(s.up_within(1, t0, t0 + 50_000));
    s.checks.history.insert(
        0,
        vec![
            (UnixMs(t0 + 10_000), Life::Silent),
            (UnixMs(t0 + 30_000), Life::Up),
        ],
    );
    assert!(s.up_within(0, t0, t0 + 5_000));
    assert!(!s.up_within(0, t0 + 11_000, t0 + 29_000));
    assert!(s.up_within(0, t0 + 11_000, t0 + 31_000));
    assert!(s.up_within(0, t0 + 9_000, t0 + 12_000));
}

#[test]
fn a_violation_is_kept_and_counted() {
    let mut s = sim();
    s.violate(ViolationKind::Quota, "over".to_owned());
    assert_eq!(s.violation_count, 1);
    assert_eq!(s.violations[0].kind, ViolationKind::Quota);
    for _ in 0..(crate::sim::MAX_VIOLATIONS_KEPT + 5) {
        s.violate(ViolationKind::Orphan, "x".to_owned());
    }
    assert_eq!(s.violations.len(), crate::sim::MAX_VIOLATIONS_KEPT);
    assert_eq!(
        s.violation_count,
        crate::sim::MAX_VIOLATIONS_KEPT as u64 + 6
    );
}

#[test]
fn kinds_have_names_of_their_own() {
    let kinds = [
        ViolationKind::PlacedTwice,
        ViolationKind::Quota,
        ViolationKind::QuotaCounter,
        ViolationKind::Fairness,
        ViolationKind::Unresolved,
        ViolationKind::Orphan,
        ViolationKind::Tenure,
        ViolationKind::Tombstone,
        ViolationKind::WarmStock,
        ViolationKind::Engine,
    ];
    let names: BTreeSet<&str> = kinds.iter().map(|k| k.name()).collect();
    assert_eq!(names.len(), kinds.len());
}

#[test]
fn a_fresh_run_breaks_nothing() {
    let mut s = sim();
    s.check_step();
    s.check_end();
    assert_eq!(s.violation_count, 0);
}

/// The list says how much may go: one more is stock its profile keeps.
#[test]
fn stock_a_profile_keeps_may_not_be_ended() {
    let mut s = Simulation::new(SimConfig::of(Workload::Warm, 1)).unwrap();
    let named = s.tenants[0].warm_key.as_ref().unwrap();
    let (tenant, key) = (s.tenants[0].id, named.as_str().to_owned());
    let count = u64::from(s.tenants[0].plan.warm_count);
    s.warm_listed(tenant, &key, count + 1);
    s.warm_ended(tenant, &key);
    s.warm_ended(tenant, "a key nobody names");
    assert_eq!(s.violation_count, 0);
    s.warm_ended(tenant, &key);
    assert_eq!(s.violations[0].kind, ViolationKind::WarmStock);
}

/// A run of `workload` with no fault, up to the first moment that `is_there`.
fn until(
    workload: Workload,
    change: impl Fn(&mut SimConfig),
    is_there: impl Fn(&Simulation) -> bool,
) -> Simulation {
    let mut config = SimConfig {
        faults: Faults::NONE,
        ..SimConfig::of(workload, 3)
    };
    change(&mut config);
    let mut s = Simulation::new(config).unwrap();
    while !is_there(&s) {
        assert!(s.step().unwrap(), "the run ended before its moment came");
    }
    assert_eq!(s.violation_count, 0, "{:?}", s.violations);
    s
}

/// The first broken invariant, once every check of a step ran.
fn broken(s: &mut Simulation) -> (ViolationKind, String) {
    s.checks.dirty = true;
    s.check_step();
    let first = s.violations.first().expect("nothing was found");
    (first.kind, first.detail.clone())
}

/// A sandbox its caller has had for `ms`, with the create that made it.
fn held_for(s: &Simulation, ms: u64) -> Option<(SandboxId, OperationId)> {
    s.creates.values().find_map(|create| {
        let Some(ClientOutcome::Placed { sandbox, .. }) = &create.outcome else {
            return None;
        };
        let life = s.lives.get(sandbox)?;
        let since = s.clock.now().since(life.ready?);
        let is_held = life.ended.is_none() && since >= ms && !s.killing.contains(sandbox);
        is_held.then_some((*sandbox, create.operation))
    })
}

fn waiting(s: &Simulation) -> Option<OperationId> {
    let mut creates = s.creates.values();
    creates.find(|c| c.outcome.is_none()).map(|c| c.operation)
}

#[test]
fn a_sandbox_given_to_two_creates_is_found() {
    let ready = |s: &Simulation| held_for(s, 0).is_some() && waiting(s).is_some();
    let mut s = until(Workload::Scheduling, |_| {}, ready);
    let (_, first) = held_for(&s, 0).unwrap();
    let second = waiting(&s).unwrap();
    let answer = s.creates[&first].outcome.clone().unwrap();
    s.answer(second, answer);
    let (kind, detail) = broken(&mut s);
    assert_eq!(kind, ViolationKind::PlacedTwice, "{detail}");
}

#[test]
fn a_tenant_past_its_quota_is_found() {
    let counted = |s: &Simulation| s.checks.counted.sandboxes.len() >= 6 && s.alive.len() >= 6;
    let mut s = until(Workload::Quota, |c| c.dwell_min_ms = 15_000, counted);
    for tenant in &mut s.tenants {
        (tenant.quota.limit, tenant.quota.margin) = (0, 0);
    }
    let (kind, detail) = broken(&mut s);
    assert_eq!(kind, ViolationKind::Quota, "{detail}");
}

/// Gives `tenant` a bound that its sandboxes, less the excused ones, exceed by `excess`.
fn over_by(s: &mut Simulation, tenant: TenantId, excess: u64) {
    let held = s.quota_counts()[&tenant];
    for of in s.tenants.iter_mut().filter(|t| t.id == tenant) {
        (of.quota.limit, of.quota.margin) = (held.live - held.live_excused - excess, 0);
    }
}

/// A node that is silent for a while hides its sandboxes. They are no new ones once it speaks.
#[test]
fn an_excess_that_was_excused_outlasts_the_silence_of_a_node() {
    let counted = |s: &Simulation| s.checks.counted.sandboxes.len() >= 6 && s.alive.len() >= 6;
    let mut s = until(Workload::Quota, |c| c.dwell_min_ms = 15_000, counted);
    let life = &s.lives[s.alive.first().unwrap()];
    let (tenant, node, now) = (life.tenant, life.node, s.clock.now());
    over_by(&mut s, tenant, 1);
    s.checks.quota_carried.insert(tenant, 1);
    for silent in [true, false] {
        s.nodes[node].set_silent(silent, now);
        s.check_quota();
        assert_eq!(s.violation_count, 0, "{silent}: {:?}", s.violations);
    }
    s.checks.quota_carried.insert(tenant, 0);
    let (kind, detail) = broken(&mut s);
    assert_eq!(kind, ViolationKind::Quota, "{detail}");
}

/// A create takes one charge. Where its first node fell silent over it and it went on to another,
/// the first node comes back with a sandbox that no charge covers, until its kill lands.
#[test]
fn a_sandbox_that_its_create_went_on_without_is_excused_until_its_kill_is_due() {
    let held = |s: &Simulation| held_for(s, 0).is_some();
    let mut s = until(Workload::Quota, |c| c.dwell_min_ms = 15_000, held);
    let (sandbox, operation) = held_for(&s, 0).unwrap();
    s.checks.counted = Counted::default();
    over_by(&mut s, sandbox.tenant(), 1);
    let other = s.lives.keys().copied().find(|id| *id != sandbox);
    let create = s.creates.get_mut(&operation).unwrap();
    let Some(ClientOutcome::Placed { sandbox: given, .. }) = &mut create.outcome else {
        unreachable!("the create was answered with its sandbox");
    };
    *given = other.unwrap();
    s.check_quota();
    assert_eq!(s.violation_count, 0, "{:?}", s.violations);
    // Its node has been there for long enough to be told.
    let long_ago = UnixMs(s.clock.now().0 - ORPHAN_GRACE_MS);
    let life = s.lives.get_mut(&sandbox).unwrap();
    life.born = long_ago;
    s.nodes[life.node].life_since = long_ago;
    s.check_quota();
    assert_eq!(s.violations[0].kind, ViolationKind::Quota);
}

/// What a reconcile came too early for is over the bound until it ends, and nothing new is.
#[test]
fn an_excess_that_was_excused_falls_and_does_not_rise_again() {
    let counted = |s: &Simulation| s.checks.counted.sandboxes.len() >= 6 && s.alive.len() >= 6;
    let mut s = until(Workload::Quota, |c| c.dwell_min_ms = 15_000, counted);
    let one = *s.alive.first().unwrap();
    let tenant = s.lives[&one].tenant;
    over_by(&mut s, tenant, 2);
    s.checks.quota_carried.insert(tenant, 2);
    s.check_quota();
    assert_eq!(s.violation_count, 0, "{:?}", s.violations);
    s.alive.remove(&one);
    s.check_quota();
    assert_eq!(s.checks.quota_carried[&tenant], 1);
    s.alive.insert(one);
    let (kind, detail) = broken(&mut s);
    assert_eq!(kind, ViolationKind::Quota, "{detail}");
}

/// The reconcile left a tenant out whose sandboxes all ended: its counter stays where it was, and
/// its creates are refused for sandboxes nobody has.
#[test]
fn a_counter_that_no_reconcile_lowers_is_found() {
    let counted = |s: &Simulation| s.checks.counted.at.is_some();
    let mut s = until(Workload::Quota, |_| {}, counted);
    let tenant = s.tenants[0].id;
    let left_out = |s: &mut Simulation| {
        let at_ms = s.clock.now_i64();
        s.quota_log.record(Reconcile {
            at_ms,
            fence: 1,
            counts: BTreeMap::new(),
            applied: true,
        });
        s.check_step();
    };
    left_out(&mut s);
    assert_eq!(s.violation_count, 0, "{:?}", s.violations);
    let entered = s.runtime.enter();
    let taken = poll_once(s.quota.acquire(tenant.as_str(), 1_000, 0, 60, 0));
    drop(entered);
    assert!(matches!(taken, Some(Ok(_))));
    left_out(&mut s);
    let first = &s.violations[0];
    assert_eq!(first.kind, ViolationKind::QuotaCounter, "{}", first.detail);
}

#[test]
fn a_cell_that_nobody_counts_is_found() {
    let mut s = Simulation::new(SimConfig::of(Workload::Quota, 1)).unwrap();
    s.clock.advance_to(s.end);
    s.check_end();
    let first = &s.violations[0];
    assert_eq!(first.kind, ViolationKind::QuotaCounter, "{}", first.detail);
}

#[test]
fn a_charge_that_outlives_its_create_is_found() {
    let charged = |s: &Simulation| {
        let mut up = s.replicas.iter().filter(|r| r.up);
        up.any(|r| !r.engine().fairness().unreported_charges().is_zero())
    };
    let mut s = until(Workload::Scheduling, |_| {}, charged);
    let long_ago = UnixMs(s.clock.now().0 - CHARGE_GRACE_MS);
    for create in s.creates.values_mut() {
        create.answered_at = Some(long_ago);
    }
    s.check_end();
    let kinds: Vec<_> = s.violations.iter().map(|v| v.kind).collect();
    assert!(kinds.contains(&ViolationKind::Fairness), "{kinds:?}");
}

#[test]
fn a_create_that_nobody_answers_is_found() {
    let mut s = until(Workload::Scheduling, |_| {}, |s| waiting(s).is_some());
    let operation = waiting(&s).unwrap();
    s.checks.answers_due.insert((UnixMs(1), operation));
    s.checks.timed_at = UnixMs(0);
    let (kind, detail) = broken(&mut s);
    assert_eq!(kind, ViolationKind::Unresolved, "{detail}");
}

#[test]
fn a_sandbox_that_a_refused_create_left_is_found() {
    let settled = |s: &Simulation| held_for(s, ORPHAN_GRACE_MS).is_some();
    let few = |c: &mut SimConfig| {
        (c.rate_per_sec, c.nodes) = (1, 2);
        c.dwell_min_ms = 2 * ORPHAN_GRACE_MS;
        c.dwell_max_ms = 3 * ORPHAN_GRACE_MS;
    };
    let mut s = until(Workload::Scheduling, few, settled);
    let (_, operation) = held_for(&s, ORPHAN_GRACE_MS).unwrap();
    s.creates.get_mut(&operation).unwrap().outcome = Some(ClientOutcome::Refused {
        answer: agentrun_error::PublicCode::QuotaExceeded.answer(),
        sandboxes: Vec::new(),
    });
    let (kind, detail) = broken(&mut s);
    assert_eq!(kind, ViolationKind::Orphan, "{detail}");
}

/// The store lost the row of the tenure, as one brought back from an old backup would: the next
/// worker is given the first fence again while its holder still counts on it.
#[test]
fn two_holders_at_one_fence_are_found() {
    let held = |s: &Simulation| s.admins.iter().any(|a| a.tenure().is_some());
    let mut s = until(Workload::Store, |c| c.admins = 2, held);
    s.store
        .direct(Access::Write, &|tx| tx.delete_where(Table::Tenures, &[]))
        .unwrap();
    while s.violation_count == 0 {
        assert!(s.step().unwrap(), "two holders were not found");
    }
    let first = &s.violations[0];
    assert_eq!(first.kind, ViolationKind::Tenure, "{}", first.detail);
}

#[test]
fn a_tombstone_of_a_sandbox_that_lives_is_found() {
    let mut s = until(Workload::Deadline, |_| {}, |s| held_for(s, 0).is_some());
    let (sandbox, _) = held_for(&s, 0).unwrap();
    let node = &s.nodes[s.lives[&sandbox].node];
    let now = s.clock.now_i64();
    s.store.plant_tombstone(Tombstone {
        sandbox_id: sandbox.to_string(),
        at_ms: now,
        fence: 1,
        node_id: node.node_id.to_string(),
        instance_uid: agentrun_identity::Uuid::from_bytes([0; 16]),
        probed_at_ms: now,
    });
    let (kind, detail) = broken(&mut s);
    assert_eq!(kind, ViolationKind::Tombstone, "{detail}");
}
