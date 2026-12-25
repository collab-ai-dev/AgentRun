use std::time::Duration;

use super::{TextEncoder, decimal_digits, write_signed, write_unsigned};
use crate::counter::{Counter, ShardedCounter};
use crate::descriptor::Descriptor;
use crate::family::{MetricFamily, MetricKind, Sample};
use crate::gauge::Gauge;
use crate::histogram::Histogram;
use crate::label::LabelSet;
use crate::registry::Registry;

#[derive(Clone, Copy, crate::LabelSet)]
enum Lane {
    Reads,
    #[label(value = "a\"b\\c\nd")]
    Odd,
}

const WAIT_EDGES: [f64; 3] = [0.001, 0.01, 0.1];
const LANE_EDGES: [f64; 2] = [0.5, 1.0];

static REQUESTS: Counter = Counter::new(Descriptor::new(
    "agentrun_enc_requests_total",
    "Requests answered.\nSecond line with a \\ backslash and \"quotes\".",
));
static HTTP: ShardedCounter<16> = ShardedCounter::new(Descriptor::new(
    "agentrun_enc_http_requests_total",
    "HTTP requests answered.",
));
static RUNNING: Gauge<Lane, { Lane::CARDINALITY }> = Gauge::new(Descriptor::new(
    "agentrun_enc_lane_running",
    "Calls running in each lane.",
));
static LANE_WAIT: Histogram<2, Lane, { Lane::CARDINALITY }> = Histogram::new(
    Descriptor::new(
        "agentrun_enc_lane_wait_seconds",
        "Each call's wait for its lane.",
    ),
    &LANE_EDGES,
);
static WAIT: Histogram<3> = Histogram::new(
    Descriptor::new("agentrun_enc_wait_seconds", "Waits."),
    &WAIT_EDGES,
);

const EXPECTED: &str = r#"# HELP agentrun_enc_http_requests_total HTTP requests answered.
# TYPE agentrun_enc_http_requests_total counter
agentrun_enc_http_requests_total 5
# HELP agentrun_enc_lane_running Calls running in each lane.
# TYPE agentrun_enc_lane_running gauge
agentrun_enc_lane_running{lane="reads"} 3
agentrun_enc_lane_running{lane="a\"b\\c\nd"} -2
# HELP agentrun_enc_lane_wait_seconds Each call's wait for its lane.
# TYPE agentrun_enc_lane_wait_seconds histogram
agentrun_enc_lane_wait_seconds_bucket{lane="reads",le="0.5"} 1
agentrun_enc_lane_wait_seconds_bucket{lane="reads",le="1"} 1
agentrun_enc_lane_wait_seconds_bucket{lane="reads",le="+Inf"} 2
agentrun_enc_lane_wait_seconds_sum{lane="reads"} 3.25
agentrun_enc_lane_wait_seconds_count{lane="reads"} 2
agentrun_enc_lane_wait_seconds_bucket{lane="a\"b\\c\nd",le="0.5"} 0
agentrun_enc_lane_wait_seconds_bucket{lane="a\"b\\c\nd",le="1"} 0
agentrun_enc_lane_wait_seconds_bucket{lane="a\"b\\c\nd",le="+Inf"} 0
agentrun_enc_lane_wait_seconds_sum{lane="a\"b\\c\nd"} 0
agentrun_enc_lane_wait_seconds_count{lane="a\"b\\c\nd"} 0
# HELP agentrun_enc_requests_total Requests answered.\nSecond line with a \\ backslash and "quotes".
# TYPE agentrun_enc_requests_total counter
agentrun_enc_requests_total 7
# HELP agentrun_enc_wait_seconds Waits.
# TYPE agentrun_enc_wait_seconds histogram
agentrun_enc_wait_seconds_bucket{le="0.001"} 1
agentrun_enc_wait_seconds_bucket{le="0.01"} 3
agentrun_enc_wait_seconds_bucket{le="0.1"} 3
agentrun_enc_wait_seconds_bucket{le="+Inf"} 4
agentrun_enc_wait_seconds_sum 2.0105
agentrun_enc_wait_seconds_count 4
# HELP agentrun_metrics_name_conflicts_total Families not registered because a family registered before them holds their name or one of their sample names
# TYPE agentrun_metrics_name_conflicts_total counter
agentrun_metrics_name_conflicts_total 0
"#;

#[test]
fn the_text_is_sorted_escaped_and_exact() {
    let registry = Registry::new();
    assert!(registry.register(&WAIT));
    assert!(registry.register(&REQUESTS));
    assert!(registry.register(&LANE_WAIT));
    assert!(registry.register(&RUNNING));
    assert!(registry.register(&HTTP));

    REQUESTS.add(7);
    for _ in 0..5 {
        HTTP.inc();
    }
    RUNNING.with(Lane::Reads).set(3);
    RUNNING.with(Lane::Odd).set(-2);
    LANE_WAIT
        .with(Lane::Reads)
        .observe_duration(Duration::from_millis(250));
    LANE_WAIT
        .with(Lane::Reads)
        .observe_duration(Duration::from_secs(3));
    WAIT.observe_duration(Duration::from_micros(500));
    WAIT.observe_duration(Duration::from_millis(5));
    WAIT.observe_duration(Duration::from_millis(5));
    WAIT.observe_duration(Duration::from_secs(2));

    let mut encoder = TextEncoder::new();
    assert_eq!(encoder.encode(&registry), EXPECTED);
    // A second encode reuses the buffer and writes the same text.
    assert_eq!(encoder.encode(&registry), EXPECTED);
    assert_eq!(TextEncoder::encode_to_string(&registry), EXPECTED);
}

