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
