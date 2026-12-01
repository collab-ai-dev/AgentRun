//! The `metrics` command's text: the samples of the sentry's `Metrics` reply as families of the
//! workspace's one encoder of the Prometheus text, each sample with the label `container` first.
//! The dispatch histogram's cumulative bucket counters become one histogram again.
//!
//! The encoder renders families whose names, help and labels live for the whole process; the
//! command renders once and ends, so it leaks the few strings of one reply into them.

use agentrun_metrics::{
    Descriptor, HistogramSample, MetricFamily, MetricKind, Registry, Sample, TextEncoder,
};
use agentrun_sentry_control::{MetricKind as WireKind, MetricSample};

/// The help of a sample whose family no table of this build declares.
pub const UNKNOWN_HELP: &str = "A metric of the container's sentry.";

/// The family the encoder's registry always renders, which this text leaves out.
const REGISTRY_OWN: &str = "agentrun_metrics_name_conflicts_total";

/// The sentry's families and their help.
pub const FAMILIES: [(&str, &str); 17] = [
    (
        "agentrun_sentry_exits_total",
        "Exits of tenant threads to the sentry, by reason: syscall, fault, exception, signal, kick.",
    ),
    (
        "agentrun_sentry_refused_calls_total",
        "Calls that the sentry refused because it serves no such number, by number.",
    ),
    (
        "agentrun_sentry_refused_requests_total",
        "Requests that the sentry refused, or answered with no effect, by a rule of its own, where the guest kernel would serve the caller, by kind.",
    ),
    (
        "agentrun_sentry_processes",
        "Tenant processes that the sentry holds.",
    ),
    (
        "agentrun_sentry_threads",
        "Tenant threads that the sentry holds.",
    ),
    (
        "agentrun_sentry_processes_started_total",
        "Tenant processes that the sentry started.",
    ),
    (
        "agentrun_sentry_threads_started_total",
        "Tenant threads that the sentry started.",
    ),
    (
        "agentrun_sentry_stuck_found_total",
        "Stops that the watchdog found: a thread, a control request or the dispatch of async events.",
    ),
    (
        "agentrun_sentry_log_suppressed_total",
        "Records of the log that its rate held back, by kind: refused, control, watchdog.",
    ),
    (
        "agentrun_sentry_log_lost_total",
        "Lines of the log that a full pipe dropped.",
    ),
    (
        "agentrun_sentry_resident_bytes",
        "The sentry's own resident memory, in bytes.",
    ),
    ("agentrun_sentry_host_threads", "The sentry's own threads."),
    (
        "agentrun_sentry_descriptors",
        "The sentry's own descriptors.",
    ),
    (
        "agentrun_sentry_call_metrics_on",
        "1 while the sentry counts each call by number.",
    ),
    (
        "agentrun_sentry_dispatch_metrics_on",
        "1 while the sentry times the dispatch of each call.",
    ),
    (
        "agentrun_sentry_calls_total",
        "Calls of tenant threads, by number, while the call metrics are on.",
    ),
    (
        "agentrun_sentry_dispatch_cycles",
        "The time stamp counter's cycles of each call's dispatch, while the dispatch metrics are on.",
    ),
];

/// The help of a family: the table's, or the default; trimmed, each line break a space.
pub fn help_of(name: &str) -> String {
    let help = FAMILIES
        .iter()
        .find(|(n, _)| *n == name)
        .map_or(UNKNOWN_HELP, |(_, h)| *h);
    help.trim().replace(['\r', '\n'], " ")
}

/// Whether a name is a Prometheus name, `[a-zA-Z_:][a-zA-Z0-9_:]*`.
pub fn is_metric_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_' || b == b':')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b':')
}

/// Whether the encoder can carry a family name: `agentrun_` and then `[a-z0-9_]`, not ending in
/// `_`.
fn encoder_takes(name: &str) -> bool {
    name.len() > "agentrun_".len()
        && name.starts_with("agentrun_")
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !name.ends_with('_')
}

fn leak(text: &str) -> &'static str {
    Box::leak(text.to_owned().into_boxed_str())
}

/// One series' reading.
#[derive(Debug)]
enum Reading {
    Counter(u64),
    Gauge(i64),
    Histogram {
        counts: Vec<u64>,
        overflow: u64,
        sum: u64,
    },
}

/// A family of one reply.
#[derive(Debug)]
struct ReplyFamily {
    descriptor: Descriptor,
    kind: MetricKind,
    labels: &'static [&'static str],
    edges: &'static [f64],
    series: Vec<(Vec<&'static str>, Reading)>,
}

impl MetricFamily for ReplyFamily {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn kind(&self) -> MetricKind {
        self.kind
    }

    fn label_names(&self) -> &'static [&'static str] {
        self.labels
    }

    fn label_value(&self, series: usize, label: usize) -> &'static str {
        self.series
            .get(series)
            .and_then(|(values, _)| values.get(label))
            .copied()
            .unwrap_or("")
    }

    fn visit(&self, visitor: &mut dyn FnMut(usize, Sample<'_>)) {
        for (i, (_, reading)) in self.series.iter().enumerate() {
            match reading {
                Reading::Counter(v) => visitor(i, Sample::Counter(*v)),
                Reading::Gauge(v) => visitor(i, Sample::Gauge(*v)),
                Reading::Histogram {
                    counts,
                    overflow,
                    sum,
                } => visitor(
                    i,
                    Sample::Histogram(HistogramSample {
                        edges: self.edges,
                        counts,
                        overflow: *overflow,
                        sum: *sum,
                    }),
                ),
            }
        }
    }
}