static BUSY: Counter = Counter::new(Descriptor::new(
    "agentrun_enc_busy_seconds_total",
    "Busy time.",
));
static DRIFT: Gauge =
    Gauge::new(Descriptor::new("agentrun_enc_drift_milliseconds", "Drift.").with_scale(1000));
static BINARY: Gauge = Gauge::new(
    Descriptor::new(
        "agentrun_enc_binary_ratio",
        "A scale that is not a power of ten.",
    )
    .with_scale(1024),
);
static UNSEEN: Counter = Counter::new(Descriptor::new(
    "agentrun_enc_unseen_total",
    "A family nothing updated.",
));

#[test]
fn scaled_values_are_exact_decimals_and_zero_series_are_written() {
    let registry = Registry::new();
    registry.register(&BUSY);
    registry.register(&DRIFT);
    registry.register(&BINARY);
    registry.register(&UNSEEN);
    BUSY.add_duration(Duration::from_millis(1500));
    DRIFT.set_raw(-250);
    BINARY.set_raw(512);
    let text = TextEncoder::encode_to_string(&registry);
    assert!(
        text.contains("\nagentrun_enc_busy_seconds_total 1.5\n"),
        "{text}"
    );
    assert!(
        text.contains("\nagentrun_enc_drift_milliseconds -0.25\n"),
        "{text}"
    );
    assert!(text.contains("\nagentrun_enc_binary_ratio 0.5\n"), "{text}");
    assert!(text.contains("\nagentrun_enc_unseen_total 0\n"), "{text}");
    assert!(text.ends_with('\n'));
}

#[test]
fn number_formatting() {
    let mut out = String::new();
    write_unsigned(&mut out, 2_010_500_000, 1_000_000_000);
    out.push(' ');
    write_unsigned(&mut out, 3_000_000_000, 1_000_000_000);
    out.push(' ');
    write_unsigned(&mut out, 7, 1_000_000_000);
    out.push(' ');
    write_unsigned(&mut out, u64::MAX, 1);
    out.push(' ');
    write_signed(&mut out, i64::MIN, 1);
    out.push(' ');
    write_signed(&mut out, -1, 1000);
    assert_eq!(
        out,
        "2.0105 3 0.000000007 18446744073709551615 -9223372036854775808 -0.001"
    );
    assert_eq!(decimal_digits(1), Some(0));
    assert_eq!(decimal_digits(1000), Some(3));
    assert_eq!(decimal_digits(1024), None);
    assert_eq!(
        TextEncoder::CONTENT_TYPE,
        "text/plain; version=0.0.4; charset=utf-8"
    );
}

/// A family whose series are made while the process runs.
struct Guests {
    descriptor: Descriptor,
    guests: parking_lot::Mutex<Vec<(String, i64)>>,
}

impl MetricFamily for Guests {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn kind(&self) -> MetricKind {
        MetricKind::Gauge
    }

    fn label_names(&self) -> &'static [&'static str] {
        &["guest"]
    }

    fn label_value(&self, _series: usize, _label: usize) -> &'static str {
        ""
    }

    fn visit(&self, visitor: &mut dyn FnMut(usize, Sample<'_>)) {
        for (at, (_, value)) in self.guests.lock().iter().enumerate() {
            visitor(at, Sample::Gauge(*value));
        }
    }

    fn visit_labelled(&self, visitor: &mut dyn FnMut(&[&str], Sample<'_>)) {
        for (guest, value) in self.guests.lock().iter() {
            visitor(&[guest], Sample::Gauge(*value));
        }
    }
}

#[test]
fn a_family_may_make_its_labels_as_it_is_read() {
    static GUESTS: Guests = Guests {
        descriptor: Descriptor::new("agentrun_enc_guests", "Guests."),
        guests: parking_lot::Mutex::new(Vec::new()),
    };
    let registry = Registry::new();
    assert!(registry.register(&GUESTS));
    let text = || TextEncoder::encode_to_string(&registry);
    assert!(!text().contains("agentrun_enc_guests{"));
    *GUESTS.guests.lock() = vec![("a\"b".to_owned(), 3), ("c".to_owned(), -1)];
    let series = "agentrun_enc_guests{guest=\"a\\\"b\"} 3\nagentrun_enc_guests{guest=\"c\"} -1\n";
    assert!(text().contains(series), "{}", text());
    GUESTS.guests.lock().truncate(1);
    assert!(!text().contains("guest=\"c\""));
}
