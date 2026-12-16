//! The collector's deploy example parses as it stands, and runs dry.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use agentrun_cp_collector::{CollectorConfig, Mode};

const EXAMPLE: &str = include_str!("../../../../deploy/collector.example.toml");

#[test]
fn the_collector_s_deploy_example_parses_and_runs_dry() {
    let config = CollectorConfig::parse(EXAMPLE, Path::new("collector.example.toml")).unwrap();
    assert_eq!(config.collector.mode, Mode::DryRun);
    assert_eq!(config.origin.id(), "cell-a-primary");
    assert!(config.tls.is_some());
}
