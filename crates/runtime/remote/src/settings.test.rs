use std::time::Duration;

use agentrun_node_config::{NodeConfiguration, Switch};
use agentrun_remote_reads::ReadTerms;
use agentrun_ublk::DeviceShape;

use super::ProcessSettings;
use crate::bound::ThreadBound;

#[test]
fn the_defaults_of_the_node_file_give_the_design_defaults() {
    let configuration = NodeConfiguration::default();
    let settings = ProcessSettings::from_section(&configuration.remote(), 32);
    assert_eq!(settings.unit.run_dir, configuration.node.run_dir);
    assert_eq!(settings.bounds.device_ring_threads, 64);
    assert_eq!(settings.bounds.peer_serves, 32);
    assert_eq!(settings.keeper.worker_stall, Duration::from_secs(120));
    assert_eq!(settings.driver.disk, DeviceShape::DEFAULT);
    assert_eq!(settings.driver.reads, ReadTerms::default());
    assert_eq!(settings.driver.playback_bytes, 1 << 30);
    assert_eq!(
        settings.body_stall_percent,
        agentrun_origin::ClientSettings::default().body_stall_percent
    );
    assert_eq!(settings.admission.max_requests, 32);
    assert_eq!(settings.admission.concurrency_limit, 8);
    assert_eq!(settings.admission.background_percent, 50);
    assert_eq!(settings.provider.max_read_bytes, 4 << 20);
    assert_eq!(settings.evict_above_percent, 85);
    assert_eq!(settings.refuse_above_percent, 95);
    assert_eq!(settings.measure_every, Duration::from_secs(5));
    assert!(ThreadBound::of(&settings.bounds).unwrap().total() > 0);
}

#[test]
fn the_threads_the_peer_limits_and_the_identity_come_from_the_node_file() {
    let configuration = NodeConfiguration::default();
    let settings = ProcessSettings::from_section(&configuration.remote(), 32);
    assert_eq!(
        (
            settings.bounds.serving_threads,
            settings.bounds.background_threads
        ),
        (16, 2)
    );
    assert_eq!(settings.admission.max_buffered_bytes, 256 << 20);
    assert_eq!(settings.admission.max_consumers, 4_096);
    assert!(settings.allowed_endpoints.is_empty());
    assert_eq!(
        settings.range_identity,
        configuration.node.system_dir.join("range-identity.key")
    );

    let playback = |playback, playback_budget_mib| {
        let mut configuration = NodeConfiguration::default();
        configuration.remote_block.playback = playback;
        configuration.remote_block.playback_budget_mib = playback_budget_mib;
        let settings = ProcessSettings::from_section(&configuration.remote(), 32);
        settings.driver.playback_bytes
    };
    assert_eq!(playback(Switch::On, 64), 64 << 20);
    assert_eq!(playback(Switch::Off, 64), 0);

    let mut configuration = NodeConfiguration::default();
    configuration.remote.serving_threads = 4;
    configuration.remote.background_threads = 1;
    let provider = &mut configuration.remote_block.range_provider;
    provider.limits.max_buffered_bytes = 64 << 20;
    provider.limits.max_consumers = 16;
    provider.allowed_endpoints = vec!["ab".repeat(32)];
    configuration.remote_block.range_identity_path = Some("/etc/agentrun/range.key".into());
    configuration.remote_read.background_peer_first = true;
    let settings = ProcessSettings::from_section(&configuration.remote(), 32);
    assert!(settings.driver.reads.background_peer_first);
    assert_eq!(
        (
            settings.bounds.serving_threads,
            settings.bounds.background_threads
        ),
        (4, 1)
    );
    assert_eq!(settings.admission.max_buffered_bytes, 64 << 20);
    assert_eq!(settings.admission.max_consumers, 16);
    assert_eq!(settings.allowed_endpoints, vec!["ab".repeat(32)]);
    assert_eq!(
        settings.range_identity,
        std::path::PathBuf::from("/etc/agentrun/range.key")
    );
}

