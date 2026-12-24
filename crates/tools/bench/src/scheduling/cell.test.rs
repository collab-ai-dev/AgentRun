#![allow(clippy::unwrap_used, clippy::expect_used)]

use parking_lot::Mutex;

use crate::cli::CellArgs;
use crate::draw::Span;
use crate::node::Broken;
use crate::report::CellReport;

/// The placement families are the process's: one cell at a time counts in them.
static ONE_CELL: Mutex<()> = Mutex::new(());

const fn ms(min: u64, max: u64) -> Span {
    Span { min, max }
}

/// A small cell in virtual time.
fn cell() -> CellArgs {
    CellArgs {
        scenario: "small".to_owned(),
        nodes: 4,
        schedulers: 1,
        requests: 100,
        rate: 100.0,
        virtual_time: true,
        ..CellArgs::default()
    }
}

fn run(args: &CellArgs) -> CellReport {
    let _one = ONE_CELL.lock();
    crate::run_cell(args).unwrap()
}

/// A run whose own checks hold.
fn sound(args: &CellArgs) -> CellReport {
    let report = run(args);
    assert_eq!(report.failed_checks(), [""; 0], "{}", report.text());
    report
}

#[test]
fn replicas_that_know_nothing_of_each_other_share_the_nodes() {
    let report = sound(&CellArgs {
        schedulers: 2,
        requests: 24,
        ..cell()
    });
    assert_eq!(report.ready, 24);
    assert!(report.admitted_by_node.iter().all(|creates| *creates > 0));
}

#[test]
fn two_runs_of_one_seed_place_alike() {
    let args = CellArgs {
        schedulers: 2,
        requests: 300,
        rate: 300.0,
        lifetime_ms: ms(200, 2_000),
        ..cell()
    };
    let (one, two) = (sound(&args), sound(&args));
    assert_eq!(one.ready, two.ready);
    assert_eq!(one.messages.direct_creates, two.messages.direct_creates);
    assert_eq!(one.throughput.submitted, two.throughput.submitted);
}

#[test]
fn a_simulated_hour_passes_at_once() {
    let began = std::time::Instant::now();
    let report = sound(&CellArgs {
        nodes: 2,
        requests: 10,
        rate: 10.0 / 3_600.0,
        ..cell()
    });
    assert_eq!(report.ready, 10);
    assert!(report.lasted_ms > 3_200_000);
    assert!(began.elapsed().as_secs() < 60);
}

#[test]
fn fill_levels_decide_whether_large_creates_find_room() {
    let of = |low, high| {
        let report = sound(&CellArgs {
            scenario: "fragmentation".to_owned(),
            nodes: 8,
            rate: 100.0,
            fill_low_percent: low,
            fill_high_percent: high,
            lifetime_ms: ms(60_000, 60_000),
            ..cell()
        });
        assert_eq!(report.shapes["small"].ready, 384);
        report.shapes["large"].ready
    };
    // Spread evenly, eight nodes keep 16 vCPUs each: no room for 48.
    assert_eq!(of(100, 100), 0);
    // Packed to nine tenths, 384 vCPUs fill six nodes and part of a seventh.
    assert_eq!(of(0, 90), 1);
    assert_eq!(of(0, 100), 2);
    assert_eq!(of(20, 100), 2);
}

/// A tenant at its admitted limit goes on at every round: no tick is lost to the clock's rounding.
#[test]
fn a_tenant_at_its_admitted_limit_places_that_many_each_round() {
    let report = sound(&CellArgs {
        nodes: 200,
        schedulers: 1,
        tenants: 1,
        rate: 4_000.0,
        duration_ms: Some(3_000),
        max_admitted_operations: 128,
        max_queued_operations: 1_000,
        ..cell()
    });
    // Ten rounds a second, and no create of another caller wakes one.
    assert!(report.ready >= 3 * 1_200, "{}", report.text());
}

#[test]
fn a_cell_without_offers_sends_no_ticket() {
    let args = CellArgs {
        nodes: 2,
        requests: 200,
        rate: 0.0,
        disable_offers: true,
        ..cell()
    };
    let report = sound(&args);
    assert_eq!(report.ready, 200);
    assert_eq!(report.messages.tickets, 0);
    assert_eq!(report.messages.offered_creates, 0);
}

