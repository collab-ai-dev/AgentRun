//! The states a cell is built for, each brought about on purpose: an idle and a crowded cell, two
//! schedulers over the same nodes, room kept for large creates, a deadline shorter than a start,
//! nodes that fall silent, leave and join, states that do not reach a scheduler, a tenant at its
//! limit. Each run names what it must reach, so that a run which no longer meets its state fails.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::time::Duration;

use agentrun_cp_sim::workload::{Batch, Fault, Faults, Scripted, TenantPlan};
use agentrun_cp_sim::{Report, SimConfig, Simulation, Workload};
use agentrun_scheduling::PlacementSettings;

/// `creates` creates of each of `tenants` tenants, all at once, on `nodes` nodes, and nothing else.
fn at_once(tenants: usize, creates: u32, nodes: usize, seed: u64) -> SimConfig {
    let batches = (0..tenants)
        .map(|tenant| batch(tenant, creates, 0, 0))
        .collect();
    SimConfig {
        tenants: vec![TenantPlan::plain(); tenants],
        batches,
        nodes,
        load: Duration::from_secs(30),
        settle: Duration::from_secs(30),
        dwell_max_ms: 2_000,
        ..SimConfig::of(Workload::Scheduling, seed)
    }
}

fn batch(tenant: usize, creates: u32, at_ms: u64, every_ms: u64) -> Batch {
    Batch {
        at: Duration::from_millis(at_ms),
        tenant,
        creates,
        every: Duration::from_millis(every_ms),
    }
}

fn scripted(fault: Fault, target: usize, at_ms: u64, length_ms: u64) -> Scripted {
    Scripted {
        at: Duration::from_millis(at_ms),
        fault,
        target,
        length: Duration::from_millis(length_ms),
    }
}

fn run(mut config: SimConfig) -> Report {
    config.faults = Faults::NONE;
    let report = Simulation::new(config).unwrap().run().unwrap();
    assert!(report.passed(), "{report}");
    report
}

fn placed(report: &Report) -> u64 {
    report.stats.outcomes.get("placed").copied().unwrap_or(0)
}

fn readings(report: &Report, name: &str) -> u64 {
    let of = &report.stats.pressure_readings;
    of.get(name).copied().unwrap_or(0)
}

/// Nothing is refused, starved or started twice where nothing fails.
#[test]
fn every_create_of_a_sound_cell_is_placed_once_and_each_tenant_gets_its_own() {
    let report = run(at_once(3, 20, 4, 7));
    let stats = &report.stats;
    assert_eq!(placed(&report), 60, "{report}");
    let shares: Vec<u64> = stats.admitted_by_tenant.values().copied().collect();
    assert_eq!(shares, vec![20, 20, 20], "{report}");
    assert_eq!(stats.admitted, 60, "{report}");
}

/// A crowded cell waits on tickets; an idle one sends its creates straight to a node.
#[test]
fn the_pressure_a_replica_reads_decides_how_it_places() {
    // 160 creates of four vCPUs for the 32 of two nodes.
    let mut crowded = at_once(4, 40, 2, 11);
    for tenant in &mut crowded.tenants {
        tenant.vcpus = 4;
    }
    let crowded = run(crowded);
    let (low, high) = (readings(&crowded, "low"), readings(&crowded, "high"));
    assert!(crowded.stats.ticket_dispatches > 0, "{crowded}");
    // A create that finds room just given back goes there; no other is told that room abounds.
    assert!(high > 20, "{high} at high: {crowded}");
    assert_eq!(low, 0, "{crowded}");

    let mut idle = at_once(1, 60, 24, 17);
    // One after another, so that a replica learns what the cell is like.
    idle.batches = vec![batch(0, 60, 1_000, 100)];
    let idle = run(idle);
    assert_eq!(placed(&idle), 60, "{idle}");
    assert!(
        idle.stats.direct_creates > idle.stats.ticket_dispatches,
        "{idle}"
    );
    assert!(readings(&idle, "low") > 0, "{idle}");
}

/// Two schedulers that know nothing of each other never spend a node's room twice.
#[test]
fn two_schedulers_share_the_same_nodes() {
    let mut config = at_once(1, 24, 4, 5);
    config.replicas = 2;
    config.batches = vec![batch(0, 24, 100, 10)];
    let report = run(config);
    assert_eq!(
        (placed(&report), report.stats.admitted),
        (24, 24),
        "{report}"
    );
}

