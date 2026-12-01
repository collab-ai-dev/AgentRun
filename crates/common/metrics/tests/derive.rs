#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use agentrun_metrics::{
    Collection, Counter, Gauge, Histogram, LabelSet, MetricFamily, MetricKind, Registry,
    ShardedCounter, ShardedHistogram, TextEncoder,
};

#[derive(Clone, Copy, Debug, LabelSet)]
enum StatusClass {
    #[label(value = "2xx")]
    Success,
    #[label(value = "4xx")]
    ClientError,
    #[label(value = "5xx")]
    ServerError,
}

#[derive(Clone, Copy, Debug, LabelSet)]
enum Taker {
    Create,
    Restore,
}

#[derive(Clone, Copy, Debug, LabelSet)]
enum Outcome {
    Hit,
    Miss,
}

#[derive(Clone, Copy, Debug, LabelSet)]
struct Take {
    taker: Taker,
    outcome: Outcome,
}

const HTTP_EDGES: [f64; 7] = [0.001, 0.005, 0.01, 0.05, 0.1, 0.5, 1.0];
const WRITTEN_EDGES: [f64; 3] = [10.0, 100.0, 1000.0];

#[derive(Collection)]
#[metrics(prefix = "agentrun_demo_")]
struct DemoMetrics {
    /// HTTP requests answered,
    /// by status class.
    http_requests_total: ShardedCounter<16, StatusClass, { StatusClass::CARDINALITY }>,
    /// The time to answer an HTTP request.
    #[metric(buckets = HTTP_EDGES)]
    http_request_duration_seconds: ShardedHistogram<16, 7>,
    #[metric(help = "Jail stock takes, by taker and outcome.")]
    jail_stock_takes_total: Counter<Take, { Take::CARDINALITY }>,
    /// Calls waiting.
    #[metric(name = "agentrun_demo_waiting_calls")]
    waiting: Gauge,
    /// The share of reserved memory a pause wrote.
    #[metric(buckets = WRITTEN_EDGES, scale = 1)]
    pause_written_permille: Histogram<3>,
    /// Busy time, counted in microseconds.
    #[metric(scale = 1_000_000)]
    busy_seconds_total: Counter,
}

static DEMO: DemoMetrics = DemoMetrics::new();
static REGISTRY: Registry = Registry::new();

#[test]
fn a_struct_label_set_crosses_its_fields() {
    assert_eq!(Take::CARDINALITY, 4);
    assert_eq!(Take::NAMES, &["taker", "outcome"]);
    let take = Take {
        taker: Taker::Restore,
        outcome: Outcome::Hit,
    };
    assert_eq!(take.index(), 2);
    let first = Take {
        taker: Taker::Create,
        outcome: Outcome::Miss,
    };
    assert_eq!(first.index(), 1);
    assert_eq!(Take::value(2, 0), "restore");
    assert_eq!(Take::value(2, 1), "hit");
    assert_eq!(StatusClass::NAMES, &["status_class"]);
    let indexes: Vec<usize> = [
        StatusClass::Success,
        StatusClass::ClientError,
        StatusClass::ServerError,
    ]
    .iter()
    .map(LabelSet::index)
    .collect();
    assert_eq!(indexes, vec![0, 1, 2]);
}

#[test]
fn a_collection_registers_and_renders_every_family() {
    assert_eq!(REGISTRY.register_collection(&DEMO), 6);
    let mut kinds = Vec::new();
    DEMO.visit(&mut |family: &dyn MetricFamily| {
        kinds.push((family.descriptor().name(), family.kind()));
    });
    assert_eq!(
        kinds,
        vec![
            ("agentrun_demo_http_requests_total", MetricKind::Counter),
            (
                "agentrun_demo_http_request_duration_seconds",
                MetricKind::Histogram
            ),
            ("agentrun_demo_jail_stock_takes_total", MetricKind::Counter),
            ("agentrun_demo_waiting_calls", MetricKind::Gauge),
            (
                "agentrun_demo_pause_written_permille",
                MetricKind::Histogram
            ),
            ("agentrun_demo_busy_seconds_total", MetricKind::Counter),
        ]
    );

    DEMO.http_requests_total
        .with(StatusClass::ClientError)
        .inc();
    DEMO.http_request_duration_seconds
        .observe_duration(Duration::from_millis(3));
    DEMO.jail_stock_takes_total
        .with(Take {
            taker: Taker::Restore,
            outcome: Outcome::Miss,
        })
        .add(2);
    DEMO.waiting.set(4);
    DEMO.pause_written_permille.observe(250);
    DEMO.busy_seconds_total
        .add_duration(Duration::from_micros(2_500_001));

    let text = TextEncoder::encode_to_string(&REGISTRY);
    let expect = [
        "# HELP agentrun_demo_http_requests_total HTTP requests answered, by status class.\n",
        "# TYPE agentrun_demo_http_requests_total counter\n",
        "agentrun_demo_http_requests_total{status_class=\"2xx\"} 0\n",
        "agentrun_demo_http_requests_total{status_class=\"4xx\"} 1\n",
        "agentrun_demo_http_requests_total{status_class=\"5xx\"} 0\n",
        "agentrun_demo_http_request_duration_seconds_bucket{le=\"0.001\"} 0\n",
        "agentrun_demo_http_request_duration_seconds_bucket{le=\"0.005\"} 1\n",
        "agentrun_demo_http_request_duration_seconds_bucket{le=\"+Inf\"} 1\n",
        "agentrun_demo_http_request_duration_seconds_sum 0.003\n",
        "agentrun_demo_http_request_duration_seconds_count 1\n",
        "# HELP agentrun_demo_jail_stock_takes_total Jail stock takes, by taker and outcome.\n",
        "agentrun_demo_jail_stock_takes_total{taker=\"create\",outcome=\"hit\"} 0\n",
        "agentrun_demo_jail_stock_takes_total{taker=\"restore\",outcome=\"miss\"} 2\n",
        "# TYPE agentrun_demo_waiting_calls gauge\nagentrun_demo_waiting_calls 4\n",
        "agentrun_demo_pause_written_permille_bucket{le=\"100\"} 0\n",
        "agentrun_demo_pause_written_permille_bucket{le=\"1000\"} 1\n",
        "agentrun_demo_pause_written_permille_sum 250\n",
        "agentrun_demo_busy_seconds_total 2.500001\n",
    ];
    for line in expect {
        assert!(text.contains(line), "missing {line:?} in\n{text}");
    }
    // Families come in the order of their names.
    let order: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("# TYPE "))
        .map(|line| line.split(' ').next().unwrap())
        .collect();
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(order, sorted);
    assert_eq!(order.len(), 7);
}

#[test]
fn default_builds_the_same_collection() {
    let local = DemoMetrics::default();
    local.waiting.inc();
    assert_eq!(local.waiting.value(), 1);
    assert_eq!(local.busy_seconds_total.descriptor().scale(), 1_000_000);
}
