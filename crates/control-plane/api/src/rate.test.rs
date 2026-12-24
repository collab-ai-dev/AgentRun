use std::sync::Arc;

use agentrun_cp_e2b::{RateGroup, RateVerdict};
use agentrun_identity::{SandboxId, TenantId};

use super::*;
use crate::clock::ManualClock;
use crate::config::{MaxInFlight, PauseBudget, RateBudget, RateLimits, RateMode};

fn tenant() -> TenantId {
    TenantId::parse("tenant01").unwrap()
}

fn budget(rate: u64, burst: Option<u64>) -> RateBudget {
    RateBudget {
        rate,
        burst,
        period_secs: 1,
    }
}

fn limiter(limits: RateLimits, replicas: u32) -> (TenantRate, ManualClock) {
    let clock = ManualClock::new(1_000);
    let rate = TenantRate::new(Arc::new(clock.clone()));
    rate.install(replicas, [(tenant(), limits)]);
    (rate, clock)
}

fn admitted(rate: &TenantRate, group: RateGroup) -> bool {
    rate.check(tenant(), group).verdict == RateVerdict::Admitted
}

#[test]
fn a_replica_holds_its_share() {
    let gcra = Gcra::of(budget(100, Some(50)), 4);
    assert_eq!(gcra.interval_ns, 40_000_000);
    assert_eq!(gcra.burst, 13);
    assert_eq!(gcra.tolerance_ns, 13 * 40_000_000);
    let one = Gcra::of(budget(3, None), 10);
    assert_eq!(one.burst, 1, "the burst never below one");
    let pause = Gcra::pause(PauseBudget {
        limit: 2,
        period_secs: 60,
    });
    assert_eq!(pause.burst, 2);
    assert_eq!(pause.interval_ns, 30_000_000_000);
}

#[test]
fn a_burst_passes_then_the_budget_refuses_with_its_wait() {
    let limits = RateLimits {
        create: Some(budget(2, Some(3))),
        ..RateLimits::default()
    };
    let (rate, clock) = limiter(limits, 1);
    for _ in 0..3 {
        let decision = rate.check(tenant(), RateGroup::Create);
        assert_eq!(decision.verdict, RateVerdict::Admitted);
        assert_eq!(decision.headers.unwrap().limit, 3);
    }
    let refused = rate.check(tenant(), RateGroup::Create);
    assert_eq!(
        refused.verdict,
        RateVerdict::Limited {
            retry_after_secs: 1
        }
    );
    assert_eq!(refused.headers.unwrap().remaining, 0);
    clock.advance_ms(500);
    assert!(
        admitted(&rate, RateGroup::Create),
        "one interval later one more passes"
    );
    assert!(!admitted(&rate, RateGroup::Create));
}

#[test]
fn remaining_counts_down() {
    let limits = RateLimits {
        read: Some(budget(10, Some(4))),
        ..RateLimits::default()
    };
    let (rate, _clock) = limiter(limits, 1);
    let remaining: Vec<u64> = (0..4)
        .map(|_| {
            rate.check(tenant(), RateGroup::Read)
                .headers
                .unwrap()
                .remaining
        })
        .collect();
    assert_eq!(remaining, vec![3, 2, 1, 0]);
}

#[test]
fn an_unnamed_group_or_tenant_is_unlimited() {
    let limits = RateLimits {
        create: Some(budget(1, Some(1))),
        ..RateLimits::default()
    };
    let (rate, _clock) = limiter(limits, 1);
    for _ in 0..100 {
        assert_eq!(
            rate.check(tenant(), RateGroup::List),
            RateDecision::UNLIMITED
        );
    }
    let other = TenantId::parse("tenant02").unwrap();
    assert_eq!(
        rate.check(other, RateGroup::Create),
        RateDecision::UNLIMITED
    );
}

#[test]
fn the_shadow_mode_counts_and_admits() {
    let limits = RateLimits {
        mode: RateMode::Shadow,
        list: Some(budget(1, Some(1))),
        ..RateLimits::default()
    };
    let (rate, _clock) = limiter(limits, 1);
    let past = || {
        let limited = RateLabels {
            group: GroupLabel::List,
            mode: ModeLabel::Shadow,
            decision: DecisionLabel::Limited,
        };
        API_METRICS.rate_limit_requests_total.get(limited)
    };
    let before = past();
    for _ in 0..5 {
        let decision = rate.check(tenant(), RateGroup::List);
        assert_eq!(
            decision,
            RateDecision::UNLIMITED,
            "no header, never a refusal"
        );
    }
    assert!(past() >= before + 4, "those past the budget are counted");
}

