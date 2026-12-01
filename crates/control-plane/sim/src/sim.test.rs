use super::*;
use crate::workload::{Fault, Scripted};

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
