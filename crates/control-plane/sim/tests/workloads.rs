//! Each workload of the simulator, run short with its faults, and the scenarios each one is
//! about: the reap's tombstones under a long silence, the tenure under a crashed holder and a
//! store outage, the quota under derived-state outages, weighted fairness, warm stock kept to
//! its profiles. Every run checks every invariant after every step; one seed is one run.
//!
//! The last tests replay, from one seed each, runs in which the simulator found a defect of the
//! placement engine; each asserts the right behavior.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use agentrun_cp_sim::workload::{Episodes, Fault, Faults, Scripted, TenantPlan};
use agentrun_cp_sim::{Report, SimConfig, Simulation, Workload};

fn run(config: SimConfig) -> Report {
    Simulation::new(config).unwrap().run().unwrap()
}

fn short(workload: Workload, seed: u64) -> SimConfig {
    SimConfig {
        load: Duration::from_secs(20),
        settle: Duration::from_secs(40),
        ..SimConfig::of(workload, seed)
    }
}

/// Runs `workload` short with its faults: every invariant holds, and every part of the cell
/// worked.
fn holds(workload: Workload, seed: u64) -> Report {
    let report = run(short(workload, seed));
    assert!(report.passed(), "{report}");
    assert!(report.stats.arrivals > 0, "{report}");
    let answered: u64 = report.stats.outcomes.values().sum();
    assert!(answered > 0, "{report}");
    assert!(report.stats.admin_rounds > 0, "{report}");
    // The reap master counts for the tenants with an approximate quota, where there are any.
    let counted = report.stats.quota_granted + report.stats.quota_full > 0;
    assert!(!counted || report.stats.reconciles > 0, "{report}");
    report
}

#[test]
fn the_deadline_workload_holds_every_invariant() {
    let report = holds(Workload::Deadline, 1);
    assert!(report.stats.silences > 0, "{report}");
}

#[test]
fn the_node_workload_holds_every_invariant() {
    let report = holds(Workload::Node, 1);
    assert!(report.stats.crashes + report.stats.silences > 0, "{report}");
    assert!(report.stats.lost_replies > 0, "{report}");
}

#[test]
fn the_churn_workload_holds_every_invariant() {
    // About a run in four has a node that leaves; which one moves with every change of a loop.
    let leaves = |seed| holds(Workload::Churn, seed).stats.leaves > 0;
    assert!((1..=16).any(leaves), "no run had a node that leaves");
}

#[test]
fn the_quota_workload_holds_every_invariant() {
    let report = holds(Workload::Quota, 1);
    assert!(report.stats.quota_full > 0, "{report}");
}

#[test]
fn the_store_workload_holds_every_invariant() {
    let report = holds(Workload::Store, 1);
    assert!(
        report.store_calls.1 > 0,
        "the store refused calls: {report}"
    );
}

#[test]
fn the_scheduling_workload_holds_every_invariant() {
    let report = holds(Workload::Scheduling, 1);
    assert!(report.stats.ticket_dispatches > 0, "{report}");
}

#[test]
fn the_warm_workload_holds_every_invariant() {
    let report = holds(Workload::Warm, 1);
    assert!(report.stats.stock_builds > 0, "{report}");
}

/// A node dies while its tenants press their quota, and a reconcile comes between a charge and its
/// sandbox: whether a run looks after every step or once a second, what the reconcile could not
/// count is excused, also once the next one counts it.
#[test]
fn what_a_reconcile_came_too_early_for_is_no_excess() {
    for check_every_step in [true, false] {
        let report = run(SimConfig {
            nodes: 12,
            rate_per_sec: 20,
            load: Duration::from_secs(62),
            settle: Duration::from_secs(20),
            check_every_step,
            ..SimConfig::of(Workload::Warm, 5_001)
        });
        assert!(report.passed(), "{report}");
        assert!(report.stats.quota_full > 0, "{report}");
    }
}