#[test]
fn the_remote_keys_reach_the_read_engine() {
    let configuration = NodeConfiguration::default();
    let defaults = ProcessSettings::from_section(&configuration.remote(), 32);
    // Floors of 0 are their defaults; the window budget is in MiB.
    let scheduler = defaults.engine.scheduler;
    assert_eq!(
        (
            scheduler.startup_floor,
            scheduler.memory_fill_floor,
            scheduler.disk_fill_floor,
            scheduler.publish_floor
        ),
        (8, 64, 1, 1)
    );
    assert_eq!(scheduler.demand_ceiling, 1_024);
    assert_eq!(scheduler.background_budget, 128);
    assert_eq!(defaults.engine.window_budget, 512 << 20);
    assert!(defaults.floor_follows);
    assert_eq!(scheduler.floor_rules.window, Duration::from_secs(5));
    assert_eq!(scheduler.floor_rules.queue_percent, 300);

    let mut configuration = NodeConfiguration::default();
    configuration.remote.startup_floor = 16;
    configuration.remote.disk_fill_floor = 2;
    configuration.remote.background_budget = 64;
    configuration.remote.demand_ceiling = 256;
    configuration.remote.window_budget_mib = 128;
    configuration.remote.chain_index_mib = 64;
    configuration.remote.startup_floor_follows = false;
    configuration.remote.floor_window_ms = 2_500;
    configuration.remote.floor_hold_ms = 1_000;
    configuration.remote.floor_raise_percent = 150;
    configuration.remote.floor_cut_percent = 25;
    let settings = ProcessSettings::from_section(&configuration.remote(), 32);
    assert_eq!(settings.bounds.chain_index_bytes(), 64 << 20);
    let scheduler = settings.engine.scheduler;
    // The memory fills' default is what a smaller budget has beside the others' floors.
    assert_eq!(
        (
            scheduler.startup_floor,
            scheduler.memory_fill_floor,
            scheduler.disk_fill_floor
        ),
        (16, 45, 2)
    );
    assert_eq!(
        (scheduler.background_budget, scheduler.demand_ceiling),
        (64, 256)
    );
    assert_eq!(settings.engine.window_budget, 128 << 20);
    assert!(!settings.floor_follows);
    let rules = scheduler.floor_rules;
    assert_eq!(rules.window, Duration::from_millis(2_500));
    assert_eq!(rules.hold, Duration::from_secs(1));
    assert_eq!((rules.raise_percent, rules.cut_percent), (150, 25));
}

/// Every value of `[remote_read]` that is not the default is what the process's brokers and its
/// origin's client get.
#[test]
fn the_remote_read_keys_reach_the_brokers_and_the_client() {
    let mut configuration = NodeConfiguration::default();
    let read = &mut configuration.remote_read;
    read.hedge.enabled = false;
    read.background_peer_first = true;
    read.stream.max_window_bytes = 1 << 20;
    read.stream.readahead = false;
    read.stream.readahead_percent = 40;
    read.body_stall_percent = 80;
    read.guest_read_deadline_secs = 60;
    let settings = ProcessSettings::from_section(&configuration.remote(), 32);
    let terms = ReadTerms {
        hedge: false,
        background_peer_first: true,
        max_window_bytes: 1 << 20,
        readahead: false,
        readahead_percent: 40,
        guest_deadline: Duration::from_secs(60),
    };
    assert_eq!(settings.driver.reads, terms);
    assert_eq!(settings.body_stall_percent, 80);
    // The keeper calls a memory backing hung by the same deadline.
    assert_eq!(settings.keeper.guest_read_deadline, terms.guest_deadline);
}

#[test]
fn the_engine_hedges_at_the_node_file_s_quantile() {
    let configuration = NodeConfiguration::default();
    let defaults = ProcessSettings::from_section(&configuration.remote(), 32);
    assert_eq!(defaults.engine.hedge_quantile, 0.95);

    let mut configuration = NodeConfiguration::default();
    configuration.remote_read.hedge.quantile = 0.9;
    let settings = ProcessSettings::from_section(&configuration.remote(), 32);
    assert_eq!(settings.engine.hedge_quantile, 0.9);
    // The rest of the engine is the node file's as before.
    assert_eq!(settings.engine.scheduler, defaults.engine.scheduler);
}

#[test]
fn the_engine_s_lanes_are_the_permit_classes_the_blocking_threads_count() {
    let configuration = NodeConfiguration::default();
    let settings = ProcessSettings::from_section(&configuration.remote(), 32);
    let (engine, bounds) = (settings.engine, settings.bounds);
    assert_eq!(
        engine.waiting_read_threads as u64,
        bounds.waiting_read_threads
    );
    assert_eq!(
        engine.cache_looks as u64,
        crate::bound::BACKGROUND_CACHE_LOOKS
    );
    assert_eq!(
        engine.guest_cache_writes as u64,
        crate::bound::GUEST_CACHE_WRITES
    );
    assert_eq!(
        engine.background_cache_writes as u64,
        crate::bound::BACKGROUND_CACHE_WRITES
    );
    // Every lane's permits are among the serving runtime's blocking threads.
    let lanes = engine.waiting_read_threads
        + engine.cache_looks
        + engine.guest_cache_writes
        + engine.background_cache_writes;
    assert!(bounds.blocking_threads().unwrap() >= lanes as u64);
}
