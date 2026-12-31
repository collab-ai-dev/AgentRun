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
fn a_standalone_node_holds_its_guests_to_the_machine_s_sizes_and_a_managed_one_does_not() {
    let mut configuration = NodeConfiguration::default();
    configuration.machine.max_vcpus = 8;
    configuration.machine.max_mem_mib = 16_384;
    let settings = EngineSettings::from_control(&configuration.control(), 4, Charge::ZERO).unwrap();
    let sizes = settings.sizes;
    for (vcpus, mem_mib, ok) in [
        (1, 128, true),
        (8, 16_384, true),
        (9, 16_384, false),
        (8, 16_385, false),
        (1, 127, false),
    ] {
        let checked = sizes.check("the guest", vcpus, mem_mib);
        assert_eq!(checked.is_ok(), ok, "{vcpus} {mem_mib}");
    }
    let refused = sizes.check("the guest", 9, 512).unwrap_err().to_string();
    assert!(
        refused.contains("the guest has 9 vCPUs: this node runs 1 to 8"),
        "{refused}"
    );
    configuration.node.managed = true;
    let settings = EngineSettings::from_control(&configuration.control(), 4, Charge::ZERO).unwrap();
    assert_eq!(settings.sizes, SizeBounds::ANY);
}

#[test]
fn the_node_file_says_when_the_host_s_memory_is_under_pressure() {
    let mut configuration = NodeConfiguration::default();
    let of = |configuration: &NodeConfiguration| {
        EngineSettings::from_control(&configuration.control(), 4, Charge::ZERO)
            .unwrap()
            .memory_pressure
    };
    assert_eq!(of(&configuration), MemoryPressureSettings::default());
    let memory = &mut configuration.capacity.memory;
    memory.elevated_used_ratio = 0.7;
    memory.elevated_stall_percent = 2.5;
    memory.high_used_ratio = 0.8;
    assert_eq!(
        of(&configuration),
        MemoryPressureSettings {
            elevated_used_ppm: 700_000,
            elevated_stall_centipercent: 250,
            high_used_ppm: 800_000,
        }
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

#[test]
fn a_cold_boot_takes_its_class_age_and_the_nodes_kernel_features() {
    let mut configuration = NodeConfiguration::default();
    configuration.classes.best_effort.reclaim_min_age_ms = 4_000;
    let set = {
        let mut configuration = configuration.clone();
        configuration.machine.page_reporting_order = Some(4);
        EngineSettings::from_control(&configuration.control(), 4, Charge::ZERO).unwrap()
    };
    let line = set.boot_line(SandboxClass::BestEffort);
    assert_eq!(line.page_reporting, PageReporting::Fixed(4));
    configuration
        .vmm
        .firecracker
        .kernel_features
        .lockup_detector = true;
    let mut settings =
        EngineSettings::from_control(&configuration.control(), 4, Charge::ZERO).unwrap();
    assert_eq!(
        settings.boot_line(SandboxClass::LatencySensitive),
        BootLine {
            reclaim_min_age_ms: 30_000,
            kernel_features: KernelFeatures::default(),
            page_reporting: PageReporting::BySize(None),
            network: None,
        }
    );
    settings.guest_base = Some(
        crate::entry::GuestBase::of_node_file(
            &configuration.control(),
            agentrun_node_config::Backend::Firecracker,
            agentrun_vmm_ir::GuestArch::X86_64,
        )
        .unwrap(),
    );
    let line = settings.boot_line(SandboxClass::BestEffort);
    assert_eq!(line.reclaim_min_age_ms, 4_000);
    assert!(line.kernel_features.lockup_detector);
    assert!(!line.kernel_features.cpu_mitigations);
}

#[test]
fn a_restored_guest_is_told_its_class_s_age_and_every_guest_how_often_it_looks() {
    let configuration = NodeConfiguration::default();
    let settings = EngineSettings::from_control(&configuration.control(), 4, Charge::ZERO).unwrap();
    let age = |class| settings.restored_reclaim_age(class);
    assert_eq!(age(SandboxClass::BestEffort), 5_000);
    assert_eq!(age(SandboxClass::LatencySensitive), 30_000);
    assert_eq!(settings.trim_free_lists_secs, 10);
    let mut configuration = NodeConfiguration::default();
    configuration.machine.trim_free_lists_secs = 0;
    let settings = EngineSettings::from_control(&configuration.control(), 4, Charge::ZERO).unwrap();
    assert_eq!(settings.trim_free_lists_secs, 0);
}

#[test]
fn the_lanes_have_one_resolver_and_the_engine_reads_it() {
    let mut configuration = agentrun_node_config::NodeConfiguration::default();
    for cpus in [1, 4, 64, 512] {
        let settings =
            EngineSettings::from_control(&configuration.control(), cpus, Charge::ZERO).unwrap();
        assert_eq!(settings.lanes, LaneBounds::of(&configuration.node, cpus));
    }
    configuration.node.lanes.starts = 5;
    configuration.node.lanes.reads = 0;
    let lanes = LaneBounds::of(&configuration.node, 64);
    assert_eq!((lanes.starts, lanes.reads), (5, 1));
    assert_eq!(
        lanes.total(),
        lanes.reads
            + lanes.ends
            + lanes.mutations
            + lanes.captures
            + lanes.starts
            + lanes.background
            + lanes.versions
    );
}
