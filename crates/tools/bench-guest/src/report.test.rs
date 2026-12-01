use std::time::Duration;

use super::*;

#[test]
fn a_window_reports_nearest_rank_quantiles() {
    let latencies: Vec<Duration> = (1..=100).rev().map(Duration::from_micros).collect();
    let window = ProbeWindow::of("wakeup", 3, latencies, 2);
    assert_eq!(window.samples, 100);
    assert_eq!(window.errors, 2);
    assert_eq!(window.p50_us.round(), 50.0);
    assert_eq!(window.p90_us.round(), 90.0);
    assert_eq!(window.p99_us.round(), 99.0);
    assert_eq!(window.max_us.round(), 100.0);
    assert_eq!(window.mean_us.round(), 51.0);
    let empty = ProbeWindow::of("cpu", 0, Vec::new(), 5);
    assert_eq!(empty.samples, 0);
    assert_eq!(empty.p99_us, 0.0);
    let text = serde_json::to_string(&window).unwrap();
    assert!(text.starts_with("{\"probe\":\"wakeup\",\"window\":3,"));
}