#[test]
fn a_pause_budget_is_per_sandbox() {
    let limits = RateLimits {
        pause_per_sandbox: Some(PauseBudget {
            limit: 1,
            period_secs: 60,
        }),
        ..RateLimits::default()
    };
    let (rate, clock) = limiter(limits, 8);
    let a = SandboxId::parse("ar1-tenant01-0000000000000000000000001-node0001").unwrap();
    let b = SandboxId::parse("ar1-tenant01-0000000000000000000000002-node0001").unwrap();
    assert!(admitted(&rate, RateGroup::Pause(a)));
    assert!(!admitted(&rate, RateGroup::Pause(a)));
    assert!(
        admitted(&rate, RateGroup::Pause(b)),
        "another sandbox has its own budget"
    );
    clock.advance_ms(60_000);
    assert!(
        admitted(&rate, RateGroup::Pause(a)),
        "not divided by the replicas"
    );
}

#[test]
fn a_reload_keeps_unchanged_buckets_and_carries_a_changed_one() {
    let limits = RateLimits {
        create: Some(budget(1, Some(2))),
        ..RateLimits::default()
    };
    let (rate, _clock) = limiter(limits, 1);
    assert!(admitted(&rate, RateGroup::Create));
    assert!(admitted(&rate, RateGroup::Create));
    assert!(!admitted(&rate, RateGroup::Create));
    rate.install(1, [(tenant(), limits)]);
    assert!(
        !admitted(&rate, RateGroup::Create),
        "the same limits keep the bucket"
    );
    let faster = RateLimits {
        create: Some(budget(4, Some(2))),
        ..RateLimits::default()
    };
    rate.install(1, [(tenant(), faster)]);
    assert!(
        !admitted(&rate, RateGroup::Create),
        "the debt is carried: no free burst"
    );
    rate.install(1, []);
    assert!(
        admitted(&rate, RateGroup::Create),
        "a tenant no longer named is unlimited"
    );
}

#[test]
fn a_carried_debt_never_exceeds_the_new_tolerance() {
    let old = Gcra::of(budget(1, Some(10)), 1);
    let new = Gcra::of(budget(1, Some(1)), 1);
    let now = 5_000_000_000;
    let tat = now + old.tolerance_ns;
    assert_eq!(new.carry(&old, tat, now), now + new.tolerance_ns);
    assert_eq!(new.carry(&old, now - 1, now), 0);
}

#[test]
fn checks_take_no_lock_and_race_safely() {
    let limits = RateLimits {
        mutate: Some(budget(1, Some(1_000))),
        ..RateLimits::default()
    };
    let (rate, _clock) = limiter(limits, 1);
    let rate = Arc::new(rate);
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let rate = Arc::clone(&rate);
            std::thread::spawn(move || {
                (0..500)
                    .filter(|_| admitted(&rate, RateGroup::Mutate))
                    .count()
            })
        })
        .collect();
    let total: usize = threads.into_iter().map(|t| t.join().unwrap()).sum();
    assert_eq!(total, 1_000, "exactly the burst passes");
}

/// The limits of creates alone.
fn creates(rate: u64, burst: u64, period_secs: u64) -> RateLimits {
    RateLimits {
        create: Some(RateBudget {
            rate,
            burst: Some(burst),
            period_secs,
        }),
        ..RateLimits::default()
    }
}

/// How many of `sent` creates at once pass.
fn passed(rate: &TenantRate, sent: usize) -> usize {
    (0..sent)
        .filter(|_| admitted(rate, RateGroup::Create))
        .count()
}

/// Quiet saves up no more than the burst.
#[test]
fn an_idle_budget_is_full_again_and_no_fuller() {
    let (rate, clock) = limiter(creates(10, 2, 1), 1);
    assert_eq!(passed(&rate, 1), 1);
    clock.advance_ms(3_600_000);
    assert_eq!(passed(&rate, 10), 2);
}

#[test]
fn a_replica_admits_its_share_and_no_more() {
    let (rate, clock) = limiter(creates(10, 10, 1), 2);
    assert_eq!(passed(&rate, 20), 5);
    clock.advance_ms(199);
    assert_eq!(passed(&rate, 1), 0);
    clock.advance_ms(1);
    assert_eq!(passed(&rate, 2), 1);
}

#[test]
fn the_headers_state_the_budget_and_when_it_is_full_again() {
    let (rate, clock) = limiter(creates(1, 4, 1), 1);
    let headers = |rate: &TenantRate| {
        let headers = rate.check(tenant(), RateGroup::Create).headers.unwrap();
        (headers.limit, headers.remaining, headers.reset_secs)
    };
    assert_eq!(headers(&rate), (4, 3, 1));
    assert_eq!(headers(&rate), (4, 2, 2));
    clock.advance_ms(1_000);
    assert_eq!(headers(&rate), (4, 2, 2));
}

