use super::*;

fn counter(name: &str, labels: &[(&str, &str)], value: u64) -> MetricSample {
    MetricSample {
        name: name.to_owned(),
        kind: WireKind::Counter,
        labels: labels
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        value,
    }
}

fn gauge(name: &str, value: u64) -> MetricSample {
    MetricSample {
        kind: WireKind::Gauge,
        ..counter(name, &[], value)
    }
}

/// The 18 cumulative buckets, the sum and the count of the dispatch histogram.
fn dispatch(cumulative: [u64; 18], sum: u64) -> Vec<MetricSample> {
    let mut out = Vec::new();
    for (i, c) in cumulative.iter().enumerate() {
        let le = if i == 17 {
            "+Inf".to_owned()
        } else {
            ((1u64 << (8 + i)) - 1).to_string()
        };
        out.push(counter(
            "agentrun_sentry_dispatch_cycles_bucket",
            &[("le", &le)],
            *c,
        ));
    }
    out.push(counter("agentrun_sentry_dispatch_cycles_sum", &[], sum));
    out.push(counter(
        "agentrun_sentry_dispatch_cycles_count",
        &[],
        cumulative[17],
    ));
    out
}

#[test]
fn a_running_containers_text() {
    let mut samples = vec![
        counter("agentrun_sentry_exits_total", &[("reason", "syscall")], 40),
        counter("agentrun_sentry_exits_total", &[("reason", "fault")], 2),
        gauge("agentrun_sentry_descriptors", 11),
        counter("agentrun_sentry_refused_calls_total", &[("nr", "1024")], 1),
    ];
    let mut cumulative = [0u64; 18];
    for (i, c) in cumulative.iter_mut().enumerate() {
        *c = if i < 3 { i as u64 } else { 3 };
    }
    cumulative[17] = 5;
    samples.extend(dispatch(cumulative, 900));
    let text = render("c1", &samples);
    assert!(text.contains(
        "# HELP agentrun_sentry_exits_total Exits of tenant threads to the sentry, by reason: syscall, fault, exception, signal, kick.\n"
    ));
    assert!(text.contains("# TYPE agentrun_sentry_exits_total counter\n"));
    assert!(text.contains("agentrun_sentry_exits_total{container=\"c1\",reason=\"syscall\"} 40\n"));
    assert!(text.contains("agentrun_sentry_exits_total{container=\"c1\",reason=\"fault\"} 2\n"));
    assert!(text.contains("# TYPE agentrun_sentry_descriptors gauge\n"));
    assert!(text.contains("agentrun_sentry_descriptors{container=\"c1\"} 11\n"));
    assert!(text.contains("# TYPE agentrun_sentry_dispatch_cycles histogram\n"));
    assert!(
        text.contains("agentrun_sentry_dispatch_cycles_bucket{container=\"c1\",le=\"255\"} 0\n")
    );
    assert!(
        text.contains("agentrun_sentry_dispatch_cycles_bucket{container=\"c1\",le=\"511\"} 1\n")
    );
    assert!(
        text.contains(
            "agentrun_sentry_dispatch_cycles_bucket{container=\"c1\",le=\"16777215\"} 3\n"
        )
    );
    assert!(
        text.contains("agentrun_sentry_dispatch_cycles_bucket{container=\"c1\",le=\"+Inf\"} 5\n")
    );
    assert!(text.contains("agentrun_sentry_dispatch_cycles_sum{container=\"c1\"} 900\n"));
    assert!(text.contains("agentrun_sentry_dispatch_cycles_count{container=\"c1\"} 5\n"));
    assert!(!text.contains("agentrun_metrics_name_conflicts_total"));
    // Families in the order of their names.
    let order: Vec<&str> = text
        .lines()
        .filter(|l| l.starts_with("# TYPE"))
        .map(|l| l.split(' ').nth(2).unwrap())
        .collect();
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(order, sorted);
    // Each family's comment lines come once.
    assert_eq!(
        text.matches("# TYPE agentrun_sentry_exits_total").count(),
        1
    );
}

#[test]
fn an_unknown_family_gets_the_default_help_and_values_are_escaped() {
    let samples = vec![counter(
        "agentrun_sentry_new_total",
        &[("path", "a\\b\"c\nd")],
        3,
    )];
    let text = render("c\"1", &samples);
    assert!(
        text.contains("# HELP agentrun_sentry_new_total A metric of the container's sentry.\n")
    );
    assert!(
        text.contains(
            "agentrun_sentry_new_total{container=\"c\\\"1\",path=\"a\\\\b\\\"c\\nd\"} 3\n"
        )
    );
}

#[test]
fn bad_names_are_left_out_and_bad_buckets_write_no_histogram() {
    let mut samples = vec![
        counter("9bad", &[], 1),
        counter("agentrun_sentry_has space", &[], 1),
        gauge("agentrun_sentry_threads", 4),
    ];
    let mut cumulative = [1u64; 18];
    cumulative[17] = 1;
    let mut buckets = dispatch(cumulative, 1);
    // Bounds that do not rise.
    buckets[3].labels[0].1 = "100".to_owned();
    samples.extend(buckets);
    let text = render("c1", &samples);
    assert!(!text.contains("9bad"));
    assert!(!text.contains("has space"));
    assert!(text.contains("agentrun_sentry_threads{container=\"c1\"} 4\n"));
    assert!(!text.contains("dispatch_cycles"));
}

#[test]
fn help_text_is_trimmed_with_line_breaks_as_spaces() {
    assert_eq!(
        help_of("agentrun_sentry_processes"),
        "Tenant processes that the sentry holds."
    );
    assert_eq!(help_of("x"), UNKNOWN_HELP);
    assert!(
        FAMILIES
            .iter()
            .all(|(n, h)| n.starts_with("agentrun_sentry_") && h.ends_with('.'))
    );
    assert!(is_metric_name("a:b_c9"));
    assert!(!is_metric_name("9a"));
    assert!(!is_metric_name(""));
}
