use agentrun_node_config::NodeConfiguration;

use super::*;

#[test]
fn the_node_file_gives_the_engine_its_settings() {
    let mut configuration = NodeConfiguration::default();
    configuration.node.max_sandboxes = 100;
    configuration.node.max_concurrent_restores = 7;
    configuration.lifecycle.sweep_interval_secs = 20;
    let settings =
        EngineSettings::from_control(&configuration.control(), 64, Charge::ZERO).unwrap();
    assert_eq!(settings.max_sandboxes, 100);
    assert_eq!(settings.max_concurrent_restores, 7);
    assert_eq!(settings.sweep_interval, Duration::from_secs(20));
    assert_eq!(settings.lanes.starts, 64, "one place for each CPU");
    assert_eq!(settings.lanes.reads, 16);
    assert!(!settings.managed);
    assert_eq!(settings.data_dir, settings.system_dir);
    assert_eq!(
        settings.snapshots_dir(),
        settings.data_dir.join("snapshots")
    );
    assert_eq!(
        settings.unrecorded_kills_dir(),
        settings.run_dir.join("unrecorded-kills")
    );
}

#[test]
fn a_small_host_takes_the_starts_lane_floor() {
    let configuration = NodeConfiguration::default();
    let settings = EngineSettings::from_control(&configuration.control(), 4, Charge::ZERO).unwrap();
    assert_eq!(settings.lanes.starts, 32);
}

#[test]
fn the_node_file_s_mark_range_is_the_node_s_admission_marks() {
    let mut configuration = NodeConfiguration::default();
    let settings = EngineSettings::from_control(&configuration.control(), 4, Charge::ZERO).unwrap();
    assert_eq!(settings.native_marks, (0x8000_0000, 0x8000_0000));
    configuration.network.native.marks = Some("0x10000-0x1ffff".to_owned());
    let settings = EngineSettings::from_control(&configuration.control(), 4, Charge::ZERO).unwrap();
    assert_eq!(settings.native_marks, (0x8001_0000, 0xffff_0000));
}
