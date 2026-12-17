use super::*;

const BEFORE: &str = r#"
# HELP agentrun_phase_duration_seconds The timed parts of an operation.
# TYPE agentrun_phase_duration_seconds histogram
agentrun_phase_duration_seconds_sum{operation="create",phase="vmm_restore"} 1.5
agentrun_phase_duration_seconds_count{operation="create",phase="vmm_restore"} 3
agentrun_phase_duration_seconds_sum{operation="create",phase="network"} 0.3
agentrun_phase_duration_seconds_count{operation="create",phase="network"} 3
agentrun_process_pool_claims_total 10
"#;

const AFTER: &str = r#"
agentrun_phase_duration_seconds_sum{operation="create",phase="vmm_restore"} 1.75
agentrun_phase_duration_seconds_count{operation="create",phase="vmm_restore"} 4
agentrun_phase_duration_seconds_sum{operation="create",phase="network"} 0.3
agentrun_phase_duration_seconds_count{operation="create",phase="network"} 3
agentrun_phase_duration_seconds_sum{operation="create",phase="guest_ready"} 0.05
agentrun_phase_duration_seconds_count{operation="create",phase="guest_ready"} 1
agentrun_process_pool_claims_total 11 1700000000000
not a series
"#;

#[test]
fn a_scrape_reads_every_series_and_skips_the_rest() {
    let scrape = parse(AFTER);
    assert_eq!(scrape.len(), 7);
    assert_eq!(scrape["agentrun_process_pool_claims_total"], 11.0);
}

