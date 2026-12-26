use super::*;
use crate::workload::{Fault, Reports, Scripted};

fn small(workload: Workload, seed: u64) -> SimConfig {
    SimConfig {
        load: Duration::from_secs(6),
        settle: Duration::from_secs(10),
        nodes: 4,
        rate_per_sec: 10,
        ..SimConfig::of(workload, seed)
    }
}

#[test]
fn a_short_run_answers_creates_and_holds_its_invariants() {
    let report = Simulation::new(small(Workload::Scheduling, 1))
        .unwrap()
        .run()
        .unwrap();
    assert!(report.passed(), "{report}");
    assert!(report.stats.arrivals > 0);
    assert!(
        report.stats.outcomes.get("placed").copied().unwrap_or(0) > 0,
        "{report}"
    );
    assert!(report.stats.rounds > 0);
    assert_eq!(report.simulated_ms, 16_000);
}

#[test]
fn one_seed_is_one_run() {
    let a = Simulation::new(small(Workload::Node, 5))
        .unwrap()
        .run()
        .unwrap();
    let b = Simulation::new(small(Workload::Node, 5))
        .unwrap()
        .run()
        .unwrap();
    assert_eq!(a, b);
    let c = Simulation::new(small(Workload::Node, 6))
        .unwrap()
        .run()
        .unwrap();
    assert_ne!(a.digest, c.digest);
}

#[test]
fn a_scripted_fault_hits_its_target_and_heals() {
    let mut config = small(Workload::Scheduling, 2);
    config.scripted = vec![
        Scripted {
            at: Duration::from_secs(1),
            fault: Fault::Crash,
            target: 1,
            length: Duration::from_secs(2),
        },
        Scripted {
            at: Duration::from_secs(1),
            fault: Fault::Silent,
            target: 2,
            length: Duration::from_secs(12),
        },
    ];
    let sim = Simulation::new(config).unwrap();
    let report = sim.run().unwrap();
    assert_eq!(report.stats.crashes, 1);
    assert_eq!(report.stats.silences, 1);
    assert!(
        report.stats.channels_ended >= 1,
        "a silence past the keepalive ends channels"
    );
    assert_eq!(
        report.nodes_up_silent_down,
        (4, 0, 0),
        "every fault heals by the end"
    );
    assert!(report.passed(), "{report}");
}

/// The derived state restarts without its data, and later a node goes silent: the reap ends the
/// node's sandboxes as it does where nothing was lost, although most of them never changed since.
#[test]
fn the_reap_knows_every_deadline_of_a_node_after_the_derived_state_lost_them() {
    let run = |loses: bool| {
        let mut config = small(Workload::Deadline, 4);
        config.faults = crate::workload::Faults::NONE;
        // The reap owner asks every five minutes whether the store still holds what it wrote.
        config.load = Duration::from_secs(510);
        config.scripted = vec![Scripted {
            at: Duration::from_secs(340),
            fault: Fault::Silent,
            target: 0,
            length: Duration::from_secs(150),
        }];
        if loses {
            config.scripted.push(Scripted {
                at: Duration::from_secs(30),
                fault: Fault::DerivedLoss,
                target: 0,
                length: Duration::from_secs(1),
            });
        }
        let report = Simulation::new(config).unwrap().run().unwrap();
        assert!(report.passed(), "{report}");
        report.stats.tombstones
    };
    let kept = run(false);
    assert!(kept > 1, "{kept} tombstones");
    assert_eq!(run(true), kept);
}

#[test]
fn an_invalid_configuration_is_refused_before_the_run() {
    let mut config = small(Workload::Scheduling, 1);
    config.nodes = 0;
    assert!(Simulation::new(config).is_err());
}

#[test]
fn the_admin_settings_pass_the_workers_checks() {
    for workload in Workload::ALL {
        admin_settings(workload).check().unwrap();
    }
}

/// Twice the creates its replicas can take: what waits for an engine grows as long as they arrive,
/// and no node goes stale for it, because a frame counts as it arrives.
#[test]
fn an_overloaded_engine_queues_and_loses_no_node() {
    let config = |rate_per_sec| {
        let mut config = small(Workload::Churn, 3);
        config.faults = crate::workload::Faults::NONE;
        config.nodes = 12;
        config.node_slots = 1_000;
        config.node_vcpus = 1_000;
        config.node_memory_mib = 2_000_000;
        config.replicas = 1;
        config.rate_per_sec = rate_per_sec;
        config.load = Duration::from_secs(10);
        config.settle = Duration::from_secs(40);
        // 100 creates a second fill the engine: 10 ms each, over a turn, its answer and its start.
        config.service = crate::workload::ServiceTime {
            turn_us: 1_000,
            answer_us: 1_000,
            create_us: 8_000,
            report_us: 1_000,
        };
        config
    };
    let calm = Simulation::new(config(25)).unwrap().run().unwrap();
    let pressed = Simulation::new(config(200)).unwrap().run().unwrap();
    assert!(calm.passed(), "{calm}");
    assert!(pressed.passed(), "{pressed}");
    assert!(calm.stats.backlog_largest < 50, "{calm}");
    assert!(pressed.stats.backlog_largest > 200, "{pressed}");
    assert_eq!(calm.stats.live_nodes_lowest, Some(12), "{calm}");
    assert_eq!(pressed.stats.live_nodes_lowest, Some(12), "{pressed}");
}

/// The same creates against nodes that report at every change and at their beat only.
#[test]
fn a_run_states_when_its_nodes_reported() {
    let run = |reports| {
        let mut config = small(Workload::Scheduling, 1);
        config.reports = reports;
        Simulation::new(config).unwrap().run().unwrap()
    };
    let (change, beat) = (run(Reports::OnChange), run(Reports::AtBeat));
    assert!(change.passed(), "{change}");
    assert!(beat.passed(), "{beat}");
    assert_eq!(change.stats.arrivals, beat.stats.arrivals);
    assert!(change.to_string().contains("reports on change"), "{change}");
    assert!(beat.to_string().contains("reports at the beat"), "{beat}");
}