/// A larger burst adds its difference, and a faster rate shortens what is still owed.
#[test]
fn a_changed_limit_carries_what_the_one_before_it_admitted() {
    let (rate, clock) = limiter(creates(10, 3, 1), 1);
    assert_eq!(passed(&rate, 10), 3);
    rate.install(1, [(tenant(), creates(10, 5, 1))]);
    assert_eq!(passed(&rate, 10), 2);
    rate.install(1, [(tenant(), creates(20, 5, 1))]);
    assert_eq!(passed(&rate, 10), 0);
    clock.advance_ms(100);
    assert_eq!(passed(&rate, 10), 2);
}

#[test]
fn a_lowered_limit_refuses_at_once() {
    let (rate, clock) = limiter(creates(100, 100, 1), 1);
    assert_eq!(passed(&rate, 10), 10);
    rate.install(1, [(tenant(), creates(1, 1, 1))]);
    assert_eq!(passed(&rate, 1), 0);
    clock.advance_ms(500);
    assert_eq!(passed(&rate, 1), 0);
    clock.advance_ms(500);
    assert_eq!(passed(&rate, 2), 1);
}

/// What was owed is owed as requests and not as time: an hour of the old limit is one request of
/// the new one.
#[test]
fn a_raised_limit_admits_at_once_whatever_the_old_period() {
    let (rate, _clock) = limiter(creates(1, 1, 3_600), 1);
    assert_eq!(passed(&rate, 2), 1);
    rate.install(1, [(tenant(), creates(100, 100, 1))]);
    assert_eq!(passed(&rate, 200), 99);
}

#[test]
fn a_reload_limits_exactly_the_tenants_and_groups_it_names() {
    let (rate, _clock) = limiter(creates(1, 1, 60), 1);
    assert_eq!(passed(&rate, 2), 1);
    let wider = RateLimits {
        list: Some(budget(1, Some(2))),
        ..creates(1, 1, 60)
    };
    rate.install(1, [(tenant(), wider)]);
    assert_eq!(passed(&rate, 2), 0, "a spent budget stays spent");
    let lists = (0..5).filter(|_| admitted(&rate, RateGroup::List)).count();
    assert_eq!(lists, 2, "a new one starts full");
    let other = TenantId::parse("tenant02").unwrap();
    rate.install(1, [(other, creates(1, 1, 60))]);
    assert_eq!(
        rate.check(tenant(), RateGroup::Create),
        RateDecision::UNLIMITED
    );
    assert!(rate.check(other, RateGroup::Create).headers.is_some());
}

fn pauses(limit: u64) -> RateLimits {
    RateLimits {
        pause_per_sandbox: Some(PauseBudget {
            limit,
            period_secs: 60,
        }),
        ..RateLimits::default()
    }
}

fn sandbox(n: usize) -> SandboxId {
    SandboxId::parse(&format!("ar1-tenant01-{n:025}-node0001")).unwrap()
}

#[test]
fn a_reload_keeps_the_pauses_of_each_sandbox() {
    let (rate, _clock) = limiter(pauses(1), 1);
    let taken = |of: usize, sent: usize| {
        (0..sent)
            .filter(|_| admitted(&rate, RateGroup::Pause(sandbox(of))))
            .count()
    };
    assert_eq!(taken(1, 2), 1);
    rate.install(1, [(tenant(), pauses(1))]);
    assert_eq!(taken(1, 1), 0);
    rate.install(1, [(tenant(), pauses(2))]);
    assert_eq!(taken(1, 3), 1);
    assert_eq!(taken(2, 3), 2);
}

#[test]
fn a_refused_pause_says_when_the_next_one_fits() {
    let (rate, clock) = limiter(pauses(2), 4);
    let pause = RateGroup::Pause(sandbox(1));
    assert!(admitted(&rate, pause) && admitted(&rate, pause));
    assert_eq!(
        rate.check(tenant(), pause).verdict,
        RateVerdict::Limited {
            retry_after_secs: 30
        }
    );
    clock.advance_ms(30_000);
    assert!(admitted(&rate, pause));
    assert!(!admitted(&rate, pause), "half a period gives one back");
}

/// How many sandboxes the tenant's pause map holds, and when it is looked through.
fn held(rate: &TenantRate) -> (usize, usize) {
    let table = rate.table.load();
    let tats = table.tenants[&tenant()].pause.as_ref().unwrap().tats.lock();
    (tats.of.len(), tats.prune_at)
}

