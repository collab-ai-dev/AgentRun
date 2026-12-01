use super::*;

#[test]
fn meminfo_is_read_in_bytes() {
    let text =
        "MemTotal:        524288 kB\nMemFree:          1000 kB\nMemAvailable:     262144 kB\n";
    assert_eq!(mem_info(text), (512 << 20, 256 << 20));
    assert_eq!(mem_info(""), (0, 0));
}

#[test]
fn the_load_is_read_in_thousandths() {
    assert_eq!(load1_milli("0.52 0.58 0.59 1/123 4567\n"), 520);
    assert_eq!(load1_milli("12.5 1 1"), 12_500);
    assert_eq!(load1_milli("3 1 1"), 3000);
    assert_eq!(load1_milli(""), 0);
}

#[test]
fn the_uptime_is_read_in_microseconds() {
    assert_eq!(uptime_from("12345.67 9999.00\n"), 12_345_670_000);
    assert_eq!(uptime_from("1.5"), 1_500_000);
    assert_eq!(uptime_from("x"), 0);
}

#[test]
fn the_metrics_name_their_memory_scope_and_the_oom_kills() {
    let record = OomRecord::default();
    record.record(crate::oom::OomKill {
        pid: 3,
        process: "x".to_string(),
        at_unix_ms: 1,
        scope: crate::oom::OomScope::Guest,
        rss_bytes: None,
    });
    let metrics = collect(7, &record);
    assert_eq!(metrics.uptime_us, 7);
    assert_eq!(metrics.oom_kills, 1);
    let value = serde_json::to_value(&metrics).unwrap();
    assert_eq!(value["memory_scope"], "guest_visible_not_host_resident");
    assert_eq!(value["recent_oom_kills"][0]["pid"], 3);
    assert!(value["supervised"].as_array().unwrap().is_empty());
}

#[test]
fn the_guard_report_reads_the_shared_counts() {
    let shared = GuardShared::default();
    shared
        .rescues
        .store(2, std::sync::atomic::Ordering::Release);
    let report = GuardReport::of(&shared);
    assert_eq!(report.rescues, 2);
    assert!(report.early_kill);
}