#[test]
fn a_full_cell_serves_waiting_creates_by_offers_as_room_returns() {
    // One replica knows its own charges and lets its queue wait; three find the nodes full.
    let report = sound(&CellArgs {
        nodes: 2,
        schedulers: 3,
        requests: 400,
        rate: 0.0,
        ..cell()
    });
    assert_eq!(report.ready, 400);
    assert!(report.messages.offered_creates > 0, "{}", report.text());
}

#[test]
fn a_node_sells_what_its_factor_says() {
    let of = |factor| {
        let report = sound(&CellArgs {
            nodes: 1,
            requests: 200,
            rate: 0.0,
            oversubscription: factor,
            lifetime_ms: ms(30_000, 30_000),
            ..cell()
        });
        report.ready
    };
    assert_eq!(of(1.0), 64);
    assert_eq!(of(2.0), 128);
}

#[test]
fn a_create_runs_only_where_its_requirement_is_met() {
    let report = sound(&CellArgs {
        scenario: "heterogeneous".to_owned(),
        nodes: 10,
        requests: 400,
        ..cell()
    });
    assert_eq!(report.ready, 400);
    assert!(report.shapes["vector"].ready > 0);
}

#[test]
fn creates_move_past_nodes_that_answer_with_a_fault() {
    let report = sound(&CellArgs {
        requests: 1_000,
        rate: 25.0,
        fault_nodes: 2,
        fault_at_ms: 0,
        fault_ms: 1_000,
        ..cell()
    });
    assert_eq!(report.ready, 1_000, "{}", report.text());
    assert_eq!(report.admitted_twice, 0);
    // The nodes that recovered are used again.
    assert!(report.admitted_by_node[..2].iter().any(|of| *of > 0));
}

#[test]
fn a_budget_below_the_start_time_is_never_ready() {
    let report = sound(&CellArgs {
        requests: 20,
        deadline_ms: 50,
        ready_ms: ms(150, 250),
        ..cell()
    });
    assert_eq!(report.ready, 0);
    assert_eq!(report.failed + report.timed_out, 20);
}

#[test]
fn every_channel_asks_once_for_the_state_a_broken_report_hid() {
    let report = sound(&CellArgs {
        schedulers: 2,
        requests: 48,
        rate: 24.0,
        broken_delta_at_ms: Some(500),
        ..cell()
    });
    assert_eq!(report.ready, 48);
    assert_eq!(report.messages.broken_deltas, 8);
    assert_eq!(report.messages.resyncs, 8);
}

#[test]
fn a_replica_that_hears_no_report_for_a_while_places_all_the_same() {
    let report = sound(&CellArgs {
        schedulers: 2,
        requests: 60,
        rate: 10.0,
        beat_ms: 1_000,
        silence_at_ms: 1_000,
        silence_ms: 4_000,
        ..cell()
    });
    assert_eq!(report.ready, 60, "{}", report.text());
}

#[test]
fn each_delay_is_counted_once() {
    let fastest = |rpc: u64, handling: u64, ready: u64| {
        let report = sound(&CellArgs {
            requests: 10,
            rate: 10.0,
            rpc_delay_ms: ms(rpc, rpc),
            create_delay_ms: ms(handling, handling),
            ready_ms: ms(ready, ready),
            ..cell()
        });
        assert_eq!(report.ready, 10);
        report.latency_ms.unwrap()
    };
    // There and back, and the end of the start pushed after it.
    let links = fastest(20, 0, 0);
    assert!((40.0..80.0).contains(&links.p50), "{links:?}");
    let all = fastest(5, 7, 20);
    assert!((37.0..60.0).contains(&all.p50), "{all:?}");
}

#[test]
fn the_warm_up_is_left_out_of_the_measurement() {
    let report = sound(&CellArgs {
        duration_ms: Some(2_000),
        warmup_ms: 1_000,
        rate: 20.0,
        ..cell()
    });
    assert_eq!(report.submitted, 40);
    assert_eq!(report.throughput.submitted, 20);
}