/// Small creates that fill one node after another leave whole nodes for the large ones; creates
/// that spread leave a little room on every node, and none that a large one fits.
#[test]
fn the_fill_levels_keep_room_for_large_creates() {
    let large = |low: u8, high: u8| {
        let small = TenantPlan::plain();
        let big = TenantPlan {
            vcpus: 12,
            mem_mib: 16_384,
            ..small
        };
        let report = run(SimConfig {
            tenants: vec![small, big],
            // Three quarters of the cell in small creates, then two that need most of a node.
            batches: vec![batch(0, 96, 100, 20), batch(1, 2, 10_000, 100)],
            placement: PlacementSettings {
                fill_low_percent: low,
                fill_high_percent: high,
                ..PlacementSettings::default()
            },
            replicas: 1,
            create_timeout_ms: 4_000,
            // Nothing ends while the run looks.
            dwell_max_ms: 1_000,
            ..at_once(1, 0, 8, 3)
        }
        .staying());
        let of = &report.stats.admitted_by_tenant;
        let counts: Vec<u64> = of.values().copied().collect();
        assert_eq!(counts[0], 96, "{report}");
        counts.get(1).copied().unwrap_or(0)
    };
    assert_eq!(large(100, 100), 0, "spread over every node");
    assert_eq!(large(0, 100), 2, "filled one after another");
    assert_eq!(large(20, 100), 2, "filled past a fifth");
}

trait Staying {
    fn staying(self) -> Self;
}

impl Staying for SimConfig {
    /// Every sandbox outlives the run.
    fn staying(mut self) -> Self {
        self.dwell_min_ms = 600_000;
        self.dwell_max_ms = 600_000;
        self.ttl_secs = 3_600;
        self
    }
}

/// Nobody is handed a sandbox after the time it asked for.
#[test]
fn a_deadline_shorter_than_a_start_answers_no_sandbox() {
    let mut config = at_once(1, 60, 4, 13);
    config.create_timeout_ms = 100;
    let report = run(config);
    let late: u64 = (report.stats.placed_latency_ms.iter())
        .filter(|(bucket, _)| **bucket > 128)
        .map(|(_, creates)| creates)
        .sum();
    assert_eq!(late, 0, "{report}");
    assert!(placed(&report) < 60, "{report}");
}

/// Where nodes are full, a create waits on their tickets and takes the room they offer it.
#[test]
fn creates_that_wait_redeem_the_room_that_nodes_offer() {
    let mut config = at_once(4, 40, 2, 19);
    for tenant in &mut config.tenants {
        tenant.vcpus = 4;
    }
    let report = run(config);
    assert!(report.stats.offers_redeemed > 0, "{report}");
    assert_eq!(placed(&report), 160, "{report}");
}

/// A gap in what nodes state is asked about once a node, and placement goes on.
#[test]
fn a_scheduler_that_missed_states_asks_for_the_whole_state_once_a_node() {
    let mut config = at_once(1, 48, 4, 23);
    config.replicas = 2;
    config.batches = vec![batch(0, 48, 100, 50)];
    // A little more than a beat: each node states itself at least once meanwhile.
    config.scripted = (0..2)
        .map(|replica| scripted(Fault::ReplicaMisses, replica, 2_600, 1_100))
        .collect();
    let report = run(config);
    assert!(report.stats.states_missed >= 8, "{report}");
    assert_eq!(report.stats.resyncs, 8, "{report}");
    assert_eq!(placed(&report), 48, "{report}");
}

/// One scheduler hears nothing for longer than a state is believed: its creates wait or go on,
/// and the other replica's never notice.
#[test]
fn a_scheduler_that_hears_nothing_for_seconds_holds_up_no_other() {
    let mut config = at_once(1, 60, 4, 29);
    config.replicas = 2;
    config.batches = vec![batch(0, 60, 1_000, 100)];
    config.scripted = vec![scripted(Fault::ReplicaMisses, 0, 2_000, 4_000)];
    let report = run(config);
    assert!(report.stats.states_missed > 0, "{report}");
    assert_eq!(
        (placed(&report), report.stats.admitted),
        (60, 60),
        "{report}"
    );
}

/// Deletes give their room back: a full cell places more than it holds at once.
#[test]
fn sandboxes_that_are_deleted_make_room() {
    let full = |stays: bool| {
        let mut config = at_once(1, 200, 4, 31);
        config.create_timeout_ms = 8_000;
        if stays {
            config = config.staying();
        }
        placed(&run(config))
    };
    let (kept, deleted) = (full(true), full(false));
    // Four nodes of 16 vCPUs, one each.
    assert_eq!(kept, 64);
    assert!(
        deleted > kept,
        "{deleted} placed with deletes, {kept} without"
    );
}

