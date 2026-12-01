//! The sentry's 17 metric families, declared once in this order; the control channel's `Metrics`
//! reply carries their samples, and the OCI runtime renders them. Each family is an
//! `agentrun-metrics` descriptor built in a constant context, so a bad name fails the build.

use agentrun_metrics::Descriptor;
use agentrun_sentry_control::{MetricKind, MetricSample};

/// A family: its descriptor and its kind on the wire (a histogram travels as counters).
#[derive(Clone, Copy, Debug)]
pub struct Family {
    pub descriptor: Descriptor,
    pub kind: MetricKind,
}

const fn counter(name: &'static str, help: &'static str) -> Family {
    Family {
        descriptor: Descriptor::new(name, help),
        kind: MetricKind::Counter,
    }
}

const fn gauge(name: &'static str, help: &'static str) -> Family {
    Family {
        descriptor: Descriptor::new(name, help),
        kind: MetricKind::Gauge,
    }
}

pub const EXITS: Family = counter(
    "agentrun_sentry_exits_total",
    "Exits of tenant threads to the sentry, by reason: syscall, fault, exception, signal, kick.",
);
pub const REFUSED_CALLS: Family = counter(
    "agentrun_sentry_refused_calls_total",
    "Calls that the sentry refused because it serves no such number, by number.",
);
pub const REFUSED_REQUESTS: Family = counter(
    "agentrun_sentry_refused_requests_total",
    "Requests that the sentry refused, or answered with no effect, by a rule of its own, where the guest kernel would serve the caller, by kind.",
);
pub const PROCESSES: Family = gauge(
    "agentrun_sentry_processes",
    "Tenant processes that the sentry holds.",
);
pub const THREADS: Family = gauge(
    "agentrun_sentry_threads",
    "Tenant threads that the sentry holds.",
);
pub const PROCESSES_STARTED: Family = counter(
    "agentrun_sentry_processes_started_total",
    "Tenant processes that the sentry started.",
);
pub const THREADS_STARTED: Family = counter(
    "agentrun_sentry_threads_started_total",
    "Tenant threads that the sentry started.",
);
pub const STUCK_FOUND: Family = counter(
    "agentrun_sentry_stuck_found_total",
    "Stops that the watchdog found: a thread, a control request or the dispatch of async events.",
);
pub const LOG_SUPPRESSED: Family = counter(
    "agentrun_sentry_log_suppressed_total",
    "Records of the log that its rate held back, by kind: refused, control, watchdog.",
);
pub const LOG_LOST: Family = counter(
    "agentrun_sentry_log_lost_total",
    "Lines of the log that a full pipe dropped.",
);
pub const RESIDENT_BYTES: Family = gauge(
    "agentrun_sentry_resident_bytes",
    "The sentry's own resident memory, in bytes.",
);
pub const HOST_THREADS: Family = gauge("agentrun_sentry_host_threads", "The sentry's own threads.");
pub const DESCRIPTORS: Family = gauge(
    "agentrun_sentry_descriptors",
    "The sentry's own descriptors.",
);
pub const CALL_METRICS_ON: Family = gauge(
    "agentrun_sentry_call_metrics_on",
    "1 while the sentry counts each call by number.",
);
pub const DISPATCH_METRICS_ON: Family = gauge(
    "agentrun_sentry_dispatch_metrics_on",
    "1 while the sentry times the dispatch of each call.",
);
pub const CALLS: Family = counter(
    "agentrun_sentry_calls_total",
    "Calls of tenant threads, by number, while the call metrics are on.",
);
pub const DISPATCH_CYCLES: Family = counter(
    "agentrun_sentry_dispatch_cycles",
    "The time stamp counter's cycles of each call's dispatch, while the dispatch metrics are on.",
);

/// The 17 families in their order.
pub const FAMILIES: [Family; 17] = [
    EXITS,
    REFUSED_CALLS,
    REFUSED_REQUESTS,
    PROCESSES,
    THREADS,
    PROCESSES_STARTED,
    THREADS_STARTED,
    STUCK_FOUND,
    LOG_SUPPRESSED,
    LOG_LOST,
    RESIDENT_BYTES,
    HOST_THREADS,
    DESCRIPTORS,
    CALL_METRICS_ON,
    DISPATCH_METRICS_ON,
    CALLS,
    DISPATCH_CYCLES,
];

/// The exit reasons in the order of the core's counts.
pub const EXIT_REASONS: [&str; 5] = ["syscall", "fault", "exception", "signal", "kick"];
/// The log's limit kinds.
pub const LOG_KINDS: [&str; 3] = ["refused", "control", "watchdog"];
/// The histogram's buckets: 17 bounds `2^(8+i) - 1`, then `+Inf`.
pub const DISPATCH_BUCKETS: usize = 18;
/// Refused calls from this number up share one label.
pub const REFUSED_CALL_TOP: u32 = 1024;
/// Counted calls from this number up share one label.
pub const CALL_TOP: u32 = 511;

