use super::*;

fn stock(entries: &[(&str, u64)]) -> Vec<(String, u64)> {
    entries
        .iter()
        .map(|(name, held)| ((*name).to_owned(), *held))
        .collect()
}

#[test]
fn stock_held_beside_a_level_is_named() {
    let held = stock(&[("levels", 4), ("other", 2), ("empty", 0)]);
    let elsewhere = held_elsewhere(&held, None);
    let names: Vec<&str> = elsewhere.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["levels", "other"]);
}

#[test]
fn the_run_s_own_profile_is_not_held_against_it() {
    let held = stock(&[("levels", 4), ("other", 2)]);
    let elsewhere = held_elsewhere(&held, Some("levels"));
    let names: Vec<&str> = elsewhere.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["other"]);
    assert!(held_elsewhere(&stock(&[("levels", 4)]), Some("levels")).is_empty());
}

#[test]
fn a_profile_that_holds_nothing_is_no_stock() {
    assert!(held_elsewhere(&stock(&[("idle", 0)]), None).is_empty());
    assert!(held_elsewhere(&[], None).is_empty());
}

#[test]
fn the_stock_series_are_the_pools_stocks_and_leaves() {
    let scrape = metrics::parse(
        r#"agentrun_process_pool_available{jail="jailed"} 3
agentrun_process_pool_claims_total{jail="jailed",outcome="hit"} 9
agentrun_jail_stock{state="ready"} 5
agentrun_vmm_cgroup_leaves_made_inline_total 1
agentrun_remote_device_stock_available{shape="memory"} 7
agentrun_lane_running{lane="starts"} 2"#,
    );
    let stocks = stocks(&scrape);
    let names: Vec<&str> = stocks.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            r#"agentrun_jail_stock{state="ready"}"#,
            r#"agentrun_process_pool_available{jail="jailed"}"#,
            r#"agentrun_remote_device_stock_available{shape="memory"}"#,
        ]
    );
}

#[test]
fn the_pool_s_ready_processes_are_summed_over_its_jails() {
    let scrape = metrics::parse(
        r#"agentrun_process_pool_available{jail="jailed"} 3
agentrun_process_pool_available{jail="isolated"} 2"#,
    );
    assert_eq!(pool_available(&scrape), Some(5.0));
    assert_eq!(pool_available(&metrics::parse("other 1")), None);
}