#[test]
fn a_silent_node_leaves_the_view_and_the_others_keep_placing() {
    let report = sound(&CellArgs {
        nodes: 20,
        requests: 600,
        rate: 20.0,
        beat_ms: 1_000,
        node_loss_percent: 10.0,
        node_loss_at_ms: 5_000,
        deadline_ms: 30_000,
        ..cell()
    });
    assert_eq!(report.lost_nodes, 2);
    assert!(report.lowest_live_nodes <= 18, "{}", report.text());
    assert_eq!(report.ready, 600, "{}", report.text());
    assert!(report.throughput.lowest_ready_second > 0);
}

#[test]
fn a_node_that_joins_takes_creates() {
    let report = sound(&CellArgs {
        nodes: 8,
        requests: 400,
        rate: 50.0,
        node_join_percent: 50.0,
        node_join_at_ms: 2_000,
        ..cell()
    });
    assert_eq!(report.ready, 400);
    assert!(report.admitted_by_node[4..].iter().all(|of| *of > 0));
}

#[test]
fn a_tenant_at_its_running_limit_is_refused_at_once() {
    let report = sound(&CellArgs {
        nodes: 8,
        tenants: 1,
        requests: 400,
        rate: 400.0,
        max_running_sandboxes: 20,
        lifetime_ms: ms(30_000, 30_000),
        ..cell()
    });
    assert!((20..=22).contains(&report.ready), "{}", report.text());
    assert_eq!(report.failed, 400 - report.ready);
}

#[test]
fn a_sandbox_that_ends_early_gives_its_room_back() {
    let args = |early| CellArgs {
        nodes: 1,
        requests: 128,
        rate: 0.0,
        lifetime_ms: ms(20_000, 20_000),
        early_delete_per_mille: early,
        ..cell()
    };
    assert_eq!(sound(&args(0)).ready, 64);
    assert!(sound(&args(1_000)).ready > 100);
}

/// Runtimes of their own, in wall time: what the virtual clock cannot show, that the parts work
/// from several threads.
#[test]
fn a_cell_on_runtimes_of_its_own_places_everything() {
    let report = run(&CellArgs {
        nodes: 7,
        schedulers: 2,
        requests: 80,
        rate: 200.0,
        lifetime_ms: ms(50, 50),
        node_batch: 3,
        node_workers: 1,
        scheduler_workers: 1,
        load_workers: 1,
        virtual_time: false,
        ..cell()
    });
    assert_eq!(report.ready, 80, "{}", report.text());
    assert_eq!(report.admitted_twice, 0);
    let by_node = &report.admitted_by_node;
    assert!(by_node.iter().all(|of| *of > 0), "{by_node:?}");
    // What each node sold is free again.
    assert!(report.drained);
}

/// Each part broken on purpose fails the check that watches it.
#[test]
fn a_broken_part_fails_its_check() {
    let breaks = |broken, args: CellArgs, check: &str| {
        let report = run(&CellArgs {
            broken: Some(broken),
            ..args
        });
        let failed = report.failed_checks();
        assert!(
            failed.iter().any(|name| name.starts_with(check)),
            "{broken:?} failed {failed:?}"
        );
    };
    breaks(
        Broken::NeverReleases,
        cell(),
        "every sandbox ended by its lifetime",
    );
    breaks(
        Broken::ReleasesTwice,
        CellArgs {
            nodes: 1,
            lifetime_ms: ms(500, 1_500),
            ..cell()
        },
        "no node sold more than it has",
    );
    breaks(
        Broken::Oversells,
        CellArgs {
            nodes: 1,
            schedulers: 3,
            requests: 200,
            rate: 0.0,
            ..cell()
        },
        "no node sold more than it has",
    );
    breaks(
        Broken::LosesAnswers,
        CellArgs {
            requests: 400,
            ..cell()
        },
        "every create ended once",
    );
    breaks(
        Broken::ClosedLoop,
        cell(),
        "the generator sent every create in time",
    );
    breaks(
        Broken::FreezesReports,
        // Few enough creates that nothing else is heard of a node.
        CellArgs {
            requests: 10,
            rate: 0.1,
            ..cell()
        },
        "no replica lost sight of a node",
    );
    breaks(
        Broken::IgnoresResync,
        CellArgs {
            requests: 40,
            rate: 10.0,
            broken_delta_at_ms: Some(1_000),
            ..cell()
        },
        "each broken change report was answered by one resync",
    );
}