/// What one `Metrics` reply reports.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub exits: [u64; 5],
    /// (number, count) with each count above 0; the number 1,024 stands for every number above.
    pub refused_calls: Vec<(u32, u64)>,
    /// (kind, count) with each count above 0.
    pub refused_requests: Vec<(&'static str, u64)>,
    pub processes: u64,
    pub threads: u64,
    pub processes_started: u64,
    pub threads_started: u64,
    pub stuck_found: u64,
    pub log_suppressed: [u64; 3],
    pub log_lost: u64,
    /// Sent only when read.
    pub resident_bytes: Option<u64>,
    pub host_threads: Option<u64>,
    pub descriptors: Option<u64>,
    pub call_metrics_on: bool,
    pub dispatch_metrics_on: bool,
    /// (number, count) with each count above 0; 511 stands for every number above.
    pub calls: Vec<(u32, u64)>,
    /// The dispatches of each bucket, not cumulative.
    pub dispatch_buckets: [u64; DISPATCH_BUCKETS],
    pub dispatch_sum: u64,
    pub dispatch_count: u64,
}

fn sample(f: &Family, suffix: &str, labels: Vec<(String, String)>, value: u64) -> MetricSample {
    MetricSample {
        name: format!("{}{suffix}", f.descriptor.name()),
        kind: f.kind,
        labels,
        value,
    }
}

fn label(key: &str, value: impl ToString) -> Vec<(String, String)> {
    vec![(key.to_owned(), value.to_string())]
}

/// The upper bound of bucket `i`, as `le` reads it.
pub fn bucket_bound(i: usize) -> String {
    if i + 1 >= DISPATCH_BUCKETS {
        "+Inf".to_owned()
    } else {
        ((1u64 << (8 + i)) - 1).to_string()
    }
}

/// The samples of a snapshot, family by family in the declared order.
pub fn samples(s: &Snapshot) -> Vec<MetricSample> {
    let mut out = Vec::with_capacity(64);
    for (reason, &v) in EXIT_REASONS.iter().zip(&s.exits) {
        out.push(sample(&EXITS, "", label("reason", reason), v));
    }
    for &(nr, v) in &s.refused_calls {
        out.push(sample(&REFUSED_CALLS, "", label("nr", nr), v));
    }
    for &(what, v) in &s.refused_requests {
        out.push(sample(&REFUSED_REQUESTS, "", label("what", what), v));
    }
    out.push(sample(&PROCESSES, "", vec![], s.processes));
    out.push(sample(&THREADS, "", vec![], s.threads));
    out.push(sample(&PROCESSES_STARTED, "", vec![], s.processes_started));
    out.push(sample(&THREADS_STARTED, "", vec![], s.threads_started));
    out.push(sample(&STUCK_FOUND, "", vec![], s.stuck_found));
    for (kind, &v) in LOG_KINDS.iter().zip(&s.log_suppressed) {
        out.push(sample(&LOG_SUPPRESSED, "", label("kind", kind), v));
    }
    out.push(sample(&LOG_LOST, "", vec![], s.log_lost));
    for (f, v) in [
        (&RESIDENT_BYTES, s.resident_bytes),
        (&HOST_THREADS, s.host_threads),
        (&DESCRIPTORS, s.descriptors),
    ] {
        if let Some(v) = v {
            out.push(sample(f, "", vec![], v));
        }
    }
    out.push(sample(
        &CALL_METRICS_ON,
        "",
        vec![],
        u64::from(s.call_metrics_on),
    ));
    out.push(sample(
        &DISPATCH_METRICS_ON,
        "",
        vec![],
        u64::from(s.dispatch_metrics_on),
    ));
    for &(nr, v) in &s.calls {
        out.push(sample(&CALLS, "", label("nr", nr), v));
    }
    let mut cumulative = 0u64;
    for (i, &v) in s.dispatch_buckets.iter().enumerate() {
        cumulative = cumulative.saturating_add(v);
        out.push(sample(
            &DISPATCH_CYCLES,
            "_bucket",
            label("le", bucket_bound(i)),
            cumulative,
        ));
    }
    out.push(sample(&DISPATCH_CYCLES, "_sum", vec![], s.dispatch_sum));
    out.push(sample(&DISPATCH_CYCLES, "_count", vec![], s.dispatch_count));
    out
}

/// The family a sample's name belongs to: its name, or a histogram's `_bucket`, `_sum` or
/// `_count`.
pub fn family_of(name: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|f| {
        let n = f.descriptor.name();
        name == n
            || (n == DISPATCH_CYCLES.descriptor.name()
                && ["_bucket", "_sum", "_count"]
                    .iter()
                    .any(|s| name.strip_prefix(n) == Some(s)))
    })
}

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;