/// A map by sandbox would grow with every sandbox that was ever paused; and one that holds only
/// sandboxes paused lately is not walked for each pause.
#[test]
fn a_full_pause_map_drops_the_sandboxes_whose_budget_is_full_again() {
    let (rate, clock) = limiter(pauses(60), 1);
    for n in 0..PAUSE_PRUNE_AT + 1 {
        assert!(admitted(&rate, RateGroup::Pause(sandbox(n))));
    }
    assert_eq!(held(&rate), (PAUSE_PRUNE_AT + 1, 2 * PAUSE_PRUNE_AT));
    for n in PAUSE_PRUNE_AT + 1..2 * PAUSE_PRUNE_AT {
        assert!(admitted(&rate, RateGroup::Pause(sandbox(n))));
    }
    clock.advance_ms(9_000);
    assert!(admitted(
        &rate,
        RateGroup::Pause(sandbox(2 * PAUSE_PRUNE_AT))
    ));
    assert_eq!(held(&rate), (1, PAUSE_PRUNE_AT));
}

/// An ID is read from the path before anybody looks whether there is such a sandbox.
#[test]
fn ids_that_a_client_makes_up_fill_no_memory() {
    let limits = RateLimits {
        mutate: Some(budget(1, Some(3))),
        ..pauses(3_600)
    };
    let (rate, clock) = limiter(limits, 1);
    for n in 0..PAUSES_MAX {
        assert!(admitted(&rate, RateGroup::Pause(sandbox(n))), "{n}");
    }
    // Past the bound a pause draws on the budget of the tenant's other changes.
    let more = |n| admitted(&rate, RateGroup::Pause(sandbox(PAUSES_MAX + n)));
    let passed = (0..1_000).filter(|n| more(*n)).count();
    assert_eq!(passed, 3);
    assert_eq!(held(&rate).0, PAUSES_MAX);
    // A sandbox that has an entry keeps its own budget.
    assert!(admitted(&rate, RateGroup::Pause(sandbox(7))));
    assert!(!admitted(&rate, RateGroup::Mutate));
    // The next look comes a second after the last, and drops what is as good as new.
    clock.advance_ms(3_600_000);
    assert!(more(0));
    assert_eq!(held(&rate).0, 1);
}

#[test]
fn a_pause_of_another_tenant_s_sandbox_makes_no_entry() {
    let (rate, _) = limiter(pauses(1), 1);
    let foreign = "ar1-tenant02-0000000000000000000000001-node0001";
    let foreign = RateGroup::Pause(SandboxId::parse(foreign).unwrap());
    for _ in 0..3 {
        assert!(admitted(&rate, foreign));
    }
    assert_eq!(held(&rate).0, 0);
}

fn at_most(create: u32, other: u32) -> RateLimits {
    RateLimits {
        max_in_flight: MaxInFlight { create, other },
        ..RateLimits::default()
    }
}

#[test]
fn a_tenant_has_as_many_requests_open_as_it_may_and_creates_apart() {
    let (rate, _) = limiter(at_most(2, 1), 4);
    let enter = |group| rate.enter(tenant(), group);
    // The bound is each replica's own: it is not divided.
    let first = enter(RateGroup::Create).unwrap();
    let _second = enter(RateGroup::Create).unwrap();
    for _ in 0..3 {
        assert_eq!(enter(RateGroup::Create).unwrap_err(), Crowded::Tenant);
    }
    // Creates that all wait leave the others their room.
    let read = enter(RateGroup::Read).unwrap();
    assert_eq!(enter(RateGroup::Delete).unwrap_err(), Crowded::Tenant);
    drop(read);
    drop(first);
    let _third = enter(RateGroup::Create).unwrap();
    let _delete = enter(RateGroup::Delete).unwrap();
    assert_eq!(enter(RateGroup::Create).unwrap_err(), Crowded::Tenant);
}

#[test]
fn a_reload_changes_the_bound_and_keeps_what_is_open() {
    let (rate, _) = limiter(at_most(2, 2), 1);
    let enter = || rate.enter(tenant(), RateGroup::Create);
    let first = enter().unwrap();
    let second = enter().unwrap();
    rate.install(1, [(tenant(), at_most(1, 2))]);
    assert_eq!(enter().unwrap_err(), Crowded::Tenant);
    drop(first);
    assert_eq!(enter().unwrap_err(), Crowded::Tenant);
    drop(second);
    let _third = enter().unwrap();
    rate.install(1, [(tenant(), at_most(2, 2))]);
    let _fourth = enter().unwrap();
    assert_eq!(enter().unwrap_err(), Crowded::Tenant);
}

#[test]
fn a_replica_has_a_bound_for_all_its_tenants() {
    let rate = TenantRate::new(Arc::new(ManualClock::new(1_000))).with_open_max(2);
    rate.install(1, [(tenant(), at_most(8, 8))]);
    let other = TenantId::parse("tenant02").unwrap();
    let first = rate.enter(tenant(), RateGroup::Create).unwrap();
    let _second = rate.enter(other, RateGroup::Read).unwrap();
    let refused = rate.enter(tenant(), RateGroup::Read).unwrap_err();
    assert_eq!(refused, Crowded::Replica);
    drop(first);
    assert!(rate.enter(tenant(), RateGroup::Read).is_ok());
}
