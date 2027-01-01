use super::*;

fn run(workload: &'static str, round: u32, us: u64) -> Run {
    Run {
        workload,
        round,
        us,
        shadow: None,
    }
}

fn restore(layered_runs: u64, together: usize, load_us: u64) -> Restore {
    Restore {
        layered_runs,
        together,
        round: 0,
        load_us,
        to_agent_us: load_us * 2,
        minor_faults: 0,
        major_faults: 0,
        mappings: 0,
        shadow: None,
        end_us: 7,
    }
}

#[test]
fn the_first_run_and_each_kind_of_restore_have_figures_of_their_own() {
    let report = Report {
        kvm: Kvm {
            modules: vec!["kvm_pvm"],
            host_is_a_guest: true,
        },
        vcpus: 2,
        memory_mib: 1_024,
        boot_args: String::new(),
        vmm_flags: Vec::new(),
        guest_kernel: Vec::new(),
        boot_us: vec![300, 100, 200],
        idle: Memory::default(),
        after_work: Memory::default(),
        runs: vec![
            run("tmpfs_write", 0, 9_000),
            run("tmpfs_write", 1, 1_000),
            run("tmpfs_write", 2, 1_200),
            run("tmpfs_write", 3, 1_100),
        ],
        restores: vec![
            restore(0, 1, 40),
            restore(256, 1, 90),
            restore(0, 1, 20),
            restore(0, 32, 400),
        ],
    };
    let mut metrics = Metrics::default();
    report.figures(&mut metrics);
    let value = |name: &str| metrics.get(name).map(|metric| metric.value);
    assert_eq!(value("boot_to_agent_p50"), Some(200.0));
    assert_eq!(value("tmpfs_write_first"), Some(9_000.0));
    assert_eq!(value("tmpfs_write_p50"), Some(1_100.0));
    assert_eq!(value("restore_0_runs_1_together_load_p50"), Some(20.0));
    assert_eq!(value("restore_0_runs_1_together_load_p99"), Some(40.0));
    assert_eq!(
        value("restore_256_runs_1_together_to_agent_p50"),
        Some(180.0)
    );
    assert_eq!(value("restore_0_runs_32_together_load_p50"), Some(400.0));
    // A host that says nothing of a group has no figure of it.
    assert_eq!(value("idle_shadow_page_tables"), None);
}
