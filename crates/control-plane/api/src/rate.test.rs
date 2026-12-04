use std::sync::Arc;

use agentrun_cp_e2b::{RateGroup, RateVerdict};
use agentrun_identity::{SandboxId, TenantId};

use super::*;
use crate::clock::ManualClock;
use crate::config::{PauseBudget, RateBudget, RateLimits, RateMode};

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
    for _ in 0..5 {
        let decision = rate.check(tenant(), RateGroup::List);
        assert_eq!(
            decision,
            RateDecision::UNLIMITED,
            "no header, never a refusal"
        );
    }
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