#[test]
fn labels_are_read_by_name() {
    let series = r#"agentrun_phase_duration_seconds_sum{operation="create",phase="vmm_restore"}"#;
    assert_eq!(label(series, "phase"), Some("vmm_restore"));
    assert_eq!(label(series, "operation"), Some("create"));
    assert_eq!(label(series, "lane"), None);
    assert_eq!(label(r#"x{a="q\"b",b="c"}"#, "b"), Some("c"));
    assert_eq!(family(series), "agentrun_phase_duration_seconds_sum");
}

#[test]
fn the_phases_of_one_create_are_the_deltas_around_it() {
    let phases = phases(&parse(BEFORE), &parse(AFTER));
    assert_eq!(phases.len(), 2, "{phases:?}");
    let restore = phases["vmm_restore"];
    assert_eq!(restore.count, 1.0);
    assert!((restore.mean_ms() - 250.0).abs() < 1e-9);
    assert!((phases["guest_ready"].mean_ms() - 50.0).abs() < 1e-9);
}

#[test]
fn the_moved_counters_are_summed() {
    let moved = moved(&parse(BEFORE), &parse(AFTER));
    assert_eq!(moved["agentrun_process_pool_claims_total"], 1.0);
}

#[test]
fn a_remote_scrape_merges_beside_the_control_s() {
    let merged = merge(
        parse("a 1\nb 2"),
        parse("b 9\nagentrun_remote_reads_total 4"),
    );
    assert_eq!(merged["b"], 2.0);
    assert_eq!(merged["agentrun_remote_reads_total"], 4.0);
}

const AROUND_BEFORE: &str = r#"
agentrun_phase_duration_seconds_sum{phase="restore"} 1.0
agentrun_phase_duration_seconds_count{phase="restore"} 10
agentrun_phase_duration_seconds_sum{phase="readiness"} 0.5
agentrun_phase_duration_seconds_count{phase="readiness"} 10
agentrun_operation_duration_seconds_sum{operation="sandbox_restore"} 2.0
agentrun_operation_duration_seconds_count{operation="sandbox_restore"} 10
agentrun_process_pool_claims_total{jail="jailed",outcome="hit"} 7
agentrun_process_pool_claims_total{jail="jailed",outcome="miss"} 2
"#;

const AROUND_AFTER: &str = r#"
agentrun_phase_duration_seconds_sum{phase="restore"} 1.012
agentrun_phase_duration_seconds_count{phase="restore"} 11
agentrun_phase_duration_seconds_sum{phase="readiness"} 0.5
agentrun_phase_duration_seconds_count{phase="readiness"} 10
agentrun_phase_duration_seconds_sum{phase="agent_connect"} 0.003
agentrun_phase_duration_seconds_count{phase="agent_connect"} 1
agentrun_operation_duration_seconds_sum{operation="sandbox_restore"} 2.02
agentrun_operation_duration_seconds_count{operation="sandbox_restore"} 11
agentrun_process_pool_claims_total{jail="jailed",outcome="hit"} 8
agentrun_process_pool_claims_total{jail="jailed",outcome="miss"} 2
"#;

fn close(got: Option<std::time::Duration>, ms: f64) -> bool {
    got.is_some_and(|got| (got.as_secs_f64() * 1000.0 - ms).abs() < 1e-6)
}

#[test]
fn a_named_phase_is_read_from_its_phase_or_its_operation() {
    let (before, after) = (parse(AROUND_BEFORE), parse(AROUND_AFTER));
    let named = |name: &str| {
        SNAPSHOT_PHASES
            .iter()
            .find(|phase| phase.name == name)
            .copied()
            .unwrap()
    };
    assert!(close(
        named_phase(&before, &after, &named("vm_start")),
        12.0
    ));
    assert!(close(
        named_phase(&before, &after, &named("agent_connect")),
        3.0
    ));
    assert!(close(named_phase(&before, &after, &named("total")), 20.0));
    assert_eq!(
        named_phase(&before, &after, &named("agent_ready")),
        None,
        "a phase that did not run between the scrapes is not read"
    );
}

#[test]
fn the_named_phases_are_the_reference_s() {
    let names: Vec<&str> = SNAPSHOT_PHASES.iter().map(|phase| phase.name).collect();
    assert_eq!(
        names,
        [
            "vm_start",
            "agent_connect",
            "agent_handshake",
            "agent_ready",
            "total"
        ]
    );
    let names: Vec<&str> = TEMPLATE_PHASES.iter().map(|phase| phase.name).collect();
    assert_eq!(names, ["vm_start", "agent_ready"]);
    assert_eq!(TEMPLATE_PHASES[0].source, PhaseSource::Phase("boot"));
}

#[test]
fn a_boot_is_attributed_to_the_pool_that_served_it() {
    let (before, after) = (parse(AROUND_BEFORE), parse(AROUND_AFTER));
    assert_eq!(pool_served(Some(&before), Some(&after)), PoolServed::Hit);
    let missed = parse(
        r#"agentrun_process_pool_claims_total{jail="jailed",outcome="hit"} 7
agentrun_process_pool_claims_total{jail="jailed",outcome="miss"} 3"#,
    );
    assert_eq!(pool_served(Some(&before), Some(&missed)), PoolServed::Miss);
    let both = parse(
        r#"agentrun_process_pool_claims_total{jail="jailed",outcome="hit"} 8
agentrun_process_pool_claims_total{jail="jailed",outcome="miss"} 3"#,
    );
    assert_eq!(pool_served(Some(&before), Some(&both)), PoolServed::Mixed);
    assert_eq!(
        pool_served(Some(&before), Some(&before)),
        PoolServed::Unattributed
    );
    assert_eq!(pool_served(None, Some(&after)), PoolServed::Unread);
    assert_eq!(PoolServed::Unattributed.as_str(), "unattributed");
}

#[test]
fn a_delta_sums_the_series_of_one_label() {
    let (before, after) = (parse(AROUND_BEFORE), parse(AROUND_AFTER));
    assert_eq!(delta(&before, &after, POOL_CLAIMS, None), 1.0);
    assert_eq!(
        delta(&before, &after, POOL_CLAIMS, Some(("outcome", "miss"))),
        0.0
    );
    assert_eq!(total(&after, POOL_CLAIMS), 10.0);
}

#[test]
fn phases_add_up_over_creates() {
    let mut sum = BTreeMap::new();
    let one = phases(&parse(BEFORE), &parse(AFTER));
    add_phases(&mut sum, one.clone());
    add_phases(&mut sum, one);
    assert_eq!(sum["vmm_restore"].count, 2.0);
    assert!((sum["vmm_restore"].total_ms - 500.0).abs() < 1e-9);
}