/// Nodes fall silent while a tenant is at its quota. One comes back with a sandbox whose create
/// went on to another node; one is away for a moment, with sandboxes that the last reconcile
/// counted past the bound; one is counted by a roster that is almost three beats old.
#[test]
fn a_node_that_speaks_again_takes_no_tenant_past_its_quota() {
    for seed in [20_818_150, 20_818_395, 20_818_130] {
        for check_every_step in [true, false] {
            let report = run(SimConfig {
                load: Duration::from_secs(55),
                settle: Duration::from_secs(20),
                check_every_step,
                ..SimConfig::of(Workload::Store, seed)
            });
            assert!(report.passed(), "{report}");
            assert!(report.stats.silences > 0, "{report}");
            assert!(report.stats.quota_full > 0, "{report}");
        }
    }
}

#[test]
fn one_seed_replays_one_run() {
    for workload in Workload::ALL {
        let config = SimConfig {
            load: Duration::from_secs(10),
            settle: Duration::from_secs(10),
            ..SimConfig::of(workload, 11)
        };
        let first = run(config.clone());
        let second = run(config.clone());
        assert_eq!(first, second, "{workload}");
        let other = run(SimConfig { seed: 12, ..config });
        assert_ne!(first.digest, other.digest, "{workload}");
    }
}

#[test]
fn the_reap_writes_tombstones_only_for_expired_sandboxes_of_a_node_silent_past_eviction() {
    // The silence starts once the deadline mirror holds the node's rows, and outlasts the
    // eviction window plus a sandbox's life and the snapshot interval.
    let config = SimConfig {
        load: Duration::from_secs(140),
        settle: Duration::from_secs(20),
        faults: Faults::NONE,
        scripted: vec![Scripted {
            at: Duration::from_secs(30),
            fault: Fault::Silent,
            target: 2,
            length: Duration::from_secs(100),
        }],
        rate_per_sec: 6,
        ..SimConfig::of(Workload::Deadline, 2)
    };
    let report = run(config);
    assert!(report.passed(), "{report}");
    assert!(report.stats.probes_unanswered > 0, "{report}");
    assert!(report.stats.tombstones > 0, "{report}");
}

#[test]
fn a_short_silence_writes_no_tombstone() {
    let config = SimConfig {
        load: Duration::from_secs(60),
        settle: Duration::from_secs(30),
        faults: Faults::NONE,
        scripted: vec![Scripted {
            at: Duration::from_secs(5),
            fault: Fault::Silent,
            target: 1,
            length: Duration::from_secs(40),
        }],
        rate_per_sec: 6,
        ..SimConfig::of(Workload::Deadline, 3)
    };
    let report = run(config);
    assert!(report.passed(), "{report}");
    assert_eq!(report.stats.tombstones, 0, "{report}");
}

#[test]
fn the_tenure_moves_when_its_holder_crashes_and_never_has_two_holders() {
    let config = SimConfig {
        load: Duration::from_secs(90),
        settle: Duration::from_secs(30),
        faults: Faults {
            admin_crash: Episodes::NONE,
            store_outage: Episodes::NONE,
            ..SimConfig::of(Workload::Store, 4).faults
        },
        scripted: vec![
            Scripted {
                at: Duration::from_secs(10),
                fault: Fault::AdminCrash,
                target: 0,
                length: Duration::from_secs(40),
            },
            Scripted {
                at: Duration::from_secs(60),
                fault: Fault::StoreOutage,
                target: 0,
                length: Duration::from_secs(20),
            },
        ],
        ..SimConfig::of(Workload::Store, 4)
    };
    let report = run(config);
    assert!(report.passed(), "{report}");
    assert!(report.tenures.len() >= 2, "{report}");
    let holders: std::collections::BTreeSet<&String> = report.tenures.values().collect();
    assert!(
        holders.len() >= 2,
        "the other worker took the tenure: {report}"
    );
    assert!(report.store_calls.1 > 0, "{report}");
}

#[test]
fn the_quota_holds_within_its_margin_through_derived_outages_and_replica_crashes() {
    let report = run(SimConfig {
        load: Duration::from_secs(45),
        settle: Duration::from_secs(30),
        ..SimConfig::of(Workload::Quota, 5)
    });
    assert!(report.passed(), "{report}");
    assert!(
        report.stats.quota_full > 0,
        "the tenants press their limits: {report}"
    );
    assert!(
        report.stats.quota_unanswered > 0,
        "the derived state failed: {report}"
    );
    assert!(report.quota_excess.values().all(|e| *e == 0), "{report}");
}

