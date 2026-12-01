use super::*;

#[test]
fn each_family_has_a_valid_name_a_period_and_total_on_a_counter() {
    let mut names = std::collections::BTreeSet::new();
    for f in &FAMILIES {
        let name = f.descriptor.name();
        assert!(name.starts_with("agentrun_sentry_"));
        assert!(f.descriptor.help().ends_with('.'), "{name}");
        assert!(names.insert(name), "{name} twice");
        let histogram = name == DISPATCH_CYCLES.descriptor.name();
        if f.kind == MetricKind::Counter && !histogram {
            assert!(name.ends_with("_total"), "{name}");
        }
        if f.kind == MetricKind::Gauge {
            assert!(!name.ends_with("_total"), "{name}");
        }
    }
    assert_eq!(names.len(), 17);
}

#[test]
fn the_histogram_is_eighteen_cumulative_buckets_then_sum_and_count() {
    let mut s = Snapshot::default();
    s.dispatch_buckets[0] = 2;
    s.dispatch_buckets[3] = 1;
    s.dispatch_buckets[17] = 4;
    s.dispatch_sum = 99;
    s.dispatch_count = 7;
    let all = samples(&s);
    let buckets: Vec<&MetricSample> = all
        .iter()
        .filter(|m| m.name == "agentrun_sentry_dispatch_cycles_bucket")
        .collect();
    assert_eq!(buckets.len(), 18);
    assert_eq!(buckets[0].labels, vec![("le".to_owned(), "255".to_owned())]);
    assert_eq!(buckets[1].labels[0].1, "511");
    assert_eq!(buckets[16].labels[0].1, "16777215");
    assert_eq!(buckets[17].labels[0].1, "+Inf");
    let values: Vec<u64> = buckets.iter().map(|b| b.value).collect();
    assert_eq!(values[..4], [2, 2, 2, 3]);
    assert_eq!(values[17], 7);
    let tail: Vec<&str> = all[all.len() - 2..]
        .iter()
        .map(|m| m.name.as_str())
        .collect();
    assert_eq!(
        tail,
        [
            "agentrun_sentry_dispatch_cycles_sum",
            "agentrun_sentry_dispatch_cycles_count"
        ]
    );
    for m in &all {
        assert!(family_of(&m.name).is_some(), "{} has no family", m.name);
    }
    assert!(family_of("agentrun_sentry_exits_total_bucket").is_none());
}

#[test]
fn own_usage_is_sent_only_when_read_and_labels_are_kept() {
    let s = Snapshot {
        refused_calls: vec![(7, 1), (1024, 3)],
        refused_requests: vec![("huge-map", 2)],
        calls: vec![(0, 10), (511, 4)],
        resident_bytes: Some(4096),
        ..Snapshot::default()
    };
    let all = samples(&s);
    assert!(
        all.iter()
            .any(|m| m.name == "agentrun_sentry_resident_bytes")
    );
    assert!(!all.iter().any(|m| m.name == "agentrun_sentry_descriptors"));
    let refused: Vec<&str> = all
        .iter()
        .filter(|m| m.name == "agentrun_sentry_refused_calls_total")
        .map(|m| m.labels[0].1.as_str())
        .collect();
    assert_eq!(refused, ["7", "1024"]);
    assert_eq!(
        all.iter()
            .filter(|m| m.name == "agentrun_sentry_exits_total")
            .count(),
        5
    );
    assert_eq!(
        all.iter()
            .filter(|m| m.name == "agentrun_sentry_log_suppressed_total")
            .count(),
        3
    );
}
