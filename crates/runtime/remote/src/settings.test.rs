use std::time::Duration;

use agentrun_node_config::NodeConfiguration;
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
    assert!(!settings.driver.background_peer_first);
    assert_eq!(settings.admission.max_requests, 32);
    assert_eq!(settings.admission.concurrency_limit, 8);
    assert_eq!(settings.admission.background_percent, 50);
    assert_eq!(settings.provider.max_read_bytes, 4 << 20);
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
    assert!(settings.driver.background_peer_first);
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
