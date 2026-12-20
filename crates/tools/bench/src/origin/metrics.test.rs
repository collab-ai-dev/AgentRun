use crate::levels::metrics::parse;

use super::*;

#[test]
fn the_columns_sum_kinds_and_take_the_burst_s_growth() {
    let before = parse(
        "agentrun_remote_fetched_bytes_total{kind=\"memory\"} 100\n\
         agentrun_remote_fetched_bytes_total{kind=\"rootfs\"} 10\n\
         agentrun_remote_source_attempts_total{kind=\"memory\"} 1\n",
    );
    let after = parse(
        "agentrun_remote_fetched_bytes_total{kind=\"memory\"} 400\n\
         agentrun_remote_fetched_bytes_total{kind=\"rootfs\"} 30\n\
         agentrun_remote_source_attempts_total{kind=\"memory\"} 5\n\
         agentrun_remote_single_flight_waits_total{kind=\"fill\"} 7\n",
    );
    let control_before = parse("agentrun_startup_fill_checkpoints{state=\"ready\"} 1\n");
    let control_after = parse(
        "agentrun_startup_fill_checkpoints{state=\"ready\"} 4\n\
         agentrun_startup_fill_checkpoints{state=\"filling\"} 2\n",
    );
    let reduced = reduce((&control_before, &control_after), (&before, &after));
    assert_eq!(reduced["bytes_fetched"], 320.0);
    assert_eq!(reduced["requests"], 4.0);
    assert_eq!(
        reduced["joined"], 7.0,
        "a family absent before grew from zero"
    );
    assert_eq!(reduced["startup_checkpoints_ready"], 4.0);
    assert!(
        !reduced.contains_key("hedges"),
        "a family not published is left out"
    );
    assert_eq!(ready_checkpoints(&control_after), 4.0);
}

#[test]
fn the_pager_and_the_memory_open_stages_are_columns_of_the_remote_process() {
    let before = parse(
        "agentrun_pager_faults_total 10\n\
         agentrun_pager_pages_served_total 100\n\
         agentrun_remote_backing_open_wait_micros_total 1000\n\
         agentrun_remote_unanswered_seconds 0\n",
    );
    let after = parse(
        "agentrun_pager_faults_total 25\n\
         agentrun_pager_pages_served_total 400\n\
         agentrun_pager_zero_pages_total 7\n\
         agentrun_remote_backing_open_wait_micros_total 4500\n\
         agentrun_remote_unanswered_seconds 2\n",
    );
    let empty = parse("");
    let reduced = reduce((&empty, &empty), (&before, &after));
    assert_eq!(reduced["pager_faults"], 15.0);
    assert_eq!(reduced["pager_pages_served"], 300.0);
    assert_eq!(reduced["pager_zero_pages"], 7.0);
    assert_eq!(reduced["backing_open_wait_us"], 3500.0);
    assert_eq!(
        reduced["unanswered_seconds"], 2.0,
        "a gauge is read after the burst"
    );
}