/// A third of the nodes falls silent for longer than a state is believed: the replicas see that
/// many fewer, and the rest place.
#[test]
fn silent_nodes_leave_the_list_and_the_rest_place() {
    let mut config = at_once(1, 300, 20, 37);
    config.batches = vec![batch(0, 300, 1_000, 90)];
    config.scripted = (0..6)
        .map(|node| scripted(Fault::Silent, node, 2_000, 22_000))
        .collect();
    let report = run(config);
    assert_eq!(report.stats.live_nodes_lowest, Some(14), "{report}");
    assert!(placed(&report) > 280, "{report}");
}

/// A partition shorter than a state is believed takes no node out.
#[test]
fn a_short_partition_loses_no_node_and_no_create() {
    let mut config = at_once(1, 200, 20, 41);
    config.batches = vec![batch(0, 200, 1_000, 40)];
    config.scripted = (0..6)
        .map(|node| scripted(Fault::Silent, node, 3_000, 10_000))
        .collect();
    let report = run(config);
    assert_eq!(report.stats.live_nodes_lowest, Some(20), "{report}");
    assert_eq!(placed(&report), 200, "{report}");
}

/// Nodes that join take creates.
#[test]
fn nodes_that_join_under_load_are_used() {
    let mut config = at_once(1, 400, 20, 43);
    config.batches = vec![batch(0, 400, 1_000, 20)];
    config.scripted = (10..20)
        .map(|node| scripted(Fault::Leave, node, 100, 4_000))
        .collect();
    let report = run(config);
    assert_eq!(report.stats.admitted_by_node.len(), 20, "{report}");
    assert_eq!(placed(&report), 400, "{report}");
}

/// The attempts that a tenant lost with their nodes do not hold its places for ever.
#[test]
fn a_tenant_places_again_after_its_attempts_were_lost_with_their_nodes() {
    let mut config = at_once(1, 0, 10, 47);
    config.tenants[0].max_admitted = 4;
    config.batches = vec![batch(0, 350, 1_000, 100)];
    config.load = Duration::from_secs(40);
    config.scripted = (0..3)
        .map(|node| scripted(Fault::Leave, node, 8_000, 60_000))
        .collect();
    let report = run(config);
    for second in 30..36 {
        let placed = report.stats.placed_at_secs.get(&second);
        assert!(placed.is_some(), "none placed in second {second}: {report}");
    }
}

/// The limit of a tenant's running sandboxes holds within one a scheduler, and what is past it is
/// refused at once instead of at its deadline.
#[test]
fn a_tenant_at_its_running_limit_is_refused_at_once() {
    let mut config = at_once(1, 0, 8, 53).staying();
    config.tenants[0].max_running = 20;
    config.replicas = 2;
    config.batches = vec![batch(0, 400, 1_000, 5)];
    let report = run(config);
    let ready = placed(&report);
    assert!((20..=22).contains(&ready), "{ready} ready: {report}");
    assert_eq!(report.stats.timed_out, 0, "{report}");
}

/// Nodes fall silent with creates on their way to them. Those creates go elsewhere once the silent
/// beats have passed, and with ten times as many beats not before the nodes speak again. No other
/// create waits for them.
#[test]
fn the_silent_beats_decide_when_a_create_leaves_a_lost_node() {
    const SILENT_FROM: u64 = 3;
    let placed_at = |beats: u32| {
        let mut config = at_once(1, 0, 10, 59);
        config.tenants[0].max_admitted = 4;
        config.placement.node_silent_beats = beats;
        config.batches = vec![batch(0, 200, 1_000, 50)];
        config.scripted = (0..3)
            .map(|node| scripted(Fault::Silent, node, SILENT_FROM * 1_000, 60_000))
            .collect();
        let report = run(config);
        assert_eq!(placed(&report), 200, "{report}");
        report.stats.placed_at_secs
    };
    let (usual, patient) = (placed_at(3), placed_at(30));
    // Three beats of five seconds, and the time to find it out.
    let lost = SILENT_FROM + 15;
    let after = |placed: &BTreeMap<u64, u64>, second| -> u64 {
        placed.range(second..).map(|(_, count)| count).sum()
    };
    assert!(after(&usual, lost) > 0, "none was caught: {usual:?}");
    assert_eq!(after(&usual, lost + 3), 0, "{usual:?}");
    assert_eq!(
        after(&patient, lost),
        after(&patient, lost + 3),
        "{patient:?}"
    );
    assert_eq!(after(&patient, lost), after(&usual, lost), "{patient:?}");
}