#[test]
fn the_fair_shares_follow_the_weights() {
    let report = run(SimConfig {
        load: Duration::from_secs(40),
        settle: Duration::from_secs(10),
        ..SimConfig::of(Workload::Scheduling, 3)
    });
    assert!(report.passed(), "{report}");
    let means = report.fairness.means();
    assert!(report.fairness.samples >= 20, "{report}");
    assert_eq!(means.len(), 4, "every tenant was backlogged: {report}");
    let max = *means.values().max().unwrap();
    let min = *means.values().min().unwrap();
    // Weighted dominant shares of tenants backlogged at every replica stay within a quarter.
    assert!(max * 4 <= min * 5, "{means:?}");
}

#[test]
fn warm_stock_is_kept_to_its_profiles_and_taken_first() {
    // The settle outlasts the controller's backoff of a profile whose creates met its quota.
    let report = run(SimConfig {
        faults: Faults::NONE,
        ..SimConfig::of(Workload::Warm, 2)
    });
    assert!(report.passed(), "{report}");
    assert!(report.stats.taken > 0, "{report}");
    assert!(report.stats.stock_builds > 0, "{report}");
    let mut counts: Vec<u64> = report.warm_idle.values().copied().collect();
    counts.sort_unstable();
    assert_eq!(
        counts,
        vec![3, 6],
        "the controller refilled each profile: {report}"
    );
}

/// A tenant whose profile keeps `count` and who creates nothing, beside one that creates: what
/// changes the stock is the warm controller alone.
fn kept_stock(count: u32, load: Duration, seed: u64) -> SimConfig {
    let base = SimConfig::of(Workload::Warm, seed);
    SimConfig {
        tenants: vec![
            TenantPlan {
                warm_count: count,
                arrivals: 0,
                ..TenantPlan::plain()
            },
            TenantPlan::plain(),
        ],
        rate_per_sec: 1,
        load,
        settle: Duration::from_secs(60),
        faults: Faults::NONE,
        ..base
    }
}

fn idle(report: &Report) -> u64 {
    report.warm_idle.values().sum()
}

/// One answer in five says that the template is not ready, and the holder changes in between.
#[test]
fn a_source_that_is_refused_now_and_then_costs_no_stock() {
    let mut config = kept_stock(6, Duration::from_secs(500), 1);
    config.admins = 2;
    config.faults.source_refused_ppm = 200_000;
    config.scripted = (0..2)
        .map(|target| Scripted {
            at: Duration::from_secs(200 + 60 * target),
            fault: Fault::AdminCrash,
            target: target as usize,
            length: Duration::from_secs(40),
        })
        .collect();
    let report = run(config);
    assert!(report.passed(), "{report}");
    let stats = &report.stats;
    assert_eq!((stats.stock_builds, stats.stock_killed), (6, 0), "{report}");
    assert_eq!(idle(&report), 6, "{report}");
}

/// The worker hears no node for ten minutes: every stock looks empty, and it builds none again.
#[test]
fn a_worker_that_hears_no_node_builds_no_stock() {
    let mut config = kept_stock(6, Duration::from_secs(700), 2);
    config.scripted = vec![Scripted {
        at: Duration::from_secs(60),
        fault: Fault::AdminDeaf,
        target: 0,
        length: Duration::from_secs(600),
    }];
    let report = run(config);
    assert!(report.passed(), "{report}");
    let stats = &report.stats;
    // Stock past the renewal age is renewed once the worker hears the nodes again.
    let renewed = stats.stock_killed;
    assert_eq!(stats.stock_builds, 6 + renewed, "{report}");
    assert!(renewed <= 6, "{report}");
    assert_eq!(idle(&report), 6, "{report}");
}

