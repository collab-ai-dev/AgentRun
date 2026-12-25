use std::time::Duration;

use super::Gauge;
use crate::descriptor::Descriptor;
use crate::family::{MetricFamily, MetricKind, Sample};
use crate::label::LabelSet;

#[derive(Clone, Copy, crate::LabelSet)]
#[label(name = "state")]
enum SandboxState {
    Running,
    Paused,
    Ended,
}

static WAITING: Gauge = Gauge::new(Descriptor::new("agentrun_test_waiting", "Waiting calls."));
static SANDBOXES: Gauge<SandboxState, { SandboxState::CARDINALITY }> =
    Gauge::new(Descriptor::new("agentrun_test_sandboxes", "Rows by state."));
static LAG: Gauge = Gauge::new(Descriptor::new("agentrun_test_lag_seconds", "Lag."));

#[test]
fn an_unlabelled_gauge_goes_up_and_down() {
    WAITING.inc();
    WAITING.inc();
    WAITING.dec();
    WAITING.add(-5);
    assert_eq!(WAITING.value(), -4);
    WAITING.set(7);
    assert_eq!(WAITING.get(()), 7);
    assert_eq!(WAITING.kind(), MetricKind::Gauge);
}

#[test]
fn a_labelled_gauge_keeps_one_cell_per_value() {
    SANDBOXES.with(SandboxState::Running).set(10);
    SANDBOXES.with(SandboxState::Paused).inc();
    SANDBOXES.with(SandboxState::Paused).add(2);
    SANDBOXES.with(SandboxState::Running).dec();
    assert_eq!(SANDBOXES.get(SandboxState::Running), 9);
    assert_eq!(SANDBOXES.get(SandboxState::Paused), 3);
    assert_eq!(SANDBOXES.get(SandboxState::Ended), 0);
    let mut seen = Vec::new();
    SANDBOXES.visit(&mut |series, sample| {
        if let Sample::Gauge(value) = sample {
            seen.push((series, SANDBOXES.label_value(series, 0), value));
        }
    });
    assert_eq!(
        seen,
        vec![(0, "running", 9), (1, "paused", 3), (2, "ended", 0)]
    );
    assert_eq!(SANDBOXES.label_names(), &["state"]);
}

/// What a scrape says of the gauge's only series.
fn scraped(gauge: &'static Gauge) -> String {
    let registry = crate::Registry::new();
    assert!(registry.register(gauge));
    let text = crate::TextEncoder::encode_to_string(&registry);
    let line = text.lines().last().unwrap();
    line.rsplit_once(' ').unwrap().1.to_owned()
}

#[test]
fn a_seconds_gauge_takes_whole_seconds_and_durations() {
    LAG.set(30);
    assert_eq!((LAG.value(), scraped(&LAG)), (30, "30".to_owned()));
    LAG.add(-10);
    assert_eq!((LAG.value(), scraped(&LAG)), (20, "20".to_owned()));
    let now = 1_798_000_000;
    LAG.set(now);
    assert_eq!((LAG.value(), scraped(&LAG)), (now, now.to_string()));
    LAG.set_duration(Duration::from_micros(250));
    assert_eq!((LAG.value(), scraped(&LAG)), (0, "0.00025".to_owned()));
    LAG.set_duration(Duration::MAX);
    assert_eq!(LAG.value(), i64::MAX / 1_000_000_000);
    LAG.set(i64::MAX);
    assert_eq!(LAG.value(), i64::MAX / 1_000_000_000);
    SANDBOXES
        .with(SandboxState::Ended)
        .set_duration(Duration::from_secs(1));
    assert_eq!(SANDBOXES.get(SandboxState::Ended), 1);
    SANDBOXES.with(SandboxState::Ended).set(0);
}