/// A histogram rebuilt from its cumulative bucket counters, or `None` when the buckets' bounds do
/// not rise or their count is not one more than the bounds.
fn histogram(name: &str, samples: &[MetricSample], container: &'static str) -> Option<ReplyFamily> {
    if !encoder_takes(name) {
        return None;
    }
    let bucket = format!("{name}_bucket");
    let mut bounds = Vec::new();
    let mut cumulative = Vec::new();
    for s in samples.iter().filter(|s| s.name == bucket) {
        let [(key, le)] = s.labels.as_slice() else {
            return None;
        };
        if key != "le" {
            return None;
        }
        if let Ok(bound) = le.parse::<u64>() {
            bounds.push(bound);
        }
        cumulative.push(s.value);
    }
    if cumulative.len() != bounds.len() + 1 || !bounds.windows(2).all(|w| w[0] < w[1]) {
        return None;
    }
    let mut counts = Vec::with_capacity(bounds.len());
    let mut before = 0u64;
    for c in &cumulative[..bounds.len()] {
        counts.push(c.wrapping_sub(before));
        before = *c;
    }
    let overflow = cumulative[bounds.len()].wrapping_sub(before);
    let sum = samples
        .iter()
        .find(|s| s.name == format!("{name}_sum"))
        .map_or(0, |s| s.value);
    let edges: Vec<f64> = bounds.iter().map(|b| *b as f64).collect();
    Some(ReplyFamily {
        descriptor: Descriptor::new(leak(name), leak(&help_of(name))).with_scale(1),
        kind: MetricKind::Histogram,
        labels: &["container"],
        edges: Box::leak(edges.into_boxed_slice()),
        series: vec![(
            vec![container],
            Reading::Histogram {
                counts,
                overflow,
                sum,
            },
        )],
    })
}

/// Renders a `Metrics` reply as Prometheus text for the container `id`.
pub fn render(id: &str, samples: &[MetricSample]) -> String {
    let container = leak(id);
    let registry: &'static Registry = Box::leak(Box::new(Registry::new()));
    let valid: Vec<&MetricSample> = samples
        .iter()
        .filter(|s| is_metric_name(&s.name) && encoder_takes(&s.name))
        .collect();

    // The histograms: a name whose `_bucket` samples carry `le`.
    let mut histogram_names: Vec<String> = Vec::new();
    for s in &valid {
        if let Some(base) = s.name.strip_suffix("_bucket")
            && s.labels.iter().any(|(k, _)| k == "le")
            && !histogram_names.iter().any(|h| h == base)
        {
            histogram_names.push(base.to_owned());
        }
    }
    let owned: Vec<MetricSample> = valid.iter().map(|s| (*s).clone()).collect();
    for name in &histogram_names {
        if let Some(family) = histogram(name, &owned, container) {
            registry.register(Box::leak(Box::new(family)));
        }
    }
    let in_histogram = |n: &str| {
        histogram_names.iter().any(|h| {
            n.strip_prefix(h.as_str())
                .is_some_and(|rest| matches!(rest, "_bucket" | "_sum" | "_count"))
        })
    };

    // The counters and gauges, by name, their series in the order the sentry sent them.
    let mut families: Vec<ReplyFamily> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for s in valid.iter().filter(|s| !in_histogram(&s.name)) {
        let keys: Vec<&str> = s.labels.iter().map(|(k, _)| k.as_str()).collect();
        let at = match names.iter().position(|n| *n == s.name) {
            Some(at) => at,
            None => {
                let mut labels = vec!["container"];
                labels.extend(keys.iter().map(|k| leak(k)));
                families.push(ReplyFamily {
                    descriptor: Descriptor::new(leak(&s.name), leak(&help_of(&s.name)))
                        .with_scale(1),
                    kind: match s.kind {
                        WireKind::Counter => MetricKind::Counter,
                        WireKind::Gauge => MetricKind::Gauge,
                    },
                    labels: Box::leak(labels.into_boxed_slice()),
                    edges: &[],
                    series: Vec::new(),
                });
                names.push(s.name.clone());
                names.len() - 1
            }
        };
        let family = &mut families[at];
        if family.labels.len() != keys.len() + 1
            || family.labels[1..].iter().zip(&keys).any(|(a, b)| a != b)
        {
            continue;
        }
        let mut values = vec![container];
        values.extend(s.labels.iter().map(|(_, v)| leak(v)));
        let reading = match family.kind {
            MetricKind::Gauge => Reading::Gauge(i64::try_from(s.value).unwrap_or(i64::MAX)),
            _ => Reading::Counter(s.value),
        };
        family.series.push((values, reading));
    }
    for family in families {
        registry.register(Box::leak(Box::new(family)));
    }
    let text = TextEncoder::encode_to_string(registry);
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let named = if line.starts_with('#') {
            line.split(' ').nth(2)
        } else {
            line.split([' ', '{']).next()
        };
        if named == Some(REGISTRY_OWN) {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[cfg(test)]
#[path = "metrics_text.test.rs"]
mod tests;