/// Stock is renewed once an age, not once a round.
#[test]
fn an_hour_renews_each_sandbox_once_in_its_age() {
    let config = SimConfig {
        check_every_step: false,
        ..kept_stock(5, Duration::from_secs(3_600), 3)
    };
    let report = run(config);
    assert!(report.passed(), "{report}");
    // The renewal age of a run is 600 s.
    let ages = 3_660_u64.div_ceil(600);
    let builds = report.stats.stock_builds;
    assert!(builds > 5 * 4 && builds <= 5 * ages + 1, "{report}");
    // A renewal builds the new one before it ends the old one, so the run may end between them.
    assert!((5..=6).contains(&idle(&report)), "{report}");
}

/// A node that drains holds stock nobody can take: it is built elsewhere within a minute.
#[test]
fn the_stock_of_a_draining_node_is_built_elsewhere() {
    let mut config = kept_stock(12, Duration::from_secs(200), 4);
    config.nodes = 3;
    config.scripted = vec![Scripted {
        at: Duration::from_secs(60),
        fault: Fault::Drain,
        target: 1,
        length: Duration::from_secs(120),
    }];
    let report = run(config);
    assert!(report.passed(), "{report}");
    let stats = &report.stats;
    assert!(stats.stock_builds > 12, "{report}");
    assert_eq!(stats.stock_builds - stats.stock_killed, 12, "{report}");
    assert_eq!(idle(&report), 12, "{report}");
}

/// After a channel ends and is redialled, the engine asks about every create with no end, a
/// create its node took (`creating`) whose `create_settled` went with the old channel among them.
#[test]
fn a_create_accepted_before_its_channel_ended_is_asked_after_the_redial() {
    let report = run(SimConfig::of(Workload::Node, 4));
    assert!(report.passed(), "{report}");
}

/// A `creating` attempt on an incarnation the membership replaced ends, and its local charge no
/// longer waits for a report of that incarnation.
#[test]
fn a_creating_charge_on_a_crashed_node_is_released() {
    let report = run(SimConfig::of(Workload::Warm, 4));
    assert!(report.passed(), "{report}");
}

/// A caller that leaves while an offer is redeemed is answered with the redeem's node in its
/// ledger; a `ready` answer to the attempt's cancel is killed as a stray; and past the deadline
/// the attempt is cancelled until its node answers, not again every round.
#[test]
fn a_create_cancelled_during_its_redeem_leaves_no_sandbox() {
    let report = run(SimConfig::of(Workload::Node, 1));
    assert!(report.passed(), "{report}");
}

/// A create moved on from a silent node and was answered elsewhere; its replica crashed before the
/// node spoke again. Nobody is left who knows of the first sandbox: it lives until its expiry, and
/// the run counts it. The same run without the crash leaves none, because the replica tells the
/// node as soon as it speaks.
#[test]
fn a_second_sandbox_outlives_only_a_replica_that_died_before_its_node_spoke() {
    let run = |crash: bool| {
        // Half the cell goes silent under many starts: some are under way on it at that moment.
        let mut scripted: Vec<Scripted> = (0..4)
            .map(|target| Scripted {
                at: Duration::from_secs(5),
                fault: Fault::Silent,
                target,
                length: Duration::from_secs(40),
            })
            .collect();
        if crash {
            scripted.push(Scripted {
                at: Duration::from_secs(35),
                fault: Fault::ReplicaCrash,
                target: 0,
                length: Duration::from_secs(2),
            });
        }
        run(SimConfig {
            load: Duration::from_secs(48),
            settle: Duration::from_secs(25),
            faults: Faults::NONE,
            scripted,
            replicas: 1,
            rate_per_sec: 60,
            node_vcpus: 1_000,
            node_memory_mib: 2_000_000,
            node_slots: 1_000,
            check_every_step: false,
            ..SimConfig::of(Workload::Churn, 2)
        })
    };
    let (told, untold) = (run(false), run(true));
    assert!(told.passed(), "{told}");
    assert!(told.stats.cancels > 0, "{told}");
    assert_eq!(told.stats.orphans_of_dead_replicas, 0, "{told}");
    assert!(untold.passed(), "{untold}");
    assert!(untold.stats.orphans_of_dead_replicas > 0, "{untold}");
}
